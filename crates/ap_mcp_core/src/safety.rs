//! The rules a call must pass before it reaches the vehicle.

use crate::{Profile, SkillError, VehicleKind};

/// Bounds on what a movement may ask for. A request over a limit is refused,
/// never quietly reduced.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    /// Greatest height above home, in metres.
    pub max_altitude_m: f32,
    /// Greatest horizontal distance from where the vehicle's position
    /// estimate started, in metres.
    pub max_distance_m: f32,
    /// Greatest speed, in metres per second.
    pub max_speed_m_s: f32,
}

impl Limits {
    /// The limits used unless the server is started with others.
    pub const DEFAULT: Self = Self {
        max_altitude_m: 30.0,
        max_distance_m: 200.0,
        max_speed_m_s: 10.0,
    };
}

impl Default for Limits {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Parameters that guard the vehicle and so cannot be changed through the
/// server: fences, failsafes, arming checks, avoidance and the safety switch.
pub const PROTECTED_PARAMETER_PREFIXES: &[&str] =
    &["FENCE_", "FS_", "ARMING_", "AFS_", "AVOID_", "BRD_SAFETY"];
/// Failsafe settings of a subsystem, such as `BATT_FS_LOW_ACT`, carry this in their name.
const FAILSAFE_MARKER: &str = "_FS_";
/// Protected parameters that no prefix covers: the throttle failsafe, the
/// automatic disarm, and the IDs the vehicle and its ground station go by.
const PROTECTED_PARAMETER_NAMES: &[&str] = &[
    "THR_FAILSAFE",
    "DISARM_DELAY",
    "SYSID_THISMAV",
    "SYSID_MYGCS",
    "SYSID_ENFORCE",
    "MAV_SYSID",
    "MAV_GCS_SYSID",
];

/// The mode that runs whatever mission is on board.
const AUTO_MODE: &str = "AUTO";

/// The safety settings the server was started with.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Safety {
    /// The tool set on offer.
    pub profile: Profile,
    /// Whether skills that change the vehicle may run on real hardware. When
    /// false they run only on a vehicle that reports itself as a simulator.
    pub allow_real_vehicle: bool,
    /// Whether the mission-running mode may be selected.
    pub allow_auto_mode: bool,
    /// Bounds on movement.
    pub limits: Limits,
}

fn refused(tool: &str, reason: String) -> SkillError {
    SkillError::Refused {
        tool: tool.to_owned(),
        reason,
    }
}

impl Safety {
    /// Refuses a height above home that is not positive or is over the limit.
    pub fn check_altitude(&self, tool: &str, altitude_m: f32) -> Result<(), SkillError> {
        let max = self.limits.max_altitude_m;
        if !altitude_m.is_finite() || altitude_m <= 0.0 {
            return Err(refused(
                tool,
                format!("altitude must be above 0 m, got {altitude_m}"),
            ));
        }
        if altitude_m > max {
            return Err(refused(
                tool,
                format!("{altitude_m} m is above the server's altitude limit of {max} m"),
            ));
        }
        Ok(())
    }

    /// Refuses a horizontal distance from the origin that is over the limit.
    pub fn check_distance(&self, tool: &str, distance_m: f32) -> Result<(), SkillError> {
        let max = self.limits.max_distance_m;
        if !distance_m.is_finite() || distance_m > max {
            return Err(refused(
                tool,
                format!(
                    "the target is {distance_m:.0} m from the start point, beyond the server's \
                     distance limit of {max} m"
                ),
            ));
        }
        Ok(())
    }

    /// Refuses a speed that is not positive or is over the limit.
    pub fn check_speed(&self, tool: &str, speed_m_s: f32) -> Result<(), SkillError> {
        let max = self.limits.max_speed_m_s;
        if !speed_m_s.is_finite() || speed_m_s <= 0.0 || speed_m_s > max {
            return Err(refused(
                tool,
                format!("speed must be above 0 and at most {max} m/s, got {speed_m_s}"),
            ));
        }
        Ok(())
    }

    /// The modes that may be selected on this kind of vehicle. Pilot-flown modes
    /// are left out because the server has no sticks.
    pub fn settable_modes(&self, kind: VehicleKind) -> Vec<&'static str> {
        let mut modes: Vec<&'static str> = match kind {
            VehicleKind::Copter => vec!["GUIDED", "LOITER", "BRAKE", "LAND", "RTL", "SMART_RTL"],
            VehicleKind::Plane => vec!["GUIDED", "LOITER", "RTL", "QLOITER", "QLAND", "QRTL"],
            VehicleKind::Rover => vec!["GUIDED", "HOLD", "LOITER", "RTL", "SMART_RTL"],
            VehicleKind::Sub | VehicleKind::Other => Vec::new(),
        };
        if self.allow_auto_mode && !modes.is_empty() {
            modes.push(AUTO_MODE);
        }
        modes
    }

    /// Refuses a mode that is not in [`Safety::settable_modes`].
    pub fn check_mode(&self, tool: &str, kind: VehicleKind, mode: &str) -> Result<(), SkillError> {
        let allowed = self.settable_modes(kind);
        if allowed.contains(&mode) {
            return Ok(());
        }
        let why = if mode == AUTO_MODE && !allowed.is_empty() {
            "AUTO runs whatever mission is on the vehicle and is off unless the server is \
             started with --allow-auto-mode"
                .to_owned()
        } else if allowed.is_empty() {
            format!("mode changes are not supported on a {kind:?} yet")
        } else {
            format!(
                "{mode} is not a mode this server may select on a {kind:?}; it may select {}",
                allowed.join(", ")
            )
        };
        Err(refused(tool, why))
    }

    /// Refuses a parameter that guards the vehicle.
    pub fn check_parameter_write(&self, tool: &str, name: &str) -> Result<(), SkillError> {
        let protected = PROTECTED_PARAMETER_PREFIXES
            .iter()
            .any(|prefix| name.starts_with(prefix))
            || name.contains(FAILSAFE_MARKER)
            || PROTECTED_PARAMETER_NAMES.contains(&name);
        if protected {
            return Err(refused(
                tool,
                format!(
                    "{name} is a fence, failsafe, arming-check, avoidance or identity setting; \
                     these cannot be changed through this server"
                ),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn safety() -> Safety {
        Safety::default()
    }

    #[test]
    fn an_altitude_over_the_limit_is_refused_with_the_limit() {
        let e = safety().check_altitude("takeoff", 31.0).unwrap_err();
        assert!(e.to_string().contains("30 m"), "{e}");
        assert!(safety().check_altitude("takeoff", 30.0).is_ok());
    }

    #[test]
    fn an_altitude_that_is_not_a_positive_number_is_refused() {
        for bad in [0.0, -5.0, f32::NAN, f32::INFINITY] {
            assert!(safety().check_altitude("takeoff", bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn distance_and_speed_limits_are_enforced() {
        assert!(safety().check_distance("goto", 200.0).is_ok());
        assert!(safety().check_distance("goto", 201.0).is_err());
        assert!(safety().check_distance("goto", f32::NAN).is_err());
        assert!(safety().check_speed("set_speed", 10.0).is_ok());
        assert!(safety().check_speed("set_speed", 10.5).is_err());
        assert!(safety().check_speed("set_speed", 0.0).is_err());
    }

    #[test]
    fn manual_modes_are_never_settable() {
        for mode in ["STABILIZE", "ACRO", "ALT_HOLD", "FLIP"] {
            let e = safety().check_mode("set_mode", VehicleKind::Copter, mode);
            assert!(e.is_err(), "{mode}");
        }
        assert!(
            safety()
                .check_mode("set_mode", VehicleKind::Copter, "RTL")
                .is_ok()
        );
    }

    #[test]
    fn auto_needs_its_own_switch() {
        let e = safety()
            .check_mode("set_mode", VehicleKind::Copter, "AUTO")
            .unwrap_err();
        assert!(e.to_string().contains("--allow-auto-mode"), "{e}");
        let allowing = Safety {
            allow_auto_mode: true,
            ..safety()
        };
        assert!(
            allowing
                .check_mode("set_mode", VehicleKind::Copter, "AUTO")
                .is_ok()
        );
    }

    #[test]
    fn a_vehicle_kind_without_a_mode_list_refuses_every_mode() {
        let e = safety()
            .check_mode("set_mode", VehicleKind::Sub, "GUIDED")
            .unwrap_err();
        assert!(e.to_string().contains("not supported"), "{e}");
    }

    #[test]
    fn fence_failsafe_and_arming_parameters_cannot_be_written() {
        for name in [
            "FENCE_ENABLE",
            "FS_THR_ENABLE",
            "ARMING_CHECK",
            "BATT_FS_LOW_ACT",
            "BATT2_FS_CRT_ACT",
            "THR_FAILSAFE",
            "AFS_ENABLE",
            "AVOID_ENABLE",
            "DISARM_DELAY",
            "SYSID_THISMAV",
            "MAV_SYSID",
            "BRD_SAFETY_DEFLT",
        ] {
            assert!(
                safety()
                    .check_parameter_write("set_parameter", name)
                    .is_err()
            );
        }
        assert!(
            safety()
                .check_parameter_write("set_parameter", "WP_SPD")
                .is_ok()
        );
    }
}

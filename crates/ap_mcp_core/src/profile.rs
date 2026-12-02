//! Profiles decide which skills a server offers.

use crate::SkillInfo;

/// The set of skills the server was started with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Profile {
    /// Skills that only read from the vehicle.
    #[default]
    Readonly,
    /// Every skill, including those that fly and configure the vehicle.
    Flight,
}

impl Profile {
    /// Whether this profile offers the skill.
    pub fn allows(self, info: &SkillInfo) -> bool {
        match self {
            Profile::Readonly => !info.class.changes_vehicle(),
            Profile::Flight => true,
        }
    }
}

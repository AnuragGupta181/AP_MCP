//! ArduPilot's published parameter documentation: names, units, ranges and choices.
//! It describes the latest release, so it advises and never overrides the vehicle.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use ap_mcp_core::VehicleKind;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

const DOCS_URL_BASE: &str = "https://autotest.ardupilot.org/Parameters";
const DOCS_FILE: &str = "apm.pdef.json";
/// A downloaded copy is used for this long before it is fetched again.
const CACHE_MAX_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(30);
const CACHE_DIR_NAME: &str = "ap_mcp";
/// How much a query word found in the name counts, against one found in the text.
const NAME_MATCH_WEIGHT: usize = 3;

/// What is documented about one parameter.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ParamDoc {
    /// Full parameter name.
    pub name: String,
    /// Short human title.
    pub display_name: String,
    /// What the parameter does.
    pub description: String,
    /// Units of the value, when it has any.
    pub units: Option<String>,
    /// Lowest and highest documented value.
    pub range: Option<(f32, f32)>,
    /// The meaning of each allowed value, for parameters that are a choice.
    pub values: BTreeMap<String, String>,
    /// The meaning of each bit, for parameters that are a set of flags.
    pub bitmask: BTreeMap<String, String>,
    /// Whether the vehicle sets this itself.
    pub read_only: bool,
    /// Whether a change only takes effect after a reboot.
    pub reboot_required: bool,
}

impl ParamDoc {
    /// Checks a new value against what is documented, saying what is wrong with it.
    pub fn check_value(&self, value: f32) -> Result<(), String> {
        let name = &self.name;
        if let Some((low, high)) = self.range {
            if value < low || value > high {
                return Err(format!(
                    "{value} is outside the documented range of {name}, {low} to {high}"
                ));
            }
        } else if !self.values.is_empty() {
            let allowed = self
                .values
                .keys()
                .any(|key| key.parse::<f32>().is_ok_and(|choice| choice == value));
            if !allowed {
                let choices = self
                    .values
                    .iter()
                    .map(|(key, meaning)| format!("{key} ({meaning})"))
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err(format!(
                    "{value} is not a documented value of {name}; the choices are {choices}"
                ));
            }
        }
        Ok(())
    }
}

/// One parameter as the documentation file spells it.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawDoc {
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    description: String,
    units: Option<String>,
    range: Option<RawRange>,
    #[serde(default)]
    values: BTreeMap<String, String>,
    #[serde(default)]
    bitmask: BTreeMap<String, String>,
    read_only: Option<String>,
    reboot_required: Option<String>,
}

#[derive(Deserialize)]
struct RawRange {
    low: String,
    high: String,
}

fn is_true(flag: &Option<String>) -> bool {
    flag.as_deref() == Some("True")
}

/// The documentation for one firmware.
#[derive(Debug, Default)]
pub struct ParamDocSet {
    by_name: BTreeMap<String, ParamDoc>,
}

impl ParamDocSet {
    /// Reads a documentation file's text. Entries that are not parameters are skipped.
    pub fn parse(json: &str) -> Result<Self, String> {
        let groups: BTreeMap<String, BTreeMap<String, serde_json::Value>> =
            serde_json::from_str(json)
                .map_err(|e| format!("the parameter documentation is not readable: {e}"))?;
        let mut by_name = BTreeMap::new();
        for (name, raw) in groups.into_values().flatten() {
            let Ok(raw) = serde_json::from_value::<RawDoc>(raw) else {
                continue;
            };
            let range = raw
                .range
                .and_then(|r| Some((r.low.trim().parse().ok()?, r.high.trim().parse().ok()?)));
            let doc = ParamDoc {
                name: name.clone(),
                display_name: raw.display_name,
                description: raw.description,
                units: raw.units,
                range,
                values: raw.values,
                bitmask: raw.bitmask,
                read_only: is_true(&raw.read_only),
                reboot_required: is_true(&raw.reboot_required),
            };
            by_name.insert(name, doc);
        }
        Ok(Self { by_name })
    }

    /// What is documented about a parameter, by its full name.
    pub fn get(&self, name: &str) -> Option<&ParamDoc> {
        self.by_name.get(name)
    }

    /// How many parameters are documented.
    pub fn len(&self) -> usize {
        self.by_name.len()
    }

    /// Whether nothing is documented.
    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }

    /// The parameters that best match the words in `query`, best first.
    ///
    /// Every word must appear somewhere in the parameter's name, title or description.
    pub fn search(&self, query: &str, limit: usize) -> Vec<&ParamDoc> {
        let words: Vec<String> = query
            .split_whitespace()
            .map(str::to_ascii_lowercase)
            .collect();
        if words.is_empty() {
            return Vec::new();
        }
        let mut scored: Vec<(usize, &ParamDoc)> = self
            .by_name
            .values()
            .filter_map(|doc| {
                let name = doc.name.to_ascii_lowercase();
                let text = format!("{} {}", doc.display_name, doc.description).to_ascii_lowercase();
                let mut score = 0;
                for word in &words {
                    if name.contains(word.as_str()) {
                        score += NAME_MATCH_WEIGHT;
                    } else if text.contains(word.as_str()) {
                        score += 1;
                    } else {
                        return None;
                    }
                }
                Some((score, doc))
            })
            .collect();
        // Stable, so equal scores stay in name order.
        scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        scored.into_iter().take(limit).map(|(_, doc)| doc).collect()
    }
}

/// Where the documentation comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocSource {
    /// Downloaded from ArduPilot's site on first use and kept for a week.
    Download,
    /// One file, used for every vehicle.
    File(PathBuf),
    /// No documentation; nothing is downloaded.
    Off,
}

/// Parameter documentation, loaded the first time it is needed.
pub struct ParamDocs {
    source: DocSource,
    loaded: Mutex<HashMap<VehicleKind, Arc<ParamDocSet>>>,
}

impl ParamDocs {
    /// Documentation from `source`. Nothing is read or downloaded until it is asked for.
    pub fn new(source: DocSource) -> Self {
        Self {
            source,
            loaded: Mutex::new(HashMap::new()),
        }
    }

    /// Documentation that is already in memory, for every kind of vehicle.
    pub fn fixed(set: ParamDocSet) -> Self {
        let set = Arc::new(set);
        let loaded = [
            VehicleKind::Copter,
            VehicleKind::Plane,
            VehicleKind::Rover,
            VehicleKind::Sub,
            VehicleKind::Other,
        ]
        .into_iter()
        .map(|kind| (kind, Arc::clone(&set)))
        .collect();
        Self {
            source: DocSource::Off,
            loaded: Mutex::new(loaded),
        }
    }

    /// The documentation for one kind of vehicle, or why there is none.
    pub async fn for_kind(&self, kind: VehicleKind) -> Result<Arc<ParamDocSet>, String> {
        let mut loaded = self.loaded.lock().await;
        if let Some(set) = loaded.get(&kind) {
            return Ok(Arc::clone(set));
        }
        let text = match &self.source {
            DocSource::Off => {
                return Err("parameter documentation is switched off".to_owned());
            }
            DocSource::File(path) => read_file(path)?,
            DocSource::Download => {
                let firmware = firmware_directory(kind)
                    .ok_or_else(|| format!("there is no parameter documentation for a {kind:?}"))?;
                tokio::task::spawn_blocking(move || cached_download(firmware))
                    .await
                    .map_err(|e| format!("the documentation download did not finish: {e}"))??
            }
        };
        let set = Arc::new(ParamDocSet::parse(&text)?);
        loaded.insert(kind, Arc::clone(&set));
        Ok(set)
    }
}

/// The directory on ArduPilot's site holding a firmware's documentation.
fn firmware_directory(kind: VehicleKind) -> Option<&'static str> {
    match kind {
        VehicleKind::Copter => Some("ArduCopter"),
        VehicleKind::Plane => Some("ArduPlane"),
        VehicleKind::Rover => Some("Rover"),
        VehicleKind::Sub => Some("ArduSub"),
        VehicleKind::Other => None,
    }
}

fn read_file(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("could not read {}: {e}", path.display()))
}

/// The per-user cache directory for this program, when the platform has one.
fn cache_dir() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Library/Caches"))
    } else {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
    };
    base.map(|base| base.join(CACHE_DIR_NAME))
}

fn is_fresh(path: &Path) -> bool {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|modified| SystemTime::now().duration_since(modified).ok())
        .is_some_and(|age| age < CACHE_MAX_AGE)
}

/// Returns the documentation text, from the cache when it is recent enough.
/// A failed download falls back to an old cached copy when there is one.
fn cached_download(firmware: &'static str) -> Result<String, String> {
    let cached = cache_dir().map(|dir| dir.join(format!("{firmware}-{DOCS_FILE}")));
    if let Some(path) = cached.as_deref().filter(|path| is_fresh(path)) {
        return read_file(path);
    }
    let url = format!("{DOCS_URL_BASE}/{firmware}/{DOCS_FILE}");
    match download(&url) {
        Ok(text) => {
            if let Some(path) = &cached {
                // Failing to save only means the next run downloads again.
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = std::fs::write(path, &text);
            }
            Ok(text)
        }
        Err(reason) => match cached.as_deref().filter(|path| path.exists()) {
            Some(stale) => {
                tracing::warn!("{reason}; using the older copy at {}", stale.display());
                read_file(stale)
            }
            None => Err(reason),
        },
    }
}

fn download(url: &str) -> Result<String, String> {
    tracing::info!("downloading parameter documentation from {url}");
    let failed = |e: ureq::Error| format!("could not download {url}: {e}");
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(DOWNLOAD_TIMEOUT))
        .build()
        .into();
    let mut response = agent.get(url).call().map_err(failed)?;
    response.body_mut().read_to_string().map_err(failed)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) const SAMPLE: &str = r#"{
        "": {
            "WP_SPD": {
                "Description": "Defines the speed which the aircraft will attempt to maintain horizontally during a waypoint mission",
                "DisplayName": "Waypoint Speed",
                "Range": {"high": "20", "low": "0.1"},
                "Units": "m/s"
            },
            "FRAME_CLASS": {
                "Description": "Controls major frame class for multicopter component",
                "DisplayName": "Frame Class",
                "Values": {"0": "Undefined", "1": "Quad", "2": "Hexa"},
                "RebootRequired": "True"
            }
        },
        "BATT_": {
            "BATT_CAPACITY": {
                "Description": "Capacity of the battery in mAh when full",
                "DisplayName": "Battery capacity",
                "Units": "mAh"
            },
            "BATT_FS_LOW_ACT": {
                "Description": "What action the vehicle should perform if it hits a low battery failsafe",
                "DisplayName": "Low battery failsafe action",
                "Values": {"0": "None", "1": "Land", "2": "RTL"}
            }
        },
        "json": {"version": 0}
    }"#;

    pub(crate) fn sample() -> ParamDocSet {
        ParamDocSet::parse(SAMPLE).unwrap()
    }

    #[test]
    fn parameters_are_read_and_the_version_entry_is_skipped() {
        let set = sample();
        assert_eq!(set.len(), 4);
        let speed = set.get("WP_SPD").unwrap();
        assert_eq!(speed.units.as_deref(), Some("m/s"));
        assert_eq!(speed.range, Some((0.1, 20.0)));
        assert!(set.get("FRAME_CLASS").unwrap().reboot_required);
        assert!(set.get("version").is_none());
    }

    #[test]
    fn a_value_outside_the_range_is_explained() {
        let set = sample();
        let speed = set.get("WP_SPD").unwrap();
        assert!(speed.check_value(5.0).is_ok());
        let e = speed.check_value(50.0).unwrap_err();
        assert!(e.contains("0.1 to 20"), "{e}");
    }

    #[test]
    fn a_value_that_is_not_one_of_the_choices_lists_them() {
        let set = sample();
        let frame = set.get("FRAME_CLASS").unwrap();
        assert!(frame.check_value(1.0).is_ok());
        let e = frame.check_value(9.0).unwrap_err();
        assert!(e.contains("1 (Quad)"), "{e}");
    }

    #[test]
    fn a_parameter_with_no_range_or_choices_accepts_any_value() {
        assert!(
            sample()
                .get("BATT_CAPACITY")
                .unwrap()
                .check_value(1e6)
                .is_ok()
        );
    }

    #[test]
    fn search_needs_every_word_and_prefers_matches_in_the_name() {
        let set = sample();
        let names = |query: &str| -> Vec<&str> {
            set.search(query, 10)
                .iter()
                .map(|d| d.name.as_str())
                .collect()
        };
        assert_eq!(names("battery failsafe"), vec!["BATT_FS_LOW_ACT"]);
        assert_eq!(names("batt"), vec!["BATT_CAPACITY", "BATT_FS_LOW_ACT"]);
        assert_eq!(names("speed"), vec!["WP_SPD"]);
        assert!(names("gimbal").is_empty());
        assert!(names("   ").is_empty());
        assert_eq!(set.search("batt", 1).len(), 1);
    }

    #[tokio::test]
    async fn switched_off_documentation_says_so() {
        let docs = ParamDocs::new(DocSource::Off);
        let e = docs.for_kind(VehicleKind::Copter).await.unwrap_err();
        assert!(e.contains("switched off"), "{e}");
    }

    #[tokio::test]
    async fn a_missing_file_is_named() {
        let docs = ParamDocs::new(DocSource::File("/nonexistent/pdef.json".into()));
        let e = docs.for_kind(VehicleKind::Copter).await.unwrap_err();
        assert!(e.contains("/nonexistent/pdef.json"), "{e}");
    }
}

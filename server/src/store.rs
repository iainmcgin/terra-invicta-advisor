//! Loads `snapshot.dat`, `odds.dat`, `screen.dat` and `log.dat` from the folder the mod writes them to.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::thread;
use std::time::{Duration, SystemTime};

use jsonschema::Validator;
use jsonschema::error::{ValidationError, ValidationErrorKind};
use serde::de::DeserializeOwned;
use serde_json::Value;
use serde_path_to_error::Segment;

use crate::contract::{Log, Odds, Screen, Snapshot};
use crate::older_files;

/// The age past which `snapshot.dat` is out of date: the mod writes it every few seconds while
/// the game runs. It writes the other files less often, so their age says less.
pub const STALE_AFTER_SECONDS: u64 = 30;

/// How far a file's date can be ahead of this computer's clock before its age has no meaning. That
/// clock can differ a little from the one of Windows.
const CLOCK_SLACK: Duration = Duration::from_secs(60);

/// Completes "The snapshot is ..." or "The odds file is ...".
pub const DATED_IN_THE_FUTURE: &str = "dated more than a minute in the future: the clocks of the \
    game and of this server disagree, so its age is not known.";

/// The only `format_version` this server reads.
const FORMAT_VERSION: i64 = 1;

/// The most bytes that are read: far more than the 2 MB that the mod writes in a long campaign.
const MOST_BYTES: u64 = 64 << 20;

/// How long to wait before the second read. The mod can replace a file while the server reads it,
/// and on Windows that can briefly make the file missing, locked or incomplete.
const RETRY_DELAY: Duration = Duration::from_millis(50);

static SNAPSHOT_SCHEMA: LazyLock<Validator> =
    LazyLock::new(|| compile(include_str!("../../contract/snapshot.schema.json")));
static ODDS_SCHEMA: LazyLock<Validator> =
    LazyLock::new(|| compile(include_str!("../../contract/odds.schema.json")));
static SCREEN_SCHEMA: LazyLock<Validator> =
    LazyLock::new(|| compile(include_str!("../../contract/screen.schema.json")));
static LOG_SCHEMA: LazyLock<Validator> =
    LazyLock::new(|| compile(include_str!("../../contract/log.schema.json")));

fn compile(schema: &str) -> Validator {
    let schema: Value = serde_json::from_str(schema).expect("the schema is JSON");
    jsonschema::options()
        .should_validate_formats(true)
        .build(&schema)
        .expect("the schema compiles")
}

/// The folder holding the mod's files.
#[derive(Clone)]
pub struct Store {
    pub data_dir: PathBuf,
}

/// The contents of one file, and how long ago it was written.
#[derive(Debug)]
pub struct Loaded<T> {
    pub value: T,
    pub age_seconds: u64,
    /// Whether the file is dated more than a minute ahead of this computer's clock. `age_seconds`
    /// is then 0 and has no meaning.
    pub clocks_disagree: bool,
}

/// Why a file could not be loaded. The messages are read by the AI advisor and
/// the player, so the only value of the file that they quote is its `format_version`.
#[derive(thiserror::Error, Debug)]
pub enum StoreError {
    #[error(
        "{} does not exist. Start the game with the advisor mod enabled and load a \
         campaign. If one is already loaded, check that the server is reading the \
         folder the mod writes to.",
        path.display()
    )]
    Missing { path: PathBuf },
    #[error(
        "{} cannot be read: {reason}. Try again in a few seconds. If it still \
         fails, reload the campaign so that the mod writes the file again.",
        path.display()
    )]
    Unreadable { path: PathBuf, reason: String },
    #[error(
        "{} has format_version {found}, but this server reads version \
         {FORMAT_VERSION}. {}",
        path.display(),
        if *found > FORMAT_VERSION {
            "Update the server."
        } else {
            "Update the mod."
        }
    )]
    Version { path: PathBuf, found: i64 },
    #[error(
        "{} does not match the expected format at {field} (failed check: {check}). \
         Update the mod and the server to matching releases. If they already match, \
         report this as a bug.",
        path.display()
    )]
    Invalid {
        path: PathBuf,
        /// A JSON pointer into the file, or `the top level` if the root itself failed.
        field: String,
        check: String,
    },
}

/// When a file was written, and its length.
pub type Stamp = (SystemTime, u64);

impl Store {
    /// Returns a stamp that changes when the mod writes a new snapshot. It is much cheaper than
    /// reading the file.
    pub fn stamp(&self) -> Option<Stamp> {
        self.stamp_of("snapshot.dat")
    }

    pub(crate) fn stamp_of(&self, name: &str) -> Option<Stamp> {
        let file = fs::metadata(self.data_dir.join(name)).ok()?;
        Some((file.modified().ok()?, file.len()))
    }

    /// Reads `snapshot.dat` and checks it against its schema. Blocks, and tries once more after
    /// 50 ms if the file is missing or unreadable.
    ///
    /// Fields that an older mod did not write are added to `unknown`.
    ///
    /// # Errors
    ///
    /// Returns what the player can do about it, if the file still cannot be read, has another
    /// `format_version` or does not match its schema.
    pub fn snapshot(&self) -> Result<Loaded<Snapshot>, StoreError> {
        let mut loaded = self.load("snapshot.dat", &SNAPSHOT_SCHEMA, thread::sleep)?;
        older_files::list_what_is_missing(&mut loaded.value);
        Ok(loaded)
    }

    /// Reads `odds.dat`, like [`Store::snapshot`].
    pub fn odds(&self) -> Result<Loaded<Odds>, StoreError> {
        self.load("odds.dat", &ODDS_SCHEMA, thread::sleep)
    }

    /// Reads `screen.dat`, like [`Store::snapshot`].
    pub fn screen(&self) -> Result<Loaded<Screen>, StoreError> {
        self.load("screen.dat", &SCREEN_SCHEMA, thread::sleep)
    }

    /// Reads `log.dat`, like [`Store::snapshot`]. The mod writes it only when something in it
    /// changed, so its age is no sign of a problem.
    pub fn log(&self) -> Result<Loaded<Log>, StoreError> {
        self.load("log.dat", &LOG_SCHEMA, thread::sleep)
    }

    /// `pause` is `thread::sleep`, except in tests, which use it to change the
    /// file between the two reads.
    fn load<T: DeserializeOwned>(
        &self,
        name: &str,
        schema: &Validator,
        pause: impl FnOnce(Duration),
    ) -> Result<Loaded<T>, StoreError> {
        let path = self.data_dir.join(name);
        let (json, age_seconds, clocks_disagree) = match read(&path) {
            Err(StoreError::Missing { .. } | StoreError::Unreadable { .. }) => {
                pause(RETRY_DELAY);
                read(&path)?
            }
            result => result?,
        };

        // Before the schema, so that another version's file is reported as such
        // rather than as whichever field it changed.
        match json.get("format_version").and_then(Value::as_i64) {
            Some(FORMAT_VERSION) => {}
            Some(found) => return Err(StoreError::Version { path, found }),
            None => {
                return Err(StoreError::Invalid {
                    path,
                    field: "/format_version".to_string(),
                    check: "an integer is required".to_string(),
                });
            }
        }
        if let Err(error) = schema.validate(&json) {
            return Err(StoreError::Invalid {
                path,
                field: failing_field(&error),
                check: error.kind().keyword().to_string(),
            });
        }
        // The schema allows a few things the types do not, such as `1.0` for an
        // integer. serde's message would quote the value, so only the place is kept.
        let value =
            serde_path_to_error::deserialize(json).map_err(|error| StoreError::Invalid {
                path,
                field: pointer(error.path()),
                check: "type".to_string(),
            })?;
        Ok(Loaded {
            value,
            age_seconds,
            clocks_disagree,
        })
    }
}

/// Returns the parsed file, its age and whether its date is too far ahead. All come from one open
/// handle, so that they describe the same version of it.
fn read(path: &Path) -> Result<(Value, u64, bool), StoreError> {
    let unreadable = |reason: String| StoreError::Unreadable {
        path: path.to_path_buf(),
        reason,
    };
    let io_error = |error: io::Error| match error.kind() {
        io::ErrorKind::NotFound => StoreError::Missing {
            path: path.to_path_buf(),
        },
        _ => unreadable(error.to_string()),
    };

    let file = File::open(path).map_err(io_error)?;
    let metadata = file.metadata().map_err(io_error)?;
    let modified = metadata.modified().map_err(io_error)?;
    if metadata.len() > MOST_BYTES {
        return Err(unreadable(format!(
            "it is longer than {} MB",
            MOST_BYTES >> 20
        )));
    }
    let mut bytes = Vec::new();
    // The file can grow while it is read.
    file.take(MOST_BYTES)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    let json = serde_json::from_slice(&bytes)
        .map_err(|error| unreadable(format!("it is not complete JSON ({error})")))?;

    // A date ahead of the clock gives an age of zero.
    let age = SystemTime::now().duration_since(modified);
    let clocks_disagree = age.as_ref().is_err_and(|e| e.duration() > CLOCK_SLACK);
    Ok((json, age.unwrap_or_default().as_secs(), clocks_disagree))
}

/// Returns a JSON pointer to the field that failed. For a missing or unexpected field, jsonschema
/// points at the object around it.
fn failing_field(error: &ValidationError) -> String {
    let object = error.instance_path().to_string();
    match error.kind() {
        ValidationErrorKind::Required {
            property: Value::String(name),
        } => format!("{object}/{name}"),
        ValidationErrorKind::AdditionalProperties { unexpected } if !unexpected.is_empty() => {
            format!("{object}/{}", unexpected[0])
        }
        _ if object.is_empty() => "the top level".to_string(),
        _ => object,
    }
}

/// Returns the JSON pointer for a path that serde stopped at, written as [`failing_field`] writes
/// the schema's.
fn pointer(path: &serde_path_to_error::Path) -> String {
    let pointer: String = path
        .iter()
        .filter_map(|segment| match segment {
            Segment::Seq { index } => Some(format!("/{index}")),
            Segment::Map { key } => Some(format!("/{}", key.replace('~', "~0").replace('/', "~1"))),
            Segment::Enum { .. } | Segment::Unknown => None,
        })
        .collect();
    if pointer.is_empty() {
        "the top level".to_string()
    } else {
        pointer
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const SNAPSHOT: &str = include_str!("../../contract/samples/snapshot.json");
    const ODDS: &str = include_str!("../../contract/samples/odds.json");

    /// A data folder in which `snapshot.dat` holds `contents`.
    fn folder(contents: &str) -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("snapshot.dat"), contents).unwrap();
        let store = Store {
            data_dir: dir.path().to_path_buf(),
        };
        (dir, store)
    }

    fn set_mtime(store: &Store, time: SystemTime) {
        File::options()
            .write(true)
            .open(store.data_dir.join("snapshot.dat"))
            .unwrap()
            .set_modified(time)
            .unwrap();
    }

    /// The sample with `change` applied to it.
    fn changed(change: impl FnOnce(&mut Value)) -> String {
        let mut sample: Value = serde_json::from_str(SNAPSHOT).unwrap();
        change(&mut sample);
        sample.to_string()
    }

    /// The error for a `snapshot.dat` holding `contents`.
    fn error(contents: &str) -> (StoreError, String) {
        let (_dir, store) = folder(contents);
        let error = store.snapshot().expect_err("the file is bad");
        let message = error.to_string();
        assert!(message.contains("snapshot.dat"), "no file name: {message}");
        (error, message)
    }

    /// Loads the snapshot, running `during_pause` if the store waits to retry.
    /// Also returns the waits, so tests can tell whether it did.
    fn load_counting(
        store: &Store,
        during_pause: impl FnOnce(),
    ) -> (Result<Loaded<Snapshot>, StoreError>, Vec<Duration>) {
        let mut pauses = Vec::new();
        let result = store.load("snapshot.dat", &SNAPSHOT_SCHEMA, |delay| {
            pauses.push(delay);
            during_pause();
        });
        (result, pauses)
    }

    /// Such a file is not the mod's, and would fill the memory.
    #[test]
    fn a_file_that_is_far_too_long_is_not_read() {
        let (_dir, store) = folder("");
        let file = File::options()
            .write(true)
            .open(store.data_dir.join("snapshot.dat"))
            .unwrap();
        file.set_len(MOST_BYTES + 1).unwrap();
        let said = store.snapshot().expect_err("too long").to_string();
        assert!(said.contains("longer than 64 MB"), "{said}");
    }

    #[test]
    fn loads_sample() {
        let (dir, store) = folder(SNAPSHOT);
        fs::write(dir.path().join("odds.dat"), ODDS).unwrap();

        let snapshot = store.snapshot().expect("the snapshot sample loads");
        let odds = store.odds().expect("the odds sample loads");

        let mut expected: Value = serde_json::from_str(SNAPSHOT).unwrap();
        // An optional field that is null loads as if it were missing.
        for faction in expected["factions"].as_array_mut().unwrap() {
            faction
                .as_object_mut()
                .unwrap()
                .retain(|key, value| !(value.is_null() && key.starts_with("control_point_")));
        }
        assert_eq!(serde_json::to_value(snapshot.value).unwrap(), expected);
        let expected: Value = serde_json::from_str(ODDS).unwrap();
        assert_eq!(serde_json::to_value(odds.value).unwrap(), expected);
    }

    #[test]
    fn age_comes_from_mtime() {
        let (_dir, store) = folder(SNAPSHOT);
        set_mtime(&store, SystemTime::now() - Duration::from_secs(100));

        let age = store.snapshot().unwrap().age_seconds;

        assert!((100..=102).contains(&age), "age was {age}");
    }

    #[test]
    fn future_mtime_is_age_zero() {
        let (_dir, store) = folder(SNAPSHOT);
        set_mtime(&store, SystemTime::now() + Duration::from_secs(100));

        assert_eq!(store.snapshot().unwrap().age_seconds, 0);
    }

    #[test]
    fn a_file_more_than_a_minute_in_the_future_means_the_clocks_disagree() {
        let (_dir, store) = folder(SNAPSHOT);
        for (ahead, disagree) in [(30, false), (100, true)] {
            set_mtime(&store, SystemTime::now() + Duration::from_secs(ahead));

            let loaded = store.snapshot().unwrap();

            assert_eq!(loaded.clocks_disagree, disagree, "{ahead} seconds ahead");
        }
    }

    #[test]
    fn missing_file_says_start_game_and_load_campaign() {
        let (_dir, store) = folder(SNAPSHOT);

        let error = store.odds().expect_err("there is no odds.dat");

        assert!(matches!(error, StoreError::Missing { .. }), "{error:?}");
        let message = error.to_string();
        for part in ["odds.dat", "Start the game", "load a campaign"] {
            assert!(message.contains(part), "no {part:?} in: {message}");
        }
    }

    #[test]
    fn truncated_file_is_unreadable() {
        let (error, _) = error(&SNAPSHOT[..SNAPSHOT.len() / 2]);

        assert!(matches!(error, StoreError::Unreadable { .. }), "{error:?}");
    }

    #[test]
    fn a_file_that_opens_but_cannot_be_read_is_unreadable() {
        let (dir, store) = folder(SNAPSHOT);
        // A directory opens but cannot be read, even by root.
        fs::create_dir(dir.path().join("odds.dat")).unwrap();

        let error = store.odds().expect_err("odds.dat is a directory");

        assert!(matches!(error, StoreError::Unreadable { .. }), "{error:?}");
    }

    #[test]
    fn version_2_says_update_the_server() {
        // Also breaks the schema, as a newer format would.
        let (error, message) = error(r#"{"format_version": 2}"#);

        assert!(
            matches!(error, StoreError::Version { found: 2, .. }),
            "{error:?}"
        );
        assert!(message.contains("Update the server"), "{message}");
    }

    #[test]
    fn version_0_says_update_the_mod() {
        let (error, message) = error(r#"{"format_version": 0}"#);

        assert!(
            matches!(error, StoreError::Version { found: 0, .. }),
            "{error:?}"
        );
        assert!(message.contains("Update the mod"), "{message}");
    }

    #[test]
    fn absent_or_non_integer_version_is_invalid() {
        for contents in [
            changed(|s| {
                s.as_object_mut().unwrap().remove("format_version");
            }),
            changed(|s| s["format_version"] = json!("2")),
            changed(|s| s["format_version"] = json!(2.5)),
            "[]".to_string(),
        ] {
            let (error, message) = error(&contents);
            assert!(matches!(error, StoreError::Invalid { .. }), "{error:?}");
            assert!(message.contains("/format_version"), "{message}");
        }
    }

    #[test]
    fn schema_violation_is_invalid() {
        // 6 deserializes as an integer: only the schema rejects it.
        let (error, message) = error(&changed(|s| s["alien"]["threat_lights"] = json!(6)));

        assert!(matches!(error, StoreError::Invalid { .. }), "{error:?}");
        assert!(message.contains("/alien/threat_lights"), "{message}");
        assert!(message.contains("maximum"), "{message}");
    }

    #[test]
    fn invalid_message_names_the_field_without_quoting_it() {
        let cases = [
            (
                changed(|s| s["alien"]["threat_lights"] = json!("sentinel")),
                "/alien/threat_lights",
            ),
            (
                changed(|s| {
                    s["alien"].as_object_mut().unwrap().remove("known_sites");
                }),
                "/alien/known_sites",
            ),
            (
                changed(|s| s["alien"]["surprise"] = json!("sentinel")),
                "/alien/surprise",
            ),
        ];
        for (contents, field) in cases {
            let (_, message) = error(&contents);
            assert!(message.contains(field), "no {field}: {message}");
            assert!(!message.contains("sentinel"), "quotes a value: {message}");
        }
    }

    /// The schema counts `1.0` as an integer, so only the types reject it.
    #[test]
    fn a_value_only_the_types_reject_is_named_without_quoting_it() {
        for field in ["/player_faction/id", "/factions/1/id"] {
            let contents = changed(|s| {
                *s.pointer_mut(field).expect("in the sample") = json!(987654321.0);
            });
            let (error, message) = error(&contents);

            assert!(matches!(error, StoreError::Invalid { .. }), "{error:?}");
            assert!(message.contains(field), "no {field}: {message}");
            assert!(!message.contains("987654321"), "quotes a value: {message}");
        }
    }

    #[test]
    fn retries_once_when_first_read_is_truncated() {
        let (_dir, store) = folder(&SNAPSHOT[..SNAPSHOT.len() / 2]);
        let path = store.data_dir.join("snapshot.dat");

        let (result, pauses) = load_counting(&store, || fs::write(&path, SNAPSHOT).unwrap());

        result.expect("the second read sees the whole file");
        assert_eq!(pauses, [Duration::from_millis(50)]);
    }

    #[test]
    fn retries_once_when_first_read_finds_no_file() {
        let (_dir, store) = folder(SNAPSHOT);
        let path = store.data_dir.join("snapshot.dat");
        fs::remove_file(&path).unwrap();

        let (result, pauses) = load_counting(&store, || fs::write(&path, SNAPSHOT).unwrap());

        result.expect("the second read finds the file");
        assert_eq!(pauses.len(), 1);
    }

    #[test]
    fn a_file_that_stays_bad_is_read_only_twice() {
        let (_dir, store) = folder("{");

        let (result, pauses) = load_counting(&store, || {});

        assert!(matches!(result, Err(StoreError::Unreadable { .. })));
        assert_eq!(pauses.len(), 1);
    }

    #[test]
    fn version_and_schema_errors_are_not_retried() {
        for (contents, is_version) in [
            (r#"{"format_version": 2}"#, true),
            (r#"{"format_version": 1}"#, false),
        ] {
            let (_dir, store) = folder(contents);

            let (result, pauses) = load_counting(&store, || {});

            let error = result.expect_err("the file is bad");
            let expected = if is_version {
                matches!(error, StoreError::Version { found: 2, .. })
            } else {
                matches!(error, StoreError::Invalid { .. })
            };
            assert!(expected, "{contents}: {error:?}");
            assert_eq!(pauses, [], "{contents} was retried");
        }
    }
}

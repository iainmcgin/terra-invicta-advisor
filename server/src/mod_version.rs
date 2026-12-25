//! Whether the installed mod is older than this server, and what that explains.
//!
//! An answer says it once, in `mod_warning`. The notes about single fields that have no
//! value ask here for the reason, so that they do not say it again.

use crate::contract::Snapshot;

/// The first version of the mod that writes every field this server reads. Raise it to
/// `Version` in ModInfo.json when a field is added to the contract. The server's own version
/// can be ahead: not every release of it needs a new mod.
const NEEDED: [u64; 3] = [0, 1, 0];

pub(crate) const OLDER: &str = "The installed mod is older than this server: update it and restart \
    the game. Until then, look up in the game what is missing or \"not known\" here.";

/// Returns whether `version` is older than `needed`, or `None` if it is not numbers with dots
/// between them.
fn is_older_than(version: &str, needed: &[u64]) -> Option<bool> {
    let parts = version.trim().split('.').map(|part| {
        // `parse` would also take "+2".
        let digits = part.bytes().all(|b| b.is_ascii_digit());
        part.parse::<u64>().ok().filter(|_| digits)
    });
    let mut parts = parts.collect::<Option<Vec<_>>>()?;
    let mut needed = needed.to_vec();
    // 0.2 is 0.2.0.
    let length = parts.len().max(needed.len());
    parts.resize(length, 0);
    needed.resize(length, 0);
    Some(parts < needed)
}

/// Returns the text of `mod_warning`, if the mod is known to be older.
pub(crate) fn warning(s: &Snapshot) -> Option<&'static str> {
    (is_older_than(&s.mod_version, &NEEDED) == Some(true)).then_some(OLDER)
}

/// Returns why fields have no value although `unknown` does not list them. `None` if `mod_warning`
/// says it.
pub(crate) fn why_missing(s: &Snapshot) -> Option<&'static str> {
    match is_older_than(&s.mod_version, &NEEDED) {
        Some(true) => None,
        Some(false) => {
            Some("They could not be read; `errors` may say why. Look them up in the game.")
        }
        None => Some(
            "They could not be read; `errors` may say why. Or the mod is older than this server, which its \
             version does not tell. Look them up in the game.",
        ),
    }
}

/// Returns the text that stands for a whole section that the file lacks.
pub(crate) fn section_not_known(s: &Snapshot) -> String {
    match why_missing(s) {
        Some(why) => format!("Not known. {why}"),
        None => "Not known.".to_string(),
    }
}

/// Versions for tests that hold whatever `NEEDED` is.
#[cfg(test)]
pub(crate) const OLD: &str = "0.0.1";
#[cfg(test)]
pub(crate) const CURRENT: &str = "999.0.0";
#[cfg(test)]
pub(crate) const UNREADABLE: &str = "nightly";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_compared_as_numbers() {
        let older = |version| is_older_than(version, &[0, 10, 0]);
        for version in ["0.9.0", "0.2.0", "0.9", "0.9.99.7", "0"] {
            assert_eq!(older(version), Some(true), "{version}");
        }
        for version in ["0.10.0", "0.10", "0.10.0.1", "0.11.0", "1.0", " 0.10.0 "] {
            assert_eq!(older(version), Some(false), "{version}");
        }
    }

    #[test]
    fn a_version_that_is_not_numbers_is_neither_older_nor_newer() {
        for version in [
            "",
            "nightly",
            "0.1.0-beta",
            "v0.1.0",
            "0..1",
            "+0.1",
            "0.-1",
            "99999999999999999999",
        ] {
            assert_eq!(is_older_than(version, &NEEDED), None, "{version}");
        }
    }

    /// Above the mod of this release, it would call that one old. It can be below: a mod that only
    /// corrects something writes the same fields.
    #[test]
    fn the_mod_and_the_server_are_not_older_than_needed() {
        let info = include_str!("../../ModInfo.json");
        let info: serde_json::Value = serde_json::from_str(info).expect("JSON");
        let version = info["Version"].as_str().expect("a version");
        assert_eq!(is_older_than(version, &NEEDED), Some(false), "ModInfo.json");
        let server = env!("CARGO_PKG_VERSION");
        assert_eq!(is_older_than(server, &NEEDED), Some(false), "{server}");
    }

    #[test]
    fn the_mod_of_this_release_is_not_called_old() {
        let info = include_str!("../../ModInfo.json");
        let info: serde_json::Value = serde_json::from_str(info).expect("JSON");
        let sample = include_str!("../../contract/samples/snapshot.json");
        let mut s: Snapshot = serde_json::from_str(sample).expect("a snapshot");
        s.mod_version = info["Version"].as_str().expect("a version").to_string();
        assert_eq!(warning(&s), None);
    }

    #[test]
    fn the_reason_blames_the_mod_only_if_it_may_be_old() {
        let why = |version: &str| {
            let sample = include_str!("../../contract/samples/snapshot.json");
            let mut s: Snapshot = serde_json::from_str(sample).expect("a snapshot");
            s.mod_version = version.to_string();
            (warning(&s), why_missing(&s))
        };
        assert_eq!(why(OLD), (Some(OLDER), None));
        let (warning, reason) = why(CURRENT);
        assert_eq!(warning, None);
        let reason = reason.expect("a reason");
        assert!(!reason.contains("older"));
        // A read can fail without a word there: `Reads.OrNull`.
        assert!(reason.contains("`errors` may say why"), "{reason}");
        let (warning, reason) = why(UNREADABLE);
        assert_eq!(warning, None);
        assert!(reason.expect("a reason").contains("Or the mod is older"));
    }
}

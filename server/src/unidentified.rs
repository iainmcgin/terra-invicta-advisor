//! Councilors that the player sees but cannot identify. The snapshot and the odds number them
//! apart, anew in each write: `src/Core/TemporaryRefs.cs`. So only the place can say that two
//! numbers mean one person, and only if there is nobody else like that in either file.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{BuildHasher, RandomState};

use crate::contract::{Odds, Snapshot};
use crate::names::same_target;

/// What the other file has for such a councilor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Other {
    Same(i64),
    /// Several are there, or the files are from different moments.
    CannotTell,
    /// The other file has nobody there.
    None,
}

/// The server's own numbers for the unidentified targets of the odds.
///
/// The mod gives the same numbers to other people in the next sweep. In one mission phase -1010 was
/// in Tallinn and then in Oslo, and `check_plan` gave the chance for the wrong person. The numbers
/// here are never used twice. So a number from older odds, or from before a restart, is an error
/// and not somebody else.
pub(crate) struct Numbers {
    next: i64,
    /// A hash of the odds as the mod wrote them, and its numbers with those given for them.
    odds: Option<(u64, BTreeMap<i64, i64>)>,
    hash: RandomState,
}

impl Numbers {
    pub(crate) fn new() -> Self {
        let hash = RandomState::new();
        // Six digits: far from those of the mod, and hardly ever those of the server before.
        let random = hash.hash_one("start") % 800_000;
        Numbers {
            next: -100_000 - i64::try_from(random).unwrap_or_default(),
            odds: None,
            hash,
        }
    }

    pub(crate) fn give(&mut self, o: &mut Odds) {
        let written = serde_json::to_string(o).unwrap_or_default();
        let written = self.hash.hash_one(written);
        if self.odds.as_ref().is_none_or(|(odds, _)| *odds != written) {
            let mut given = BTreeMap::new();
            for entry in o.entries.iter().filter(|e| e.target.id < 0) {
                given.entry(entry.target.id).or_insert(0);
            }
            // The nearest to zero first, in the order of the mod.
            for number in given.values_mut().rev() {
                *number = self.next;
                self.next -= 1;
            }
            self.odds = Some((written, given));
        }
        let given = self.odds.iter().flat_map(|(_, given)| given);
        let given: BTreeMap<_, _> = given.collect();
        for entry in &mut o.entries {
            if let Some(number) = given.get(&entry.target.id) {
                entry.target.id = **number;
            }
        }
    }
}

/// Returns why a negative number cannot be a target, with those that can. `None` if it is one.
pub(crate) fn refusal(s: &Snapshot, o: &Odds, number: i64) -> Option<String> {
    let targets: Vec<_> = o.entries.iter().map(|e| &e.target).collect();
    if number >= 0 || targets.iter().any(|t| t.id == number) {
        return None;
    }
    let mut message = match in_snapshot(s).find(|(id, _)| *id == number) {
        Some((_, place)) => {
            let mut message = format!(
                "{number} is a number of `get_councilors`, now of someone in {place}, and no target."
            );
            if let Other::Same(target) = of_councilor(s, o, place) {
                message.push_str(&format!(" The one there now is target {target}."));
            }
            message
        }
        None => format!(
            "{number} is not a target now. The numbers of unidentified councilors end with the \
             next odds and with the server."
        ),
    };
    let now: BTreeMap<i64, &str> = targets
        .iter()
        .filter(|t| t.id < 0)
        .map(|t| (t.id, t.name.as_str()))
        .collect();
    let now: Vec<String> = now
        .iter()
        .rev()
        .map(|(id, name)| format!("{name}: {id}"))
        .collect();
    message.push_str(&match now.is_empty() {
        true => " No unidentified councilor is a target now.".to_string(),
        false => format!(" Unidentified targets now: {}.", now.join("; ")),
    });
    Some(message)
}

fn in_snapshot(s: &Snapshot) -> impl Iterator<Item = (i64, &str)> {
    let hidden = s.councilors.iter().filter(|c| c.id < 0 && !c.is_mine);
    hidden.filter_map(|c| Some((c.id, c.location.as_deref()?)))
}

/// Returns the numbers and places in the odds, where `UnidentifiedCouncilors.NameAt` writes
/// "Unknown (Athens, Greece)".
fn in_odds(o: &Odds) -> Vec<(i64, &str)> {
    let targets = o.entries.iter().map(|e| &e.target).filter(|t| t.id < 0);
    let mut found: Vec<(i64, &str)> = targets
        .filter_map(|t| {
            let (_, place) = t.name.split_once(" (")?;
            Some((t.id, place.strip_suffix(')')?))
        })
        .collect();
    found.sort_unstable();
    found.dedup();
    found
}

/// Returns whether as many have no place in the one file as in the other, such as those in a fleet
/// without a name.
fn as_many_without_a_place(s: &Snapshot, o: &Odds) -> bool {
    let hidden = s.councilors.iter().filter(|c| c.id < 0 && !c.is_mine);
    let hidden = hidden.filter(|c| c.location.is_none()).count();
    let targets = o.entries.iter().map(|e| &e.target).filter(|t| t.id < 0);
    let targets = targets.filter(|t| !t.name.contains(" ("));
    let targets: BTreeSet<i64> = targets.map(|t| t.id).collect();
    hidden == targets.len()
}

fn other(s: &Snapshot, o: &Odds, place: &str, wanted: fn(&[i64], &[i64]) -> Option<i64>) -> Other {
    let at = |found: &mut dyn Iterator<Item = (i64, &str)>| -> Vec<i64> {
        let there = found.filter(|(_, other)| same_target(other, place));
        there.map(|(id, _)| id).collect()
    };
    let known = at(&mut in_snapshot(s));
    let target = at(&mut in_odds(o).into_iter());
    // Someone whose place only one file has could be any of those with a place in the other.
    let is_same_number = as_many_without_a_place(s, o);
    // Outside the phase nobody writes new odds, but the snapshot goes on.
    if !s.mission_phase_active
        || o.session != s.session
        || o.game_date != s.game_date
        || !is_same_number
    {
        return Other::CannotTell;
    }
    match wanted(&known, &target) {
        Some(id) if known.len() == 1 && target.len() == 1 => Other::Same(id),
        Some(_) => Other::CannotTell,
        None => Other::None,
    }
}

/// Returns the number that `get_councilors` has for a target of the odds. `None` if it is
/// identified.
pub(crate) fn of_target(s: &Snapshot, o: &Odds, id: i64) -> Option<Other> {
    let found = in_odds(o).into_iter().find(|(other, _)| *other == id)?;
    Some(other(s, o, found.1, |known, _| known.first().copied()))
}

/// Returns the number that the odds have for a councilor of the snapshot at `place`.
pub(crate) fn of_councilor(s: &Snapshot, o: &Odds, place: &str) -> Other {
    other(s, o, place, |_, target| target.first().copied())
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// The numbers and places in both files.
    fn world(known: &[(i64, &str)], targets: &[(i64, &str)]) -> (Snapshot, Odds) {
        let s = include_str!("../../contract/samples/snapshot.json");
        let o = include_str!("../../contract/samples/odds.json");
        let mut s: Value = serde_json::from_str(s).expect("JSON");
        let mut o: Value = serde_json::from_str(o).expect("JSON");
        let hidden = s["councilors"][2].clone();
        s["mission_phase_active"] = json!(true);
        s["councilors"] = known
            .iter()
            .map(|(id, place)| {
                let mut c = hidden.clone();
                (c["id"], c["location"]) = (json!(id), json!(place));
                c
            })
            .collect();
        let entry = o["entries"][0].clone();
        // Twice, as for two missions.
        o["entries"] = targets
            .iter()
            .chain(targets)
            .map(|(id, place)| {
                let mut e = entry.clone();
                e["target"] = json!({"id": id, "name": format!("Unknown ({place})")});
                e
            })
            .collect();
        (
            serde_json::from_value(s).expect("a snapshot"),
            serde_json::from_value(o).expect("odds"),
        )
    }

    #[test]
    fn one_at_a_place_in_both_files_is_the_same_person() {
        let (s, mut o) = world(
            &[(-1, "Athens"), (-2, "Kyiv")],
            &[(-1001, "Kyiv, Ukraine"), (-1002, "Athens, Greece")],
        );
        assert_eq!(of_target(&s, &o, -1002), Some(Other::Same(-1)));
        assert_eq!(of_councilor(&s, &o, "Kyiv"), Other::Same(-1001));
        assert_eq!(of_target(&s, &o, 5003), None, "an identified target");
        o.game_date = "2027-03-01".parse().expect("a date");
        assert_eq!(of_target(&s, &o, -1002), Some(Other::CannotTell));
    }

    #[test]
    fn two_at_a_place_cannot_be_told_apart() {
        let (s, o) = world(
            &[(-1, "Athens"), (-2, "Athens")],
            &[(-1001, "Athens, Greece"), (-1002, "Athens, Greece")],
        );
        assert_eq!(of_target(&s, &o, -1001), Some(Other::CannotTell));
        assert_eq!(of_councilor(&s, &o, "Athens"), Other::CannotTell);
        // One of two is enough to doubt it.
        let (s, o) = world(
            &[(-1, "Athens"), (-2, "Athens")],
            &[(-1001, "Athens, Greece")],
        );
        assert_eq!(of_target(&s, &o, -1001), Some(Other::CannotTell));
        let (s, o) = world(&[(-1, "Athens")], &[]);
        assert_eq!(of_councilor(&s, &o, "Athens"), Other::None);
    }

    /// Then the odds are those of the last phase, whatever their date.
    #[test]
    fn nobody_is_linked_while_no_mission_phase_is_active() {
        let (mut s, o) = world(&[(-1, "Athens")], &[(-1001, "Athens, Greece")]);
        assert_eq!(of_target(&s, &o, -1001), Some(Other::Same(-1)));
        s.mission_phase_active = false;
        assert_eq!(of_target(&s, &o, -1001), Some(Other::CannotTell));
        assert_eq!(of_councilor(&s, &o, "Athens"), Other::CannotTell);
    }

    /// The one without a place in one file can be the one with a place in the other.
    #[test]
    fn someone_without_a_place_in_only_one_file_makes_it_doubtful() {
        let (mut s, mut o) = world(
            &[(-1, "Athens"), (-2, "Kyiv")],
            &[(-1001, "Athens, Greece"), (-1002, "Kyiv, Ukraine")],
        );
        s.councilors[1].location = None;
        assert_eq!(of_target(&s, &o, -1001), Some(Other::CannotTell));
        assert_eq!(of_councilor(&s, &o, "Athens"), Other::CannotTell);
        for entry in o.entries.iter_mut().filter(|e| e.target.id == -1002) {
            entry.target.name = "Unknown".to_string();
        }
        assert_eq!(of_target(&s, &o, -1001), Some(Other::Same(-1)));
    }
}

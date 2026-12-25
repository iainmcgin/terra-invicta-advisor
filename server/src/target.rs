//! Finds the target that a question names. Every tool that takes one must come here, so that
//! none answers for another person or nation than the one meant.

use std::collections::BTreeSet;

use crate::campaign::resolve;
use crate::contract::{Federation, Nation, Odds, Snapshot};
use crate::names::{Match, find as find_name, fold, is_part_of, long_name, matched};
use crate::unidentified;

/// The most nations that a name can fit. More would mean that it is any short text.
const MOST_NATIONS: usize = 8;

/// Returns `query`, with the full name for a nation such as "USA", or why it can be no target.
pub(crate) fn meant(s: &Snapshot, o: Option<&Odds>, query: &str) -> Result<String, String> {
    let query = query.trim();
    if let (Some(o), Ok(number)) = (o, query.parse())
        && let Some(why) = unidentified::refusal(s, o, number)
    {
        return Err(why);
    }
    let wanted = fold(query);
    let is_target = o.is_some_and(|o| o.entries.iter().any(|e| fold(&e.target.name) == wanted));
    if !is_target {
        not_a_federation(s, query)?;
    }
    Ok(match nation(s, query) {
        Some(nation) => nation.name.clone(),
        None => query.to_string(),
    })
}

/// Returns the federation of this name, or the European Union for "EU".
pub(crate) fn federation<'a>(s: &'a Snapshot, query: &str) -> Option<&'a Federation> {
    let wanted = fold(query.trim());
    let name = if wanted == "eu" {
        "european union"
    } else {
        &wanted
    };
    let mut federations = s.federations.iter().flatten();
    federations.find(|f| fold(&f.name) == name)
}

/// Returns an error with the members if `query` is a federation: no tool takes one for a nation.
pub(crate) fn not_a_federation(s: &Snapshot, query: &str) -> Result<(), String> {
    let is_eu = fold(query.trim()) == "eu";
    if let Some(federation) = federation(s, query) {
        let members: Vec<&str> = federation.members.iter().map(|m| m.name.as_str()).collect();
        return Err(format!(
            "The {} is a federation, not a nation. Name one of its members: {}.",
            federation.name,
            members.join(", ")
        ));
    }
    match is_eu {
        true => Err("The EU is not a nation. Name one of its members.".to_string()),
        false => Ok(()),
    }
}

/// Returns the nation that an argument names, or an explanation that the advisor can act on.
pub(crate) fn resolve_nation<'a>(s: &'a Snapshot, query: &str) -> Result<&'a Nation, String> {
    // A nation can have the name of a federation.
    match nation(s, query) {
        Some(nation) => Ok(nation),
        None => {
            not_a_federation(s, query)?;
            resolve(&s.nations, "nation", query, |n| n.id, |n| &n.name)
        }
    }
}

/// Explains a name that no target has: the nations that it is a part of, such as "Korea", and that
/// none of them is one. `None` if there are none.
pub(crate) fn only_part_of(s: &Snapshot, query: &str, computed: bool) -> Option<String> {
    if nation(s, query).is_some() {
        return None;
    }
    let nations = s.nations.iter().filter(|n| is_part_of(&n.name, query));
    let nations: Vec<&str> = nations.map(|n| n.name.as_str()).collect();
    let none = match (nations.len(), computed) {
        (0, _) => return None,
        (1, true) => "it is not a valid target for that",
        (2, true) => "neither is a valid target for that",
        (_, true) => "none of them is a valid target for that",
        (1, false) => "there are no odds for it",
        (_, false) => "there are no odds for any of them",
    };
    let shown = nations.len().min(MOST_NATIONS);
    let more = match nations.len() - shown {
        0 => String::new(),
        more => format!(", and {more} more"),
    };
    Some(format!(
        "\"{query}\" can be {}{more}: {none}.",
        nations[..shown].join(" or ")
    ))
}

/// Returns the nation with exactly this name, or a short one such as "UK".
pub(crate) fn nation<'a>(s: &'a Snapshot, query: &str) -> Option<&'a Nation> {
    let query = query.trim();
    let wanted = fold(query);
    let is_short = long_name(&wanted).is_some();
    match find_name(&s.nations, query, |n| n.id, |n| &n.name) {
        Match::One(nation) if is_short || fold(&nation.name) == wanted => Some(nation),
        _ => None,
    }
}

/// Returns whether a target of this name is the nation or something in it: "Kenya", "Kenya
/// (Executive)", "Nairobi, Kenya" or "Unknown (Nairobi, Kenya)".
fn is_of(target: &str, nation: &str) -> bool {
    let (target, nation) = (fold(target), fold(nation));
    let target = target.as_str();
    let of = |text: &str| text == nation || text.ends_with(&format!(", {nation}"));
    let inside = target.strip_suffix(')').and_then(|t| t.rsplit_once(" ("));
    of(target) || inside.is_some_and(|(before, place)| of(before) || of(place))
}

/// Finds a target, like `names::find`. An error is a refusal, to be given as it is.
pub(crate) fn find<'a, T>(
    s: &Snapshot,
    o: &Odds,
    items: &'a [T],
    query: &str,
    id: impl Fn(&T) -> i64,
    name: impl Fn(&T) -> &str,
) -> Result<Match<'a, T>, String> {
    let meant = meant(s, Some(o), query)?;
    let exact = |item: &T| fold(name(item)) == fold(&meant);
    let found = match nation(s, &meant) {
        // Nigeria is not meant by "Niger" where that is no target.
        Some(nation) if !items.iter().any(exact) => {
            let inside = items.iter().filter(|i| is_of(name(i), &nation.name));
            matched(&inside.collect::<Vec<_>>(), &id, &name)
        }
        _ => find_name(items, &meant, &id, &name),
    };
    let Match::One(item) = found else {
        return Ok(found);
    };
    // Another one there may be no target of this mission, but the name fits both.
    if id(item) < 0 && meant.parse::<i64>().is_err() {
        let targets = o.entries.iter().map(|e| &e.target);
        let there: BTreeSet<i64> = targets
            .filter(|t| t.id < 0 && t.name == name(item))
            .map(|t| t.id)
            .collect();
        if there.len() > 1 {
            let there = there.iter().map(|id| format!("{} (id {id})", name(item)));
            return Ok(Match::Many(there.collect()));
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::contract::Entry;

    /// Two missions, each with its own targets.
    fn world(nations: &[(i64, &str)], targets: [&[(i64, &str)]; 2]) -> (Snapshot, Odds) {
        let s = include_str!("../../contract/samples/snapshot.json");
        let o = include_str!("../../contract/samples/odds.json");
        let mut s: Value = serde_json::from_str(s).expect("JSON");
        let mut o: Value = serde_json::from_str(o).expect("JSON");
        let nation = s["nations"][0].clone();
        let nations = nations.iter().map(|(id, name)| {
            let mut nation = nation.clone();
            (nation["id"], nation["name"]) = (json!(id), json!(name));
            nation
        });
        s["nations"] = nations.collect();
        let entry = o["entries"][0].clone();
        let of = |mission: &str, targets: &[(i64, &str)]| -> Vec<Value> {
            let entries = targets.iter().map(|(id, name)| {
                let mut e = entry.clone();
                e["mission"] = json!(mission);
                e["target"] = json!({"id": id, "name": name});
                e
            });
            entries.collect()
        };
        o["entries"] = json!([of("Purge", targets[0]), of("Assassinate", targets[1])].concat());
        (
            serde_json::from_value(s).expect("a snapshot"),
            serde_json::from_value(o).expect("odds"),
        )
    }

    /// Among the targets of the first mission.
    fn purge(world: &(Snapshot, Odds), query: &str) -> Result<Vec<String>, String> {
        let (s, o) = world;
        let entries = o.entries.iter().filter(|e| e.mission == "Purge");
        let entries: Vec<&Entry> = entries.collect();
        let found = find(s, o, &entries, query, |e| e.target.id, |e| &e.target.name)?;
        Ok(match found {
            Match::One(entry) => vec![entry.target.name.clone()],
            Match::Many(found) => found,
            Match::None(_) => Vec::new(),
        })
    }

    #[test]
    fn a_nation_that_is_no_target_does_not_become_one_with_a_longer_name() {
        let nations = [
            (1, "Niger"),
            (2, "Nigeria"),
            (3, "Guinea"),
            (4, "Papua New Guinea"),
        ];
        let world = world(
            &nations,
            [
                &[
                    (2, "Nigeria"),
                    (13, "Guinea (Executive)"),
                    (4, "Papua New Guinea"),
                ],
                &[],
            ],
        );
        assert_eq!(purge(&world, "Niger"), Ok(vec![]));
        assert_eq!(purge(&world, "Nigeri"), Ok(vec!["Nigeria".to_string()]));
        assert_eq!(purge(&world, "niger (executive)"), Ok(vec![]));
        let guinea = purge(&world, "Guinea").expect("an answer");
        assert_eq!(guinea, ["Guinea (Executive)"], "not Papua New Guinea");
    }

    #[test]
    fn a_cut_list_of_nations_says_how_many_more_there_are() {
        let names: Vec<String> = (0..11).map(|i| format!("Saint {i}")).collect();
        let nations: Vec<(i64, &str)> = (0..).zip(names.iter().map(String::as_str)).collect();
        let (s, _) = world(&nations, [&[], &[]]);
        let text = only_part_of(&s, "Saint", true).expect("a text");
        assert!(text.contains("Saint 7, and 3 more: none"), "{text}");
        let (s, _) = world(&nations[..8], [&[], &[]]);
        let text = only_part_of(&s, "Saint", true).expect("a text");
        assert!(!text.contains("more"), "{text}");
    }

    #[test]
    fn two_at_a_place_are_several_also_if_only_one_is_a_target_of_the_mission() {
        let oslo = "Unknown (Oslo, Norway)";
        let world = world(&[(1, "Norway")], [&[(-1, oslo)], &[(-1, oslo), (-2, oslo)]]);
        assert_eq!(purge(&world, oslo).map(|found| found.len()), Ok(2));
        assert_eq!(purge(&world, "-1"), Ok(vec![oslo.to_string()]));
    }

    #[test]
    fn spaces_around_a_short_name_do_not_matter() {
        let (s, _) = world(&[(1, "United States"), (2, "United Kingdom")], [&[], &[]]);
        for query in [" USA ", "uk ", " United States"] {
            assert!(nation(&s, query).is_some(), "{query:?}");
        }
    }
}

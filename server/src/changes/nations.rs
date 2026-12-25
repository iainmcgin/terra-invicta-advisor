//! What changed in the nations: control points, wars, opinion and the rest.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value};

use super::lines::{Line, Lines};
use super::period::{Between, Since};
use super::{list, owner, section, text};
use crate::history::State;

/// Compares each nation of both moments. `me` is the player's faction.
pub(super) fn nations(lines: &mut Lines, then: &State, now: &State, me: &str) {
    // Older records have only the player's opinion, to the nearest 5%.
    let own_opinion = section(then, "opinions").is_empty();
    // By owner: the nations in which points were disabled.
    let mut disabled: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let (before, after) = (section(then, "society"), section(now, "society"));
    let (then, now) = (section(then, "nations"), section(now, "nations"));
    for (key, new) in now {
        let name = text(new, "name");
        lines.nation = Some(name.to_string());
        let Some(old) = then.get(key) else {
            let text = format!("{name}: not in the list of nations before");
            lines.add("wars_and_nations", &[], text);
            continue;
        };
        control_points(lines, name, old, new, me);
        relations(lines, name, old, new);
        changed_amounts(lines, name, old, new);
        // A history of an older version does not have them.
        if let Some((from, to)) = before.get(key).zip(after.get(key)) {
            society(lines, name, from, to, &owners(new));
        }
        if own_opinion && old["my_opinion"] != new["my_opinion"] {
            let (from, to) = (&old["my_opinion"], &new["my_opinion"]);
            let text = format!("{name}: opinion of you about {from} to {to}");
            lines.add("details", &[me], text);
        }
        for (owner, what) in newly_disabled(name, old, new) {
            disabled.entry(owner).or_default().push(what);
        }
    }
    lines.nation = None;
    for (key, old) in then {
        if !now.contains_key(key) {
            let text = format!("{}: not in the list of nations any more", text(old, "name"));
            lines.add("wars_and_nations", &[], text);
        }
    }
    for (faction, nations) in disabled {
        let text = format!("{faction}: {}", nations.join(", "));
        lines.add("newly_disabled", &[&faction], text);
    }
}

/// Pairs the control points of both moments, or returns `None` if they are not the same points.
pub(crate) fn pairs<'a>(old: &'a Value, new: &'a Value) -> Option<Vec<(&'a Value, &'a Value)>> {
    let (old, new) = (old["points"].as_array()?, new["points"].as_array()?);
    let pairs: Vec<_> = old.iter().zip(new).collect();
    let same = old.len() == new.len() && pairs.iter().all(|(a, b)| a["type"] == b["type"]);
    same.then_some(pairs)
}

fn newly_disabled(name: &str, old: &Value, new: &Value) -> Vec<(String, String)> {
    let mut count: BTreeMap<&str, (usize, bool)> = BTreeMap::new();
    for (a, b) in pairs(old, new).unwrap_or_default() {
        if b["benefits_disabled"] == true && a["benefits_disabled"] != true {
            let (points, executive) = count.entry(owner(b)).or_default();
            *points += 1;
            *executive |= b["executive"] == true;
        }
    }
    let describe = |(owner, (points, executive)): (&str, (usize, bool))| {
        let what = match (points, executive) {
            (1, false) => name.to_string(),
            (1, true) => format!("{name} (executive)"),
            (points, false) => format!("{name} ({points})"),
            (points, true) => format!("{name} ({points}, executive)"),
        };
        (owner.to_string(), what)
    };
    count.into_iter().map(describe).collect()
}

/// Returns who has a point in the nation, each faction once.
fn owners(nation: &Value) -> Vec<&str> {
    let points = nation["points"].as_array().into_iter().flatten();
    let owners: BTreeSet<&str> = points.map(owner).collect();
    owners.into_iter().collect()
}

fn control_points(lines: &mut Lines, name: &str, old: &Value, new: &Value, me: &str) {
    let Some(same) = pairs(old, new) else {
        let text = format!("{name}: it has other control points than before, so none is compared");
        lines.add("wars_and_nations", &[], text);
        return;
    };
    for (a, b) in same {
        let kind = text(b, "type");
        let (from, to) = (owner(a), owner(b));
        let was_disabled = a["benefits_disabled"] == true;
        if from != to {
            let executive = b["executive"] == true;
            let executive_note = if executive && kind != "Executive" {
                " (executive)"
            } else {
                ""
            };
            let point = format!("{name}, {kind}{executive_note}");
            let before = if was_disabled { " (was disabled)" } else { "" };
            let both = [from, to];
            if from == me {
                lines.add("you_lost", &both, format!("{point}: to {to}{before}"));
            } else if to == me {
                lines.add("you_gained", &both, format!("{point}: from {from}{before}"));
            } else {
                let group = if executive { "executives" } else { "points" };
                lines.add(group, &both, format!("{point}: {from} to {to}{before}"));
            }
            continue;
        }
        let point = format!("{name}, {kind} of {to}");
        if was_disabled && b["benefits_disabled"] != true {
            lines.add("details", &[to], format!("{point}: not disabled any more"));
        }
        if (a["defended"] == true) != (b["defended"] == true) {
            let now = if b["defended"] == true {
                "defended now"
            } else {
                "not defended any more"
            };
            lines.add("defended", &[to], format!("{point}: {now}"));
        }
    }
}

/// Adds the wars and alliances that began or ended.
fn relations(lines: &mut Lines, name: &str, old: &Value, new: &Value) {
    for (field, came, went) in [
        ("wars", "at war with", "not at war any more with"),
        ("allies", "allied with", "not allied any more with"),
    ] {
        let (before, now) = (list(old, field), list(new, field));
        let not_in = |a: &[String], b: &[String]| -> Vec<String> {
            a.iter().filter(|name| !b.contains(name)).cloned().collect()
        };
        for (label, names) in [(came, not_in(&now, &before)), (went, not_in(&before, &now))] {
            if !names.is_empty() {
                let text = format!("{name}: {label} {}", names.join(", "));
                lines.add("wars_and_nations", &[], text);
            }
        }
    }
}

/// Adds the amounts of a nation that are different, as details.
fn changed_amounts(lines: &mut Lines, name: &str, old: &Value, new: &Value) {
    for (field, label) in [
        ("mission_control", "mission control"),
        ("boost_month", "Boost a month"),
        ("armies", "armies"),
        ("nuclear_weapons", "nuclear weapons"),
        ("unrest", "unrest"),
    ] {
        if old[field] != new[field] {
            let text = format!("{name}: {label} {} to {}", old[field], new[field]);
            lines.add("details", &owners(new), text);
        }
    }
}

fn society(lines: &mut Lines, name: &str, old: &Value, new: &Value, owners: &[&str]) {
    for (field, label) in [
        ("cohesion", "cohesion"),
        ("research_month", "Research a month"),
    ] {
        let (from, to) = (&old[field], &new[field]);
        if from != to && from.is_number() && to.is_number() {
            lines.add("details", owners, format!("{name}: {label} {from} to {to}"));
        }
    }
}

/// Adds the public opinion of each faction, with what it was.
pub(super) fn opinions(lines: &mut Lines, base: &Since, now: &State, between: &Between, me: &str) {
    let nations = section(now, "nations");
    for (key, new) in section(now, "opinions") {
        let Some((date, old)) = between.opinions.get(key) else {
            continue;
        };
        let percent = |opinion: &Value, faction: &str| opinion[faction].as_i64().unwrap_or(0);
        let factions: BTreeSet<&String> = [old, new]
            .into_iter()
            .filter_map(Value::as_object)
            .flat_map(Map::keys)
            .collect();
        let mut moved: Vec<(&str, i64, i64)> = factions
            .into_iter()
            .map(|f| (f.as_str(), percent(old, f), percent(new, f)))
            .filter(|(_, old, new)| old != new)
            .collect();
        moved.sort_by_key(|(_, old, new)| std::cmp::Reverse((new - old).abs()));
        let Some((_, from, to)) = moved.first() else {
            continue;
        };
        let fall = percent(old, me) - percent(new, me);
        let size = (to - from).abs() + 1000 * fall.max(0);
        let since = match *date == base.date {
            true => String::new(),
            false => format!(", from {date}"),
        };
        let name = text(&nations[key], "name");
        let parts = moved
            .iter()
            .map(|(f, old, new)| format!("{f} {old}% to {new}%"));
        let parts = parts.collect::<Vec<_>>().join(", ");
        lines.all.push(Line {
            group: "opinion",
            factions: moved.iter().map(|(f, _, _)| (*f).to_string()).collect(),
            nation: Some(name.to_string()),
            size,
            text: format!("{name}{since}: {parts}"),
        });
    }
}

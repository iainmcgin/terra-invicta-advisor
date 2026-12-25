//! Habs, fleets, councilors and alien sites, which can come into view and leave it.

use chrono::NaiveDate;
use serde_json::Value;

use super::lines::Lines;
use super::period::{Between, Since, Thing, all_seen};
use super::{is_hidden, list, section, text};
use crate::history::{State, record};

/// Compares the things that can come into view and leave it.
pub(super) fn things(
    lines: &mut Lines,
    base: &Since,
    now: &State,
    between: &Between,
    today: NaiveDate,
) {
    let group_of = |section: &str, faction: &str| match section {
        "councilors" => "councilors",
        "habs" | "fleets" if !between.aliens.contains(faction) => "space",
        _ => "aliens",
    };
    // The snapshot does not name the owner of a site, but only the aliens have them.
    let alien = between.aliens.iter().next().map_or("", String::as_str);
    let faction_of = |section: &str, record: &'_ Value| match section {
        "alien_sites" => alien.to_string(),
        _ => text(record, "faction").to_string(),
    };
    for (thing, new) in all_seen(now) {
        let (name, key) = &thing;
        let faction = &*faction_of(name, new);
        let group = group_of(name, faction);
        let described = describe(name, new);
        match section(&base.state, name).get(key) {
            Some(old) if !between.interrupted.contains(&thing) => {
                moved(lines, &thing, group, old, new, between);
            }
            // What it did in the meantime is not known.
            None if !between.seen_before.contains(&thing) => {
                let first = between.first_seen.get(&thing).unwrap_or(&today);
                lines.add(
                    group,
                    &[faction],
                    format!("first seen {first}: {described}"),
                );
            }
            _ => lines.add(group, &[faction], format!("visible again: {described}")),
        }
    }
    for (thing, (last, old)) in &between.last_seen {
        let (name, key) = thing;
        // Those that were out of view already at the start are no change.
        if section(now, name).contains_key(key) || *last < base.date {
            continue;
        }
        let faction = &*faction_of(name, old);
        let text = format!("last seen {last}, not visible now: {}", describe(name, old));
        lines.add(group_of(name, faction), &[faction], text);
    }
}

fn describe(section: &str, record: &Value) -> String {
    let name = text(record, "name");
    let faction = match text(record, "faction") {
        "" if is_hidden(record, "faction") => "faction not known",
        "" => "no faction",
        faction => faction,
    };
    let place = match text(record, "location") {
        "" if is_hidden(record, "location") => "place not known".to_string(),
        "" => "in transit".to_string(),
        place => format!("at {place}"),
    };
    match section {
        "habs" => {
            let modules = record["under_construction"].as_array();
            let modules = modules.map_or(0, Vec::len);
            let building = match modules {
                0 => String::new(),
                1 => ", 1 module being built".to_string(),
                count => format!(", {count} modules being built"),
            };
            let kind = text(record, "type").to_lowercase();
            format!("{name}, {kind} of {faction}, {place}{building}")
        }
        "fleets" => {
            let to = match text(record, "destination") {
                "" => String::new(),
                to => format!(" to {to}"),
            };
            format!("{name}, fleet of {faction}, {place}{to}")
        }
        "councilors" => format!("{name} ({faction}), {place}"),
        _ => format!("{} in {}", text(record, "kind"), text(record, "region")),
    }
}

/// Returns what a hab began to build, finished and gave up. Another date for the same module is
/// left out, because two modules of one kind cannot be told apart.
fn building(old: &Value, new: &Value) -> String {
    let field = "under_construction";
    let mut ended: Vec<&Value> = old[field].as_array().into_iter().flatten().collect();
    let mut begun = Vec::new();
    for module in new[field].as_array().into_iter().flatten() {
        match ended
            .iter()
            .position(|other| other["module"] == module["module"])
        {
            Some(i) => {
                ended.remove(i);
            }
            None => begun.push(record::building(module)),
        }
    }
    let count =
        |hab: &Value, module: &str| list(hab, "modules").iter().filter(|m| *m == module).count();
    let ended = ended.iter().map(|module| text(module, "module"));
    let (finished, gone): (Vec<&str>, Vec<&str>) =
        ended.partition(|module| count(new, module) >= count(old, module));
    let parts = [
        ("building", begun.join(", ")),
        ("finished", finished.join(", ")),
        ("no longer building", gone.join(", ")),
    ];
    let parts = parts.iter().filter(|(_, modules)| !modules.is_empty());
    let parts: Vec<String> = parts
        .map(|(what, modules)| format!("{what} {modules}"))
        .collect();
    parts.join(", ")
}

/// Adds what is different about something that was visible all the time.
fn moved(
    lines: &mut Lines,
    thing: &Thing,
    group: &'static str,
    old: &Value,
    new: &Value,
    between: &Between,
) {
    let section = thing.0;
    let name = text(new, "name");
    let (from, to) = (text(old, "faction"), text(new, "faction"));
    let differs = |field: &str| {
        let hidden = is_hidden(old, field)
            || between
                .hidden_fields
                .contains(&(thing.clone(), field.to_string()));
        !hidden && old[field] != new[field]
    };
    if differs("faction") {
        let or_nobody = |name: &str| {
            if name.is_empty() {
                "nobody".to_string()
            } else {
                name.to_string()
            }
        };
        let text = format!("{name}: {} to {}", or_nobody(from), or_nobody(to));
        lines.add(group, &[from, to], text);
    }
    if section == "habs" {
        if differs("tier") {
            let text = format!("{name} ({to}): tier {} to {}", old["tier"], new["tier"]);
            lines.add(group, &[to], text);
        }
        if differs("modules") {
            modules(lines, group, old, new);
        }
        if differs("under_construction") {
            let text = building(old, new);
            if !text.is_empty() {
                lines.add(group, &[to], format!("{name} ({to}): {text}"));
            }
        }
    } else if section != "alien_sites" && (differs("location") || differs("destination")) {
        let group = if section == "fleets" && group == "space" {
            "details"
        } else {
            group
        };
        let before = describe(section, old);
        let before = before.rsplit_once(", ").map_or("", |(_, place)| place);
        let text = format!("{}, before {before}", describe(section, new));
        lines.add(group, &[to], text);
    }
}

/// Adds how many modules a hab has, and as details which ones came and went.
fn modules(lines: &mut Lines, group: &'static str, old: &Value, new: &Value) {
    let (name, faction) = (text(new, "name"), text(new, "faction"));
    let (before, now) = (list(old, "modules"), list(new, "modules"));
    let count = format!(
        "{name} ({faction}): {} to {} modules",
        before.len(),
        now.len()
    );
    lines.add(group, &[faction], count);
    let mut gone = before;
    let mut came = Vec::new();
    for module in now {
        match gone.iter().position(|other| *other == module) {
            Some(i) => {
                gone.remove(i);
            }
            None => came.push(module),
        }
    }
    for (label, modules) in [("new modules", came), ("without", gone)] {
        if !modules.is_empty() {
            let text = format!("{name}: {label} {}", modules.join(", "));
            lines.add("details", &[faction], text);
        }
    }
}

//! Known habs and fleets.

use serde_json::{Value, json};

use super::{INCOMPLETE, counted, find_faction, of_faction, remove, shorten_numbers};
use crate::contract::{Fleet, Hab, Snapshot};

/// Returns the known habs and fleets, or those of one faction.
pub fn get_habs(s: &Snapshot, faction: Option<&str>) -> Result<Value, String> {
    let list = |records: Vec<Value>| -> Value {
        let mut records = Value::Array(records);
        shorten_numbers(&mut records);
        records
    };
    let habs = |habs: Vec<&Hab>| -> Value { habs.into_iter().map(hab_line).collect() };
    let fleets = |fleets: Vec<&Fleet>| list(fleets.into_iter().map(fleet_in_short).collect());
    let Some(query) = faction else {
        return Ok(json!({
            "habs": habs(s.habs.iter().collect()),
            "fleets": fleets(s.fleets.iter().collect()),
            "incomplete": INCOMPLETE,
        }));
    };
    let faction = find_faction(s, query)?;
    let (theirs, unknown_habs) = of_faction(&s.habs, faction, |h| (&h.faction, &h.unknown));
    let (flying, unknown_fleets) = of_faction(&s.fleets, faction, |f| (&f.faction, &f.unknown));
    let mut answer = json!({
        "faction": { "id": faction.id, "name": faction.name },
        "habs": habs(theirs),
        "fleets": fleets(flying),
        "faction_unknown": { "habs": habs(unknown_habs), "fleets": fleets(unknown_fleets) },
        "incomplete": INCOMPLETE,
    });
    if faction.is_alien {
        answer["known_sites"] = json!(s.alien.known_sites);
    }
    Ok(answer)
}

/// Shortens a record: the owner by name only, and no empty list of unknown fields.
fn owned(mut record: Value) -> Value {
    if record["faction"].is_object() {
        record["faction"] = record["faction"]["name"].take();
    }
    if record["unknown"] == json!([]) {
        remove(&mut record, &["unknown"]);
    }
    record
}

/// Returns a fleet without the number of its ships, which the classes say unless some are not
/// known.
fn fleet_in_short(fleet: &Fleet) -> Value {
    let mut record = owned(json!(fleet));
    if let Some(classes) = &fleet.ship_classes {
        record["ship_classes"] = json!(counted(classes.iter().cloned()));
        if fleet.ship_count == i64::try_from(classes.len()).ok() {
            remove(&mut record, &["ship_count"]);
        }
    }
    record
}

/// Returns a hab in a line, such as "7001 One; The Initiative; tier 1 Base; Luna, Earth; Core, 2
/// Solar Collector". A field that is `None` is in `unknown`, except an owner that it does not have.
fn hab_line(hab: &Hab) -> Value {
    let mut parts = vec![format!("{} {}", hab.id, hab.name)];
    match &hab.faction {
        Some(faction) => parts.push(faction.name.clone()),
        None if hab.unknown.iter().any(|field| field == "faction") => {}
        None => parts.push("no owner".to_string()),
    }
    parts.push(format!("tier {} {}", hab.tier, hab.type_));
    parts.push(hab.location.clone());
    parts.extend(
        hab.modules
            .iter()
            .map(|names| counted(names.iter().cloned())),
    );
    let work = hab.under_construction.iter().flatten();
    let mut work: Vec<_> = work.map(|w| (w.completion, &w.module)).collect();
    // The next date first, and those without one last.
    work.sort_by_key(|(date, _)| (date.is_none(), *date));
    let work = work.into_iter().map(|(date, module)| match date {
        Some(date) => format!("{module} until {date}"),
        None => format!("{module} (date not shown)"),
    });
    let work = counted(work);
    if !work.is_empty() {
        parts.push(format!("being built: {work}"));
    }
    if !hab.unknown.is_empty() {
        parts.push(format!("not known: {}", hab.unknown.join(", ")));
    }
    json!(parts.join("; "))
}

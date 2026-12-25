//! The answers to campaign questions, built from one snapshot.
//!
//! `get_nation` returns its record whole, so that the `unknown` list travels
//! with the fields it explains. The other answers shorten records. `left_out` in
//! `campaign_summary`, `get_research` and `get_resources` says where the rest is.

use serde_json::{Value, json};

use crate::contract::{Faction, Nation, Ref, Snapshot};
use crate::control_points;
use crate::names::{Match, find};
use crate::older_mod;
use crate::query::rounded;
use crate::target;
pub(crate) use habs::get_habs;
use projects::my_projects;
pub(crate) use projects::{NAME_LISTS, get_research};
pub(crate) use resources::{RESOURCE_PARTS, get_resources};
pub(crate) use summary::campaign_summary;

mod habs;
mod projects;
mod resources;
mod summary;
#[cfg(test)]
mod tests;

/// The note on every answer that lists councilors, habs or fleets. It must not say how many are
/// missing: the player does not know.
pub(crate) const INCOMPLETE: &str = "Only what your faction can see. There may be others.";

/// Removes the null fields of a record whose `unknown` lists every hidden field. A field that is
/// not there then means none.
pub(crate) fn drop_nulls(record: &mut Value) {
    if let Some(fields) = record.as_object_mut() {
        fields.retain(|_, value| !value.is_null());
    }
}

pub(crate) fn remove(record: &mut Value, fields: &[&str]) {
    if let Value::Object(record) = record {
        record.retain(|field, _| !fields.contains(&field.as_str()));
    }
}

/// Rounds all numbers in `value` to six digits, as `query` shows them.
pub(crate) fn shorten_numbers(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(shorten_numbers),
        Value::Object(fields) => fields.values_mut().for_each(shorten_numbers),
        Value::Number(number) if number.is_f64() => {
            *value = rounded(number.as_f64().unwrap_or_default());
        }
        _ => {}
    }
}

/// Returns the record of the player's faction, or `None` if the file has none.
pub(crate) fn player(s: &Snapshot) -> Option<&Faction> {
    s.factions.iter().find(|f| f.id == s.player_faction.id)
}

/// Returns the player's faction for an answer.
///
/// `current_projects` in the file has every project with points. A finished one that is still in
/// its slot is taken out.
pub(crate) fn own_faction(s: &Snapshot, faction: &Faction) -> Value {
    let mut faction = json!(faction);
    if let Some(current) = faction["current_projects"].as_array_mut() {
        let slots = my_projects(s);
        let completed = |id: &Value| {
            let listed = |list: &[String]| list.iter().any(|name| id == name);
            // The mod leaves a finished one in a closed slot out of `my_projects`, and has the
            // paused ones there. A repeatable one is available again.
            let left_out =
                s.research.project_slots.is_some() && !slots.iter().any(|p| p["data_name"] == *id);
            listed(&s.research.completed_projects)
                && (left_out || !listed(&s.research.available_projects))
        };
        current.retain(|id| {
            !completed(id)
                && !slots
                    .iter()
                    .any(|p| p["data_name"] == *id && p["finished"] == true)
        });
    }
    faction
}

/// Removes from a record of the player's faction what `control_point_budget` has. An unknown field
/// stays, with its reason.
fn remove_what_the_budget_has(faction: &mut Value) {
    for field in ["control_point_capacity", "control_point_use"] {
        if !faction[field].is_null() {
            remove(faction, &[field]);
        }
    }
}

/// Returns one nation, found by name or ID.
pub fn get_nation(s: &Snapshot, query: &str) -> Result<Value, String> {
    let nation = target::resolve_nation(s, query)?;
    // `public_opinion` is keyed by faction name, so say which one is the player's.
    let mut answer = json!({
        "control_point_cost": control_points::cost(nation),
        "nation": nation,
        "your_faction": s.player_faction,
    });
    let mut not_known = older_mod::missing_from_nations(&[nation]);
    match &s.federations {
        None => not_known.push("federation"),
        Some(all) => {
            let id = nation.federation.as_ref().map(|f| f.id);
            if let Some(federation) = all.iter().find(|f| Some(f.id) == id) {
                let members = federation.members.iter().map(|m| m.name.as_str());
                answer["federation"] = json!({
                    "name": federation.name,
                    "leader": federation.leader.name,
                    "leader_can_veto": federation.leader_can_veto,
                    "members": members.collect::<Vec<_>>(),
                });
            }
        }
    }
    if nation.can_leave_federation == Some(true)
        && let Some(leader) = leader_who_can_refuse(s, nation)
    {
        answer["leave_federation_note"] = json!(format!(
            "`can_leave_federation` only means that the player can try: {leader}, the leader, can still \
             refuse. Whether it would is not known."
        ));
    }
    Ok(older_mod::note(s, answer, &not_known))
}

/// Returns the leader of the nation's federation, if the leader can refuse to let a member leave.
pub(crate) fn leader_who_can_refuse<'a>(s: &'a Snapshot, nation: &Nation) -> Option<&'a str> {
    let id = nation.federation.as_ref()?.id;
    let mut federations = s.federations.iter().flatten();
    let federation = federations.find(|f| f.id == id)?;
    federation
        .leader_can_veto
        .then_some(federation.leader.name.as_str())
}

/// Counts equal names, such as "Core, 2 Solar Collector", in the order of the first of each.
fn counted(names: impl Iterator<Item = String>) -> String {
    let mut found: Vec<(String, usize)> = Vec::new();
    for name in names {
        match found.iter_mut().find(|(other, _)| *other == name) {
            Some((_, count)) => *count += 1,
            None => found.push((name, 1)),
        }
    }
    let texts = found.into_iter().map(|(name, count)| match count {
        1 => name,
        _ => format!("{count} {name}"),
    });
    texts.collect::<Vec<_>>().join(", ")
}

/// Returns the record that `query` names, or an explanation that the advisor can act on.
pub(crate) fn resolve<'a, T>(
    items: &'a [T],
    kind: &str,
    query: &str,
    id: impl Fn(&T) -> i64,
    name: impl Fn(&T) -> &str,
) -> Result<&'a T, String> {
    match find(items, query, id, name) {
        Match::One(item) => Ok(item),
        Match::Many(candidates) => Err(format!(
            "Several {kind}s match \"{query}\": {}. Ask again with the full name or the id.",
            candidates.join(", ")
        )),
        Match::None(close) if close.is_empty() => Err(format!("No {kind} matches \"{query}\".")),
        Match::None(close) => Err(format!(
            "No {kind} matches \"{query}\". Close names: {}.",
            close.join(", ")
        )),
    }
}

pub(crate) fn find_faction<'a>(s: &'a Snapshot, query: &str) -> Result<&'a Faction, String> {
    let id = |f: &Faction| f.id;
    if let Match::None(_) = find(&s.factions, query, id, |f| &f.name) {
        let names: Vec<&str> = s.factions.iter().map(|f| f.name.as_str()).collect();
        return Err(format!(
            "No faction matches \"{query}\". Factions: {}.",
            names.join(", ")
        ));
    }
    resolve(&s.factions, "faction", query, id, |f| &f.name)
}

/// Returns the records of `faction`, and apart from them those whose owner is hidden. The player
/// can see the second kind, so a filter must not make them look absent.
pub(crate) fn of_faction<'a, T>(
    records: &'a [T],
    faction: &Faction,
    owner: impl Fn(&T) -> (&Option<Ref>, &Vec<String>),
) -> (Vec<&'a T>, Vec<&'a T>) {
    let theirs = records
        .iter()
        .filter(|r| owner(r).0.as_ref().is_some_and(|o| o.id == faction.id))
        .collect();
    let unknown = records
        .iter()
        .filter(|r| {
            let (owner, unknown) = owner(r);
            owner.is_none() && unknown.iter().any(|field| field == "faction")
        })
        .collect();
    (theirs, unknown)
}

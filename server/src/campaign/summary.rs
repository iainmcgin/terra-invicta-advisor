//! `campaign_summary`: what the start of a chat needs, in one answer of a bounded length.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use super::projects::{paused_in_short, projects_in_short, slots_in_short};
use super::{
    INCOMPLETE, counted, drop_nulls, own_faction, player, remove, remove_what_the_budget_has,
    shorten_numbers,
};
use crate::contract::{ControlPoint, Faction, Nation, Ref, Snapshot};
use crate::control_points;
use crate::older_mod;

/// The aim for the length of the summary, in characters of JSON.
///
/// The nations get what the rest leaves, so a longer rest shortens only them. The server wraps
/// about 250 characters around it, `mod_warning` included. The aim keeps the whole answer under
/// 8,000, also with a few failed reads in `errors`. A very long part of the player's own can still
/// break that: each of the councilors, the faction and the notes are always there.
const SUMMARY_LENGTH: usize = 7550;
/// The least room for the nations, however long the rest and `continuity` are.
const NATIONS_ROOM: usize = 1200;
const NATIONS_ROOM_BESIDE: usize = 800;
/// Room for the names of the nations that did not fit.
const OTHER_NATIONS_ROOM: usize = 300;
/// Room for the alien councilors, habs and fleets together.
pub(super) const ALIENS_ROOM: usize = 1000;
/// Room for the alien sites on Earth.
const SITES_ROOM: usize = 300;
/// Long parts of a councilor that only `get_councilors` gives.
pub(super) const LONG_COUNCILOR_FIELDS: [&str; 3] = ["orgs", "xp", "augmentations"];
/// The unrest above which a nation loses investment points.
const HIGH_UNREST: f64 = 2.0;

/// Returns the player's faction, nations, councilors, threats and current research. Long parts are
/// left out, and `left_out` says where they are.
///
/// `continuity` returns what earlier chats left, in about the number of characters that it gets.
pub(crate) fn campaign_summary(s: &Snapshot, continuity: Option<&dyn Fn(usize) -> Value>) -> Value {
    let mut summary = without_nations(s);
    let nations = held_nations(s);
    let mut records: Vec<_> = nations.iter().map(|n| held_nation(s, n)).collect();
    records.iter_mut().for_each(shorten_numbers);
    let lengths: Vec<_> = records.iter().map(length).collect();
    let floor = match continuity {
        Some(_) => NATIONS_ROOM_BESIDE,
        None => NATIONS_ROOM,
    };
    let least = floor.min(lengths.iter().sum());
    // It takes room from the nations, but does not push the rest out.
    if let Some(continuity) = continuity {
        let taken = length(&summary) + least + OTHER_NATIONS_ROOM + 250;
        summary["continuity"] = continuity(SUMMARY_LENGTH.saturating_sub(taken));
    }
    if length(&summary) + least + OTHER_NATIONS_ROOM + 400 > SUMMARY_LENGTH {
        // Another tool has these, and the next step needs them least.
        for councilor in summary["councilors"].as_array_mut().into_iter().flatten() {
            remove(
                councilor,
                &["attributes", "traits", "job", "missions_count"],
            );
        }
        summary["councilors_note"] =
            json!("Shortened: `get_councilors` has attributes, traits and jobs.");
    }
    let room = |taken: usize| {
        let left = SUMMARY_LENGTH.saturating_sub(length(&summary) + taken);
        left.max(floor)
    };
    let mut fits = fitting(&lengths, room(0));
    if fits.contains(&false) {
        // The note about the rest needs room too.
        fits = fitting(&lengths, room(OTHER_NATIONS_ROOM + 400));
        let cut = nations.iter().zip(&fits).filter(|(_, fits)| !**fits);
        let cut: Vec<&Nation> = cut.map(|(nation, _)| *nation).collect();
        summary["other_nations"] = other_nations(s, &cut);
    }
    let mut fits = fits.into_iter();
    records.retain(|_| fits.next().unwrap_or_default());
    // Without the list, a reader cannot take it for "none".
    if !records.is_empty() || nations.is_empty() {
        summary["nations"] = records.into();
    }
    summary
}

/// Returns the part of the summary that is there whatever its length is.
fn without_nations(s: &Snapshot) -> Value {
    // Seven names with points for each tech. `leader` and `my_share` stay.
    let mut techs = json!(s.research.techs);
    for tech in techs.as_array_mut().into_iter().flatten() {
        remove(tech, &["contributions", "data_name"]);
        tech["leader"] = tech["leader"]["name"].take();
    }
    let mut summary = json!({
        "control_point_budget": control_points::budget(s),
        "faction": player(s).map(|faction| faction_in_short(s, faction)),
        "mission_phase_active": s.mission_phase_active,
        "councilors": own_councilors(s),
        "threats": threats(s),
        "research": {
            "techs": techs,
            "my_projects": projects_in_short(s),
            "project_slots": slots_in_short(s),
        },
        "notes": s.notes,
        "left_out": "`get_nation`: allies, rivals, armies, military tech, economy, each control \
            point. `query`: compares nations. `get_councilors`: missions, orgs, XP and what it buys, and with \
            the aliens as `faction` all known alien councilors. `get_habs`: habs and fleets, \
            likewise the aliens', and their sites on Earth. \
            `get_research`: completed and paused projects, and the race for each global tech. \
            `search_log`: what happened, and what was done to you. `get_resources`: objectives.",
    });
    if s.notes.is_empty() {
        // Otherwise `s.notes` says it.
        summary["incomplete"] = json!(INCOMPLETE);
    }
    if let Some(paused) = paused_in_short(s) {
        summary["research"]["paused_projects"] = json!(paused);
    }
    summary = older_mod::note(s, summary, &older_mod::missing_from_research(&s.research));
    shorten_numbers(&mut summary);
    summary
}

fn faction_in_short(s: &Snapshot, faction: &Faction) -> Value {
    let mut faction = own_faction(s, faction);
    count_only(&mut faction, "completed_projects");
    remove(&mut faction, &["is_player", "is_alien"]);
    remove_what_the_budget_has(&mut faction);
    if s.research.project_slots.is_some() {
        // With the paused ones, `my_projects` has them all.
        remove(&mut faction, &["current_projects"]);
    }
    faction
}

fn own_councilors(s: &Snapshot) -> Vec<Value> {
    let councilors = s.councilors.iter().filter(|c| c.is_mine);
    let in_short = |councilor| {
        let mut councilor = json!(councilor);
        count_only(&mut councilor, "missions");
        shorten_councilor(&mut councilor);
        remove(&mut councilor, &["is_mine", "faction"]);
        for field in ["mission_target", "turned"] {
            // `unknown` has it, or there is no mission.
            if councilor[field].is_null() {
                remove(&mut councilor, &[field]);
            }
        }
        councilor
    };
    councilors.map(in_short).collect()
}

/// Returns the nations where the player holds a control point: those with the worst warnings first,
/// then the largest.
fn held_nations(s: &Snapshot) -> Vec<&Nation> {
    let nations = s.nations.iter();
    let mut held: Vec<_> = nations
        .filter(|nation| own_points(s, nation).next().is_some())
        .collect();
    held.sort_by(|a, b| {
        let (warned_a, warned_b) = (warnings(s, a), warnings(s, b));
        warned_b.cmp(&warned_a).then(b.gdp.total_cmp(&a.gdp))
    });
    held
}

fn own_points<'a>(s: &'a Snapshot, nation: &'a Nation) -> impl Iterator<Item = &'a ControlPoint> {
    let points = nation.control_points.iter();
    points.filter(|point| control_points::is_mine(s, point))
}

/// Returns what is wrong in a nation, the worst first: a war, high unrest, and a control point of
/// the player that is disabled or not defended.
fn warnings(s: &Snapshot, nation: &Nation) -> [bool; 4] {
    [
        !nation.wars.is_empty(),
        nation.unrest > HIGH_UNREST,
        own_points(s, nation).any(|p| p.benefits_disabled),
        own_points(s, nation).any(|p| !p.defended),
    ]
}

/// Returns the names of the nations that did not fit, and how many of them have each warning.
fn other_nations(s: &Snapshot, nations: &[&Nation]) -> Value {
    let lengths: Vec<_> = nations.iter().map(|n| length(&json!(n.name))).collect();
    let fits = fitting(&lengths, OTHER_NATIONS_ROOM);
    let names = nations.iter().zip(fits).filter(|(_, fits)| *fits);
    let names: Vec<_> = names.map(|(nation, _)| &nation.name).collect();
    let warnings: Vec<_> = nations.iter().map(|n| warnings(s, n)).collect();
    let count = |i: usize| warnings.iter().filter(|warned| warned[i]).count();
    json!({
        "count": nations.len(),
        "names": names,
        "warnings": format!(
            "{} at war, {} with unrest above {HIGH_UNREST}, {} where a control point of yours is \
             disabled, {} where one is not defended",
            count(0), count(1), count(2), count(3),
        ),
        "note": "You hold control points in these too. `query` lists them: table `nations`, where \
            `my_control_points` >= 1.",
    })
}

pub(super) fn length(value: &Value) -> usize {
    value.to_string().chars().count()
}

/// Returns which records of these lengths fit into `room`. One that is too long is passed over, and
/// those after it are still tried.
fn fitting(lengths: &[usize], room: usize) -> Vec<bool> {
    let mut left = room;
    let fits = lengths.iter().map(|length| {
        let fits = *length < left;
        if fits {
            left -= length + 1;
        }
        fits
    });
    fits.collect()
}

/// Replaces the list `field` by its length, under the name `<field>_count`. A null stays, because
/// `unknown` can list it.
pub(super) fn count_only(record: &mut Value, field: &str) {
    if let Some(count) = record[field].as_array().map(Vec::len) {
        remove(record, &[field]);
        record[format!("{field}_count")] = json!(count);
    }
}

/// Removes the long fields, also from `unknown`: without the field, its reason has no use there.
pub(super) fn shorten_councilor(record: &mut Value) {
    remove(record, &LONG_COUNCILOR_FIELDS);
    if let Some(unknown) = record["unknown"].as_array_mut() {
        unknown.retain(|field| !LONG_COUNCILOR_FIELDS.iter().any(|long| field == long));
    }
}

/// Returns what advice needs to know first about a nation in which the player holds a control
/// point.
fn held_nation(s: &Snapshot, nation: &Nation) -> Value {
    let me = s.player_faction.id;
    let mut others = BTreeMap::<&str, usize>::new();
    let (mut mine, mut undefended, mut disabled) = (0, Vec::new(), Vec::new());
    for point in &nation.control_points {
        match &point.faction {
            Some(faction) if faction.id == me => {
                mine += 1;
                if !point.defended {
                    undefended.push(&point.type_);
                }
                if point.benefits_disabled {
                    disabled.push(&point.type_);
                }
            }
            other => {
                let name = other.as_ref().map_or("nobody", |f| f.name.as_str());
                *others.entry(name).or_default() += 1;
            }
        }
    }
    let mut points = json!({ "total": nation.control_points.len(), "yours": mine });
    if !others.is_empty() {
        points["others"] = json!(others);
    }
    for (field, types) in [
        ("yours_not_defended", undefended),
        ("yours_with_benefits_disabled", disabled),
    ] {
        if !types.is_empty() {
            points[field] = json!(types);
        }
    }
    let mut record = json!({
        "id": nation.id,
        "name": nation.name,
        "gdp": nation.gdp,
        "unrest": nation.unrest,
        "cohesion": nation.cohesion,
        "control_points": points,
        "executive_faction": nation.executive_faction.as_ref().map(|f| &f.name),
        "public_opinion_of_you": nation.public_opinion.get(&s.player_faction.name),
        "wars": nation.wars.iter().map(|n| &n.name).collect::<Vec<_>>(),
        "allies_count": nation.allies.len(),
    });
    if !nation.unknown.is_empty() {
        record["unknown"] = json!(nation.unknown);
    }
    record
}

/// Returns the alien record, with the councilors, habs and fleets that are known to be alien.
fn threats(s: &Snapshot) -> Value {
    let mut sites: Vec<_> = s.alien.known_sites.iter().map(|site| json!(site)).collect();
    let site_count = sites.len();
    let lengths: Vec<_> = sites.iter().map(length).collect();
    let mut fits = fitting(&lengths, SITES_ROOM).into_iter();
    sites.retain(|_| fits.next().unwrap_or_default());
    let mut cut = Map::new();
    if sites.len() < site_count {
        cut.insert("known_sites".to_string(), json!(site_count - sites.len()));
    }
    // A bare null could be read as no lights, and so as no threat.
    let lights = s.alien.threat_lights;
    let lights = lights.map_or_else(|| json!("not known"), |n| json!(n));
    let mut threats = json!({
        "threat_lights": lights,
        "known_sites": sites,
        "known_sites_count": site_count,
        "unknown": s.alien.unknown,
    });
    for (name, shown, count) in share_room(alien_records(s)) {
        threats[format!("{name}_count")] = json!(count);
        if shown.len() < count {
            cut.insert(name.to_string(), json!(count - shown.len()));
        }
        // Without the list, a reader cannot take it for "none".
        if !shown.is_empty() || count == 0 {
            threats[name] = shown.into();
        }
    }
    if !cut.is_empty() {
        threats["not_shown"] = cut.into();
    }
    threats
}

/// Returns the councilors, habs and fleets of the aliens, with their names in the answer.
fn alien_records(s: &Snapshot) -> [(&'static str, Vec<Value>); 3] {
    let is_alien = |owner: &Option<Ref>| {
        let owner = owner.as_ref();
        owner.is_some_and(|o| s.factions.iter().any(|f| f.id == o.id && f.is_alien))
    };
    let councilors = s.councilors.iter().filter(|c| is_alien(&c.faction));
    let habs = s.habs.iter().filter(|h| is_alien(&h.faction));
    let habs = habs.map(|hab| {
        let mut record = json!(hab);
        if let Some(modules) = &hab.modules {
            // An alien base has twenty.
            record["modules"] = json!(counted(modules.iter().cloned()));
        }
        record
    });
    let mut fleets: Vec<_> = s.fleets.iter().filter(|f| is_alien(&f.faction)).collect();
    // Those with a known destination first, in case not all fit.
    fleets.sort_by_key(|f| f.destination.is_none());
    [
        ("alien_councilors", councilors.map(|c| json!(c)).collect()),
        ("alien_habs", habs.collect()),
        ("alien_fleets", fleets.iter().map(|f| json!(f)).collect()),
    ]
}

/// Returns what fits of each list, with the number of all its records. The lists take turns, so
/// that a long one leaves room for the others.
fn share_room<const N: usize>(
    lists: [(&'static str, Vec<Value>); N],
) -> [(&'static str, Vec<Value>, usize); N] {
    let mut turns = Vec::new();
    let mut shared = lists.map(|(name, records)| {
        let list = turns.len();
        turns.push(Vec::new());
        let count = records.len();
        for mut record in records {
            // The list's name says whose they are. What they build has no date here: `get_habs`.
            remove(&mut record, &["faction", "is_mine", "under_construction"]);
            count_only(&mut record, "missions");
            shorten_councilor(&mut record);
            if name == "alien_councilors" {
                drop_nulls(&mut record);
            }
            if record["unknown"] == json!([]) {
                remove(&mut record, &["unknown"]);
            }
            shorten_numbers(&mut record);
            turns[list].push(record);
        }
        (name, Vec::new(), count)
    });
    let longest = turns.iter().map(Vec::len).max().unwrap_or_default();
    let mut waiting = Vec::new();
    for turn in 0..longest {
        for (list, records) in turns.iter().enumerate() {
            waiting.extend(records.get(turn).map(|record| (list, record)));
        }
    }
    let lengths: Vec<_> = waiting.iter().map(|(_, record)| length(record)).collect();
    let fits = fitting(&lengths, ALIENS_ROOM);
    for ((list, record), fits) in waiting.into_iter().zip(fits) {
        if fits {
            shared[list].1.push(record.clone());
        }
    }
    shared
}

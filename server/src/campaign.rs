//! The answers to campaign questions, built from one snapshot.
//!
//! `get_nation` returns its record whole, so that the `unknown` list travels
//! with the fields it explains. The other answers shorten records. `left_out` in
//! `campaign_summary`, `get_research` and `get_resources` says where the rest is.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::contract::{Faction, Fleet, Hab, Nation, PlayerObjective, Ref, Snapshot};
use crate::control_points;
use crate::names::{Match, find};
use crate::older_mod;
use crate::query::rounded;
use crate::target;
use crate::tech_race;

/// Goes on every answer that lists councilors, habs or fleets. It must not say
/// how many are missing: the player does not know.
pub(crate) const INCOMPLETE: &str = "Only what your faction can see. There may be others.";

/// How long the summary should be, in characters of JSON. The nations get what the
/// rest leaves, so a new field needs no other change here. The server wraps about 250 around
/// it, `mod_warning` included, and an answer should stay under 8,000 with a few failed reads
/// in `errors` too. A very long part of the player's own can still break that: each of the
/// councilors, the faction and the notes are always there.
const SUMMARY_LENGTH: usize = 7550;
/// The least room for the nations, however long the rest is, and that beside `continuity`.
const NATIONS_ROOM: usize = 1200;
const NATIONS_ROOM_BESIDE: usize = 800;
/// Room for the names of the nations that did not fit.
const OTHER_NATIONS_ROOM: usize = 300;
/// Room for the alien councilors, habs and fleets together.
const ALIENS_ROOM: usize = 1000;
/// The most paused projects that the summary names.
const PAUSED_NAMED: usize = 5;
/// Room for the alien sites on Earth.
const SITES_ROOM: usize = 300;
/// Long parts of a councilor that only `get_councilors` gives.
const LONG_COUNCILOR_FIELDS: [&str; 3] = ["orgs", "xp", "augmentations"];
/// Above this, unrest cuts a nation's investment points.
const HIGH_UNREST: f64 = 2.0;

/// The player's faction, nations, councilors, threats and current research. Long
/// parts are left out, and `left_out` says where they are.
///
/// `continuity` gives what the chats before left, in about the characters that it is told.
pub(crate) fn campaign_summary(s: &Snapshot, continuity: Option<&dyn Fn(usize) -> Value>) -> Value {
    let me = s.player_faction.id;
    let mut nations: Vec<_> = s
        .nations
        .iter()
        .filter(|n| {
            n.control_points
                .iter()
                .any(|p| p.faction.as_ref().is_some_and(|f| f.id == me))
        })
        .collect();
    nations.sort_by(|a, b| {
        let (warned_a, warned_b) = (warnings(s, a), warnings(s, b));
        warned_b.cmp(&warned_a).then(b.gdp.total_cmp(&a.gdp))
    });
    let councilors = s.councilors.iter().filter(|c| c.is_mine);
    let councilors: Vec<_> = councilors
        .map(|councilor| {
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
        })
        .collect();

    // Seven names with points for each tech. `leader` and `my_share` stay.
    let mut techs = json!(s.research.techs);
    for tech in techs.as_array_mut().into_iter().flatten() {
        remove(tech, &["contributions", "data_name"]);
        tech["leader"] = tech["leader"]["name"].take();
    }

    let mut summary = json!({
        "control_point_budget": control_points::budget(s),
        "faction": s.factions.iter().find(|f| f.id == me).map(|f| {
            let mut faction = own_faction(s, f);
            count_only(&mut faction, "completed_projects");
            remove(&mut faction, &["is_player", "is_alien"]);
            for field in ["control_point_capacity", "control_point_use"] {
                // `control_point_budget` has it. An unknown one stays with its reason.
                if !faction[field].is_null() {
                    remove(&mut faction, &[field]);
                }
            }
            if s.research.project_slots.is_some() {
                // With the paused ones, `my_projects` has them all.
                remove(&mut faction, &["current_projects"]);
            }
            faction
        }),
        "mission_phase_active": s.mission_phase_active,
        "councilors": councilors,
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
        // Else they say it.
        summary["incomplete"] = json!(INCOMPLETE);
    }
    if let Some(paused) = paused_in_short(s) {
        summary["research"]["paused_projects"] = json!(paused);
    }
    summary = older_mod::note(s, summary, &older_mod::missing_from_research(&s.research));
    shorten_numbers(&mut summary);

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
        // Of what is here, another tool has these, and the next step needs them least.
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

/// What is wrong in a nation, the worst first: a war, high unrest, and a control
/// point of the player's that is disabled or not defended.
fn warnings(s: &Snapshot, nation: &Nation) -> [bool; 4] {
    let me = s.player_faction.id;
    let points = nation.control_points.iter();
    let mine = points.filter(|p| p.faction.as_ref().is_some_and(|f| f.id == me));
    [
        !nation.wars.is_empty(),
        nation.unrest > HIGH_UNREST,
        mine.clone().any(|p| p.benefits_disabled),
        mine.clone().any(|p| !p.defended),
    ]
}

/// The nations that the summary has no room for: their names, and how many of them
/// have each warning.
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

fn length(value: &Value) -> usize {
    value.to_string().chars().count()
}

/// Which records of these lengths fit into `room`. One that is too long is passed
/// over, and those after it are still tried.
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

/// Replaces the list `field` by its length, under the name `<field>_count`. A null
/// stays, since `unknown` can list it.
fn count_only(record: &mut Value, field: &str) {
    if let Some(count) = record[field].as_array().map(Vec::len) {
        remove(record, &[field]);
        record[format!("{field}_count")] = json!(count);
    }
}

/// Takes out the long fields, also from `unknown`, where they would explain nothing.
fn shorten_councilor(record: &mut Value) {
    remove(record, &LONG_COUNCILOR_FIELDS);
    if let Some(unknown) = record["unknown"].as_array_mut() {
        unknown.retain(|field| !LONG_COUNCILOR_FIELDS.iter().any(|long| field == long));
    }
}

/// Where `unknown` has every field that is hidden, so that one that is not there means none.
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

/// To six digits, as `query` shows them.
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

/// The record of the player's faction. `None`: the file has none.
pub(crate) fn player(s: &Snapshot) -> Option<&Faction> {
    s.factions.iter().find(|f| f.id == s.player_faction.id)
}

/// The player's faction. Its `current_projects` are every project with points, so a
/// finished one that is still in its slot is taken out.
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

/// What advice needs to know first about a nation in which the player holds a
/// control point.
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

/// The alien record, with the councilors, habs and fleets known to be the
/// aliens'.
fn threats(s: &Snapshot) -> Value {
    let is_alien = |owner: &Option<Ref>| {
        owner
            .as_ref()
            .is_some_and(|o| s.factions.iter().any(|f| f.id == o.id && f.is_alien))
    };
    let habs: Vec<_> = s.habs.iter().filter(|h| is_alien(&h.faction)).collect();
    let mut fleets: Vec<_> = s.fleets.iter().filter(|f| is_alien(&f.faction)).collect();
    // Those known to be on their way somewhere, in case not all fit.
    fleets.sort_by_key(|f| f.destination.is_none());
    let councilors: Vec<_> = s
        .councilors
        .iter()
        .filter(|c| is_alien(&c.faction))
        .collect();
    // A bare null could be read as no lights, and so as no threat.
    let lights = s
        .alien
        .threat_lights
        .map_or_else(|| json!("not known"), |n| json!(n));

    let mut sites: Vec<_> = s.alien.known_sites.iter().map(|site| json!(site)).collect();
    let site_count = sites.len();
    let mut fits = fitting(&sites.iter().map(length).collect::<Vec<_>>(), SITES_ROOM).into_iter();
    sites.retain(|_| fits.next().unwrap_or_default());

    let mut threats = json!({
        "threat_lights": lights,
        "known_sites": sites,
        "known_sites_count": site_count,
        "unknown": s.alien.unknown,
    });
    let lists = [
        (
            "alien_councilors",
            councilors.iter().map(|c| json!(c)).collect(),
        ),
        (
            "alien_habs",
            habs.iter()
                .map(|h| {
                    let mut record = json!(h);
                    if let Some(modules) = &h.modules {
                        // An alien base has twenty.
                        record["modules"] = json!(counted(modules.iter().cloned()));
                    }
                    record
                })
                .collect(),
        ),
        ("alien_fleets", fleets.iter().map(|f| json!(f)).collect()),
    ];
    let mut cut = Map::new();
    let shown = threats["known_sites"].as_array().map_or(0, Vec::len);
    if shown < site_count {
        cut.insert("known_sites".to_string(), json!(site_count - shown));
    }
    for (name, shown, count) in share_room(lists) {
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

/// What fits of each list, with the number of all its records. The lists take turns,
/// so that a long one leaves room for the others.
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

/// One nation, found by name or id.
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

/// The leader of the nation's federation, if it can refuse to let a member leave.
pub(crate) fn leader_who_can_refuse<'a>(s: &'a Snapshot, nation: &Nation) -> Option<&'a str> {
    let id = nation.federation.as_ref()?.id;
    let mut federations = s.federations.iter().flatten();
    let federation = federations.find(|f| f.id == id)?;
    federation
        .leader_can_veto
        .then_some(federation.leader.name.as_str())
}

/// Lists of names that `get_research` only counts, unless `include` names them.
pub(crate) const NAME_LISTS: [&str; 3] =
    ["visible_projects", "completed_projects", "finished_techs"];

/// Global research and the player's projects.
pub(crate) fn get_research(s: &Snapshot, include: &[&str]) -> Value {
    let mut research = json!(s.research);
    research["my_projects"] = my_projects(s).into();
    let mut left_out = Map::new();
    for name in NAME_LISTS {
        if !include.contains(&name) {
            let count = research[name].as_array().map(Vec::len);
            left_out.insert(name.to_string(), json!(count));
            remove(&mut research, &[name]);
        }
    }
    if !left_out.is_empty() {
        research["left_out"] = left_out.into();
        research["left_out_note"] = json!(
            "Only counted: name one in `include` for the list. For the state of one project: \
             `lookup_template`."
        );
    }
    tech_race::add_to(research, s)
}

/// `my_projects` in the slots, without what `slots_in_short` or another field says.
fn projects_in_short(s: &Snapshot) -> Vec<Value> {
    let mut projects = my_projects(s);
    projects.retain(|project| project["paused"] != true);
    for project in &mut projects {
        remove(project, &["paused", "slot_number"]);
    }
    projects
}

/// The paused ones with their progress, in one line, since they can be many. `None` if
/// there are none, or the mod did not write them.
fn paused_in_short(s: &Snapshot) -> Option<String> {
    let projects = s.research.my_projects.iter();
    let paused: Vec<_> = projects.filter(|p| p.paused == Some(true)).collect();
    let named = paused.iter().take(PAUSED_NAMED);
    let mut texts: Vec<String> = named
        .map(|p| format!("{} ({:.0} of {:.0})", p.name, p.progress, p.cost))
        .collect();
    if paused.len() > PAUSED_NAMED {
        texts.push(format!("{} more", paused.len() - PAUSED_NAMED));
    }
    (!texts.is_empty()).then(|| texts.join("; "))
}

/// Which project slots are in use, free or closed. `None` if the mod did not write it.
fn slots_in_short(s: &Snapshot) -> Option<String> {
    let slots = s.research.project_slots.as_ref()?.iter();
    let texts = slots.map(|slot| {
        let state = match (slot.open, slot.needs_pick) {
            (false, _) => format!("closed, needs {}", slot.opened_by),
            (true, Some(true)) => "needs a pick".to_string(),
            (true, _) => "in use".to_string(),
        };
        format!("{} {state}", slot.slot_number)
    });
    Some(texts.collect::<Vec<_>>().join("; "))
}

/// The projects in the player's slots and the paused ones, each with whether it is
/// finished and whether it gets research.
///
/// `TIFactionState.DistributeResearchToSlots` completes a project once it has its
/// points. `OnProjectComplete` then marks the slot, adds the project to the completed
/// ones and takes it off the available ones, unless it is repeatable. The project and
/// its points stay in the slot until the player picks one there: `NewProjectRequired`,
/// `SetProjectInSlot`. The mark is `completed`, which an older mod does not write.
fn my_projects(s: &Snapshot) -> Vec<Value> {
    let research = &s.research;
    let slots = research.my_projects.iter();
    slots
        .map(|project| {
            let listed = |list: &[String]| list.contains(&project.data_name);
            let completed = listed(&research.completed_projects);
            let repeatable = completed && listed(&research.available_projects);
            let has_points = project.progress >= project.cost;
            let (finished, slot) = if let Some(marked) = project.completed {
                let waits = "This slot waits for you to pick a project.";
                (Some(marked), marked.then_some(waits))
            } else if repeatable {
                // `TIProjectTemplate.GetResearchCost` is the base cost times one more
                // than the times it was finished, so the run before cost at least half
                // of what the next one does.
                if project.progress < project.cost / 2.0 {
                    (Some(false), None)
                } else {
                    let slot = "It is repeatable and was finished before. The cost shown rises as \
                                soon as a run is finished, so this can be a finished run, with \
                                the slot waiting for a pick, or the next run. Ask the player.";
                    (None, Some(slot))
                }
            } else if completed && has_points {
                let slot = "This slot waits for you to pick a project, if it is still open. The slot \
                            that an org gives and the one that a hab gives close when you lose what \
                            opened them.";
                (Some(true), Some(slot))
            } else if completed {
                // `OnProjectComplete` without a slot, as for a narrative event.
                let slot = "It was completed without all its points. Whether the slot waits for a \
                            pick is not known.";
                (Some(true), Some(slot))
            } else if has_points {
                let slot = "It has all its points but is not listed as completed. The game \
                            completes it when it next adds research, or the list is not complete.";
                (None, Some(slot))
            } else {
                (Some(false), None)
            };
            let paused = project.paused;
            let weight = project.my_weight;
            let mut project = json!(project);
            remove(&mut project, &["completed"]); // `finished` says it.
            project["finished"] = json!(finished);
            if paused == Some(true) {
                project["gets_research"] = json!(false);
            } else if let (Some(false), Some(false), Some(weight)) = (paused, finished, weight) {
                project["gets_research"] = json!(weight > 0.0);
            }
            if finished.is_none() {
                project["unknown"] = json!(["finished"]);
            }
            if let Some(slot) = slot {
                project["slot"] = json!(slot);
            }
            project
        })
        .collect()
}

/// Known habs and fleets, or those of one faction.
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

/// The owner by name only, and no empty list of unknown fields.
fn owned(mut record: Value) -> Value {
    if record["faction"].is_object() {
        record["faction"] = record["faction"]["name"].take();
    }
    if record["unknown"] == json!([]) {
        remove(&mut record, &["unknown"]);
    }
    record
}

/// The classes say how many ships there are, unless they are not all known.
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

/// Such as "7001 One; The Initiative; tier 1 Base; Luna, Earth; Core, 2 Solar Collector".
/// `None` among its fields is in `unknown`, except an owner that it does not have.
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

/// Such as "Core, 2 Solar Collector", in the order of the first of each.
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

/// What `get_resources` gives in full only by `include`.
pub(crate) const RESOURCE_PARTS: [&str; 2] = ["objectives", "rivals"];

/// What the player holds and earns, and a line for each rival.
pub(crate) fn get_resources(s: &Snapshot, include: &[&str]) -> Value {
    let (mine, others): (Vec<_>, Vec<_>) =
        s.factions.iter().partition(|f| f.id == s.player_faction.id);
    let mine = mine.first().map(|f| {
        let mut mine = own_faction(s, f);
        remove(&mut mine, &["is_player", "is_alien", "completed_projects"]);
        if s.player_objectives.is_some() {
            remove(&mut mine, &["objectives"]);
        }
        for field in ["control_point_capacity", "control_point_use"] {
            // `control_point_budget` has it. An unknown one stays with its reason.
            if !mine[field].is_null() {
                remove(&mut mine, &[field]);
            }
        }
        mine
    });
    let mut left_out = Vec::new();
    let rivals: Vec<Value> = if include.contains(&"rivals") {
        others.into_iter().map(other_faction).collect()
    } else {
        left_out.push(
            "`rivals` in `include`: rivals in full, with the names of known completed projects"
                .to_string(),
        );
        others.into_iter().map(|f| json!(rival_line(f))).collect()
    };
    left_out.push("`completed_projects` in `include` of `get_research`: yours".to_string());
    // Lessons in how to use the screens, and standing aims that every campaign has.
    let is_short = |o: &&PlayerObjective| {
        !include.contains(&"objectives")
            && match o.type_.as_str() {
                "Tutorial" => true,
                "General" => o.needs.is_empty() && o.count.is_none(),
                _ => false,
            }
    };
    let objectives = match &s.player_objectives {
        Some(all) => {
            let (short, full): (Vec<_>, Vec<_>) = all.iter().partition(is_short);
            let (lessons, standing): (Vec<_>, Vec<_>) =
                short.into_iter().partition(|o| o.type_ == "Tutorial");
            if !lessons.is_empty() || !standing.is_empty() {
                let mut counted = vec![format!("{} tutorial objective(s)", lessons.len())];
                counted.extend(standing.iter().map(|o| format!("\"{}\"", o.name)));
                left_out.push(format!("`objectives` in `include`: {}", counted.join(", ")));
            }
            json!(full)
        }
        None => json!("not known"),
    };
    let mut answer = json!({
        "control_point_budget": control_points::budget(s),
        "mine": mine,
        "objectives": objectives,
        "objectives_note": "`needs`: techs and projects that the game names. Empty: do what `text` says.",
        "rivals": rivals,
        "left_out": left_out.join("; "),
    });
    let mut note = Vec::new();
    let text = answer["rivals"].to_string();
    if text.contains("Research (") {
        note.push("Their Research is without the bonus for its categories.".to_string());
    }
    if text.contains(NOT_READY) {
        note.push(format!(
            "{NOT_READY}: the game works this income out by the next day. It is not hidden."
        ));
    }
    if !note.is_empty() {
        answer["rivals_note"] = json!(note.join(" "));
    }
    shorten_numbers(&mut answer);
    answer
}

/// In a line of a rival, for an income that waits for the game.
const NOT_READY: &str = "(?)";

/// The resources in the order in which the game's bar has them.
const IN_ORDER: [&str; 12] = [
    "Money",
    "Influence",
    "Operations",
    "Boost",
    "Water",
    "Volatiles",
    "Metals",
    "NobleMetals",
    "Fissiles",
    "Antimatter",
    "Exotics",
    "Research",
];

/// Such as "The Initiative: Money 400 (-20.5), Boost 9.5 (?); mission control 2
/// of 4; not shown: Antimatter". A resource that is not named has no stock and no income.
fn rival_line(f: &Faction) -> String {
    let empty = BTreeMap::new();
    let stocks = f.resources.as_ref().unwrap_or(&empty);
    let income = f.monthly_income.as_ref().unwrap_or(&empty);
    let control = (f.mission_control_used, f.mission_control_capacity);
    let mut projects = Vec::new();
    if let Some(current) = &f.current_projects {
        projects.push(match current.is_empty() {
            true => "researching no project".to_string(),
            false => format!("researching: {}", current.join(", ")),
        });
    }
    if let Some(completed) = &f.completed_projects {
        let s = if completed.len() == 1 { "" } else { "s" };
        projects.push(format!("{} completed project{s} known", completed.len()));
    }
    if stocks.is_empty() && income.is_empty() && control == (None, None) {
        return match projects.is_empty() {
            true => format!(
                "{}: no stock, income, mission control or projects shown",
                f.name
            ),
            false => format!(
                "{}: no stock, income or mission control shown; {}",
                f.name,
                projects.join("; ")
            ),
        };
    }
    let (mut parts, mut hidden, mut waiting) = (Vec::new(), Vec::new(), Vec::new());
    // An older mod writes no income of others at all.
    let no_income = match f.monthly_income {
        Some(_) => NOT_READY,
        None => "(income not known)",
    };
    for name in IN_ORDER {
        let a_month = income.get(name).map(|x| {
            let sign = if *x >= 0.0 { "+" } else { "" };
            format!("{sign}{}", rounded(*x))
        });
        match (stocks.get(name).copied(), income.get(name).copied()) {
            (Some(stock), Some(x)) if stock == 0.0 && x == 0.0 => {}
            (stock, Some(_)) => {
                let stock = stock.map_or(String::new(), |x| format!("{} ", rounded(x)));
                parts.push(format!("{name} {stock}({})", a_month.unwrap_or_default()));
            }
            (Some(0.0), None) => waiting.push(name),
            (Some(stock), None) => {
                parts.push(format!("{name} {} {no_income}", rounded(stock)));
            }
            (None, None) => hidden.push(name),
        }
    }
    let known = |x: Option<f64>| x.map_or("not known".to_string(), |x| rounded(x).to_string());
    let mut line = format!(
        "{}: {}; mission control {} of {}",
        f.name,
        parts.join(", "),
        known(control.0),
        known(control.1)
    );
    for part in &projects {
        line.push_str(&format!("; {part}"));
    }
    if projects.is_empty() {
        hidden.push("projects");
    }
    if !waiting.is_empty() {
        line.push_str(&format!("; no stock {no_income}: {}", waiting.join(", ")));
    }
    if !hidden.is_empty() {
        line.push_str(&format!("; not shown: {}", hidden.join(", ")));
    }
    line
}

/// `unknown` does not say why a key has no value. If the stock is shown, so is the income,
/// and it only waits for the game.
fn other_faction(f: &Faction) -> Value {
    let mut record = json!(f);
    let waiting: Vec<&str> = f
        .unknown
        .iter()
        .filter_map(|field| field.strip_prefix("monthly_income."))
        .filter(|name| {
            let shown = |stocks: &BTreeMap<String, f64>| stocks.contains_key(*name);
            *name == "Research" || f.resources.as_ref().is_some_and(shown)
        })
        .collect();
    if !waiting.is_empty() {
        record["monthly_income_not_ready"] = json!(waiting);
    }
    record
}

/// The record `query` names, or an explanation the advisor can act on.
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

/// Splits out the records of `faction`, and those whose owner is hidden: the
/// player can see them, so a filter must not make them look absent.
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SAMPLE: &str = include_str!("../../contract/samples/snapshot.json");

    fn summary(s: &Snapshot) -> Value {
        campaign_summary(s, None)
    }

    fn sample() -> Value {
        serde_json::from_str(SAMPLE).expect("the sample is JSON")
    }

    fn snapshot(value: Value) -> Snapshot {
        serde_json::from_value(value).expect("a snapshot")
    }

    /// The sample with a hab and a fleet of the aliens, and a hab and a fleet
    /// whose owner is hidden.
    fn extended() -> Value {
        let mut v = sample();
        let aliens = json!({"id": 4007, "name": "The Aliens"});
        let add = |v: &mut Value, section: &str, id: i64, faction: Value, unknown: Value| {
            let mut record = v[section][0].clone();
            record["id"] = json!(id);
            record["faction"] = faction;
            record["unknown"] = unknown;
            v[section].as_array_mut().expect("a section").push(record);
        };
        add(&mut v, "habs", 7003, aliens.clone(), json!([]));
        add(&mut v, "fleets", 8003, aliens, json!([]));
        add(&mut v, "habs", 7004, Value::Null, json!(["faction"]));
        add(&mut v, "fleets", 8004, Value::Null, json!(["faction"]));
        // No owner at all, which is not the same as a hidden one.
        add(&mut v, "habs", 7005, Value::Null, json!([]));
        v
    }

    #[test]
    fn the_control_point_budget_is_in_the_answers_that_plans_start_from() {
        let s = snapshot(sample());
        for answer in [summary(&s), get_resources(&s, &[])] {
            assert_eq!(answer["control_point_budget"]["capacity"], 148.0);
            assert_eq!(answer["control_point_budget"]["free"], 111.54);
            let first = answer.as_object().and_then(|fields| fields.keys().next());
            assert_eq!(first.map(String::as_str), Some("control_point_budget"));
        }
        let nation = get_nation(&s, "South Korea").expect("one nation");
        assert_eq!(nation["control_point_cost"], 18.23);
    }

    fn ids(list: &Value) -> Vec<i64> {
        list.as_array()
            .unwrap_or_else(|| panic!("expected a list, got {list}"))
            .iter()
            .map(|r| r["id"].as_i64().expect("an id"))
            .collect()
    }

    #[test]
    fn sao_tome_matches_without_accents() {
        let answer = get_nation(&snapshot(sample()), "sao tome").expect("one nation");
        assert_eq!(answer["nation"], sample()["nations"][0]);
        assert_eq!(answer["your_faction"], sample()["player_faction"]);
    }

    #[test]
    fn korea_lists_both_candidates() {
        let error = get_nation(&snapshot(sample()), "korea").expect_err("ambiguous");
        for part in ["korea", "South Korea (id 5002)", "North Korea (id 5003)"] {
            assert!(error.contains(part), "{part} is missing from: {error}");
        }
    }

    #[test]
    fn south_korea_exact() {
        let answer = get_nation(&snapshot(sample()), "South Korea").expect("one nation");
        assert_eq!(answer["nation"]["id"], 5002);
    }

    #[test]
    fn unknown_nation_suggests_names() {
        let error = get_nation(&snapshot(sample()), "Sout Koreo").expect_err("no match");
        for part in ["No nation matches \"Sout Koreo\"", "South Korea"] {
            assert!(error.contains(part), "{part} is missing from: {error}");
        }
        let error = get_nation(&snapshot(sample()), "qqqq").expect_err("no match");
        assert_eq!(error, "No nation matches \"qqqq\".");
    }

    #[test]
    fn summary_has_only_player_nations() {
        let answer = summary(&snapshot(sample()));
        assert_eq!(ids(&answer["nations"]), [5002]);
    }

    #[test]
    fn summary_has_the_player_faction_own_councilors_and_current_research() {
        let answer = summary(&snapshot(sample()));
        let faction = &sample()["factions"][0];
        for field in ["id", "resources", "monthly_income", "objectives", "unknown"] {
            assert_eq!(
                answer["faction"][field],
                short(faction[field].clone()),
                "{field}"
            );
        }
        assert_eq!(answer["faction"]["completed_projects_count"], 1);
        assert_eq!(ids(&answer["councilors"]), [6001]);
        let mut techs = sample()["research"]["techs"].clone();
        for tech in techs.as_array_mut().unwrap() {
            // `get_research` has the points of each faction.
            remove(tech, &["contributions"]);
        }
        // What is not in `get_research` in the same words: only the names.
        for tech in techs.as_array_mut().unwrap() {
            tech["leader"] = tech["leader"]["name"].clone();
            remove(tech, &["data_name"]);
        }
        assert_eq!(answer["research"]["techs"], short(techs));
        assert_eq!(
            answer["research"]["my_projects"][0]["data_name"],
            sample()["research"]["my_projects"][0]["data_name"]
        );
    }

    #[test]
    fn summary_passes_on_notes_and_leaves_failed_reads_to_the_wrapper() {
        let mut v = sample();
        v["errors"] = json!(["nations: read failed"]);
        let answer = summary(&snapshot(v));
        assert_eq!(answer["notes"], sample()["notes"]);
        assert_eq!(
            answer.get("errors"),
            None,
            "the server's wrapper reports failed reads, for every tool"
        );
    }

    #[test]
    fn summary_threats_lists_threat_lights_and_known_alien_objects() {
        let threats = summary(&snapshot(extended()))["threats"].clone();
        assert_eq!(threats["threat_lights"], 1);
        assert_eq!(threats["known_sites"], sample()["alien"]["known_sites"]);
        assert_eq!(ids(&threats["alien_habs"]), [7003]);
        assert_eq!(ids(&threats["alien_fleets"]), [8003]);
    }

    #[test]
    fn the_summary_names_the_weights_that_an_older_mod_did_not_write() {
        let fields = |v| summary(&snapshot(v))["not_known"]["fields"].clone();
        assert_eq!(fields(sample()), Value::Null);

        let mut v = sample();
        let tech = v["research"]["techs"][0].as_object_mut().expect("a tech");
        tech.retain(|field, _| field != "my_weight" && field != "my_share");
        assert_eq!(fields(v), json!(["techs.my_weight", "techs.my_share"]));
    }

    #[test]
    fn no_threat_lights_stays_the_number_zero() {
        let mut v = sample();
        v["alien"]["threat_lights"] = json!(0);
        let threats = summary(&snapshot(v))["threats"].clone();
        assert_eq!(threats["threat_lights"], json!(0));
    }

    #[test]
    fn summary_threats_lists_the_known_alien_councilors() {
        let answer = summary(&snapshot(sample()));
        assert_eq!(answer["threats"]["alien_councilors"], json!([]));

        let mut v = sample();
        v["councilors"][1]["faction"] = json!({"id": 4007, "name": "The Aliens"});
        let answer = summary(&snapshot(v.clone()));
        let mut councilor = v["councilors"][1].clone();
        remove(&mut councilor, &["faction", "is_mine"]);
        drop_nulls(&mut councilor);
        count_only(&mut councilor, "missions");
        shorten_councilor(&mut councilor);
        assert_eq!(
            answer["threats"]["alien_councilors"],
            short(json!([councilor]))
        );
    }

    #[test]
    fn a_hidden_threat_level_reads_as_not_known() {
        let mut v = sample();
        v["alien"]["threat_lights"] = Value::Null;
        v["alien"]["unknown"] = json!(["threat_lights"]);
        let threats = summary(&snapshot(v))["threats"].clone();
        assert_eq!(threats["threat_lights"], "not known");
        assert_eq!(threats["unknown"], json!(["threat_lights"]));
    }

    #[test]
    fn faction_filter_applies_to_habs_and_fleets() {
        let s = snapshot(extended());
        let answer = get_habs(&s, Some("initiative")).expect("one faction");
        assert_eq!(line_ids(&answer["habs"]), [7002]);
        assert_eq!(ids(&answer["fleets"]), [8002]);
        assert_eq!(line_ids(&answer["faction_unknown"]["habs"]), [7004]);
        assert_eq!(ids(&answer["faction_unknown"]["fleets"]), [8004]);

        let all = get_habs(&s, None).expect("no filter");
        assert_eq!(line_ids(&all["habs"]), [7001, 7002, 7003, 7004, 7005]);
        assert_eq!(ids(&all["fleets"]), [8001, 8002, 8003, 8004]);
    }

    fn all_councilors(s: &Snapshot) -> Result<Value, String> {
        crate::councilors::get_councilors(s, None, &[], None)
    }

    fn councilors(s: &Snapshot, faction: &str) -> Result<Value, String> {
        crate::councilors::get_councilors(s, Some(faction), &[], None)
    }

    /// The numbers at the start of the lines.
    fn line_ids(list: &Value) -> Vec<i64> {
        let lines = list.as_array().expect("a list").iter();
        lines
            .map(|line| {
                line.as_str()
                    .and_then(|line| line.split(' ').next()?.parse().ok())
            })
            .map(|id| id.expect("an id"))
            .collect()
    }

    #[test]
    fn a_hab_is_a_line_with_its_modules_counted_and_what_is_being_built() {
        let mut v = extended();
        for (i, name) in ["One", "Two", "Three"].into_iter().enumerate() {
            v["habs"][i]["name"] = json!(name);
            v["habs"][i]["location"] = json!("Luna, Earth");
            v["habs"][i]["type"] = json!("Base");
            v["habs"][i]["tier"] = json!(1);
            v["habs"][i]["faction"] = json!({"id": 4003, "name": "The Initiative"});
            v["habs"][i]["under_construction"] = json!([]);
        }
        let hab = &mut v["habs"][0];
        hab["modules"] = json!(["Core", "Solar Collector", "Lab", "Solar Collector"]);
        hab["under_construction"] = json!([
            {"module": "Solar Collector", "completion": null},
            {"module": "Solar Collector", "completion": null},
            {"module": "Lab", "completion": "2027-05-01"},
        ]);
        v["habs"][1]["modules"] = json!(["Core"]);
        v["habs"][1]["faction"] = Value::Null;
        v["habs"][2]["modules"] = Value::Null;
        v["habs"][2]["faction"] = Value::Null;
        v["habs"][2]["unknown"] = json!(["modules", "faction"]);
        let answer = get_habs(&snapshot(v), None).expect("an answer");
        assert_eq!(
            answer["habs"][0],
            "7001 One; The Initiative; tier 1 Base; Luna, Earth; Core, 2 Solar Collector, Lab; \
             being built: Lab until 2027-05-01, 2 Solar Collector (date not shown)"
        );
        assert_eq!(
            answer["habs"][1],
            "7002 Two; no owner; tier 1 Base; Luna, Earth; Core"
        );
        assert_eq!(
            answer["habs"][2],
            "7003 Three; tier 1 Base; Luna, Earth; not known: modules, faction"
        );
    }

    #[test]
    fn a_fleet_has_its_ships_counted_by_class() {
        let mut v = extended();
        v["fleets"][0]["ship_count"] = json!(3);
        v["fleets"][0]["ship_classes"] = json!(["Kite", "Kite", "Heron"]);
        v["fleets"][1]["ship_count"] = json!(3);
        v["fleets"][1]["ship_classes"] = json!(["Kite"]);
        let answer = get_habs(&snapshot(v), None).expect("an answer");
        let fleets = &answer["fleets"];
        assert_eq!(fleets[0]["ship_classes"], "2 Kite, Heron");
        assert_eq!(fleets[0].get("ship_count"), None);
        assert_eq!(fleets[1]["ship_count"], 3, "not the same number");
    }

    #[test]
    fn a_faction_filter_that_matches_no_single_faction_is_an_error() {
        let s = snapshot(sample());
        for answer in [get_habs(&s, Some("the")), councilors(&s, "the")] {
            let error = answer.expect_err("ambiguous");
            assert!(error.contains("The Initiative (id 4003)"), "{error}");
        }
        let error = get_habs(&s, Some("Humanity Frist")).expect_err("no match");
        assert!(error.contains("Humanity First"), "{error}");
    }

    #[test]
    fn a_faction_query_that_matches_nothing_lists_every_faction() {
        let s = snapshot(sample());
        for answer in [get_habs(&s, Some("qqqq")), councilors(&s, "qqqq")] {
            assert_eq!(
                answer.expect_err("no match"),
                "No faction matches \"qqqq\". Factions: The Resistance, Humanity First, \
                 The Initiative, The Aliens."
            );
        }
    }

    #[test]
    fn resources_have_a_line_for_each_rival_and_records_only_if_asked_for() {
        let s = snapshot(sample());
        let answer = get_resources(&s, &[]);
        assert_eq!(
            answer["mine"]["resources"]["Money"],
            short(sample())["factions"][0]["resources"]["Money"]
        );
        assert_eq!(answer["mine"].get("completed_projects"), None);
        let lines = answer["rivals"].as_array().expect("lines");
        assert_eq!(lines.len(), 3);
        let left_out = answer["left_out"].as_str().expect("a text");
        assert!(left_out.contains("`rivals` in `include`: rivals in full, with the names"));
        assert!(left_out.contains("`completed_projects` in `include` of `get_research`: yours"));
        let full = get_resources(&s, &["rivals"]);
        assert_eq!(ids(&full["rivals"]), [4002, 4003, 4007]);
    }

    #[test]
    fn a_line_of_a_rival_tells_hidden_from_not_ready_and_from_nothing() {
        let mut v = sample();
        let rival = &mut v["factions"][2];
        rival["resources"] = json!({"Money": 400.0, "Influence": 5.0, "Boost": 9.5, "Water": 0.0,
            "Fissiles": 3.0, "Metals": 0.0});
        rival["monthly_income"] =
            json!({"Money": -20.5, "Influence": 12.0, "Water": 0.0, "Research": 88.0});
        rival["unknown"] = json!([
            "resources.Operations",
            "resources.Antimatter",
            "monthly_income.Operations",
            "monthly_income.Antimatter",
            "monthly_income.Boost",
            "monthly_income.Fissiles",
            "mission_control_used"
        ]);
        rival["mission_control_used"] = Value::Null;
        rival["mission_control_capacity"] = json!(4.0);
        rival["current_projects"] = json!(["Project_Kite", "Project_Lantern"]);
        rival["completed_projects"] = json!(["Project_OutpostCore"]);
        let answer = get_resources(&snapshot(v), &[]);
        assert_eq!(
            answer["rivals"][1],
            "The Initiative: Money 400 (-20.5), Influence 5 (+12), Boost 9.5 (?), \
             Fissiles 3 (?), Research (+88); mission control not known of 4; \
             researching: Project_Kite, Project_Lantern; 1 completed project known; no stock (?): Metals; not shown: Operations, Volatiles, NobleMetals, Antimatter, Exotics"
        );
        let note = answer["rivals_note"].as_str().expect("a note");
        assert!(
            note.contains("without the bonus for its categories"),
            "{note}"
        );
        let mut old = sample();
        old["factions"][1]["monthly_income"] = Value::Null;
        old["factions"][1]["resources"] = json!({"Money": 5.0});
        let line = get_resources(&snapshot(old), &[])["rivals"][0].to_string();
        assert!(
            line.contains("income not known") && !line.contains(NOT_READY),
            "{line}"
        );
        assert_eq!(
            answer["rivals"][2],
            "The Aliens: no stock, income, mission control or projects shown"
        );
    }

    #[test]
    fn a_rivals_income_that_waits_for_the_game_is_not_taken_for_hidden() {
        let answer = get_resources(&snapshot(sample()), &["rivals"]);
        let others = &answer["rivals"];
        assert_eq!(others[1]["monthly_income"]["Boost"], 6.25);
        // Not Antimatter: its stock is hidden too.
        assert_eq!(others[1]["monthly_income_not_ready"], json!(["Fissiles"]));
        assert_eq!(others[0].get("monthly_income_not_ready"), None);
    }

    #[test]
    fn a_tutorial_objective_is_only_counted_and_a_standing_aim_only_named() {
        let mut s = snapshot(sample());
        let mut lesson = s.player_objectives.as_ref().expect("a list")[0].clone();
        let before = s.player_objectives.as_ref().map(Vec::len).expect("a list");
        lesson.type_ = "Tutorial".to_string();
        lesson.name = "Click here".to_string();
        let mut aim = lesson.clone();
        aim.type_ = "General".to_string();
        aim.name = "Industrialize Space".to_string();
        let needy = aim.clone();
        aim.needs.clear();
        aim.count = None;
        let all = s.player_objectives.as_mut().expect("a list");
        all.extend([lesson, aim, needy]);
        let answer = get_resources(&s, &[]);
        // One General objective has a need.
        assert_eq!(
            answer["objectives"].as_array().map(Vec::len),
            Some(before + 1)
        );
        assert!(!answer.to_string().contains("Click here"));
        let left = answer["left_out"].as_str().expect("a text");
        assert!(
            left.contains("1 tutorial objective(s), \"Industrialize Space\""),
            "{left}"
        );
        let all = get_resources(&s, &["objectives"]);
        assert_eq!(all["objectives"].as_array().map(Vec::len), Some(before + 3));
    }

    /// As the summary shows numbers: 3.0 is 3.
    fn short(mut value: Value) -> Value {
        shorten_numbers(&mut value);
        value
    }

    /// 8,000 less what the server wraps around an answer, with some to spare.
    const UNWRAPPED: usize = 7700;

    /// A late campaign: 40 nations held, with 60 allies each, 6 councilors, and 80 alien
    /// fleets, habs and councilors each. The smallest nations are in trouble.
    fn late() -> Snapshot {
        let mut v = sample();
        let mut nation = v["nations"][1].clone();
        nation["allies"] = (0..60)
            .map(|i| json!({"id": 9000 + i, "name": format!("Ally number {i}")}))
            .collect();
        v["nations"] = (0..40)
            .map(|i| {
                let mut nation = nation.clone();
                nation["id"] = json!(5100 + i);
                nation["name"] = json!(format!("Nation number {i}"));
                nation["gdp"] = json!(1e9 * f64::from(i));
                nation["wars"] = json!([]);
                for point in nation["control_points"].as_array_mut().unwrap() {
                    point["defended"] = json!(i != 3);
                    point["benefits_disabled"] = json!(i == 2);
                }
                match i {
                    0 => nation["wars"] = json!([{"id": 1, "name": "A foe"}]),
                    1 => nation["unrest"] = json!(6.0),
                    _ => {}
                }
                nation
            })
            .collect();
        let mut fleet = v["fleets"][0].clone();
        fleet["faction"] = json!({"id": 4007, "name": "The Aliens"});
        fleet["location"] = json!("Mars");
        fleet["destination"] = Value::Null;
        let mut fleets = vec![fleet.clone(); 80];
        fleets[79]["id"] = json!(8999);
        fleets[79]["destination"] = json!("Low Earth Orbit 1");
        v["fleets"] = fleets.into();
        let mut hab = v["habs"][0].clone();
        hab["faction"] = json!({"id": 4007, "name": "The Aliens"});
        v["habs"] = vec![hab; 80].into();
        let mut alien = v["councilors"][1].clone();
        alien["faction"] = json!({"id": 4007, "name": "The Aliens"});
        let mut councilors = vec![v["councilors"][0].clone(); 6];
        councilors.extend(vec![alien; 80]);
        v["councilors"] = councilors.into();
        let projects = &mut v["research"]["my_projects"];
        let paused = vec![projects[1].clone(); 12];
        projects.as_array_mut().unwrap().extend(paused);
        snapshot(v)
    }

    #[test]
    fn a_nation_that_can_leave_says_that_the_leader_can_still_refuse() {
        let note = |can: Option<bool>, veto: bool| {
            let mut s = snapshot(sample());
            let nation = s.nations.iter_mut().find(|n| n.name == "South Korea");
            nation.expect("a nation").can_leave_federation = can;
            s.federations.as_mut().expect("a list")[0].leader_can_veto = veto;
            let answer = get_nation(&s, "South Korea").expect("a nation");
            answer["leave_federation_note"].as_str().map(str::to_string)
        };
        let text = note(Some(true), true).expect("a note");
        assert!(text.contains("can still refuse"), "{text}");
        assert_eq!(note(Some(true), false), None);
        assert_eq!(note(Some(false), true), None);
        assert_eq!(note(None, true), None);
    }

    #[test]
    fn a_nation_shows_who_is_in_its_federation() {
        let answer = get_nation(&snapshot(sample()), "South Korea").expect("a nation");
        assert_eq!(answer["federation"]["name"], "Pacific Union", "{answer:#}");
        let members = answer["federation"]["members"].as_array().expect("names");
        assert!(members.contains(&json!("South Korea")), "{members:?}");
        assert!(answer.get("not_known").is_none());

        let mut old = snapshot(sample());
        old.federations = None;
        let answer = get_nation(&old, "South Korea").expect("a nation");
        assert_eq!(answer["not_known"]["fields"], json!(["federation"]));
    }

    #[test]
    fn objectives_show_what_is_still_needed_or_are_not_known() {
        let mut s = snapshot(sample());
        let shown = get_resources(&s, &[]);
        assert_eq!(shown["objectives"][0]["needs"][0]["name"], "Example Tech");
        assert!(shown["objectives_note"].to_string().contains("Empty"));
        s.player_objectives = None;
        assert_eq!(get_resources(&s, &[])["objectives"], "not known");
    }

    #[test]
    fn a_late_summary_stays_short_and_says_what_it_leaves_out() {
        let answer = campaign_summary(&late(), Some(&|room| json!("n".repeat(room.max(1800)))));
        assert!(
            length(&answer) < UNWRAPPED,
            "{} characters",
            length(&answer)
        );

        let shown = answer["nations"].as_array().expect("a list");
        let names: Vec<_> = shown.iter().map(|n| n["name"].as_str().unwrap()).collect();
        assert_eq!(
            names[..3],
            [0, 1, 2].map(|i| format!("Nation number {i}")),
            "at war, in unrest, disabled"
        );
        assert_eq!(shown[0]["allies_count"], 60);
        let others = &answer["other_nations"];
        assert_eq!(others["count"], 40 - shown.len(), "a nation is missing");
        let next = format!("Nation number {}", 39 - (shown.len() - 3));
        assert_eq!(others["names"][0], "Nation number 3", "not defended");
        assert_eq!(others["names"][1], next, "then the largest");

        let threats = &answer["threats"];
        for list in ["alien_councilors", "alien_habs", "alien_fleets"] {
            let shown = threats[list].as_array().map_or(0, Vec::len);
            assert!(shown > 0, "{list} has no part of the room");
            assert_eq!(threats[format!("{list}_count")], 80);
            assert_eq!(threats["not_shown"][list], 80 - shown);
        }
        assert_eq!(threats["alien_fleets"][0]["id"], 8999, "one on its way");
        let left_out = answer["left_out"].as_str().expect("a text");
        for tool in [
            "`get_nation`",
            "`query`",
            "`get_councilors`",
            "`get_habs`",
            "`get_research`",
            "armies, military tech",
        ] {
            assert!(left_out.contains(tool), "{tool}: {left_out}");
        }
    }

    #[test]
    fn many_alien_sites_are_cut_and_get_habs_has_them_all() {
        let mut v = json!(late());
        v["alien"]["known_sites"] = (0..300)
            .map(|i| json!({"region": format!("Region {i}"), "kind": "Alien Activity"}))
            .collect();
        let s = snapshot(v.clone());
        let answer = summary(&s);
        assert!(
            length(&answer) < UNWRAPPED,
            "{} characters",
            length(&answer)
        );
        let threats = &answer["threats"];
        let shown = threats["known_sites"].as_array().unwrap().len();
        assert!(shown > 5, "{shown}");
        assert_eq!(threats["known_sites_count"], 300);
        assert_eq!(threats["not_shown"]["known_sites"], 300 - shown);
        let all = get_habs(&s, Some("The Aliens")).expect("an answer");
        assert_eq!(all["known_sites"], v["alien"]["known_sites"]);
    }

    #[test]
    fn nations_without_room_are_not_an_empty_list() {
        let mut v = json!(late());
        for nation in v["nations"].as_array_mut().unwrap() {
            nation["name"] = json!("A long name ".repeat(400));
        }
        let answer = summary(&snapshot(v));
        assert_eq!(answer.get("nations"), None);
        assert_eq!(answer["other_nations"]["count"], 40);

        let mut v = sample();
        v["nations"] = json!([]);
        assert_eq!(summary(&snapshot(v))["nations"], json!([]));
    }

    #[test]
    fn a_councilor_in_the_summary_has_no_orgs_or_xp() {
        let mut v = sample();
        v["councilors"][0]["unknown"] = json!(["turned", "xp", "augmentations"]);
        let answer = summary(&snapshot(v));
        let councilor = &answer["councilors"][0];
        for field in LONG_COUNCILOR_FIELDS {
            assert_eq!(councilor.get(field), None, "{field}");
        }
        assert_eq!(councilor["unknown"], json!(["turned"]));
        let left_out = answer["left_out"].as_str().unwrap();
        assert!(
            left_out.contains("`get_councilors`: missions, orgs, XP"),
            "{left_out}"
        );
    }

    #[test]
    fn nations_that_do_not_fit_are_counted_by_what_is_wrong_there() {
        let mut v = json!(late());
        for (i, nation) in v["nations"].as_array_mut().unwrap().iter_mut().enumerate() {
            nation["wars"] = json!([{"id": 1, "name": "A foe"}]);
            nation["unrest"] = json!(if i < 30 { 2.0 } else { 2.5 });
        }
        let answer = summary(&snapshot(v));
        let others = &answer["other_nations"];
        let shown = answer["nations"].as_array().unwrap().len();
        let warnings = others["warnings"].as_str().expect("a text");
        let expected = format!(
            "{} at war, {} with unrest above 2,",
            40 - shown,
            10_usize.saturating_sub(shown)
        );
        assert!(warnings.starts_with(&expected), "{expected}: {warnings}");
        assert!(others["note"].as_str().unwrap().contains("`query`"));
    }

    #[test]
    fn a_record_that_does_not_fit_hides_neither_itself_nor_the_next() {
        let mut v = extended();
        v["habs"][2]["modules"] = (0..200)
            .map(|i| json!(format!("Alien module {i}")))
            .collect();
        let threats = summary(&snapshot(v.clone()))["threats"].clone();
        assert_eq!(threats.get("alien_habs"), None, "reads as none");
        assert_eq!(threats["alien_habs_count"], 1);
        assert_eq!(threats["not_shown"], json!({"alien_habs": 1}));

        let mut small = v["habs"][2].clone();
        small["id"] = json!(7009);
        small["modules"] = json!([]);
        v["habs"].as_array_mut().unwrap().push(small);
        let threats = summary(&snapshot(v))["threats"].clone();
        assert_eq!(ids(&threats["alien_habs"]), [7009]);
        assert_eq!(threats["not_shown"], json!({"alien_habs": 1}));
    }

    #[test]
    fn a_finished_project_is_not_current_in_get_resources() {
        let mut v = sample();
        v["research"]["my_projects"][0]["progress"] = json!(250.0);
        v["research"]["my_projects"][0]
            .as_object_mut()
            .expect("a project")
            .remove("completed");
        v["research"]["my_projects"]
            .as_array_mut()
            .expect("projects")
            .truncate(1);
        v["research"]["completed_projects"] =
            json!(["Project_OutpostCoreModule", "Project_OutpostMiningComplex"]);
        v["research"]["available_projects"] = json!([]);
        let mine = get_resources(&snapshot(v), &[])["mine"].clone();
        assert_eq!(
            mine["current_projects"],
            json!([]),
            "neither one in its slot nor one in a slot that closed"
        );
    }

    #[test]
    fn a_nation_in_the_summary_says_who_holds_it_and_what_is_at_risk() {
        let mut v = sample();
        v["nations"][1]["control_points"][0]["benefits_disabled"] = json!(true);
        let nation = summary(&snapshot(v))["nations"][0].clone();
        assert_eq!(
            nation["control_points"],
            json!({
                "total": 3,
                "yours": 2,
                "others": {"nobody": 1},
                "yours_not_defended": ["MassMedia"],
                "yours_with_benefits_disabled": ["MassMedia"],
            })
        );
        assert_eq!(nation["executive_faction"], "The Resistance");
        assert_eq!(nation["wars"], json!(["North Korea"]));
        assert_eq!(nation["public_opinion_of_you"], 0.31);
        assert_eq!(nation.get("allies"), None);
    }

    #[test]
    fn the_name_lists_of_research_are_counted_until_asked_for() {
        let s = snapshot(sample());
        let research = &sample()["research"];
        let answer = get_research(&s, &[]);
        for name in NAME_LISTS {
            assert_eq!(answer.get(name), None, "{name}");
            let count = research[name].as_array().map(Vec::len);
            assert_eq!(answer["left_out"][name], json!(count), "{name}");
        }
        let answer = get_research(&s, &["finished_techs", "visible_projects"]);
        for name in ["finished_techs", "visible_projects"] {
            assert_eq!(answer[name], research[name], "{name}");
        }
        assert_eq!(answer["left_out"].as_object().map(Map::len), Some(1));
        let all = get_research(&s, &NAME_LISTS);
        assert_eq!(
            (all.get("left_out"), all.get("left_out_note")),
            (None, None)
        );
    }

    /// `my_projects` after the player's only project has this state, in both tools.
    fn my_project(progress: f64, cost: f64, completed: bool, available: bool) -> Value {
        const ID: &str = "Project_OutpostCoreModule";
        let mut v = sample();
        v["research"]["my_projects"][0]["progress"] = json!(progress);
        v["research"]["my_projects"][0]["cost"] = json!(cost);
        // As an older mod writes it.
        v["research"]["my_projects"][0]
            .as_object_mut()
            .expect("a project")
            .remove("completed");
        for (list, listed) in [
            ("completed_projects", completed),
            ("available_projects", available),
        ] {
            v["research"][list] = if listed { json!([ID]) } else { json!([]) };
        }
        let s = snapshot(v);
        let project = get_research(&s, &[])["my_projects"][0].clone();
        let mut in_short = project.clone();
        remove(&mut in_short, &["paused", "slot_number"]);
        assert_eq!(
            summary(&s)["research"]["my_projects"][0],
            short(in_short),
            "the two tools disagree"
        );
        project
    }

    /// The player's first project as the current mod writes it.
    fn my_first_project(change: impl FnOnce(&mut Value)) -> Value {
        let mut v = sample();
        change(&mut v["research"]);
        let answer = get_research(&snapshot(v), &[]);
        answer["my_projects"][0].clone()
    }

    /// Else swaps would be advised although a slot is free.
    #[test]
    fn free_and_closed_slots_are_in_both_tools() {
        let s = snapshot(sample());
        let slots = &sample()["research"]["project_slots"];
        let research = get_research(&s, &[]);
        assert_eq!(research["project_slots"], *slots);
        assert_eq!(
            summary(&s)["research"]["project_slots"],
            "1 in use; 2 needs a pick; 3 closed, needs hab"
        );
    }

    #[test]
    fn the_summary_has_paused_projects_in_one_line() {
        let research = summary(&snapshot(sample()))["research"].clone();
        assert_eq!(
            research["paused_projects"],
            "Outpost Mining Complex (90 of 400)"
        );
        assert_eq!(research["my_projects"].as_array().map(Vec::len), Some(1));
        let many = summary(&late())["research"].clone();
        let many = many["paused_projects"].as_str().expect("a line");
        assert!(many.ends_with("; 8 more"), "{many}");
        let mut none = sample();
        none["research"]["my_projects"]
            .as_array_mut()
            .expect("a list")
            .truncate(1);
        let research = summary(&snapshot(none))["research"].clone();
        assert_eq!(research.get("paused_projects"), None);
    }

    #[test]
    fn a_paused_project_keeps_its_progress_and_gets_no_research() {
        let research = get_research(&snapshot(sample()), &[]);
        let paused = &research["my_projects"][1];
        assert_eq!(paused["progress"], 90.0);
        assert_eq!(paused["paused"], true);
        assert_eq!(paused["gets_research"], false);
        assert_eq!(research.get("not_known"), None);
    }

    #[test]
    fn a_project_gets_research_if_its_slot_has_a_weight() {
        assert_eq!(my_first_project(|_| ())["gets_research"], true);
        let idle = my_first_project(|r| r["my_projects"][0]["my_weight"] = json!(0.0));
        assert_eq!(idle["gets_research"], false);
        let unread = my_first_project(|r| {
            r["my_projects"][0]
                .as_object_mut()
                .unwrap()
                .remove("my_weight");
        });
        assert_eq!(unread.get("gets_research"), None);
    }

    /// A mod that says nothing of `paused` can have written the weight of a closed slot.
    #[test]
    fn a_weight_alone_does_not_say_that_a_project_gets_research() {
        let project = my_first_project(|r| {
            r["my_projects"][0]
                .as_object_mut()
                .unwrap()
                .remove("paused");
        });
        assert_eq!(project["my_weight"], 1.0);
        assert_eq!(project.get("gets_research"), None);
    }

    /// The mod leaves it out of `my_projects`. Its points are those of the finished run.
    #[test]
    fn a_finished_repeatable_project_in_a_closed_slot_is_not_current() {
        let mut v = sample();
        let id = v["research"]["my_projects"][1]["data_name"].clone();
        v["research"]["my_projects"].as_array_mut().unwrap().pop();
        v["research"]["completed_projects"] = json!([id]);
        let current = |v: &Value| {
            get_resources(&snapshot(v.clone()), &[])["mine"]["current_projects"].clone()
        };
        assert_eq!(current(&v), json!(["Project_OutpostCoreModule"]));
        // An older mod did not say which are paused, so this one may be.
        v["research"]
            .as_object_mut()
            .unwrap()
            .remove("project_slots");
        assert_eq!(current(&v), json!(["Project_OutpostCoreModule", id]));
    }

    /// The game's own mark decides where the points cannot.
    #[test]
    fn the_mark_of_the_game_says_whether_a_repeatable_project_is_finished() {
        for finished in [true, false] {
            let project = my_first_project(|research| {
                let id = research["my_projects"][0]["data_name"].clone();
                research["completed_projects"] = json!([id]);
                research["my_projects"][0]["progress"] = json!(200.0);
                research["my_projects"][0]["completed"] = json!(finished);
            });
            assert_eq!(project["finished"], finished);
            assert_eq!(project.get("unknown"), None);
            assert_eq!(project.get("slot").is_some(), finished);
        }
    }

    #[test]
    fn an_older_mod_does_not_know_the_slots() {
        let mut v = sample();
        let research = v["research"].as_object_mut().unwrap();
        research.remove("project_slots");
        let answer = get_research(&snapshot(v), &[]);
        assert_eq!(
            answer["not_known"]["fields"],
            json!(["project_slots", "my_projects.paused"])
        );
    }

    /// Such as 506 of 500 points.
    #[test]
    fn a_finished_project_says_that_its_slot_waits() {
        let project = my_project(506.16, 500.0, true, false);
        assert_eq!(project["finished"], true);
        let slot = project["slot"].as_str().expect("a text");
        assert!(slot.contains("waits for you to pick"), "{slot}");
        assert!(slot.contains("if it is still open"), "{slot}");
        assert_eq!(project.get("unknown"), None);
    }

    #[test]
    fn a_project_in_progress_is_not_finished() {
        let project = my_project(60.0, 250.0, false, true);
        assert_eq!(project["finished"], false);
        assert_eq!(project.get("slot"), None);
    }

    /// Its cost goes up as soon as it is finished, so 506 of 1,000 can be a finished
    /// first run or an unfinished second one.
    #[test]
    fn a_repeatable_project_that_may_be_finished_is_not_known() {
        let project = my_project(506.0, 1000.0, true, true);
        assert_eq!(project["finished"], Value::Null);
        assert_eq!(project["unknown"], json!(["finished"]));
        let slot = project["slot"].as_str().expect("a text");
        assert!(slot.contains("repeat"), "{slot}");
    }

    /// The run before cost at least half as much.
    #[test]
    fn a_repeatable_project_below_half_its_cost_is_not_finished() {
        assert_eq!(my_project(499.0, 1000.0, true, true)["finished"], false);
    }

    /// Finished some other way, such as by an event: the slot keeps it.
    #[test]
    fn a_project_completed_without_its_points_does_not_promise_a_free_slot() {
        let project = my_project(100.0, 500.0, true, false);
        assert_eq!(project["finished"], true);
        let slot = project["slot"].as_str().expect("a text");
        assert!(slot.contains("not known"), "{slot}");
    }

    #[test]
    fn enough_points_without_a_completion_is_not_known() {
        let project = my_project(500.0, 500.0, false, true);
        assert_eq!(project["finished"], Value::Null);
        assert_eq!(project["unknown"], json!(["finished"]));
    }

    #[test]
    fn research_is_the_whole_research_record_and_the_race_for_each_tech() {
        let mut answer = get_research(&snapshot(sample()), &NAME_LISTS);
        let race = answer.as_object_mut().and_then(|a| a.remove("race"));
        assert_eq!(race.expect("a race").as_array().map(Vec::len), Some(3));
        let mut expected = sample()["research"].clone();
        for tech in expected["techs"].as_array_mut().expect("techs") {
            remove(tech, &["contributions"]);
        }
        for (i, gets_research) in [true, false].into_iter().enumerate() {
            remove(&mut expected["my_projects"][i], &["completed"]);
            expected["my_projects"][i]["finished"] = json!(false);
            expected["my_projects"][i]["gets_research"] = json!(gets_research);
        }
        assert_eq!(answer, expected);
    }

    /// Research has no hidden fields in the contract, so `get_research` has no
    /// `unknown` to carry.
    #[test]
    fn hidden_fields_survive() {
        let s = snapshot(sample());
        let v = sample();
        let summary = summary(&s);
        let nation = get_nation(&s, "South Korea").expect("one nation");
        let councilors = all_councilors(&s).expect("no filter");
        let habs = get_habs(&s, None).expect("no filter");
        let resources = get_resources(&s, &["rivals"]);
        for (answer, pointer, source) in [
            (&summary, "/faction/unknown", "/factions/0/unknown"),
            (&summary, "/councilors/0/unknown", "/councilors/0/unknown"),
            (&summary, "/threats/unknown", "/alien/unknown"),
            (&nation, "/nation/unknown", "/nations/1/unknown"),
            (&councilors, "/others/0/unknown", "/councilors/1/unknown"),
            (&habs, "/fleets/1/unknown", "/fleets/1/unknown"),
            (&resources, "/rivals/0/unknown", "/factions/1/unknown"),
        ] {
            let expected = v.pointer(source).expect("in the sample");
            assert_eq!(answer.pointer(pointer), Some(expected), "{pointer}");
        }
    }

    #[test]
    fn habs_and_councilors_carry_incomplete_note() {
        let s = snapshot(sample());
        let text = "Only what your faction can see. There may be others.";
        // The notes of the mod say the same.
        assert_eq!(summary(&s).get("incomplete"), None);
        let mut v = sample();
        v["notes"] = json!([]);
        let without_notes = summary(&snapshot(v));
        for (tool, answer) in [
            ("summary without notes", Ok(without_notes)),
            ("councilors", all_councilors(&s)),
            ("councilors of one faction", councilors(&s, "4002")),
            ("habs", get_habs(&s, None)),
            ("habs of one faction", get_habs(&s, Some("4002"))),
        ] {
            assert_eq!(answer.expect(tool)["incomplete"], text, "{tool}");
        }
    }
}

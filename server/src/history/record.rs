//! What is kept of a snapshot. Only what it shows as visible at that moment, so the history
//! never holds more than the player could have written down.

use std::collections::HashSet;

use chrono::NaiveDate;
use serde_json::{Map, Value, json};

/// The sections by name, each with things by key. A key is only for finding the same thing again:
/// it is never in an answer.
pub(crate) type State = Map<String, Value>;

pub(crate) const RESOURCES: [&str; 9] = [
    "Money",
    "Influence",
    "Operations",
    "Boost",
    "Water",
    "Volatiles",
    "Metals",
    "NobleMetals",
    "Fissiles",
];

fn list<'a>(value: &'a Value, field: &str) -> impl Iterator<Item = &'a Value> {
    value[field].as_array().into_iter().flatten()
}

fn is_unknown(record: &Value, field: &str) -> bool {
    list(record, "unknown").any(|unknown| unknown == field)
}

/// Returns the name in a reference, or null.
fn name(reference: &Value) -> Value {
    reference["name"].clone()
}

fn names(record: &Value, field: &str) -> Value {
    list(record, field).map(name).collect()
}

/// Rounds to a multiple of `step`, so that a slow drift is not a change each time.
fn stepped(value: &Value, step: f64) -> Value {
    value.as_f64().map_or(Value::Null, |value| {
        json!(((value / step).round() * step * 100.0).round() / 100.0)
    })
}

/// Rounds to two significant digits, because the research of nations goes from below 1 to hundreds.
fn two_digits(value: &Value) -> Value {
    value.as_f64().map_or(Value::Null, |x| {
        let step = 10_f64.powf(x.abs().max(0.1).log10().floor() - 1.0);
        stepped(&json!(x), step)
    })
}

/// Returns the fields of `record`, each with its value, or listed in `hidden`.
fn visible(record: &Value, fields: &[(&str, Value)]) -> Value {
    let mut kept = Map::new();
    let mut hidden = Vec::new();
    for (field, value) in fields {
        if is_unknown(record, field) {
            hidden.push(*field);
        } else if !value.is_null() {
            kept.insert((*field).to_string(), value.clone());
        }
    }
    if !hidden.is_empty() {
        kept.insert("hidden".into(), json!(hidden));
    }
    kept.into()
}

/// Returns what is kept of a snapshot. `snapshot` is the whole file as JSON, so a field that is
/// added to the contract does not change the types here.
pub(crate) fn state(snapshot: &Value) -> State {
    let me = &snapshot["player_faction"]["name"];
    let mine = list(snapshot, "councilors").filter(|c| c["is_mine"] == true);
    let nations = || list(snapshot, "nations");
    let finished = list(&snapshot["research"], "finished_techs");
    let alien_sites = list(&snapshot["alien"], "known_sites");
    let alien_sites = alien_sites.map(|site| {
        let key = format!("{}|{}", site["region"], site["kind"]);
        (key, site.clone())
    });
    let sections: [(&str, Map<String, Value>); 12] = [
        ("me", Map::from_iter([("name".to_string(), me.clone())])),
        ("mine", mine.map(|c| (key(c), c["name"].clone())).collect()),
        (
            "nations",
            nations().map(|n| (key(n), nation(n, me))).collect(),
        ),
        // The next two are apart from the nations, so that a change of one percent does not
        // write a whole nation.
        ("opinions", nations().filter_map(opinions).collect()),
        ("society", nations().map(society).collect()),
        ("habs", list(snapshot, "habs").map(hab).collect()),
        (
            "fleets",
            list(snapshot, "fleets").filter_map(fleet).collect(),
        ),
        (
            "sites",
            list(snapshot, "space_bodies").flat_map(sites).collect(),
        ),
        (
            "techs",
            list(&snapshot["research"], "techs").map(tech).collect(),
        ),
        (
            "finished_techs",
            finished.map(|id| (text(id), json!(true))).collect(),
        ),
        (
            "councilors",
            list(snapshot, "councilors").filter_map(councilor).collect(),
        ),
        ("alien_sites", alien_sites.collect()),
    ];
    let sections = sections.into_iter();
    sections
        .map(|(name, things)| (name.to_string(), things.into()))
        .collect()
}

fn key(record: &Value) -> String {
    record["id"].to_string()
}

/// Returns the opinions in a nation, in whole percent.
fn opinions(nation: &Value) -> Option<(String, Value)> {
    if is_unknown(nation, "public_opinion") {
        return None;
    }
    let opinions = nation["public_opinion"].as_object()?.iter();
    let kept = opinions.filter_map(|(faction, part)| {
        let percent = (part.as_f64()? * 100.0).round() as i64;
        Some((faction.clone(), json!(percent)))
    });
    Some((key(nation), Value::Object(kept.collect())))
}

fn society(nation: &Value) -> (String, Value) {
    let cohesion = ("cohesion", stepped(&nation["cohesion"], 0.5));
    let research = ("research_month", two_digits(&nation["research_month"]));
    (key(nation), visible(nation, &[cohesion, research]))
}

fn hab(hab: &Value) -> (String, Value) {
    let fields = ["name", "type", "tier", "location", "modules"];
    let mut fields = fields.map(|f| (f, hab[f].clone())).to_vec();
    fields.push(("faction", name(&hab["faction"])));
    fields.push(("under_construction", hab["under_construction"].clone()));
    (key(hab), visible(hab, &fields))
}

/// Returns a fleet, or `None` for one without a name: its key could tell it apart later.
fn fleet(fleet: &Value) -> Option<(String, Value)> {
    if is_unknown(fleet, "name") {
        return None;
    }
    let fields = ["name", "location", "destination", "ship_count"];
    let mut fields = fields.map(|f| (f, fleet[f].clone())).to_vec();
    fields.push(("faction", name(&fleet["faction"])));
    Some((key(fleet), visible(fleet, &fields)))
}

/// Returns the sites of a body on which a base is known.
fn sites(body: &Value) -> impl Iterator<Item = (String, Value)> {
    let taken = list(body, "sites").filter(|site| !site["base"].is_null());
    taken.map(move |site| {
        let key = format!("{}|{}", body["name"], site["site"]);
        let kept = json!({
            "body": body["name"],
            "site": site["site"],
            "base": name(&site["base"]),
            "owner": name(&site["base_owner"]),
        });
        (key, kept)
    })
}

fn tech(tech: &Value) -> (String, Value) {
    let kept = json!({
        "name": tech["name"],
        "progress": stepped(&tech["progress"], 1.0),
        "cost": tech["cost"],
        "leader": name(&tech["leader"]),
        "contributions": tech["contributions"],
    });
    (text(&tech["data_name"]), kept)
}

/// Returns a councilor of another faction, or `None` for an unidentified one, who has a negative
/// number that is different in each file. Such a councilor is not kept at all, not even as a count.
fn councilor(councilor: &Value) -> Option<(String, Value)> {
    let has_number = councilor["id"].as_i64().is_some_and(|id| id > 0);
    if councilor["is_mine"] == true || !has_number || is_unknown(councilor, "name") {
        return None;
    }
    let fields = [
        ("name", councilor["name"].clone()),
        ("faction", name(&councilor["faction"])),
        ("location", councilor["location"].clone()),
        ("current_mission", councilor["current_mission"].clone()),
    ];
    Some((key(councilor), visible(councilor, &fields)))
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

fn nation(nation: &Value, me: &Value) -> Value {
    let points: Vec<Value> = list(nation, "control_points")
        .map(|point| {
            let mut kept = json!({
                "type": point["type"],
                "owner": name(&point["faction"]),
            });
            for flag in ["executive", "defended", "benefits_disabled"] {
                if point[flag] == true {
                    kept[flag] = json!(true);
                }
            }
            for date in ["disabled_until", "defended_until"] {
                if point[date].is_string() {
                    kept[date] = point[date].clone();
                }
            }
            kept
        })
        .collect();
    let opinion = nation["public_opinion"].as_object();
    let factions = opinion
        .into_iter()
        .flatten()
        .filter(|(name, _)| *name != "Undecided");
    let most = factions.max_by(|(_, a), (_, b)| {
        let number = |value: &Value| value.as_f64().unwrap_or_default();
        number(a).total_cmp(&number(b))
    });
    let mine = &nation["public_opinion"][me.as_str().unwrap_or_default()];
    json!({
        "name": nation["name"],
        "mission_control": nation["mission_control"],
        "boost_month": stepped(&nation["boost_month"], 0.05),
        "armies": nation["armies"],
        "nuclear_weapons": nation["nuclear_weapons"],
        "unrest": stepped(&nation["unrest"], 0.5),
        "wars": names(nation, "wars"),
        "allies": names(nation, "allies"),
        "my_opinion": stepped(mine, 0.05),
        "most_popular": most.map(|(name, value)| json!([name, stepped(value, 0.05)])),
        "points": points,
    })
}

/// Returns the stocks and mission control of each human faction, without a resource that is hidden
/// or null in the file.
pub(crate) fn stocks(snapshot: &Value) -> State {
    let human = list(snapshot, "factions").filter(|f| f["is_alien"] != true);
    let row = |faction: &Value| {
        let mut row = Map::new();
        for resource in RESOURCES {
            let hidden = is_unknown(faction, "resources")
                || is_unknown(faction, &format!("resources.{resource}"));
            let value = &faction["resources"][resource];
            if !hidden && value.is_number() {
                row.insert(resource.to_string(), stepped(value, 0.01));
            }
        }
        for field in ["mission_control_used", "mission_control_capacity"] {
            if !is_unknown(faction, field) && faction[field].is_number() {
                row.insert(field.to_string(), faction[field].clone());
            }
        }
        (text(&faction["name"]), row.into())
    };
    human.map(row).collect()
}

/// Returns the lines of the game's logs, which are texts for the player.
pub(super) fn log(snapshot: &Value) -> Vec<Value> {
    let missions = list(snapshot, "mission_log").map(|entry| ("mission", entry));
    let events = list(snapshot, "events").map(|entry| ("event", entry));
    missions
        .chain(events)
        .map(|(from, entry)| json!({ "from": from, "date": entry["date"], "text": entry["text"] }))
        .collect()
}

fn records<'a>(state: &'a State, section: &str) -> Option<&'a Map<String, Value>> {
    state.get(section)?.as_object()
}

/// Returns what turns `old` into `new`: each thing that changed or came, whole, and null for each
/// that is gone.
pub(super) fn difference(old: &State, new: &State) -> State {
    let empty = Map::new();
    let mut changes = State::new();
    for section in old
        .keys()
        .chain(new.keys().filter(|s| !old.contains_key(*s)))
    {
        let old = records(old, section).unwrap_or(&empty);
        let new = records(new, section).unwrap_or(&empty);
        let mut changed = Map::new();
        for (key, value) in new {
            if old.get(key) != Some(value) {
                changed.insert(key.clone(), value.clone());
            }
        }
        for key in old.keys().filter(|key| !new.contains_key(*key)) {
            changed.insert(key.clone(), Value::Null);
        }
        if !changed.is_empty() {
            changes.insert(section.clone(), changed.into());
        }
    }
    changes
}

pub(super) fn apply(state: &mut State, changes: &State) {
    for (section, changed) in changes {
        let records = state.entry(section.as_str()).or_insert_with(|| json!({}));
        let (Some(records), Some(changed)) = (records.as_object_mut(), changed.as_object()) else {
            continue;
        };
        for (key, value) in changed {
            if value.is_null() {
                records.remove(key);
            } else {
                records.insert(key.clone(), value.clone());
            }
        }
    }
}

/// Writes a module that a hab builds, with its date if the game shows one.
pub(crate) fn building(module: &Value) -> String {
    let name = module["module"].as_str().unwrap_or_default();
    match module["completion"].as_str() {
        Some(date) => format!("{name} (done {date})"),
        None => name.to_string(),
    }
}

/// The lists that the mod can fail to read: its words for them in `errors`, the name of the field,
/// and what to call them. The mod then writes an empty list, which must not be taken for "none".
pub(super) const LISTS: [(&str, &str, &str); 8] = [
    ("list of known habs", "habs", "known habs"),
    ("list of known fleets", "fleets", "known fleets"),
    ("list of known councilors", "councilors", "known councilors"),
    ("list of nations", "nations", "nations"),
    ("list of factions", "factions", "factions"),
    ("list of finished techs", "finished_techs", "finished techs"),
    ("global research slot", "techs", "techs in progress"),
    (
        "list of known alien sites",
        "known_sites",
        "known alien sites",
    ),
];

/// Returns the lists that are missing or incomplete in this file.
pub(super) fn unread_lists(snapshot: &Value) -> Vec<&'static str> {
    let is_named = |words: &str, field: &str| {
        // `DocumentRepair` in the mod names the field instead.
        let repaired = format!(": {field} had an empty item");
        let mut errors = list(snapshot, "errors").filter_map(Value::as_str);
        let places = [snapshot, &snapshot["alien"], &snapshot["research"]];
        errors.any(|error| error.contains(words) || error.contains(&repaired))
            || places.iter().any(|place| is_unknown(place, field))
    };
    let unread = LISTS
        .iter()
        .filter(|(words, field, _)| is_named(words, field));
    unread.map(|(_, _, shown)| *shown).collect()
}

/// Returns the kinds of things of which the mod left one out, because a part of it could not be
/// read. Its errors begin with "hab 12 (name) left out: ". For a part of a hab, the name of the
/// part follows.
pub(crate) fn left_out(errors: &[String]) -> Vec<&'static str> {
    let is_of = |error: &String, kind: &str| {
        let label = error.split_once(" left out: ").map(|(label, _)| label);
        let label = label.and_then(|label| label.strip_prefix(kind)?.strip_prefix(' '));
        label.is_some_and(|label| {
            let name = label
                .trim_start_matches(|c: char| c.is_ascii_digit())
                .trim_start();
            name.is_empty() || name.starts_with('(') && name.ends_with(')') && !name.contains("), ")
        })
    };
    let mut kinds = vec!["hab", "fleet", "councilor"];
    kinds.retain(|kind| errors.iter().any(|error| is_of(error, kind)));
    kinds
}

/// The mission log now, and from when on it is complete.
///
/// It is a queue in the save that loses only its oldest lines
/// (`TINotificationQueueState.AddItem`, `CleanSummaryQueue`). So a line that was there, is newer
/// than one that still is, and is missing now, belongs to a future that did not happen.
///
/// Events are no evidence of that. The player can switch the log off for a kind of message and
/// leave the news on, and the news loses its lines much sooner.
pub(super) struct MissionLog {
    lines: HashSet<String>,
    oldest: Option<String>,
}

impl MissionLog {
    pub fn of(snapshot: &Value, log: &[Value]) -> Self {
        let mut errors = list(snapshot, "errors").filter_map(Value::as_str);
        // A failed read can be why lines are missing.
        let failed = errors.any(|error| error.contains("mission log"));
        let missions = log
            .iter()
            .filter(|line| line["from"] == "mission" && !failed);
        let dates = missions.clone().filter_map(|line| line["date"].as_str());
        Self {
            oldest: dates.min().map(str::to_string),
            lines: missions.map(line_key).collect(),
        }
    }

    /// Returns whether this line of an earlier record is missing, though the log goes back further.
    pub fn lacks(&self, line: &Value) -> bool {
        let date = line["date"].as_str().zip(self.oldest.as_deref());
        line["from"] == "mission"
            && date.is_some_and(|(date, oldest)| date > oldest)
            && !self.lines.contains(&line_key(line))
    }
}

/// Returns what makes two lines the same one.
pub(super) fn line_key(line: &Value) -> String {
    json!([line["from"], line["date"], line["text"]]).to_string()
}

/// Returns whether `then` cannot be an earlier moment of the campaign as it is `now`.
///
/// A finished tech stays finished, one in progress never goes back, and a base does not become a
/// station. The owner of a hab does not count, because habs are captured.
pub(super) fn contradicts(then: &State, now: &State) -> bool {
    if then.get("me") != now.get("me") {
        return true;
    }
    let empty = Map::new();
    let then = |section| records(then, section).unwrap_or(&empty);
    let now = |section| records(now, section).unwrap_or(&empty);
    let techs = now("techs");
    let has_less = then("techs").iter().any(|(key, then)| {
        let progress = |tech: &Value| tech["progress"].as_f64();
        let now = techs.get(key).and_then(progress);
        now.zip(progress(then))
            .is_some_and(|(now, then)| now < then)
    });
    let (finished, habs) = (now("finished_techs"), now("habs"));
    let mut was_finished = then("finished_techs").keys();
    has_less
        || was_finished.any(|tech| !finished.contains_key(tech))
        || then("habs").iter().any(|(key, then)| {
            let now = habs.get(key);
            now.is_some_and(|now| then["type"] != now["type"])
        })
}

/// Returns whether one of the player's councilors is the same. They are drawn at random when a
/// campaign starts. Without any on one side, there is no evidence that it is the same campaign.
pub(super) fn shares_a_councilor(then: &State, now: &State) -> bool {
    let both = records(then, "mine").zip(records(now, "mine"));
    both.is_some_and(|(then, now)| then.iter().any(|(key, name)| now.get(key) == Some(name)))
}

pub(crate) fn date(value: &Value) -> Option<NaiveDate> {
    value.as_str()?.parse().ok()
}

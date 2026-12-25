//! `plan_missions`: the best set of missions for all the player's councilors at
//! once, from the odds file and the stock of resources.

mod solve;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::campaign::player;
use crate::contract::{Councilor, Entry, Odds, Ref, Snapshot};
use crate::control_points::{self, Standing};
use crate::names::{Match, fold, same_target};
use crate::no_odds;
use crate::odds::{
    DIFFERENT_SESSION, NOT_EVALUATED, WHY_NO_ODDS, date_warning, explain_no_site, find_councilor,
};
use crate::rounding::round4;
use crate::steps;
use crate::target;
use solve::{Choice, Demand, Effort, MOST_PEOPLE, Person, Plan, Problem, Solver, add_alternatives};

/// More would not fit in an answer that can still be read.
const MOST_WANTED: usize = 20;

/// Steps of the search for the best plan. This bounds the work, and is
/// not always enough: 2 of 250 random large questions, and 117 of 420 made to be slow, were not
/// proven, before spends had a price. The answer says so.
const STEPS: usize = 500_000;

/// The same for the alternatives, and for all entries left out together.
const EXTRA_STEPS: usize = 200_000;

/// Weights beyond these would make rounding matter.
const WEIGHTS: std::ops::RangeInclusive<f64> = 0.001..=1000.0;

/// Decide between plans of equal score: taken off the value of a choice that
/// replaces an assigned mission, and of one that spends the whole stock of a
/// resource. The first outweighs the second for a full council. Both are far below
/// the least that a mission can be worth, a weight of 0.001 at a chance of 1%.
const REPLACING: f64 = 2e-7;
const SPENDING_ALL: f64 = 1e-8;

/// The least that the cheapest step of a mission is worth, however high the price.
/// At the smallest weight it is still more than the two amounts above.
const LEAST_WORTH: f64 = 0.001;

/// Scores closer than this are equal: more than all that is taken off a plan.
const EQUAL: f64 = 5e-6;

/// Chance per unit that a slider spend must buy, unless the caller says otherwise:
/// 64 Influence must buy at least 6.4 points. Money steps cost ten times as much.
const DEFAULT_PRICES: [(&str, f64); 3] = [
    ("Influence", 0.001),
    ("Operations", 0.001),
    ("Money", 0.0001),
];

/// Completes an error about the form of the arguments.
const EXAMPLE: &str = "For example: {\"wanted\": [{\"mission\": \"Purge\", \"target\": \"Kenya (Executive)\", \
    \"weight\": 2}, {\"mission\": \"Crackdown\"}], \"keep\": {\"Influence\": 50}, \"min_chance\": 0.3}";

/// For the row of a mission with a slider that its councilor already has.
const ASSIGNED_WITH_SLIDER: &str = "The spend already made on it is not known. Leaving it as it is \
    costs nothing more. `spend` and `chance` apply only if it is assigned again.";

/// The most characters in an answer, less what the wrapper adds.
const MOST_CHARACTERS: usize = 5_600;

const ASSUMPTIONS: &str = "Score: the sum of weight x (chance - price x spend), with `prices` per unit; \
    `score_without_prices`: of weight x chance. Each councilor, each entry of `wanted`, and each mission on one target \
    is used at most once, with the spends in the odds only. Chances are rounded down, and the game works them out \
    again when the missions resolve. Missions of one plan can change each other's chances (a Crackdown before a \
    Purge), which is not counted.";

/// The arguments, described in `schema`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    wanted: Vec<Wanted>,
    keep: Option<BTreeMap<String, f64>>,
    price: Option<BTreeMap<String, f64>>,
    min_chance: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Wanted {
    pub mission: String,
    pub target: Option<NameOrId>,
    pub councilor: Option<NameOrId>,
    pub weight: Option<f64>,
}

#[derive(Clone, Deserialize)]
#[serde(untagged, expecting = "expected a name or an id")]
pub(crate) enum NameOrId {
    Name(String),
    Id(i64),
}

impl NameOrId {
    pub fn text(&self) -> String {
        match self {
            Self::Name(name) => name.clone(),
            Self::Id(id) => id.to_string(),
        }
    }
}

/// The JSON Schema of the arguments.
pub fn schema() -> Map<String, Value> {
    let name_or_id = |description: &str| json!({"type": "string", "description": description});
    let schema = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["wanted"],
        "properties": {
            "wanted": {
                "type": "array",
                "minItems": 1,
                "maxItems": MOST_WANTED,
                "description": "The missions worth doing. Each entry is used at most once: repeat it for \
                    several targets.",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["mission"],
                    "properties": {
                        "mission": {
                            "type": "string",
                            "description": "Its name or dataName, not an id."
                        },
                        "target": name_or_id("Default: any."),
                        "councilor": name_or_id("The only one who may do it."),
                        "weight": {
                            "type": "number",
                            "minimum": WEIGHTS.start(),
                            "maximum": WEIGHTS.end(),
                            "default": 1,
                            "description": "Of a success, compared with the others."
                        }
                    }
                }
            },
            "keep": {
                "type": "object",
                "additionalProperties": {"type": "number", "minimum": 0},
                "description": "Amounts not to spend, such as {\"Influence\": 50}."
            },
            "price": {
                "type": "object",
                "additionalProperties": {"type": "number", "minimum": 0},
                "description": "Chance that one unit must buy. Default: Influence and Operations 0.001, \
                    Money 0.0001. 0: free to spend."
            },
            "min_chance": {
                "type": "number",
                "minimum": 0,
                "maximum": 1,
                "description": "Leaves out lower chances: 0.5 is 50%."
            }
        }
    });
    schema.as_object().cloned().unwrap_or_default()
}

/// A wanted entry, once its names are resolved.
pub(crate) struct Want {
    /// `dataName`
    pub mission: String,
    pub mission_name: String,
    pub target: Option<Ref>,
    councilor: Option<Ref>,
    weight: f64,
    /// Why no councilor can do it, whatever the rest of the plan.
    pub impossible: Option<String>,
}

/// One of the player's councilors.
pub(crate) struct Member<'a> {
    pub record: &'a Councilor,
    /// The mission already assigned in this mission phase.
    pub current: Option<&'a str>,
}

/// The player's councilors.
pub(crate) fn team(s: &Snapshot) -> Vec<Member<'_>> {
    s.councilors
        .iter()
        .filter(|c| c.is_mine)
        .map(|record| Member {
            record,
            // Outside the phase it is under way: it cannot be changed, returns
            // nothing, and is over when the next missions are assigned.
            current: record
                .current_mission
                .as_deref()
                .filter(|_| s.mission_phase_active),
        })
        .collect()
}

impl Member<'_> {
    pub fn name(&self) -> &str {
        &self.record.name
    }

    /// Whether this mission on this target is what they are assigned to now.
    pub fn already_has(&self, entry: &Entry) -> bool {
        let target = self.record.mission_target.as_deref();
        self.current == Some(&entry.mission_name)
            && target.is_some_and(|t| same_target(t, &entry.target.name))
    }

    pub fn has(&self, mission_name: &str) -> bool {
        let missions = self.record.missions.as_deref().unwrap_or_default();
        missions.iter().any(|m| fold(m) == fold(mission_name))
    }
}

/// A mission that is already assigned.
pub(crate) struct Assigned {
    /// `None` if the name fits no mission that the game shows.
    pub data_name: Option<String>,
    pub name: String,
    pub target: Ref,
}

/// Where a `Choice` came from.
#[derive(Clone, Copy)]
struct Source<'a> {
    entry: &'a Entry,
    chance: f64,
    /// The chance less the price of the spend.
    worth: f64,
}

/// One spend in the odds that `min_chance` and the stock do not rule out.
struct Step {
    spend: f64,
    chance: f64,
    worth: f64,
}

/// `lookup_mission` finds a mission that no councilor has, if the game shows it.
pub fn plan_missions(
    s: &Snapshot,
    o: &Odds,
    arguments: &Map<String, Value>,
    lookup_mission: &dyn Fn(&str) -> Result<Value, String>,
) -> Result<Value, String> {
    let request = parse(arguments)?;
    if o.session != s.session {
        return Err(DIFFERENT_SESSION.to_string());
    }
    let team = team(s);
    if team.is_empty() {
        return Err("None of the councilors in the snapshot is yours.".to_string());
    }
    let stock = Stock::new(s, &request)?;
    let prices = prices(&stock, &request)?;
    let min_chance = request.min_chance.unwrap_or(0.0);
    let wants = request.wanted.iter();
    let wants = wants.map(|wanted| resolve_want(s, o, &team, wanted, lookup_mission));
    let wants = wants.collect::<Result<Vec<_>, _>>()?;

    let assigned = team
        .iter()
        .map(|member| assigned_mission(s, o, &team, member, lookup_mission))
        .collect();

    let planner = Planner {
        s,
        o,
        lookup: lookup_mission,
        team,
        stock,
        prices,
        min_chance,
        wants,
        assigned,
    };
    let model = planner.model()?;
    Ok(planner.answer(&model))
}

/// The arguments with two slips put right: one entry without its list, and
/// numbers written as text.
fn lenient(mut arguments: Map<String, Value>) -> Value {
    fn number(value: &mut Value) {
        let parsed = value.as_str().and_then(|text| text.trim().parse().ok());
        if let Some(number) = parsed.and_then(serde_json::Number::from_f64) {
            *value = Value::Number(number);
        }
    }
    if let Some(wanted) = arguments.get_mut("wanted") {
        if wanted.is_object() {
            *wanted = json!([wanted.take()]);
        }
        for entry in wanted.as_array_mut().into_iter().flatten() {
            if let Some(weight) = entry.get_mut("weight") {
                number(weight);
            }
        }
    }
    if let Some(min_chance) = arguments.get_mut("min_chance") {
        number(min_chance);
    }
    for name in ["keep", "price"] {
        let amounts = arguments.get_mut(name).and_then(Value::as_object_mut);
        amounts.into_iter().flatten().for_each(|(_, v)| number(v));
    }
    Value::Object(arguments)
}

fn parse(arguments: &Map<String, Value>) -> Result<Request, String> {
    let request: Request =
        serde_path_to_error::deserialize(lenient(arguments.clone())).map_err(|error| {
            let place = error.path().to_string();
            let place = if place == "." {
                "the arguments"
            } else {
                &place
            };
            format!(
                "plan_missions cannot read {place}: {}. {EXAMPLE}",
                error.inner()
            )
        })?;
    if request.wanted.is_empty() || request.wanted.len() > MOST_WANTED {
        return Err(format!(
            "`wanted` must have 1 to {MOST_WANTED} entries. It has {}. {EXAMPLE}",
            request.wanted.len()
        ));
    }
    for (i, wanted) in request.wanted.iter().enumerate() {
        if wanted.weight.is_some_and(|w| !WEIGHTS.contains(&w)) {
            return Err(format!(
                "`wanted[{i}].weight` must be from {} to {}. Leave out what you do not want done.",
                WEIGHTS.start(),
                WEIGHTS.end()
            ));
        }
    }
    if request
        .min_chance
        .is_some_and(|c| !(0.0..=1.0).contains(&c))
    {
        return Err("`min_chance` must be from 0 to 1: 0.5 is 50%.".to_string());
    }
    Ok(request)
}

/// The player's resources, and what to keep of them.
struct Stock {
    /// Known amounts, by the game's `FactionResource` name.
    amounts: BTreeMap<String, f64>,
    keep: BTreeMap<String, f64>,
}

/// The player's stocks that are known, by resource.
pub(crate) fn known_stock(s: &Snapshot) -> BTreeMap<String, f64> {
    let me = player(s);
    let mut amounts: BTreeMap<String, f64> = me
        .and_then(|f| f.resources.clone())
        .unwrap_or_default()
        .into_iter()
        .collect();
    // A resource listed as unknown has no amount, whatever stands beside it.
    let hidden = me.map_or(&[][..], |f| &f.unknown);
    amounts.retain(|name, _| {
        let is = |field: &String| field == "resources" || field[..] == format!("resources.{name}");
        !hidden.iter().any(is)
    });
    amounts
}

impl Stock {
    fn new(s: &Snapshot, request: &Request) -> Result<Self, String> {
        let amounts = known_stock(s);
        let mut keep = BTreeMap::new();
        for (name, amount) in request.keep.iter().flatten() {
            let known = amounts.keys().find(|k| k.eq_ignore_ascii_case(name.trim()));
            let Some(known) = known else {
                let names: Vec<&str> = amounts.keys().map(String::as_str).collect();
                return Err(format!(
                    "`keep` has \"{name}\", which is not a resource whose stock is known. Those \
                     are: {}.",
                    names.join(", ")
                ));
            };
            if !amount.is_finite() || *amount < 0.0 {
                return Err(format!("`keep.{name}` must be zero or more."));
            }
            if keep.insert(known.clone(), *amount).is_some() {
                return Err(format!("`keep` has {known} twice."));
            }
        }
        Ok(Self { amounts, keep })
    }

    fn kept(&self, resource: &str) -> f64 {
        self.keep.get(resource).copied().unwrap_or(0.0)
    }
}

/// The price of each resource: the caller's, or else the default.
fn prices(stock: &Stock, request: &Request) -> Result<BTreeMap<String, f64>, String> {
    let defaults = DEFAULT_PRICES.map(|(name, price)| (name.to_string(), price));
    let mut prices = BTreeMap::from(defaults);
    let names: BTreeSet<String> = stock.amounts.keys().chain(prices.keys()).cloned().collect();
    let mut given = BTreeSet::new();
    for (name, price) in request.price.iter().flatten() {
        let Some(known) = names.iter().find(|n| n.eq_ignore_ascii_case(name.trim())) else {
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            return Err(format!(
                "`price` has \"{name}\", which is not one of: {}.",
                names.join(", ")
            ));
        };
        if !price.is_finite() || *price < 0.0 {
            return Err(format!(
                "`price.{name}` must be zero or more: 0 makes it free to spend."
            ));
        }
        if !given.insert(known) {
            return Err(format!("`price` has {known} twice."));
        }
        prices.insert(known.clone(), *price);
    }
    Ok(prices)
}

/// The names of missions that the odds file or a councilor's own list holds.
fn known_missions(o: &Odds, team: &[Member]) -> BTreeMap<String, String> {
    let ours = |id: i64| team.iter().any(|m| m.record.id == id);
    let mut known = BTreeMap::new();
    for e in o.entries.iter().filter(|e| ours(e.councilor.id)) {
        if !known.contains_key(&e.mission) {
            known.insert(e.mission.clone(), e.mission_name.clone());
        }
    }
    for n in o.not_computed.iter().filter(|n| ours(n.councilor.id)) {
        known.insert(n.mission.clone(), n.mission_name.clone());
    }
    for m in o.skipped_missions.iter().filter(|m| ours(m.councilor.id)) {
        known.insert(m.mission.clone(), m.mission_name.clone());
    }
    known
}

/// The dataName and name of the mission `query` names. An exact name comes first,
/// also that of a mission nobody has: "Orbit" must not find Deorbit.
fn resolve_mission(
    o: &Odds,
    team: &[Member],
    query: &str,
    lookup: &dyn Fn(&str) -> Result<Value, String>,
) -> Result<(String, String), String> {
    let known = known_missions(o, team);
    let wanted = fold(query.trim());
    let exact = known
        .iter()
        .find(|(data_name, _)| fold(data_name) == wanted);
    let named: Vec<_> = known
        .iter()
        .filter(|(_, name)| fold(name) == wanted)
        .collect();
    if let Some((data_name, name)) = exact.or(match named[..] {
        [one] => Some(one),
        _ => None,
    }) {
        return Ok((data_name.clone(), name.clone()));
    }
    let not_found = if named.is_empty() {
        match lookup(query) {
            Ok(record) => {
                let text = |field: &str| record[field].as_str().unwrap_or(query).to_string();
                return Ok((text("dataName"), text("display_name")));
            }
            Err(error) => error,
        }
    } else {
        String::new()
    };
    // A mission can be in a councilor's list without any odds, and the list has
    // no dataName. The name then stands in for it.
    let mut all = known;
    for name in team.iter().flat_map(|m| m.record.missions.iter().flatten()) {
        if all.values().all(|n| n != name) {
            all.insert(name.clone(), name.clone());
        }
    }
    let part: Vec<_> = all
        .iter()
        .filter(|(data_name, name)| {
            !wanted.is_empty()
                && (fold(name).contains(&wanted) || fold(data_name).contains(&wanted))
        })
        .collect();
    let listed = |missions: &[(&String, &String)]| {
        let names: Vec<String> = missions
            .iter()
            .map(|(data_name, name)| match data_name == name {
                true => name.to_string(),
                false => format!("{name} ({data_name})"),
            })
            .collect();
        names.join(", ")
    };
    match part[..] {
        [(data_name, name)] => Ok((data_name.clone(), name.clone())),
        [] => {
            let names: Vec<&str> = all.values().map(String::as_str).collect();
            Err(format!(
                "No mission matches \"{query}\". {not_found} Your councilors have: {}.",
                names.join(", ")
            ))
        }
        _ => Err(format!(
            "Several missions match \"{query}\": {}. Ask again with one of these names.",
            listed(&part)
        )),
    }
}

/// An alternative without what it has in common with the best plan. A field that differs in part
/// is given whole, so that nothing is taken for equal that is not.
fn what_differs(plan: &Value, mut alternative: Value) -> Value {
    let rows = |of: &Value| of["missions"].as_array().cloned().unwrap_or_default();
    let names = |rows: &[Value]| -> Vec<Value> {
        rows.iter().map(|row| row["councilor"].clone()).collect()
    };
    let (best, all) = (rows(plan), rows(&alternative));
    let (same, other): (Vec<Value>, Vec<Value>) =
        all.iter().cloned().partition(|row| best.contains(row));
    let used = names(&all);
    let mut idle = names(&best);
    idle.retain(|name| !used.contains(name));
    alternative["missions"] = json!(other);
    for (field, names) in [("as_in_plan", names(&same)), ("not_used", idle)] {
        if !names.is_empty() {
            alternative[field] = json!(names);
        }
    }
    if let Some(fields) = alternative.as_object_mut() {
        fields.retain(|name, value| {
            !matches!(name.as_str(), "resources" | "control_points") || *value != plan[name]
        });
    }
    alternative
}

pub(crate) fn resolve_want(
    s: &Snapshot,
    o: &Odds,
    team: &[Member],
    wanted: &Wanted,
    lookup: &dyn Fn(&str) -> Result<Value, String>,
) -> Result<Want, String> {
    let (mission, mission_name) = resolve_mission(o, team, &wanted.mission, lookup)?;
    let councilor = match &wanted.councilor {
        Some(query) => Some(find_councilor(s, &query.text())?),
        None => None,
    };
    let mut want = Want {
        mission,
        mission_name,
        target: None,
        councilor,
        weight: wanted.weight.unwrap_or(1.0),
        impossible: None,
    };
    let candidates: Vec<&Member> = team
        .iter()
        .filter(|m| want.councilor.as_ref().is_none_or(|c| c.id == m.record.id))
        .collect();
    let candidate = |id: i64| candidates.iter().any(|m| m.record.id == id);
    // Everyone's, so that a target only another councilor can take is recognized.
    let everyones: Vec<&Entry> = o
        .entries
        .iter()
        .filter(|e| e.mission == want.mission)
        .collect();
    let mut targets: BTreeMap<i64, &Ref> = BTreeMap::new();
    for e in &everyones {
        targets.insert(e.target.id, &e.target);
    }
    let targets: Vec<&Ref> = targets.into_values().collect();

    let query = wanted.target.as_ref().map(NameOrId::text);
    let mut close_names = Vec::new();
    if let Some(query) = &query {
        match target::find(s, o, &targets, query, |t| t.id, |t| &t.name)? {
            Match::One(target) => want.target = Some((*target).clone()),
            Match::Many(found) => {
                return Err(format!(
                    "Several targets of {} match \"{query}\": {}. Ask again with the full name \
                     or the id.",
                    want.mission_name,
                    found.join(", ")
                ));
            }
            Match::None(close) => {
                close_names = close;
                // Only for the answer to repeat. Zero is not an id in the odds.
                want.target = Some(Ref {
                    id: 0,
                    name: query.clone(),
                });
            }
        }
    }

    let usable = everyones.iter().any(|e| {
        candidate(e.councilor.id) && want.target.as_ref().is_none_or(|t| t.id == e.target.id)
    });
    if usable {
        return Ok(want);
    }
    let who = match &want.councilor {
        Some(councilor) => councilor.name.clone(),
        None => "any of your councilors".to_string(),
    };
    let not_computed = o
        .not_computed
        .iter()
        .any(|n| n.mission == want.mission && candidate(n.councilor.id));
    let skipped = o
        .skipped_missions
        .iter()
        .any(|m| m.mission == want.mission && candidate(m.councilor.id));
    let has_odds = everyones.iter().any(|e| candidate(e.councilor.id));
    let missed = not_computed || !o.errors.is_empty();
    let mut reason = if skipped {
        NOT_EVALUATED.to_string()
    } else if has_odds && missed {
        format!("No odds for this target. They may not have been computed, {WHY_NO_ODDS}")
    } else if has_odds {
        format!("Not a valid target for {who}, as of {}.", o.game_date)
    } else if not_computed {
        format!("No odds are available for this mission, {WHY_NO_ODDS}")
    } else if candidates.iter().any(|m| m.has(&want.mission_name)) {
        why_each(s, o, &candidates, &want, lookup)
    } else if candidates.iter().all(|m| m.record.missions.is_some()) {
        match &want.councilor {
            Some(councilor) => format!("{} does not have this mission.", councilor.name),
            None => "None of your councilors has this mission.".to_string(),
        }
    } else {
        "There are no odds for it, and it is not known who has this mission.".to_string()
    };
    let inert: Vec<&str> = candidates
        .iter()
        .filter(|_| has_odds || not_computed)
        .filter(|m| m.has(&want.mission_name) && no_odds::has_none(o, m.record.id))
        .map(|m| m.name())
        .collect();
    if !inert.is_empty() {
        reason.push_str(&format!(" {}", may_be_unable(&inert)));
    }
    let part = query.filter(|_| want.target.as_ref().is_some_and(|t| t.id == 0));
    let part = part.filter(|_| has_odds);
    if let Some(nations) = part.and_then(|q| target::only_part_of(s, &q, !missed)) {
        reason.push_str(&format!(" {nations}"));
    } else if !close_names.is_empty() {
        reason.push_str(&format!(" Close names: {}.", close_names.join(", ")));
    }
    let reason = explain_no_site(s, o, &want.mission_name, reason);
    want.impossible = Some(reason);
    Ok(want)
}

/// Why nobody of `candidates` who has the mission has odds for it, each reason once.
fn why_each(
    s: &Snapshot,
    o: &Odds,
    candidates: &[&Member],
    want: &Want,
    lookup: no_odds::Lookup,
) -> String {
    let mut reasons: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for member in candidates.iter().filter(|m| m.has(&want.mission_name)) {
        let mission = (want.mission.as_str(), want.mission_name.as_str());
        let why = no_odds::why(s, o, member.record, mission, lookup);
        reasons.entry(why).or_default().push(member.name());
    }
    let same = reasons.len() == 1
        && reasons
            .values()
            .all(|names| names.len() == candidates.len());
    let texts = reasons.into_iter().map(|(why, names)| match same {
        true => why,
        false => format!("{}: {why}", names.join(", ")),
    });
    texts.collect::<Vec<_>>().join(" ")
}

/// The snapshot has only the names of an assigned mission and its target.
pub(crate) fn assigned_mission(
    s: &Snapshot,
    o: &Odds,
    team: &[Member],
    member: &Member,
    lookup: &dyn Fn(&str) -> Result<Value, String>,
) -> Option<Assigned> {
    let name = member.record.current_mission.as_deref()?;
    let known = known_missions(o, team);
    let data_name = match known.into_iter().find(|(_, known)| known == name) {
        Some((data_name, _)) => Some(data_name),
        None => lookup(name)
            .ok()
            .and_then(|record| record["dataName"].as_str().map(str::to_string)),
    };
    let target = member
        .record
        .mission_target
        .as_deref()
        .unwrap_or("a target that is not known");
    let same = |other: &str| same_target(other, target);
    let mut entries = o.entries.iter();
    let in_odds = entries.find(|e| e.mission_name == name && same(&e.target.name));
    let id = in_odds.map(|e| e.target.id).or_else(|| {
        let nation = s.nations.iter().find(|n| same(&n.name));
        nation.map(|n| n.id)
    });
    Some(Assigned {
        data_name,
        name: name.to_string(),
        target: Ref {
            // Zero is the id of nothing, so its cost is then not known.
            id: id.unwrap_or(0),
            name: target.to_string(),
        },
    })
}

/// `GetPossibleMissionList`, which the mod asks, gives a detained councilor none.
fn may_be_unable(names: &[&str]) -> String {
    format!(
        "There are no odds for any mission by {}, who may be detained or unable to act.",
        names.join(", ")
    )
}

struct Planner<'a> {
    s: &'a Snapshot,
    o: &'a Odds,
    lookup: no_odds::Lookup<'a>,
    team: Vec<Member<'a>>,
    stock: Stock,
    /// Chance per unit, by resource. Any other has no price.
    prices: BTreeMap<String, f64>,
    min_chance: f64,
    wants: Vec<Want>,
    /// By place in `team`. Outside the mission phase these are under way.
    assigned: Vec<Option<Assigned>>,
}

/// The question as the search takes it. Its people are the team, in order, and
/// its resources those of `Stock::amounts`, in order.
struct Model<'a> {
    problem: Problem,
    sources: Vec<Source<'a>>,
    /// By mission and target.
    keys: HashMap<(&'a str, i64), usize>,
    /// Why a better plan may exist than the odds and the stock can show.
    gaps: Vec<String>,
    /// By person: whether reassigning them returns an amount that is not known.
    unknown_refund: Vec<bool>,
}

/// What reassigning a councilor returns.
///
/// `AssignCouncilorToMission.Execute` (0x2fb154) takes the cost from the stock at
/// once. When the councilor already has a mission and the mission phase is open, it
/// first returns `TIMissionState.resources`, what that mission took. So the stock in
/// the snapshot is already reduced by every assigned mission. The disassembly shows
/// this, and two real files agree: from 1 to 16 February 2027 the stock of Influence
/// fell by 38 more than missions of the first phase and the income explain, and
/// missions for 40 were assigned on the 16th.
pub(crate) enum Refund<'a> {
    Known(Option<(&'a str, f64)>),
    /// The snapshot does not have the spend of a mission with a slider. The
    /// resource, if that is known.
    Unknown(Option<&'a str>),
}

/// What the odds say that reassigning `member` returns.
pub(crate) fn refund<'a>(o: &'a Odds, member: &Member<'a>) -> Refund<'a> {
    let Some(current) = member.current else {
        return Refund::Known(None);
    };
    let mut entries = o.entries.iter();
    let of_current =
        entries.find(|e| e.councilor.id == member.record.id && e.mission_name == current);
    match of_current {
        None => Refund::Unknown(None),
        Some(e) => match &e.resource {
            None => Refund::Known(None),
            // A fixed cost, the same for every target.
            Some(r) if e.certain => Refund::Known(e.chances.first().map(|c| (r.as_str(), c.spend))),
            Some(r) => Refund::Unknown(Some(r)),
        },
    }
}

impl<'a> Planner<'a> {
    fn entries_of(&self, member: &Member, mission: &str) -> impl Iterator<Item = &'a Entry> {
        let id = member.record.id;
        let mine = self.o.entries.iter().filter(move |e| e.councilor.id == id);
        mine.filter(move |e| e.mission == mission)
    }

    fn refund(&self, member: &Member<'a>) -> Refund<'a> {
        refund(self.o, member)
    }

    /// Whether a councilor may be used for an entry.
    fn may_do(&self, want: &Want, member: &Member) -> bool {
        let id = member.record.id;
        want.impossible.is_none() && want.councilor.as_ref().is_none_or(|c| c.id == id)
    }

    /// The odds an entry can use: any target, or the one it names.
    fn entries_for<'b>(
        &'b self,
        want: &'b Want,
        member: &'b Member,
    ) -> impl Iterator<Item = &'a Entry> + 'b {
        let usable = if self.may_do(want, member) {
            usize::MAX
        } else {
            0
        };
        self.entries_of(member, &want.mission)
            .filter(|e| want.target.as_ref().is_none_or(|t| t.id == e.target.id))
            .take(usable)
    }

    /// What the odds file lacks for the wanted missions.
    fn missing_odds(&self) -> Vec<String> {
        let mut gaps = Vec::new();
        if !self.o.errors.is_empty() {
            gaps.push(
                "Some reads failed while the odds were computed: see `odds_errors`.".to_string(),
            );
        }
        let mut lacking: BTreeMap<(&str, Option<String>), BTreeSet<&str>> = BTreeMap::new();
        for want in &self.wants {
            for member in self.team.iter().filter(|m| self.may_do(want, m)) {
                let id = member.record.id;
                let mut rows = self.o.not_computed.iter();
                let partly = rows.any(|n| n.councilor.id == id && n.mission == want.mission);
                // `may_be_unable` says it below for those without any odds.
                let absent = member.has(&want.mission_name)
                    && !no_odds::has_none(self.o, id)
                    && self.entries_of(member, &want.mission).next().is_none();
                let mission = (want.mission.as_str(), want.mission_name.as_str());
                let why = match (partly, absent) {
                    (true, _) => None,
                    (_, true) => Some(no_odds::why(
                        self.s,
                        self.o,
                        member.record,
                        mission,
                        self.lookup,
                    )),
                    _ => continue,
                };
                let names = lacking.entry((&want.mission_name, why)).or_default();
                names.insert(member.name());
            }
        }
        for ((mission, why), names) in lacking {
            let names = names.into_iter().collect::<Vec<_>>().join(", ");
            gaps.push(match why {
                None => format!("Some odds are missing for {mission} by {names}, {WHY_NO_ODDS}"),
                Some(why) => format!("No odds for {mission} by {names}. {why}"),
            });
        }
        let inert: Vec<&str> = self
            .team
            .iter()
            .filter(|m| {
                let wanted = self.wants.iter().any(|w| m.has(&w.mission_name));
                wanted && no_odds::has_none(self.o, m.record.id)
            })
            .map(Member::name)
            .collect();
        if !inert.is_empty() {
            gaps.push(may_be_unable(&inert));
        }
        gaps
    }

    /// The spends of an entry that can be used, cheapest first. A spend of a
    /// resource whose stock is not known cannot.
    fn steps(&self, entry: &Entry) -> Vec<Step> {
        let resource = entry.resource.as_deref();
        let known = resource.is_none_or(|r| self.stock.amounts.contains_key(r));
        // A certain mission has a fixed cost, which is no choice.
        let price = resource
            .filter(|_| !entry.certain)
            .and_then(|r| self.prices.get(r))
            .copied()
            .unwrap_or(0.0);
        let usable = steps::payable(entry)
            .filter(|c| c.chance > 0.0 && c.chance >= self.min_chance && (known || c.spend == 0.0));
        usable
            .enumerate()
            .filter_map(|(place, c)| {
                let mut worth = c.chance - price * c.spend;
                if place == 0 {
                    // Never worse than leaving the mission out, and a better
                    // chance still counts for more.
                    worth = worth.max(LEAST_WORTH * (1.0 + c.chance));
                }
                (worth > 0.0).then_some(Step {
                    spend: c.spend,
                    chance: c.chance,
                    worth,
                })
            })
            .collect()
    }

    /// The choices that the odds, the stock and `min_chance` leave.
    fn model(&self) -> Result<Model<'a>, String> {
        if self.team.len() > MOST_PEOPLE {
            return Err(format!(
                "plan_missions can plan for at most {MOST_PEOPLE} councilors. You have {}.",
                self.team.len()
            ));
        }
        let mut gaps = self.missing_odds();
        let named: BTreeSet<(&str, i64)> = self
            .wants
            .iter()
            .filter_map(|w| Some((w.mission.as_str(), w.target.as_ref()?.id)))
            .collect();
        let mut sources = Vec::new();
        let mut keys: HashMap<(&'a str, i64), usize> = HashMap::new();
        let mut kinds: HashMap<(&'a str, Option<i64>), usize> = HashMap::new();
        let mut unknown_stock = BTreeSet::new();
        let mut people = Vec::new();
        for member in &self.team {
            let mut choices = Vec::new();
            for (w, want) in self.wants.iter().enumerate() {
                for entry in self.entries_for(want, member) {
                    let id = (entry.mission.as_str(), entry.target.id);
                    let next = keys.len();
                    let key = *keys.entry(id).or_insert(next);
                    let specific = named.contains(&id).then_some(id.1);
                    let next = kinds.len();
                    let kind = *kinds.entry((id.0, specific)).or_insert(next);
                    let resource = entry.resource.as_ref();
                    let stocked = resource
                        .and_then(|r| self.stock.amounts.keys().position(|known| known == r));
                    if let Some(r) = resource
                        && stocked.is_none()
                        && steps::payable(entry).any(|c| c.spend > 0.0)
                    {
                        unknown_stock.insert(r);
                    }
                    for step in self.steps(entry) {
                        let spend = stocked
                            .filter(|_| step.spend > 0.0)
                            .map(|r| (r, step.spend));
                        let replaces = member.current.is_some() && !member.already_has(entry);
                        let share = spend.map_or(0.0, |(r, amount)| {
                            let stock = self.stock.amounts.values().nth(r).copied();
                            (amount / stock.unwrap_or(0.0).max(amount)).min(1.0)
                        });
                        let taken_off =
                            if replaces { REPLACING } else { 0.0 } + share * SPENDING_ALL;
                        choices.push(Choice {
                            want: w,
                            kind,
                            key,
                            value: want.weight * step.worth - taken_off,
                            spend,
                            source: sources.len(),
                        });
                        sources.push(Source {
                            entry,
                            chance: step.chance,
                            worth: step.worth,
                        });
                    }
                }
            }
            people.push(Person {
                choices,
                ..Person::default()
            });
        }
        for resource in unknown_stock {
            gaps.push(format!(
                "Your stock of {resource} is not known, so no plan spends any."
            ));
        }

        let mut unknown_refund = Vec::new();
        for (member, person) in self.team.iter().zip(&mut people) {
            let refund = self.refund(member);
            let amounts = self.stock.amounts.keys();
            person.refund = amounts
                .map(|name| match refund {
                    Refund::Known(Some((r, amount))) if r == name => amount,
                    Refund::Known(_) | Refund::Unknown(_) => 0.0,
                })
                .collect();
            unknown_refund.push(matches!(refund, Refund::Unknown(_)));
            if let Some(current) = member.current {
                let target = member.record.mission_target.as_deref();
                let entries = self.o.entries.iter().filter(|e| e.mission_name == current);
                let matching: Vec<&Entry> = entries
                    .filter(|e| target.is_some_and(|t| same_target(t, &e.target.name)))
                    .collect();
                let held: BTreeSet<usize> = matching
                    .iter()
                    .filter_map(|e| keys.get(&(e.mission.as_str(), e.target.id)).copied())
                    .collect();
                // A target that is in the odds but not wanted has no key, and needs none.
                if matching.is_empty() && self.wants.iter().any(|w| w.mission_name == current) {
                    gaps.push(format!(
                        "{} already has {current}, but its target could not be matched with one \
                         in the odds. A plan may give another councilor the same target.",
                        member.name()
                    ));
                }
                person.holds = held.into_iter().collect();
            }
            if member.record.unknown.iter().any(|u| u == "current_mission") {
                gaps.push(format!(
                    "It is not known whether {} already has a mission.",
                    member.name()
                ));
            }
        }

        let same = |a: &Want, b: &Want| {
            let id = |r: &Option<Ref>| r.as_ref().map(|r| r.id);
            a.mission == b.mission
                && id(&a.target) == id(&b.target)
                && id(&a.councilor) == id(&b.councilor)
                && a.weight == b.weight
        };
        let mut problem = Problem {
            people,
            same: self
                .wants
                .iter()
                .map(|w| self.wants.iter().position(|v| same(v, w)).unwrap_or(0))
                .collect(),
            available: self
                .stock
                .amounts
                .iter()
                .map(|(name, amount)| amount - self.stock.kept(name))
                .collect(),
        };
        problem.prune();
        Ok(Model {
            problem,
            sources,
            keys,
            gaps,
            unknown_refund,
        })
    }

    /// Whether the unknown refunds could pay for a better plan: whether there is
    /// one when the resources they may return have no limit.
    fn refunds_could_help(&self, model: &Model, best: f64) -> bool {
        let mut rich = model.problem.clone();
        let mut any = false;
        for (member, person) in self.team.iter().zip(&model.problem.people) {
            // Someone who cannot be reassigned returns nothing.
            if person.choices.is_empty() {
                continue;
            }
            if let Refund::Unknown(resource) = self.refund(member) {
                for (name, amount) in self.stock.amounts.keys().zip(&mut rich.available) {
                    if resource.is_none_or(|r| r == name) {
                        *amount = f64::from(u32::MAX);
                        any = true;
                    }
                }
            }
        }
        let mut effort = Effort::new(EXTRA_STEPS);
        any && (Solver::new(&rich)
            .best(&Demand::default(), best + EQUAL, &mut effort)
            .is_some()
            || effort.exhausted)
    }

    fn answer(&self, model: &Model) -> Value {
        let solver = Solver::new(&model.problem);
        let mut effort = Effort::new(STEPS);
        let mut plans: Vec<Plan> = solver
            .best(&Demand::default(), 0.0, &mut effort)
            .into_iter()
            .collect();
        let proven = !effort.exhausted;
        let mut others = Effort::new(EXTRA_STEPS);
        if !plans.is_empty() {
            add_alternatives(&solver, &mut plans, 2, &mut others);
        }
        let mut gaps = model.gaps.clone();
        let best = plans.first().map_or(0.0, |p| p.value);
        if self.refunds_could_help(model, best) {
            let names: Vec<&str> = self
                .team
                .iter()
                .enumerate()
                .filter(|(i, _)| {
                    model.unknown_refund[*i] && !model.problem.people[*i].choices.is_empty()
                })
                .map(|(_, m)| m.name())
                .collect();
            gaps.push(format!(
                "Reassigning returns what the current mission took. That is not known for {}, so \
                 it is counted as nothing. With it, a better plan may be possible.",
                names.join(", ")
            ));
        }
        for (member, assigned) in self.team.iter().zip(&self.assigned) {
            if let Some(assigned) = assigned.as_ref().filter(|a| a.data_name.is_none()) {
                gaps.push(format!(
                    "{} has {}, which could not be looked up. If it gains a control point, the \
                     use of capacity here is too low.",
                    member.name(),
                    assigned.name
                ));
            }
        }
        let left_out = self.left_out(model, &solver, plans.first());
        let standings: Vec<Standing> = plans
            .iter()
            .map(|plan| self.control_points(model, plan).0)
            .collect();
        let within: Vec<usize> = (1..plans.len())
            .filter(|i| matches!(standings[*i], Standing::Fits | Standing::MayExceed))
            .collect();
        let better_fit = standings.first() == Some(&Standing::Exceeds) && !within.is_empty();

        let mut answer = json!({
            "odds_game_date": self.o.game_date.to_string(),
            "prices": self.prices,
            "assumptions": ASSUMPTIONS,
        });
        if !plans.is_empty() || !proven {
            answer["proven_best"] = json!(proven);
        }
        if let Some(warning) = date_warning(self.s, self.o) {
            answer["date_warning"] = json!(warning);
        }
        if !self.o.errors.is_empty() {
            answer["odds_errors"] = json!(self.o.errors);
        }
        if !self.s.mission_phase_active {
            answer["phase_warning"] = json!(
                "No mission phase is open, so nothing can be assigned now. This plan combines the \
                 odds of the last phase with the stock of today. Ask again in the next phase."
            );
        }
        if !proven {
            answer["search_note"] = json!(
                "The search stopped at its limit. A better plan may exist. Ask for fewer missions, \
                 or name their targets."
            );
        } else if others.exhausted {
            answer["search_note"] =
                json!("The search for alternatives stopped at its limit. Better ones may exist.");
        }
        if !gaps.is_empty() {
            answer["may_be_missing"] = json!(gaps);
        }
        if plans.is_empty() {
            answer["plan"] = Value::Null;
            answer["not_in_plan"] = json!(left_out);
            return answer;
        }

        if better_fit {
            answer["control_point_note"] = json!(
                "The best plan goes above the control point capacity if all of it succeeds. An \
                 alternative with `within_capacity` does not. Its own warning, if it has one, says \
                 when it still could."
            );
        }
        let notes: BTreeSet<&str> = plans
            .iter()
            .flat_map(|plan| self.outcomes(model, plan))
            .filter_map(|(mission, _)| control_points::note(mission))
            .collect();
        if !notes.is_empty() {
            answer["control_point_missions"] = json!(notes);
        }

        if plans.len() > 1 {
            answer["alternatives_note"] = json!(
                "What an alternative does not have (`resources`, `control_points`) is as in `plan`."
            );
        }
        let first = self.outline(model, &plans[0]);
        // Each level leaves out more.
        for level in 0..=5 {
            let detail = Detail {
                other_targets: [3, 1, 0, 0, 0, 0][level],
                chances: level < 3,
            };
            answer["plan"] = self.describe(model, &plans[0], &detail);
            let mut shown: Vec<usize> = (1..plans.len()).collect();
            if level >= 4 && better_fit {
                shown = within[..1].to_vec();
            }
            shown.truncate([2, 2, 2, 2, 1, usize::from(better_fit)][level]);
            answer["alternatives"] = shown
                .into_iter()
                .map(|i| {
                    let mut outline = what_differs(&first, self.outline(model, &plans[i]));
                    if better_fit && within.contains(&i) {
                        outline["within_capacity"] = json!(true);
                    }
                    outline
                })
                .collect();
            let most = [20, 20, 20, 10, 6, 4][level];
            answer["not_in_plan"] = left_out.iter().take(most).cloned().collect();
            if level > 0 {
                let mut cut = vec!["`other_targets`".to_string()];
                if level >= 3 {
                    cut.push("`chances`".to_string());
                }
                if level >= 4 && plans.len() > 1 {
                    cut.push("alternatives".to_string());
                }
                if left_out.len() > most {
                    cut.push(format!(
                        "{} more entries of `not_in_plan`",
                        left_out.len() - most
                    ));
                }
                answer["shortened"] = json!(format!(
                    "To keep the answer short, it leaves out some or all of: {}. Ask for fewer \
                     missions to see them.",
                    cut.join(", ")
                ));
            }
            if answer.to_string().chars().count() <= MOST_CHARACTERS {
                break;
            }
        }
        answer
    }

    /// The missions that will be resolved if this plan is followed: its own, and
    /// those already assigned that it keeps. Outside the mission phase it keeps all.
    fn outcomes<'b>(&'b self, model: &Model<'b>, plan: &Plan) -> Vec<(&'b str, &'b Ref)> {
        let mut outcomes: Vec<(&str, &Ref)> = Vec::new();
        for (i, assigned) in self.assigned.iter().enumerate() {
            let choice = self.choice(model, plan, i);
            if let Some(choice) = choice {
                let entry = model.sources[choice.source].entry;
                outcomes.push((&entry.mission, &entry.target));
            }
            if (choice.is_none() || !self.s.mission_phase_active)
                && let Some(assigned) = assigned
                && let Some(data_name) = &assigned.data_name
            {
                outcomes.push((data_name, &assigned.target));
            }
        }
        outcomes
    }

    fn control_points(&self, model: &Model, plan: &Plan) -> (Standing, Map<String, Value>) {
        let (standing, fields) = control_points::after_all(self.s, &self.outcomes(model, plan));
        (standing, control_points::in_numbers(fields))
    }

    fn score(&self, model: &Model, plan: &Plan) -> f64 {
        self.total(model, plan, |source| source.worth)
    }

    fn score_without_prices(&self, model: &Model, plan: &Plan) -> f64 {
        self.total(model, plan, |source| source.chance)
    }

    fn total(&self, model: &Model, plan: &Plan, of: impl Fn(&Source) -> f64) -> f64 {
        (0..self.team.len())
            .filter_map(|i| self.choice(model, plan, i))
            .map(|c| self.wants[c.want].weight * of(&model.sources[c.source]))
            .sum()
    }

    fn choice<'b, 'c>(
        &self,
        model: &'b Model<'c>,
        plan: &Plan,
        person: usize,
    ) -> Option<&'b Choice> {
        Some(&model.problem.people[person].choices[plan.picks[person]?])
    }

    /// The plan in full.
    fn describe(&self, model: &Model<'a>, plan: &Plan, detail: &Detail) -> Value {
        let mut missions = Vec::new();
        let mut idle = Vec::new();
        for (i, member) in self.team.iter().enumerate() {
            let current = member
                .current
                .map(|mission| json!({"mission": mission, "target": member.record.mission_target}));
            let Some(choice) = self.choice(model, plan, i) else {
                let mut row = json!({"councilor": member.name()});
                if let Some(current) = current {
                    row["keeps"] = current;
                }
                if no_odds::has_none(self.o, member.record.id) {
                    row["note"] =
                        json!("No odds for any mission: may be detained or unable to act.");
                }
                idle.push(row);
                continue;
            };
            let Source { entry, chance, .. } = model.sources[choice.source];
            let want = &self.wants[choice.want];
            let mut row = json!({
                "councilor": entry.councilor,
                "mission": entry.mission,
                "mission_name": entry.mission_name,
                "target": entry.target,
                "spend": choice.spend.map_or(0.0, |(_, amount)| amount),
                "resource": entry.resource,
                "chance": chance,
                "weight": want.weight,
            });
            if member.already_has(entry) {
                row["already_assigned"] = json!(true);
                if !entry.certain {
                    row["assigned_note"] = json!(ASSIGNED_WITH_SLIDER);
                }
            } else if let Some(current) = current {
                row["replaces"] = current;
            }
            let spent = choice.spend.map_or(0.0, |(_, amount)| amount);
            if let Some(next) = steps::payable(entry).find(|c| c.spend > spent) {
                row["next_step"] = json!(format!(
                    "{} {} gives {}",
                    next.spend,
                    entry.resource.as_deref().unwrap_or_default(),
                    next.chance
                ));
            }
            if detail.chances && entry.chances.len() > 1 {
                row["chances"] = json!(entry.chances);
            }
            if want.target.is_none() {
                self.add_other_targets(model, plan, i, detail.other_targets, &mut row);
            }
            missions.push(row);
        }
        let mut described = json!({
            "score": round4(self.score(model, plan)),
            "score_without_prices": round4(self.score_without_prices(model, plan)),
            "missions": missions,
            "resources": self.resources(model, plan),
            "control_points": self.control_points(model, plan).1,
            "councilors_not_used": idle,
        });
        let unknown: Vec<&str> = (0..self.team.len())
            .filter(|i| model.unknown_refund[*i] && plan.picks[*i].is_some())
            .map(|i| self.team[i].name())
            .collect();
        if !unknown.is_empty() {
            described["left_is_at_least"] = json!(format!(
                "Assigning {} again, to another mission or the same, also returns what the current \
                 mission took. That is not known and not counted.",
                unknown.join(", ")
            ));
        }
        described
    }

    /// For a mission that could have any target: how many there were, and the
    /// next best for this councilor at no higher spend.
    fn add_other_targets(
        &self,
        model: &Model<'a>,
        plan: &Plan,
        person: usize,
        most: usize,
        row: &mut Value,
    ) {
        let Some(choice) = self.choice(model, plan, person) else {
            return;
        };
        let want = &self.wants[choice.want];
        let limit = choice.spend.map_or(0.0, |(_, amount)| amount);
        let chosen = model.sources[choice.source];
        let considered: BTreeSet<i64> = self
            .team
            .iter()
            .flat_map(|m| self.entries_for(want, m))
            .map(|e| e.target.id)
            .collect();
        let mut taken: BTreeSet<usize> = BTreeSet::new();
        for i in 0..self.team.len() {
            match self.choice(model, plan, i) {
                Some(choice) => _ = taken.insert(choice.key),
                None => taken.extend(&model.problem.people[i].holds),
            }
        }
        // From the odds, as the search drops choices that it can do without.
        let mut others: Vec<(&Ref, Step)> = self
            .entries_for(want, &self.team[person])
            .filter(|e| {
                let key = model.keys.get(&(e.mission.as_str(), e.target.id));
                key.is_none_or(|key| !taken.contains(key))
            })
            .filter_map(|e| {
                let steps = self.steps(e).into_iter().filter(|s| s.spend <= limit);
                let best = steps.max_by(|a, b| {
                    let by_worth = a.worth.total_cmp(&b.worth);
                    by_worth.then(b.spend.total_cmp(&a.spend))
                })?;
                Some((&e.target, best))
            })
            .collect();
        others.sort_by(|(a, a_step), (b, b_step)| {
            b_step
                .worth
                .total_cmp(&a_step.worth)
                .then(a_step.spend.total_cmp(&b_step.spend))
                .then_with(|| a.name.cmp(&b.name))
                .then(a.id.cmp(&b.id))
        });
        row["targets_considered"] = json!(considered.len());
        row["other_targets_as_good"] = json!(
            others
                .iter()
                .filter(|(_, s)| s.worth >= chosen.worth)
                .count()
        );
        if most > 0 {
            row["other_targets"] = others
                .iter()
                .take(most)
                .map(|(target, step)| {
                    json!({"target": target, "spend": step.spend, "chance": step.chance})
                })
                .collect();
        }
    }

    /// What a plan does to each resource that it touches.
    fn resources(&self, model: &Model, plan: &Plan) -> Value {
        let mut resources = Map::new();
        for (r, (name, stock)) in self.stock.amounts.iter().enumerate() {
            let (spent, returned) = model.problem.flow(&plan.picks, r);
            let kept = self.stock.kept(name);
            if spent == 0.0 && returned == 0.0 {
                continue;
            }
            let mut row = json!({
                "stock": round4(*stock),
                "spent": round4(spent),
                "left": round4(stock + returned - spent),
            });
            if kept > 0.0 {
                row["keep"] = json!(kept);
            }
            if returned > 0.0 {
                row["returned_by_reassigning"] = json!(round4(returned));
                // What a councilor's own mission returns is there in time for their
                // next one.
                let beyond_own: f64 = (0..self.team.len())
                    .filter_map(|i| {
                        let (spent_on, amount) = self.choice(model, plan, i)?.spend?;
                        let own = model.problem.people[i].refund[r];
                        (spent_on == r).then_some((amount - own).max(0.0))
                    })
                    .sum();
                if beyond_own > (stock - kept).max(0.0) {
                    row["order"] = json!(
                        "The plan spends some of what reassigning returns. First assign the \
                         councilors that have `replaces` or `already_assigned`."
                    );
                }
            }
            resources.insert(name.clone(), row);
        }
        Value::Object(resources)
    }

    /// The plan in short.
    fn outline(&self, model: &Model<'a>, plan: &Plan) -> Value {
        let rows: Vec<Value> = (0..self.team.len())
            .filter_map(|i| {
                let mut row = self.brief(model, plan, i)?;
                row["councilor"] = json!(self.team[i].name());
                row["mission"] = json!(self.wants[self.choice(model, plan, i)?.want].mission_name);
                let source = model.sources[self.choice(model, plan, i)?.source];
                if self.team[i].already_has(source.entry) {
                    row["already_assigned"] = json!(true);
                    if !source.entry.certain {
                        row["assigned_note"] = json!(ASSIGNED_WITH_SLIDER);
                    }
                } else if let Some(current) = self.team[i].current {
                    row["replaces"] = json!(current);
                }
                Some(row)
            })
            .collect();
        json!({
            "score": round4(self.score(model, plan)),
            "score_without_prices": round4(self.score_without_prices(model, plan)),
            "missions": rows,
            "resources": self.resources(model, plan),
            "control_points": self.control_points(model, plan).1,
        })
    }

    fn brief(&self, model: &Model<'a>, plan: &Plan, person: usize) -> Option<Value> {
        let choice = self.choice(model, plan, person)?;
        let Source { entry, chance, .. } = model.sources[choice.source];
        let mut row = json!({"target": entry.target, "chance": chance});
        if let Some((_, amount)) = choice.spend {
            row["spend"] = json!(amount);
            row["resource"] = json!(entry.resource);
        }
        Some(row)
    }

    /// The wanted entries that the best plan does not fulfil, and why.
    fn left_out(&self, model: &Model<'a>, solver: &Solver, plan: Option<&Plan>) -> Vec<Value> {
        let mut effort = Effort::new(EXTRA_STEPS);
        let used: BTreeSet<usize> = plan.map_or_else(BTreeSet::new, |plan| {
            let choices = (0..self.team.len()).filter_map(|i| self.choice(model, plan, i));
            choices.map(|c| c.want).collect()
        });
        let mut rows = Vec::new();
        for (w, want) in self.wants.iter().enumerate() {
            if used.contains(&w) {
                continue;
            }
            let mut row = json!({"mission": want.mission_name});
            if let Some(target) = &want.target {
                row["target"] = json!(target.name);
            }
            if let Some(councilor) = &want.councilor {
                row["councilor"] = json!(councilor.name);
            }
            if want.weight != 1.0 {
                row["weight"] = json!(want.weight);
            }
            let reason = match &want.impossible {
                Some(reason) => reason.clone(),
                None => self.why_left_out(model, solver, plan, w, &used, &mut effort, &mut row),
            };
            row["reason"] = json!(reason);
            rows.push(row);
        }
        rows
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "one step of `left_out`, which has all of these at hand"
    )]
    fn why_left_out(
        &self,
        model: &Model<'a>,
        solver: &Solver,
        plan: Option<&Plan>,
        w: usize,
        used: &BTreeSet<usize>,
        effort: &mut Effort,
        row: &mut Value,
    ) -> String {
        let want = &self.wants[w];
        let people = &model.problem.people;
        let able: Vec<usize> = (0..people.len())
            .filter(|i| people[*i].choices.iter().any(|c| c.want == w))
            .collect();
        if able.is_empty() {
            return self.why_no_choice(want);
        }
        if let (Some(plan), Some(target)) = (plan, &want.target) {
            let in_plan = (0..people.len())
                .filter_map(|i| self.choice(model, plan, i))
                .map(|c| model.sources[c.source].entry)
                .any(|e| e.mission == want.mission && e.target.id == target.id);
            if in_plan {
                return "Another entry already puts this mission on this target in the plan."
                    .to_string();
            }
        }
        let busy = plan.is_some_and(|plan| able.iter().all(|i| plan.picks[*i].is_some()));
        let elsewhere = if busy {
            "Every councilor who could do it is better used elsewhere in the plan."
        } else {
            "The resources or targets that it needs are better used elsewhere in the plan."
        };
        // An entry like this one is in the plan, so a plan that fulfils one of
        // them says nothing about fulfilling both.
        let same = &model.problem.same;
        if used.iter().any(|u| same[*u] == same[w]) {
            return elsewhere.to_string();
        }

        let demand = Demand {
            want: Some(w),
            people: Vec::new(),
        };
        effort.exhausted = false;
        let with_it = solver.best(&demand, f64::NEG_INFINITY, effort);
        let unproven = effort.exhausted;
        let Some(with_it) = with_it else {
            if unproven {
                return "The search stopped before it found a plan with this mission.".to_string();
            }
            return self.why_not_affordable(model, w);
        };
        let doer = (0..people.len()).find(|i| {
            self.choice(model, &with_it, *i)
                .is_some_and(|c| same[c.want] == same[w])
        });
        if let Some(mut best_try) = doer.and_then(|i| self.brief(model, &with_it, i)) {
            best_try["councilor"] = json!(doer.map(|i| self.team[i].name()));
            row["best_with_it"] = best_try;
        }
        row["score_with_it"] = json!(round4(self.score(model, &with_it)));
        if unproven {
            row["score_note"] = json!("The search stopped at its limit, so it may be higher.");
        }
        let best = plan.map_or(0.0, |p| self.score(model, p));
        if self.score(model, &with_it) >= best - EQUAL {
            return "An equally good plan includes it.".to_string();
        }
        elsewhere.to_string()
    }

    /// Why no chance in the odds can be used for an entry.
    fn why_no_choice(&self, want: &Want) -> String {
        let chances = self.team.iter().flat_map(|m| {
            let entries = self.entries_for(want, m);
            entries.flat_map(move |e| steps::payable(e).map(move |c| (m, e, c)))
        });
        let best = chances.max_by(|a, b| {
            let by_chance = a.2.chance.total_cmp(&b.2.chance);
            by_chance.then(b.2.spend.total_cmp(&a.2.spend))
        });
        match best {
            Some((_, _, c)) if c.chance <= 0.0 => {
                "Its chance is 0% at every spend in the odds.".into()
            }
            Some((member, entry, c)) if c.chance < self.min_chance => format!(
                "Its best chance is {}, by {} against {} for {} {}. That is below `min_chance`.",
                c.chance,
                member.name(),
                entry.target.name,
                c.spend,
                entry.resource.as_deref().unwrap_or("of nothing")
            ),
            Some((_, entry, _)) => format!(
                "It costs {}, and your stock of that is not known.",
                entry.resource.as_deref().unwrap_or("a resource")
            ),
            None => "There are no odds for it.".to_string(),
        }
    }

    /// Why no plan at all has an entry that has choices.
    fn why_not_affordable(&self, model: &Model, w: usize) -> String {
        let choices = model.problem.people.iter().flat_map(|p| &p.choices);
        let cheapest = choices
            .filter(|c| c.want == w)
            .map(|c| c.spend)
            .min_by(|a, b| {
                let amount = |s: &Option<(usize, f64)>| s.map_or(0.0, |(_, amount)| amount);
                amount(a).total_cmp(&amount(b))
            });
        if let Some(Some((r, amount))) = cheapest
            && amount > model.problem.available[r].max(0.0)
            && let Some((name, stock)) = self.stock.amounts.iter().nth(r)
        {
            let kept = self.stock.kept(name);
            return format!(
                "Too expensive: it takes at least {} {name}, and you have {}{}.",
                round4(amount),
                round4(*stock),
                if kept > 0.0 {
                    format!(", of which {kept} to keep")
                } else {
                    String::new()
                }
            );
        }
        "Another councilor already has it on every target that you could pay for.".to_string()
    }
}

/// How much of the best plan to describe.
struct Detail {
    other_targets: usize,
    chances: bool,
}

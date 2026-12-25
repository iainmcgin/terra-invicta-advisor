//! `check_plan`: adds up everything in a plan and says what is wrong with it.
//!
//! No judgement of whether the plan is good. An item with a wrong name is a problem of
//! that item and is left out of the sums; the rest is still checked.

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

use rmcp::model::JsonObject;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::campaign::player;
use crate::contract::{
    AssignedMission, Entry, LaunchKind, Odds, Org, Ref, Screen, Snapshot, SpaceBody,
    SpaceBodySurvey,
};
use crate::control_points::{self, Standing};
use crate::forecast::forecast;
use crate::missions::{
    Assigned, Member, NameOrId, Refund, Wanted, assigned_mission, known_stock, refund,
    resolve_want, team,
};
use crate::names::{Match, find, fold, same_target};
use crate::odds::{date_warning, find_councilor};
use crate::orgs;
use crate::rounding::round2;
use crate::space_bodies::is_free;
use crate::steps;
use crate::target;

pub(crate) const DESCRIPTION: &str = "Checks a whole plan before you give it: pass ALL missions, launches, direct investments and orgs. `problems`: cannot pay, a councilor used twice or without the \
    mission, a target that is not possible, two of the same on one target, mission control or \
    control point capacity exceeded. An item with a wrong name is left out of the sums. \
    `kept_missions`, assigned in this phase and not replaced, count for control points and are \
    already paid. `not_checked` names what could not be checked: tell the player. No problem \
    found does not mean that the plan is good.";

const MOST: usize = 12;

const EXAMPLE: &str = "For example: {\"missions\": [{\"councilor\": \"Rand\", \"mission\": \"Purge\", \
    \"target\": \"Kenya (Executive)\", \"spend\": 8}], \"launches\": [{\"kind\": \"outpost\", \"body\": \
    \"Luna\", \"site\": \"Peary Crater\"}], \"investments\": [{\"nation\": \"France\", \"priority\": \
    \"Boost\", \"amount\": 2}], \"orgs\": [{\"org\": \"CERN\", \"councilor\": \"Rand\"}]}";

/// `AssignCouncilorToMission.Execute`: see `missions::Refund`.
const STOCK_NOTE: &str = "The game takes a mission's cost when it is assigned, so `stock` is already \
    less by the missions assigned in this phase, and they are not counted again.";

const NO_SPEND: &str = "None given, so nothing is spent.";

const OUTPOST_NOTE: &str = "Whether the site is free is not known here: the game decides it in the \
    target list of the launch.";

/// Half of what the last digit shown stands for. From 1,000 the screens round to a tenth of a
/// thousand, a million and so on: `ScreenValues.Stock` in the mod.
fn rounding(shown: f64) -> f64 {
    let units = [1e12, 1e9, 1e6, 1e3];
    let unit = units.into_iter().find(|unit| shown.abs() >= *unit);
    unit.map_or(0.0, |unit| unit / 20.0)
}

/// The lines of `problems`, the first the worst.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    CannotPay,
    UsedTwice,
    NotTheirs,
    NotPossible,
    SameTarget,
    OverLimit,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    #[serde(default)]
    missions: Vec<PlannedMission>,
    #[serde(default)]
    launches: Vec<PlannedLaunch>,
    #[serde(default)]
    investments: Vec<PlannedInvestment>,
    #[serde(default)]
    orgs: Vec<PlannedOrg>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlannedMission {
    councilor: NameOrId,
    mission: String,
    target: Option<NameOrId>,
    spend: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlannedLaunch {
    kind: String,
    body: NameOrId,
    site: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlannedInvestment {
    nation: NameOrId,
    priority: String,
    amount: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlannedOrg {
    org: NameOrId,
    councilor: NameOrId,
}

pub(crate) fn schema() -> JsonObject {
    let name_or_id = || json!({"type": "string"});
    let list = |description: &str, required: Value, properties: Value| {
        json!({
            "type": "array",
            "maxItems": MOST,
            "description": description,
            "items": {
                "type": "object",
                "additionalProperties": false,
                "required": required,
                "properties": properties,
            },
        })
    };
    let schema = json!({
        "type": "object",
        "additionalProperties": false,
        "required": [],
        "properties": {
            "missions": list(
                "New ones only: those already assigned that stay are counted. Names as in `evaluate_mission`.",
                json!(["councilor", "mission"]),
                json!({
                    "councilor": name_or_id(),
                    "mission": {"type": "string"},
                    "target": name_or_id(),
                    "spend": {
                        "type": "number",
                        "minimum": 0,
                        "description": "Where it can be chosen. Default 0.",
                    },
                }),
            ),
            "launches": list(
                "From Earth. `site` is for an outpost.",
                json!(["kind", "body"]),
                json!({
                    "kind": {
                        "type": "string",
                        "enum": ["probe", "outpost", "platform"],
                        "description": "outpost: a first base, platform: a first station.",
                    },
                    "body": name_or_id(),
                    "site": {"type": "string"},
                }),
            ),
            "investments": list(
                "Direct investments.",
                json!(["nation", "priority", "amount"]),
                json!({
                    "nation": name_or_id(),
                    "priority": {
                        "type": "string",
                        "description": "As in `direct_investment` of `get_nation`.",
                    },
                    "amount": {
                        "type": "integer",
                        "minimum": 1,

                    },
                }),
            ),
            "orgs": list(
                "From market or pool.",
                json!(["org", "councilor"]),
                json!({
                    "org": name_or_id(),
                    "councilor": name_or_id(),
                }),
            ),
        },
    });
    schema.as_object().cloned().unwrap_or_default()
}

/// The game's rules files, as far as the player may see them.
pub(crate) struct Rules<'a> {
    pub mission: &'a dyn Fn(&str) -> Result<Value, String>,
    pub module: &'a dyn Fn(&str) -> Result<Value, String>,
}

/// `odds` is the reason if there are none that can be used.
pub(crate) fn check_plan(
    s: &Snapshot,
    odds: Result<&Odds, String>,
    screen: Option<&Screen>,
    given: &JsonObject,
    rules: &Rules,
) -> Result<Value, String> {
    let request = parse(given)?;
    let none = no_odds(s)?;
    let (odds, why_no_odds) = match odds {
        Ok(odds) if odds.session == s.session => (odds, None),
        Ok(_) => (
            &none,
            Some("Those in the file are from another load of a campaign.".to_string()),
        ),
        Err(why) => (&none, Some(why)),
    };
    let mut check = Check {
        s,
        odds,
        has_odds: why_no_odds.is_none(),
        screen: screen.filter(|screen| screen.session == s.session),
        rules,
        team: team(s),
        problems: Vec::new(),
        cannot_tell: Vec::new(),
        not_checked: Vec::new(),
        standing: Vec::new(),
        notes: Vec::new(),
        rounding: BTreeMap::new(),
        costs: BTreeMap::new(),
        returned: BTreeMap::new(),
        returned_by_screen: BTreeMap::new(),
    };
    if let Some(why) = why_no_odds
        && !request.missions.is_empty()
    {
        check.not_checked.push(format!(
            "Targets and chances of the missions: there are no odds. {why}"
        ));
    }

    let orgs = check.orgs(&request.orgs);
    let (missions, planned) = check.missions(&request.missions, &orgs.gives);
    let kept = check.kept(&planned);
    check.same_target(&planned, &kept);
    let control_points = check.control_points(&planned, &kept, orgs.capacity);
    let (launches, new_control) = check.launches(&request.launches);
    let mission_control = check.mission_control(new_control);
    let investments = check.investments(&request.investments);
    let resources = check.resources();

    if !request.missions.is_empty() {
        if check.has_odds {
            check.not_checked.extend(date_warning(s, odds));
        }
        if !s.mission_phase_active {
            check.standing.push(
                "The missions at the time when they can be given. No mission phase is open now: \
                 check again when the next one starts."
                    .to_string(),
            );
        }
    }

    let mut not_checked = check.cannot_tell;
    not_checked.append(&mut check.not_checked);
    not_checked.append(&mut check.standing);
    check.problems.sort_by_key(|(kind, _)| *kind);
    let problems: Vec<_> = check.problems.into_iter().map(|(_, text)| text).collect();
    let mut answer = json!({
        "problems": problems,
        "result": match (problems.len(), not_checked.len()) {
            (0, 0) => "No problem found.".to_string(),
            (0, open) => format!(
                "No problem found in what could be checked. {open} thing(s) could not be: see \
                 `not_checked`."
            ),
            (count, 0) => format!("{count} problem(s). Change the plan, or say why it still holds."),
            (count, open) => format!(
                "{count} problem(s), and {open} thing(s) could not be checked: see `not_checked`. \
                 Change the plan, or say why it still holds."
            ),
        },
        "resources": resources,
        "stock_note": STOCK_NOTE,
        "mission_control": mission_control,
        "control_points": control_points,
    });
    if !not_checked.is_empty() {
        answer["not_checked"] = json!(not_checked);
    }
    if !check.notes.is_empty() {
        answer["notes"] = json!(check.notes);
    }
    if !s.mission_phase_active {
        answer["phase_warning"] = json!(
            "No mission phase is open, so no mission can be assigned now. `kept_missions` are under \
             way, and end before the next phase."
        );
    }
    let busy: BTreeSet<i64> = planned
        .iter()
        .map(|mission| mission.councilor)
        .chain(kept.iter().map(|(id, _)| *id))
        .collect();
    let idle = check.team.iter().filter(|m| !busy.contains(&m.record.id));
    let idle: Vec<&str> = idle.map(Member::name).collect();
    for (name, rows) in [
        ("missions", missions),
        ("kept_missions", kept_rows(&check.team, &kept)),
        ("launches", launches),
        ("investments", investments),
        ("orgs", orgs.rows),
    ] {
        if !rows.is_empty() {
            answer[name] = json!(rows);
        }
    }
    if !idle.is_empty() {
        answer["councilors_without_mission"] = json!(idle);
    }
    Ok(answer)
}

/// The arguments with small slips put right: one item without its list, null, and numbers
/// written as text.
fn parse(given: &JsonObject) -> Result<Request, String> {
    let mut given = given.clone();
    given.retain(|_, value| !value.is_null());
    for list in given.values_mut() {
        if list.is_object() {
            *list = json!([list.take()]);
        }
        for item in list.as_array_mut().into_iter().flatten() {
            for field in ["spend", "amount"] {
                let Some(value) = item.get_mut(field) else {
                    continue;
                };
                if let Some(number) = value.as_str().and_then(|t| t.trim().parse::<f64>().ok()) {
                    // It would become null, and so "none given".
                    if !number.is_finite() {
                        return Err(format!("`{field}` must be a number, not {number}."));
                    }
                    *value = json!(number);
                }
            }
        }
    }
    let request: Request =
        serde_path_to_error::deserialize(Value::Object(given)).map_err(|error| {
            let place = error.path().to_string();
            let place = if place == "." { "the plan" } else { &place };
            format!(
                "check_plan cannot read {place}: {}. {EXAMPLE}",
                error.inner()
            )
        })?;
    let lengths = [
        request.missions.len(),
        request.launches.len(),
        request.investments.len(),
        request.orgs.len(),
    ];
    if lengths == [0; 4] {
        return Err(format!("The plan is empty. {EXAMPLE}"));
    }
    if lengths.iter().any(|length| *length > MOST) {
        return Err(format!("Each list can have at most {MOST} items."));
    }
    let below = |m: &PlannedMission| m.spend.is_some_and(|spend| spend < 0.0);
    if request.missions.iter().any(below) {
        return Err("`spend` cannot be below 0.".to_string());
    }
    Ok(request)
}

/// Stands for a file that is missing, so that names are still looked up.
fn no_odds(s: &Snapshot) -> Result<Odds, String> {
    serde_json::from_value(json!({
        "format_version": 1, "session": s.session, "game_date": s.game_date, "complete": false,
        "evaluations": 0, "cap": 0, "entries": [], "not_computed": [], "skipped_missions": [],
        "errors": [],
    }))
    .map_err(|error| error.to_string())
}

/// A mission of the plan that counts.
struct Planned {
    councilor: i64,
    /// `dataName`
    mission: String,
    mission_name: String,
    target: Ref,
    /// The same as the mission that they already have.
    keeps: bool,
}

struct Orgs {
    rows: Vec<Value>,
    /// Missions that an org of the plan gives a councilor: councilor, mission name, org.
    gives: Vec<(i64, String, String)>,
    /// What they add to the control point capacity, from the next assignment phase.
    capacity: f64,
}

struct Check<'a> {
    s: &'a Snapshot,
    odds: &'a Odds,
    has_odds: bool,
    screen: Option<&'a Screen>,
    rules: &'a Rules<'a>,
    team: Vec<Member<'a>>,
    problems: Vec<(Kind, String)>,
    /// What could not be checked. First, whether a resource is enough.
    cannot_tell: Vec<String>,
    not_checked: Vec<String>,
    /// Lines that stand on every plan of a kind.
    standing: Vec<String>,
    /// What is worth knowing and neither a problem nor open.
    notes: Vec<String>,
    /// By resource, how far the cost can be off because prices were rounded.
    rounding: BTreeMap<String, f64>,
    /// By resource, then by the part of the plan.
    costs: BTreeMap<String, BTreeMap<&'static str, f64>>,
    returned: BTreeMap<String, f64>,
    /// The part of it that is a chosen spend, which only the open screen shows.
    returned_by_screen: BTreeMap<String, f64>,
}

type AssignedTo = (i64, Assigned);

impl<'a> Check<'a> {
    fn problem(&mut self, kind: Kind, text: String) {
        self.problems.push((kind, text));
    }

    fn pay(&mut self, part: &'static str, resource: &str, amount: f64) {
        if amount > 0.0 {
            let parts = self.costs.entry(resource.to_string()).or_default();
            *parts.entry(part).or_default() += amount;
        }
    }

    fn missions(
        &mut self,
        wanted: &[PlannedMission],
        gives: &[(i64, String, String)],
    ) -> (Vec<Value>, Vec<Planned>) {
        let (mut rows, mut planned) = (Vec::new(), Vec::<Planned>::new());
        for (i, item) in wanted.iter().enumerate() {
            let label = format!("missions[{i}]");
            let councilor = match find_councilor(self.s, &item.councilor.text()) {
                Ok(councilor) => councilor,
                Err(why) => {
                    self.problem(Kind::NotTheirs, format!("{label}: {why} Not counted."));
                    continue;
                }
            };
            if planned.iter().any(|p| p.councilor == councilor.id) {
                self.problem(
                    Kind::UsedTwice,
                    format!(
                        "{label}: {} already has a mission in this plan. A councilor does one a \
                         phase. {} is not counted.",
                        councilor.name, item.mission
                    ),
                );
                continue;
            }
            let label = format!("{label} ({}, {})", councilor.name, item.mission);
            if let Some((row, mission)) = self.mission(&label, &councilor, item, gives) {
                rows.push(row);
                planned.push(mission);
            }
        }
        (rows, planned)
    }

    fn mission(
        &mut self,
        label: &str,
        councilor: &Ref,
        item: &PlannedMission,
        gives: &[(i64, String, String)],
    ) -> Option<(Value, Planned)> {
        let (s, o) = (self.s, self.odds);
        let wanted = Wanted {
            mission: item.mission.clone(),
            target: item.target.clone(),
            councilor: Some(NameOrId::Id(councilor.id)),
            weight: None,
        };
        let want = match resolve_want(s, o, &self.team, &wanted, self.rules.mission) {
            Ok(want) => want,
            Err(why) => {
                self.problem(Kind::NotPossible, format!("{label}: {why} Not counted."));
                return None;
            }
        };
        let member = self.team.iter().find(|m| m.record.id == councilor.id)?;
        let (current, record) = (member.current, member.record);
        let mut row = json!({
            "councilor": councilor.name,
            "mission": want.mission_name,
        });
        let entries: Vec<&Entry> = o
            .entries
            .iter()
            .filter(|e| e.councilor.id == councilor.id && e.mission == want.mission)
            .collect();

        if entries.is_empty() && record.missions.is_some() && !member.has(&want.mission_name) {
            let given = gives.iter().find(|(id, mission, _)| {
                *id == councilor.id && fold(mission) == fold(&want.mission_name)
            });
            let Some((_, _, org)) = given else {
                self.problem(
                    Kind::NotTheirs,
                    format!("{label}: they do not have this mission. Not counted."),
                );
                return None;
            };
            self.not_checked.push(format!(
                "{label}: only {org}, in this plan, gives them this mission. Target and chance \
                 are known once they have it."
            ));
        } else if self.has_odds
            && let Some(why) = &want.impossible
        {
            // Only odds that are whole and of today prove that a target is not possible.
            let proven = o.errors.is_empty()
                && o.game_date == s.game_date
                && o.skipped_missions.iter().all(|m| m.mission != want.mission)
                && o.not_computed
                    .iter()
                    .all(|n| n.councilor.id != councilor.id || n.mission != want.mission);
            if proven {
                self.problem(Kind::NotPossible, format!("{label}: {why} Not counted."));
                return None;
            }
            self.not_checked
                .push(format!("{label}: target and chance. {why}"));
        }

        let entry = match &want.target {
            Some(target) => entries.iter().find(|e| e.target.id == target.id).copied(),
            None if entries.len() <= 1 => entries.first().copied(),
            None => {
                self.problem(
                    Kind::NotPossible,
                    format!(
                        "{label}: name a target. There are {}: `evaluate_mission` has the best. \
                         Not counted.",
                        entries.len()
                    ),
                );
                return None;
            }
        };
        let target = match (entry, &want.target) {
            (Some(entry), _) => entry.target.clone(),
            (None, Some(target)) => self.place(&target.name),
            (None, None) => Ref {
                id: 0,
                name: "a target that is not named".to_string(),
            },
        };
        row["target"] = json!(target.name);

        let same_as_now = current.is_some_and(|c| fold(c) == fold(&want.mission_name))
            && record
                .mission_target
                .as_deref()
                .is_some_and(|t| same_target(t, &target.name));
        let paid = self.paid(councilor.id);
        // Without a spend, or with the one already made, it stays as it is.
        let keeps = same_as_now
            && item.spend.is_none_or(|spend| {
                entry.is_some_and(|e| e.certain)
                    || paid
                        .as_ref()
                        .is_some_and(|(_, amount)| (amount - spend).abs() < 1e-6)
            });
        if keeps {
            row["already_assigned"] = json!(true);
            if let Some((resource, amount)) = paid.filter(|(_, amount)| *amount > 0.0) {
                row["already_paid"] = json!(format!("{amount} {resource}"));
            }
        } else {
            if let Some((resource, amount)) = self.cost(label, item, entry, &want.mission, &mut row)
            {
                self.pay("missions", &resource, amount);
            }
            if let Some(current) = current {
                row["replaces"] = json!(match &record.mission_target {
                    Some(target) => format!("{current}, {target}"),
                    None => current.to_string(),
                });
                self.give_back(councilor, current);
            }
        }
        let planned = Planned {
            councilor: councilor.id,
            mission: want.mission,
            mission_name: want.mission_name,
            target,
            keeps,
        };
        Some((row, planned))
    }

    /// The cost of a mission, with the chance that it buys, which goes into `row`.
    fn cost(
        &mut self,
        label: &str,
        item: &PlannedMission,
        entry: Option<&Entry>,
        mission: &str,
        row: &mut Value,
    ) -> Option<(String, f64)> {
        let Some(entry) = entry else {
            // The rules file has the resource, and the amount if it is fixed.
            let Ok(record) = (self.rules.mission)(mission) else {
                self.cannot_tell.push(format!("{label}: its cost."));
                return None;
            };
            let cost = &record["cost"];
            let resource = cost["resourceType"].as_str()?.to_string();
            let fixed = cost["value"].as_f64();
            let amount = fixed.or(item.spend).unwrap_or(0.0);
            if fixed.is_none() && item.spend.is_none() {
                row["spend_note"] = json!(NO_SPEND);
            }
            row["spend"] = json!(amount);
            row["resource"] = json!(resource);
            return Some((resource, amount));
        };
        if let Some(resource) = &entry.resource {
            row["resource"] = json!(resource);
        }
        let paid_in = |amount: f64| Some((entry.resource.clone()?, amount));
        if entry.certain {
            let fixed = entry.chances.first().map_or(0.0, |c| c.spend);
            row["spend"] = json!(fixed);
            row["chance"] = json!("always succeeds");
            if item.spend.is_some_and(|spend| (spend - fixed).abs() > 1e-6) {
                row["spend_note"] = json!("The cost is fixed.");
            }
            return paid_in(fixed);
        }
        let spend = item.spend.unwrap_or(0.0);
        row["spend"] = json!(spend);
        let mut chances = entry.chances.iter();
        match chances.find(|c| (c.spend - spend).abs() < 1e-6) {
            Some(chance) => {
                row["chance"] = json!(chance.chance);
                if chance.above_stock == Some(true) {
                    // Whether it can be paid is said by the sums.
                    row["chance_note"] =
                        json!("Worked out for a spend above the stock when the odds were written.");
                }
                if chance.chance <= 0.0 {
                    self.problem(Kind::NotPossible, format!("{label}: the chance is 0%."));
                }
            }
            None => {
                let steps: Vec<f64> = steps::payable(entry).map(|c| c.spend).collect();
                let top = steps.last().copied().unwrap_or(0.0);
                let resource = entry.resource.as_deref().unwrap_or_default();
                let stock = known_stock(self.s).get(resource).copied();
                // Each step costs twice the one before.
                let doublings = (spend / top).log2();
                let above =
                    spend > top && (top == 0.0 || (doublings - doublings.round()).abs() < 1e-6);
                let why = match stock {
                    Some(stock) if spend > stock => format!(
                        "the spend is above the stock of {} {resource}",
                        round2(stock)
                    ),
                    _ if above => format!(
                        "the odds go up to {top}, what was affordable when they were computed"
                    ),
                    _ => "the slider has no such step".to_string(),
                };
                row["chance"] = json!(format!("not known: {why}"));
                if above {
                    // Whether it can be paid is said by the sums.
                    self.not_checked
                        .push(format!("{label}: the chance at {spend} {resource}: {why}."));
                } else {
                    let steps: Vec<String> = steps.iter().map(f64::to_string).collect();
                    self.problem(
                        Kind::NotPossible,
                        format!(
                            "{label}: {spend} is not a step in the odds. They have {}, up to what \
                             was affordable when they were computed.",
                            steps.join(", ")
                        ),
                    );
                }
            }
        }
        if item.spend.is_none() {
            row["spend_note"] = json!(NO_SPEND);
        }
        paid_in(spend)
    }

    /// A target that the odds do not have: a nation, if one has this name.
    fn place(&self, name: &str) -> Ref {
        let meant = target::meant(self.s, None, name).unwrap_or_else(|_| name.to_string());
        match find(&self.s.nations, &meant, |n| n.id, |n| &n.name) {
            Match::One(nation) => Ref {
                id: nation.id,
                name: nation.name.clone(),
            },
            _ => Ref {
                id: 0,
                name: name.to_string(),
            },
        }
    }

    /// What the assigned mission of a councilor took, from the open screen. Only if both
    /// files are about the same mission on the same target: the screen is newer.
    fn paid(&self, councilor: i64) -> Option<(String, f64)> {
        let member = self.team.iter().find(|m| m.record.id == councilor)?;
        let mut assigned = self.screen?.assigned_missions.iter();
        let mission = assigned.find(|m| m.councilor.id == councilor)?;
        is_shown(member, Some(mission)).then_some(())?;
        // Without a cost it took nothing.
        let resource = mission.resource.clone().unwrap_or_default();
        Some((resource, mission.spend.unwrap_or(0.0)))
    }

    /// Whether the rules give the mission on the open screen a fixed cost.
    fn has_fixed_cost(&self, councilor: i64) -> bool {
        let assigned = self.screen.map(|screen| screen.assigned_missions.iter());
        let mission = assigned.into_iter().flatten();
        let mut mission = mission.filter(|m| m.councilor.id == councilor);
        let record = mission.next().map(|m| (self.rules.mission)(&m.mission));
        record.is_some_and(|record| record.is_ok_and(|r| r["cost"]["value"].is_number()))
    }

    fn give_back(&mut self, councilor: &Ref, current: &str) {
        let member = self.team.iter().find(|m| m.record.id == councilor.id);
        let from_odds = match member.map(|m| refund(self.odds, m)) {
            Some(Refund::Known(refund)) => {
                Some(refund.map_or((String::new(), 0.0), |(r, a)| (r.to_string(), a)))
            }
            Some(Refund::Unknown(_)) | None => None,
        };
        let paid = self.paid(councilor.id);
        if let Some((resource, amount)) = &paid
            && from_odds.is_none()
            && *amount > 0.0
            && !self.has_fixed_cost(councilor.id)
        {
            *self.returned_by_screen.entry(resource.clone()).or_default() += amount;
        }
        match paid.or(from_odds) {
            Some((resource, amount)) if amount > 0.0 => {
                *self.returned.entry(resource).or_default() += amount;
            }
            Some(_) => {}
            None => self.not_checked.push(format!(
                "What {} gets back for {current}, which this plan replaces. It is counted as \
                 nothing, so more may be left than `left` says.",
                councilor.name
            )),
        }
    }

    /// The missions already assigned that stay. Outside the phase they are under way.
    fn kept(&mut self, planned: &[Planned]) -> Vec<AssignedTo> {
        let mut kept = Vec::new();
        for member in &self.team {
            let id = member.record.id;
            let replaced = planned.iter().any(|p| p.councilor == id);
            if (replaced && self.s.mission_phase_active) || member.record.current_mission.is_none()
            {
                continue;
            }
            let assigned =
                assigned_mission(self.s, self.odds, &self.team, member, self.rules.mission);
            kept.extend(assigned.map(|assigned| (id, assigned)));
        }
        for (id, assigned) in &kept {
            if assigned.data_name.is_none() {
                let name = self.name(*id);
                self.not_checked.push(format!(
                    "{name} has {}, which could not be looked up. If it gains a control point, the \
                     use of capacity here is too low.",
                    assigned.name
                ));
            }
        }
        let differs = |screen: &Screen| {
            screen.mission_phase.is_some()
                && self.s.mission_phase_active
                && self.team.iter().any(|m| {
                    let mut assigned = screen.assigned_missions.iter();
                    let shown = assigned.find(|a| a.councilor.id == m.record.id);
                    !is_shown(m, shown)
                })
        };
        if self.screen.is_some_and(differs) {
            self.not_checked.push(
                "The missions assigned in the last seconds: the open screen has others than the \
                 snapshot, whose stock and missions are used here. Ask again in about 10 seconds."
                    .to_string(),
            );
        }
        kept
    }

    fn name(&self, id: i64) -> String {
        let member = self.team.iter().find(|m| m.record.id == id);
        member.map_or("Someone", |m| m.name()).to_string()
    }

    /// The same mission twice on one target, those that stay included.
    fn same_target(&mut self, planned: &[Planned], kept: &[AssignedTo]) {
        type Same<'x> = Vec<(i64, &'x String, &'x Ref)>;
        let ours = planned
            .iter()
            .filter(|p| p.target.id != 0)
            .map(|p| (p.councilor, &p.mission, &p.mission_name, &p.target));
        let theirs = kept
            .iter()
            .filter(|_| self.s.mission_phase_active)
            .filter_map(|(id, a)| Some((*id, a.data_name.as_ref()?, &a.name, &a.target)));
        let mut on: Vec<(&String, Same)> = Vec::new();
        for (councilor, mission, name, target) in ours.chain(theirs) {
            let one = (councilor, name, target);
            let mut groups = on.iter_mut();
            match groups.find(|(m, same)| {
                *m == mission
                    && same
                        .iter()
                        .any(|(_, _, t)| same_target(&t.name, &target.name))
            }) {
                Some((_, same)) => same.push(one),
                None => on.push((mission, vec![one])),
            }
        }
        let (mut found, mut notes) = (Vec::new(), Vec::new());
        for (mission, who) in on.iter().filter(|(_, who)| who.len() > 1) {
            let (_, name, target) = who[0];
            let names: Vec<String> = who.iter().map(|(id, _, _)| self.name(*id)).collect();
            let text = format!("{name} on {} by {}", target.name, names.join(" and "));
            // Both by the rules in `primer.md`.
            let more = match mission.as_str() {
                "Advise" => Some(
                    "both count. For each attribute the best adviser counts in full, the second \
                     half, the third a third.",
                ),
                "Propaganda" => Some(
                    "each success moves opinion again, the second from where the first left it.",
                ),
                _ => None,
            };
            if let Some(more) = more {
                notes.push(format!("{text}: {more}"));
                continue;
            }
            if *mission != "GainInfluence" {
                found.push(format!(
                    "{text}: after one success, the second may gain nothing."
                ));
                continue;
            }
            // Each success takes one free point, so several fit in a nation with several.
            let mut nations = self.s.nations.iter();
            let nation = nations.find(|n| fold(&n.name) == fold(&target.name));
            let free = nation.map(|n| {
                let points = n.control_points.iter();
                points.filter(|p| p.faction.is_none()).count()
            });
            if let Some(free) = free.filter(|free| *free < who.len()) {
                found.push(format!(
                    "{text}: only {free} control point(s) there are free."
                ));
            }
        }
        self.notes.extend(notes);
        for text in found {
            self.problem(Kind::SameTarget, text);
        }
    }

    fn control_points(
        &mut self,
        planned: &[Planned],
        kept: &[AssignedTo],
        from_orgs: f64,
    ) -> Value {
        let ours = planned.iter().map(|p| (p.mission.as_str(), &p.target));
        let theirs = kept
            .iter()
            .filter_map(|(_, a)| Some((a.data_name.as_deref()?, &a.target)));
        let all: Vec<(&str, &Ref)> = ours.chain(theirs).collect();
        let (standing, mut fields) = control_points::after_all(self.s, &all);
        let number = |name: &str, fields: &Map<String, Value>| fields.get(name)?.as_f64();
        let capacity = number("capacity", &fields);
        for (use_of, cost) in [
            ("use_now", "total_influence_lost_a_month_now"),
            (
                "use_after_success",
                "total_influence_lost_a_month_after_success",
            ),
        ] {
            if let Some((used, capacity)) = number(use_of, &fields).zip(capacity) {
                let lost = control_points::influence_a_month(used, capacity);
                fields.insert(cost.into(), json!(round2(lost)));
            }
        }
        if from_orgs != 0.0 {
            fields.insert("capacity_from_orgs".into(), json!(round2(from_orgs)));
            fields.insert(
                "orgs_note".into(),
                json!(
                    "The orgs of the plan work, and count here, from the next assignment phase. All \
                     other numbers are without them."
                ),
            );
            if let Some(capacity) = capacity {
                let with_orgs = capacity + from_orgs;
                fields.insert("capacity_with_orgs".into(), json!(round2(with_orgs)));
                let used = number("use_after_success", &fields).or(number("use_now", &fields));
                if let Some(used) = used {
                    let lost = control_points::influence_a_month(used, with_orgs);
                    fields.insert(
                        "total_influence_lost_a_month_with_orgs".into(),
                        json!(round2(lost)),
                    );
                }
            }
        }
        fields.insert(
            "about".into(),
            json!("After success of every mission of the plan and of `kept_missions`."),
        );
        // A plan is not to blame for an excess that is there without it.
        let gains = planned
            .iter()
            .filter(|p| !p.keeps && control_points::gains_a_point(&p.mission))
            .any(|p| !control_points::already_mine(self.s, &p.mission, &p.target));
        if gains
            && standing != Standing::Fits
            && let Some(Value::String(warning)) = fields.remove("control_point_warning")
        {
            match standing {
                Standing::NotKnown => self.not_checked.push(warning),
                Standing::Fits | Standing::MayExceed | Standing::Exceeds => {
                    self.problem(Kind::OverLimit, warning)
                }
            }
        }
        let notes: BTreeSet<&str> = all
            .iter()
            .filter_map(|(mission, _)| control_points::note(mission))
            .collect();
        if !notes.is_empty() {
            fields.insert("notes".into(), json!(notes));
        }
        Value::Object(fields)
    }

    /// The rows, and the mission control that the launches use, if known for all.
    fn launches(&mut self, wanted: &[PlannedLaunch]) -> (Vec<Value>, Option<f64>) {
        let (mut rows, mut control) = (Vec::new(), Some(0.0));
        let mut taken = BTreeSet::new();
        for (i, item) in wanted.iter().enumerate() {
            let label = format!("launches[{i}] ({}, {})", item.kind, item.body.text());
            let launch = match launch(self.s, item) {
                Ok(launch) => launch,
                Err(why) => {
                    self.problem(Kind::NotPossible, format!("{label}: {why} Not counted."));
                    continue;
                }
            };
            // A second station has another orbit, and an outpost without a site no place yet.
            let once = launch.kind == LaunchKind::Probe || launch.site.is_some();
            if once && !taken.insert((launch.kind, launch.body, launch.site)) {
                self.problem(
                    Kind::SameTarget,
                    format!("{label}: the plan already has this launch. Not counted."),
                );
                continue;
            }
            for (resource, amount) in launch.cost {
                self.pay("launches", resource, *amount);
            }
            let mut row = json!({"kind": item.kind, "body": launch.body, "cost": launch.cost});
            if let Some(site) = launch.site {
                row["site"] = json!(site);
            }
            if let Some(days) = launch.days {
                row["days"] = json!(days);
            }
            if let Some(note) = launch.other_place {
                self.not_checked.push(format!(
                    "{label}: the price at its place. {note} Count with at least this much."
                ));
            }
            if launch.kind == LaunchKind::Outpost && !launch.is_free {
                self.standing.push(format!("{label}: {OUTPOST_NOTE}"));
            }
            let core = match launch.kind {
                LaunchKind::Outpost => Some("OutpostCore"),
                LaunchKind::Platform => Some("PlatformCore"),
                LaunchKind::Probe => None,
            };
            if let Some(core) = core {
                let used = (self.rules.module)(core)
                    .ok()
                    .and_then(|record| record["missionControl"].as_f64())
                    .map(|given| -given);
                match used {
                    Some(used) => row["mission_control"] = json!(used),
                    None => self
                        .not_checked
                        .push(format!("{label}: the mission control that it uses.")),
                }
                control = control.zip(used).map(|(sum, used)| sum + used);
            }
            rows.push(row);
        }
        (rows, control)
    }

    fn mission_control(&mut self, new: Option<f64>) -> Value {
        let me = player(self.s);
        let used = me.and_then(|f| f.mission_control_used);
        let capacity = me.and_then(|f| f.mission_control_capacity);
        let (Some(used), Some(capacity)) = (used, capacity) else {
            if new != Some(0.0) {
                self.cannot_tell.push(
                    "Whether mission control is enough: use or capacity is not known.".into(),
                );
            }
            return json!("not known");
        };
        let mut answer = json!({"capacity": capacity, "used": used});
        if let Some(new) = new {
            answer["added_by_launches"] = json!(new);
            answer["free_after"] = json!(capacity - used - new);
            if new > 0.0 && used + new > capacity {
                self.problem(
                    Kind::OverLimit,
                    format!(
                        "Mission control: the launches need {new}, and {} of {capacity} is free.",
                        (capacity - used).max(0.0)
                    ),
                );
            }
        }
        answer
    }

    fn investments(&mut self, wanted: &[PlannedInvestment]) -> Vec<Value> {
        let mut rows = Vec::new();
        // The points bought by nation, against the limit for all its priorities.
        let mut bought: BTreeMap<i64, f64> = BTreeMap::new();
        let mut bought_for: BTreeMap<(i64, &str), f64> = BTreeMap::new();
        for (i, item) in wanted.iter().enumerate() {
            let nation = item.nation.text();
            let label = format!("investments[{i}] ({nation}, {})", item.priority);
            let nation = match find(&self.s.nations, &nation, |n| n.id, |n| &n.name) {
                Match::One(nation) => nation,
                other => {
                    let why = not_one(other, "nation");
                    self.problem(Kind::NotPossible, format!("{label}: {why} Not counted."));
                    continue;
                }
            };
            if !item.amount.is_finite() || item.amount < 1.0 || item.amount.fract() != 0.0 {
                self.problem(
                    Kind::NotPossible,
                    format!(
                        "{label}: `amount` must be a whole number of investment points, 1 or \
                         more. Not counted."
                    ),
                );
                continue;
            }
            let Some(prices) = &nation.direct_investment else {
                self.cannot_tell.push(format!(
                    "{label}: the price, so it is not counted. It is exported only where you hold \
                     a control point. The nation screen shows it."
                ));
                continue;
            };
            let price = match find(prices, &item.priority, |_| i64::MIN, |p| &p.priority) {
                Match::One(price) => price,
                _ => {
                    let names: Vec<&str> = prices.iter().map(|p| p.priority.as_str()).collect();
                    self.problem(
                        Kind::NotPossible,
                        format!(
                            "{label}: you cannot invest in that there. It has {}. Not counted.",
                            names.join(", ")
                        ),
                    );
                    continue;
                }
            };
            let sum = bought.entry(nation.id).or_default();
            *sum += item.amount;
            let sum = *sum;
            let of_this = bought_for.entry((nation.id, &price.priority)).or_default();
            *of_this += item.amount;
            let of_this = *of_this;
            let can_buy = price.can_buy as f64;
            // Without the limit of the nation, that of the priority stands for it.
            let left = nation.direct_investment_left.map_or(can_buy, |x| x as f64);
            if of_this > can_buy {
                self.problem(
                    Kind::NotPossible,
                    format!(
                        "{label}: the plan buys {of_this} for {} here, and only {can_buy} can be \
                         bought now.",
                        price.priority
                    ),
                );
            } else if sum > left {
                self.problem(
                    Kind::NotPossible,
                    format!(
                        "{label}: the plan buys {sum} in this nation, and {left} is left this year."
                    ),
                );
            }
            let mut cost = Map::new();
            for (resource, each) in &price.cost {
                self.pay("investments", resource, each * item.amount);
                *self.rounding.entry(resource.clone()).or_default() +=
                    rounding(*each) * item.amount;
                cost.insert(resource.clone(), json!(round2(each * item.amount)));
            }
            rows.push(json!({
                "nation": nation.name,
                "priority": price.priority,
                "points": item.amount,
                "cost": cost,
                "note": "From the rounded price on the screen.",
            }));
        }
        rows
    }

    fn orgs(&mut self, wanted: &[PlannedOrg]) -> Orgs {
        let (mut rows, mut gives) = (Vec::new(), Vec::new());
        let mut given: Vec<(i64, &Org)> = Vec::new();
        let (mut taken, mut receivers) = (BTreeSet::new(), BTreeMap::<i64, usize>::new());
        let Some(orgs) = &self.s.orgs else {
            if !wanted.is_empty() {
                self.not_checked
                    .push("The orgs: the mod did not write them.".to_string());
            }
            return Orgs {
                rows,
                gives,
                capacity: 0.0,
            };
        };
        for (i, item) in wanted.iter().enumerate() {
            let label = format!("orgs[{i}] ({})", item.org.text());
            let org: &Org = match find(orgs, &item.org.text(), |o| o.id, |o| &o.name) {
                Match::One(org) => org,
                other => {
                    let why = not_one(other, "org");
                    self.problem(Kind::NotPossible, format!("{label}: {why} Not counted."));
                    continue;
                }
            };
            let councilor = match find_councilor(self.s, &item.councilor.text()) {
                Ok(councilor) => councilor,
                Err(why) => {
                    self.problem(Kind::NotTheirs, format!("{label}: {why} Not counted."));
                    continue;
                }
            };
            if !taken.insert(org.id) {
                self.problem(
                    Kind::UsedTwice,
                    format!("{label}: the plan already gives it to someone. Not counted."),
                );
                continue;
            }
            let Some(cost) = &org.cost else {
                let owner = org.councilor.as_ref().map_or("A councilor", |c| &c.name);
                self.not_checked.push(format!(
                    "{label}: {owner} has it. What moving it costs is not exported."
                ));
                continue;
            };
            if org.can_take.is_none() {
                self.not_checked
                    .push(format!("{label}: whether {} can take it.", councilor.name));
            }
            if let Some(able) = &org.can_take
                && able.iter().all(|c| c.id != councilor.id)
            {
                let able: Vec<&str> = able.iter().map(|c| c.name.as_str()).collect();
                let able = match able[..] {
                    [] => "Nobody can now.".to_string(),
                    _ => format!("These can: {}.", able.join(", ")),
                };
                self.problem(
                    Kind::NotTheirs,
                    format!("{label}: {} cannot take it now. {able}", councilor.name),
                );
            }
            for (resource, amount) in cost {
                self.pay("orgs", resource, *amount);
            }
            for mission in org.missions.iter().flatten() {
                gives.push((councilor.id, mission.clone(), org.name.clone()));
            }
            given.push((councilor.id, org));
            let count = receivers.entry(councilor.id).or_default();
            *count += 1;
            if *count == 2 {
                self.not_checked.push(format!(
                    "Whether {} has room for all orgs of this plan together: each was checked alone.",
                    councilor.name
                ));
            }
            rows.push(json!({
                "org": org.name,
                "councilor": councilor.name,
                "cost": cost,
                "monthly_income": org.monthly_income,
                "attributes": org.attributes,
            }));
        }
        let capacity = self.capacity_of(&given);
        if rows
            .iter()
            .any(|row| row["monthly_income"].get("MissionControl").is_some())
        {
            self.not_checked
                .push("The mission control of the orgs is not counted.".to_string());
        }
        Orgs {
            rows,
            gives,
            capacity,
        }
    }

    /// What these orgs, each with the councilor who gets it, add to the control point capacity.
    fn capacity_of(&mut self, given: &[(i64, &Org)]) -> f64 {
        let mut added: BTreeMap<(i64, &str), f64> = BTreeMap::new();
        for (councilor, org) in given {
            if org.attributes.is_none() {
                self.not_checked.push(format!(
                    "What {} adds to the control point capacity: its attributes are not known.",
                    org.name
                ));
            }
            for (name, x) in org.attributes.iter().flatten() {
                if orgs::FOR_CAPACITY.contains(&name.as_str()) && *x != 0.0 {
                    *added.entry((*councilor, name.as_str())).or_default() += x;
                }
            }
        }
        let mut capacity = 0.0;
        for ((councilor, name), more) in added {
            let of = self.s.councilors.iter().find(|c| c.id == councilor);
            let now = of.and_then(|c| c.attributes.as_ref()?.get(name).copied());
            match now {
                Some(now) => capacity += more.min((orgs::MOST_OF_ONE - now).max(0.0)),
                None => self.not_checked.push(format!(
                    "What {name} {more:+} of an org adds to the control point capacity: that of the \
                     councilor is not known, and it stops at 25."
                )),
            }
        }
        capacity
    }

    /// What the plan does to each stock that it touches.
    fn resources(&mut self) -> Value {
        let stock = known_stock(self.s);
        let names: BTreeSet<&String> = self.costs.keys().chain(self.returned.keys()).collect();
        let none = BTreeMap::new();
        let mut rows = Map::new();
        let (mut problems, mut not_checked) = (Vec::new(), Vec::new());
        for name in names {
            let parts = self.costs.get(name).unwrap_or(&none);
            let cost: f64 = parts.values().sum();
            let returned = self.returned.get(name).copied().unwrap_or(0.0);
            let Some(stock) = stock.get(name).copied() else {
                if cost > 0.0 {
                    not_checked.push(format!(
                        "Whether you can pay {} {name}: the stock is not known.",
                        round2(cost)
                    ));
                }
                continue;
            };
            let left = stock + returned - cost;
            let mut row = json!({
                "stock": round2(stock),
                "cost": round2(cost),
                "left": round2(left),
            });
            if parts.len() > 1 {
                let parts = parts.iter().map(|(part, x)| (*part, round2(*x)));
                row["cost_of"] = json!(parts.collect::<BTreeMap<_, _>>());
            }
            if returned > 0.0 {
                row["returned_by_replacing"] = json!(round2(returned));
            }
            let off = match self.rounding.get(name).copied().unwrap_or(0.0) {
                off if off > 0.0 => off + rounding(stock),
                _ => 0.0,
            };
            if left.abs() < off {
                not_checked.push(format!(
                    "Whether the {name} is enough: the screen rounds prices from 1,000, so what is \
                     left can be up to {} more or less than {}.",
                    round2(off),
                    round2(left)
                ));
            } else if left < -1e-6 {
                problems.push(format!(
                    "Cannot pay: {} {name} is needed, and {} is there{}. {}",
                    round2(cost),
                    round2(stock + returned),
                    if returned > 0.0 {
                        " after replacing missions"
                    } else {
                        ""
                    },
                    when(self.s, name, cost - returned)
                ));
            } else if returned > 0.0 && cost > stock {
                row["order"] = json!("Assign the missions that replace others first.");
            }
            let by_screen = self.returned_by_screen.get(name).copied();
            if let Some(by_screen) = by_screen.filter(|_| cost > stock) {
                not_checked.push(format!(
                    "Whether the {name} is enough: it needs the {} that replacing gives back. That is the \
                     spend on the open screen. If it was changed after the snapshot was written, the \
                     stock here is still the old one. Ask again in about 10 seconds.",
                    round2(by_screen)
                ));
            }
            rows.insert(name.clone(), row);
        }
        for text in problems {
            self.problem(Kind::CannotPay, text);
        }
        self.cannot_tell.extend(not_checked);
        Value::Object(rows)
    }
}

/// When the stock of one resource covers `cost`, at the present income.
fn when(s: &Snapshot, resource: &str, cost: f64) -> String {
    let question = json!({"costs": {resource: cost}});
    let answer = question.as_object().map(|question| forecast(s, question));
    let Some(Ok(answer)) = answer else {
        return "When it is enough is not known.".to_string();
    };
    let afford = &answer["afford"];
    match (afford["when"].as_str(), afford["date"].as_str()) {
        (_, Some(date)) => format!("Enough at the present income: {date}."),
        (Some("never"), None) => "At the present income it is never enough.".to_string(),
        _ => "When it is enough is not known.".to_string(),
    }
}

struct Launching<'a> {
    kind: LaunchKind,
    body: &'a str,
    site: Option<&'a str>,
    cost: &'a BTreeMap<String, f64>,
    days: Option<f64>,
    /// The site is known to be free, or that for which the price is.
    is_free: bool,
    /// Why the price may be for another place than that of the plan.
    other_place: Option<String>,
}

/// What a launch costs, or why it is not possible.
fn launch<'a>(s: &'a Snapshot, item: &PlannedLaunch) -> Result<Launching<'a>, String> {
    let kind = LaunchKind::try_from(item.kind.as_str())
        .map_err(|_| "`kind` must be probe, outpost or platform.")?;
    let bodies = s
        .space_bodies
        .as_ref()
        .ok_or("The mod did not write the bodies in space.")?;
    let name = item.body.text();
    let name = crate::space_bodies::name_in_game(&name);
    let body: &SpaceBody = match find(bodies, name, |b| b.id, |b| &b.name) {
        Match::One(body) => body,
        other => return Err(not_one(other, "body")),
    };
    let Some(launches) = &body.launches else {
        return Err("What can be launched there is not known.".to_string());
    };
    let Some(launch) = launches.iter().find(|l| l.kind == kind) else {
        use SpaceBodySurvey::{Done, FleetSurveying, None, ProbeOnItsWay};
        return Err(match (kind, body.survey) {
            (LaunchKind::Probe, Done) => "It is already surveyed.".to_string(),
            (LaunchKind::Probe, ProbeOnItsWay | FleetSurveying) => {
                "A survey is already under way.".to_string()
            }
            (LaunchKind::Outpost, ProbeOnItsWay | FleetSurveying | None) => {
                "A base needs your own finished survey first.".to_string()
            }
            (LaunchKind::Probe, None) | (LaunchKind::Outpost, Done) | (LaunchKind::Platform, _) => {
                format!("The game does not offer to launch a {kind} there now.")
            }
        });
    };
    let cheapest = match &launch.to {
        Some(to) => format!("The price is for {to}, which needs the least Boost."),
        None => "The price is for the place that needs the least Boost.".to_string(),
    };
    let mut launching = Launching {
        kind,
        body: &body.name,
        site: None,
        cost: &launch.cost,
        days: launch.days,
        // A file without `free` cannot say it, and the price could be for a site with a hidden base.
        is_free: body.sites.iter().all(|site| is_free(site).is_some()),
        other_place: None,
    };
    match (&item.site, kind) {
        (Some(site), LaunchKind::Outpost) => {
            let site = match find(&body.sites, site, |_| i64::MIN, |site| &site.site) {
                Match::One(site) => site,
                _ => {
                    let names: Vec<&str> = body.sites.iter().map(|x| x.site.as_str()).collect();
                    return Err(format!(
                        "No single site there fits \"{site}\". Its sites: {}.",
                        names.join(", ")
                    ));
                }
            };
            if let Some(base) = &site.base {
                return Err(format!("{} already stands on {}.", base.name, site.site));
            }
            if is_free(site) == Some(false) {
                return Err(format!(
                    "{} is taken, by a base that you know nothing else about.",
                    site.site
                ));
            }
            launching.site = Some(&site.site);
            launching.is_free = is_free(site) == Some(true);
            if let Some(price) = &site.outpost {
                launching.cost = &price.cost;
                launching.days = price.days;
            } else if launch.to.as_ref() != Some(&site.site) {
                launching.other_place =
                    Some(format!("{cheapest} That of {} is not known.", site.site));
            }
        }
        (None, LaunchKind::Outpost) => {
            launching.other_place = Some(format!("No site given. {cheapest}"));
        }
        (_, LaunchKind::Platform) => launching.other_place = Some(cheapest),
        (_, LaunchKind::Probe) => {}
    }
    Ok(launching)
}

fn kept_rows(team: &[Member], kept: &[AssignedTo]) -> Vec<Value> {
    kept.iter()
        .map(|(id, assigned)| {
            let member = team.iter().find(|m| m.record.id == *id);
            json!({
                "councilor": member.map(|m| m.name()),
                "mission": assigned.name,
                "target": assigned.target.name,
            })
        })
        .collect()
}

/// Whether the open screen shows the mission and target that the snapshot has for `member`.
fn is_shown(member: &Member, shown: Option<&AssignedMission>) -> bool {
    let Some(shown) = shown else {
        return member.current.is_none();
    };
    let target = shown.target.as_ref().map(|t| t.name.as_str());
    member.current == Some(&shown.mission_name)
        && match (target, member.record.mission_target.as_deref()) {
            (Some(shown), Some(target)) => same_target(shown, target),
            (shown, target) => shown.is_none() && target.is_none(),
        }
}

/// Why a name did not find exactly one record.
pub(crate) fn not_one<T>(found: Match<T>, what: &str) -> String {
    match found {
        Match::One(_) => String::new(),
        Match::Many(names) => format!("Several match: {}.", names.join(", ")),
        Match::None(close) if close.is_empty() => format!("There is no such {what}."),
        Match::None(close) => format!("There is no such {what}. Close: {}.", close.join(", ")),
    }
}

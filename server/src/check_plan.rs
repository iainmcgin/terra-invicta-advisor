//! `check_plan`: adds up everything in a plan and says what is wrong with it.
//!
//! No judgement of whether the plan is good. An item with a wrong name is a problem of
//! that item and is left out of the sums; the rest is still checked.

mod assignments;
mod launches;
mod purchases;
mod request;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

use rmcp::model::JsonObject;
use serde_json::{Map, Value, json};

use crate::contract::{Odds, Screen, Snapshot};
use crate::missions::{Member, known_stock, team};
use crate::names::Match;
use crate::odds::date_warning;
use crate::rounding::round2;
use assignments::kept_rows;
use launches::when;
use request::parse;
pub(crate) use request::schema;

pub(crate) const DESCRIPTION: &str = "Checks a whole plan before you give it: pass ALL missions, launches, direct investments and orgs. `problems`: cannot pay, a councilor used twice or without the \
    mission, a target that is not possible, two of the same on one target, mission control or \
    control point capacity exceeded. An item with a wrong name is left out of the sums. \
    `kept_missions`, assigned in this phase and not replaced, count for control points and are \
    already paid. `not_checked` names what could not be checked: tell the player. No problem \
    found does not mean that the plan is good.";

/// `AssignCouncilorToMission.Execute`: see `missions::Refund`.
const STOCK_NOTE: &str = "The game takes a mission's cost when it is assigned, so `stock` is already \
    less by the missions assigned in this phase, and they are not counted again.";

/// Half of what the last digit shown stands for. From 1,000 the screens round to a tenth of a
/// thousand, a million and so on: `ScreenValues.Stock` in the mod.
fn rounding(shown: f64) -> f64 {
    let units = [1e12, 1e9, 1e6, 1e3];
    let unit = units.into_iter().find(|unit| shown.abs() >= *unit);
    unit.map_or(0.0, |unit| unit / 20.0)
}

/// What a line of `problems` is about, the worst first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    CannotPay,
    UsedTwice,
    NotTheirs,
    NotPossible,
    SameTarget,
    OverLimit,
}

/// The game's rules files, as far as the player can see them.
pub(crate) struct Rules<'a> {
    pub mission: &'a dyn Fn(&str) -> Result<Value, String>,
    pub module: &'a dyn Fn(&str) -> Result<Value, String>,
}

/// `odds` is the reason if no odds can be used.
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
    let mut check = Check::new(s, odds, why_no_odds.is_none(), screen, rules);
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
        "result": result(problems.len(), not_checked.len()),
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

fn result(problems: usize, not_checked: usize) -> String {
    match (problems, not_checked) {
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
    }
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

struct Check<'a> {
    s: &'a Snapshot,
    odds: &'a Odds,
    has_odds: bool,
    screen: Option<&'a Screen>,
    rules: &'a Rules<'a>,
    team: Vec<Member<'a>>,
    problems: Vec<(Kind, String)>,
    /// The first lines of `not_checked` in the answer: whether a resource is enough.
    cannot_tell: Vec<String>,
    not_checked: Vec<String>,
    /// The last lines of `not_checked` in the answer: those that every plan of a kind has.
    standing: Vec<String>,
    /// Facts about the plan that are neither a problem nor open.
    notes: Vec<String>,
    /// By resource, how far the cost can be off because prices were rounded.
    rounding: BTreeMap<String, f64>,
    /// By resource, then by the part of the plan.
    costs: BTreeMap<String, BTreeMap<&'static str, f64>>,
    /// By resource, what comes back from the missions that the plan replaces.
    returned: BTreeMap<String, f64>,
    /// The part of `returned` that is a chosen spend, which only the open screen shows.
    returned_by_screen: BTreeMap<String, f64>,
}

/// Why an item of the plan is left out of the sums.
type Dropped = (Kind, String);

impl<'a> Check<'a> {
    fn new(
        s: &'a Snapshot,
        odds: &'a Odds,
        has_odds: bool,
        screen: Option<&'a Screen>,
        rules: &'a Rules<'a>,
    ) -> Self {
        Self {
            s,
            odds,
            has_odds,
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
        }
    }

    fn drop_item(&mut self, label: &str, (kind, why): Dropped) {
        self.problem(kind, format!("{label}: {why} Not counted."));
    }

    fn problem(&mut self, kind: Kind, text: String) {
        self.problems.push((kind, text));
    }

    fn pay(&mut self, part: &'static str, resource: &str, amount: f64) {
        if amount > 0.0 {
            let parts = self.costs.entry(resource.to_string()).or_default();
            *parts.entry(part).or_default() += amount;
        }
    }

    /// What the plan does to each stock that it touches.
    fn resources(&mut self) -> Value {
        let stock = known_stock(self.s);
        let names = self.costs.keys().chain(self.returned.keys());
        let names: BTreeSet<String> = names.cloned().collect();
        let none = BTreeMap::new();
        let mut rows = Map::new();
        for name in names {
            let parts = self.costs.get(&name).unwrap_or(&none);
            let cost: f64 = parts.values().sum();
            let returned = self.returned.get(&name).copied().unwrap_or(0.0);
            let Some(stock) = stock.get(&name).copied() else {
                if cost > 0.0 {
                    self.cannot_tell.push(format!(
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
            let off = match self.rounding.get(&name).copied().unwrap_or(0.0) {
                off if off > 0.0 => off + rounding(stock),
                _ => 0.0,
            };
            if left.abs() < off {
                self.cannot_tell.push(format!(
                    "Whether the {name} is enough: the screen rounds prices from 1,000, so what is \
                     left can be up to {} more or less than {}.",
                    round2(off),
                    round2(left)
                ));
            } else if left < -1e-6 {
                let after = if returned > 0.0 {
                    " after replacing missions"
                } else {
                    ""
                };
                let text = format!(
                    "Cannot pay: {} {name} is needed, and {} is there{after}. {}",
                    round2(cost),
                    round2(stock + returned),
                    when(self.s, &name, cost - returned)
                );
                self.problem(Kind::CannotPay, text);
            } else if returned > 0.0 && cost > stock {
                row["order"] = json!("Assign the missions that replace others first.");
            }
            let by_screen = self.returned_by_screen.get(&name).copied();
            if let Some(by_screen) = by_screen.filter(|_| cost > stock) {
                self.cannot_tell.push(format!(
                    "Whether the {name} is enough: it needs the {} that replacing gives back. That is the \
                     spend on the open screen. If it was changed after the snapshot was written, the \
                     stock here is still the old one. Ask again in about 10 seconds.",
                    round2(by_screen)
                ));
            }
            rows.insert(name, row);
        }
        Value::Object(rows)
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

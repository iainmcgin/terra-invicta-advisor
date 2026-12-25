//! `nation_potential`: what it takes to raise a nation to a useful contribution.

mod plan;
mod single;
mod table;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use rmcp::model::JsonObject;
use serde_json::{Map, Value, json};

use crate::campaign::player;
use crate::contract::{Nation, Snapshot};
use crate::control_points::{self, is_mine};
use crate::nation_value::{arguments, influence_income, named, or_not_known};
use crate::priorities::Priorities;
use crate::rounding::{round2, round4};
use plan::{Each, Plan, hidden, returns};
use single::{best_held, one};
use table::table;

pub(crate) const DESCRIPTION: &str = "How many investment points and months a `goal` takes in a nation, with what taking its \
    points gives at once. With `nation`: also the price by direct investment. Without: where it \
    is quickest, and small nations. `columns` names the values in each row; null: none. \
    `extra_influence_lost_a_month`: what taking all its points costs on top of today's loss. \
    `one_more_point`: where ONE more point brings the most now. It assumes that the player holds \
    ALL control points there, all on this one priority: first find out what taking them costs \
    (`plan_missions`), and compare with `best_you_hold`, the best nation with the points held \
    now. Founding a missing space program is included.";

const GOALS: [&str; 4] = ["boost", "money", "research", "military"];

/// Far above what any nation can give, and small enough to count with.
const MOST_TARGET: f64 = 10_000.0;
/// A nation that needs longer is only counted.
const LONGEST: f64 = 120.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Goal {
    Boost,
    Money,
    Research,
    Military,
}

impl Goal {
    fn read(given: &Value) -> Result<Self, String> {
        match given.as_str() {
            Some("boost") => Ok(Self::Boost),
            Some("money") => Ok(Self::Money),
            Some("research") => Ok(Self::Research),
            Some("military") => Ok(Self::Military),
            _ => Err(format!("`goal` must be one of {}.", GOALS.join(", "))),
        }
    }

    fn unit(self) -> &'static str {
        match self {
            Self::Boost => "more Boost a month",
            Self::Money => "more Money a month",
            Self::Research => "more Research a month",
            Self::Military => "more armies",
        }
    }

    fn priority(self) -> &'static str {
        match self {
            Self::Boost => "Boost",
            Self::Money => "Funding",
            Self::Research => "Knowledge",
            Self::Military => "Build Army",
        }
    }

    /// If neither `target` nor `months` is given. Only a start, and the answer says so.
    fn usual_target(self) -> f64 {
        match self {
            Self::Boost => 0.5,
            Self::Money => 20.0,
            Self::Research => 10.0,
            Self::Military => 1.0,
        }
    }

    fn rule(self) -> &'static str {
        match self {
            Self::Boost => {
                "Boost: most near the equator. New Boost nearly always goes to a region that \
                 already has a launch facility, which need not be the best one."
            }
            Self::Money => {
                "Money: Funding priorities stop at the nation's limit, which grows with its GDP."
            }
            Self::Research => {
                "Research: only the Knowledge priority, by a formula from the game's code, not checked \
                 in play. No change of cohesion, unrest or GDP is counted."
            }
            Self::Military => {
                "Military: whoever holds the executive commands the armies. Not known here: \
                 neighbours, and whether the nation has the population and free regions for one more \
                 army. `navies_max` 0 means no coast, no military or too few control points. The \
                 position is not judged: look at the map."
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Aim {
    Target(f64),
    Months(f64),
}

pub(crate) fn schema() -> JsonObject {
    let schema = json!({
        "type": "object",
        "properties": {
            "goal": {
                "type": "string",
                "enum": GOALS,
                "description": "What the nation should give.",
            },
            "nation": {
                "type": "string",
                "description": "Its name or id.",
            },
            "target": {
                "type": "number",
                "exclusiveMinimum": 0,
                "maximum": MOST_TARGET,
                "description": "How much MORE a month the player wants to receive, or how many more \
                    armies. Default: 0.5 Boost, 20 Money, 10 Research, 1 army.",
            },
            "months": {
                "type": "number",
                "exclusiveMinimum": 0,
                "maximum": LONGEST,
                "description": "Instead of `target`: what this many months give.",
            },
        },
        "required": ["goal"],
        "additionalProperties": false,
    });
    schema.as_object().cloned().unwrap_or_default()
}

/// `priorities` is the reason if the game's files cannot be read.
pub(crate) fn nation_potential(
    s: &Snapshot,
    given: &JsonObject,
    priorities: &Result<Priorities, String>,
) -> Result<Value, String> {
    let known = ["goal", "nation", "target", "months"];
    let given = arguments("nation_potential", given, &known)?;
    let goal = Goal::read(given.get("goal").copied().unwrap_or(&Value::Null))?;
    let number = |name: &str, most: f64| match given.get(name) {
        None => Ok(None),
        Some(value) => match value.as_f64() {
            Some(x) if x > 0.0 && x <= most => Ok(Some(x)),
            _ => Err(format!("`{name}` must be more than 0, up to {most}.")),
        },
    };
    let aim = match (number("target", MOST_TARGET)?, number("months", LONGEST)?) {
        (Some(_), Some(_)) => return Err("Pass `target` or `months`, not both.".to_string()),
        (Some(target), None) => Aim::Target(target),
        (None, Some(months)) => Aim::Months(months),
        (None, None) => Aim::Target(goal.usual_target()),
    };
    let rules = priorities.as_ref().map_err(|why| {
        format!(
            "What a priority costs and gives is in the game's files, which cannot be read: {why}"
        )
    })?;

    let asked = match aim {
        Aim::Target(target) if given.contains_key("target") => {
            format!("{target} {} for the player", goal.unit())
        }
        Aim::Target(target) => format!(
            "{target} {} for the player. This is only the default: pass `target` for \
             another, or `months`.",
            goal.unit()
        ),
        Aim::Months(months) => format!("what {months} months give, in {}", goal.unit()),
    };
    let mut answer = Map::new();
    answer.insert("question".into(), json!(asked));
    answer.insert("control_point_budget".into(), control_points::budget(s));
    let income = influence_income(s);
    answer.insert("influence_income_month".into(), or_not_known(income));
    let mut not_known: Vec<String> = Vec::new();
    match given.get("nation") {
        Some(nation) => {
            let nation = named(s, nation)?;
            let row = one(s, nation, goal, aim, rules, &mut not_known);
            answer.insert("nation".into(), row);
            if goal == Goal::Boost {
                not_known.extend(rules.boost_problem(&[nation]));
            }
        }
        None => {
            table(s, goal, aim, rules, &mut answer, &mut not_known);
            if goal == Goal::Boost {
                let all: Vec<&Nation> = s.nations.iter().collect();
                not_known.extend(rules.boost_problem(&all));
            }
        }
    }
    answer.insert("best_you_hold".into(), best_held(s, goal, aim, rules));
    if !not_known.is_empty() {
        answer.insert("not_known".into(), json!(not_known));
    }
    answer.insert(
        "assumes".into(),
        json!([
            "The player holds all control points there, and all spend everything on this priority. \
             `best_you_hold`: only the points held now.",
            "`taking_all_points_adds_at_once` counts towards the target: months 0 needs no \
             investment. `returns_when_your_disabled_points_recover` does not count.",
            "`extra_influence_lost_a_month` comes on top of today's loss, which is already in \
             `influence_income_month`. Two nations together cost more than the sum.",
            "Investment points stay as they are; unrest above 2 lowers them. Not counted: bonuses from orgs, \
             councilors, habs and techs, which make it quicker. Costs are those of the default settings.",
            goal.rule(),
        ]),
    );
    Ok(Value::Object(answer))
}

/// Where a nation stands with the player's control point capacity.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Capacity {
    Fits,
    Above,
    NotKnown,
}

/// What taking all points of a nation would use and cost.
struct Taking {
    /// More than the player uses now. A disabled point uses capacity only after it recovers.
    needed: Option<f64>,
    /// Influence a month, more than now.
    lost: Option<f64>,
    /// With the use of all disabled points of the player after they recover.
    capacity: Capacity,
    /// It fits only until they do.
    for_now: bool,
}

fn taking(s: &Snapshot, nation: &Nation) -> Taking {
    let points = nation.control_points.iter();
    let missing = points
        .filter(|p| !is_mine(s, p) || p.benefits_disabled)
        .count();
    let needed = match missing {
        0 => Some(0.0),
        _ => nation.control_point_cost.map(|cost| cost * missing as f64),
    };
    let me = player(s);
    let used = me.and_then(|f| f.control_point_use);
    let limit = me.and_then(|f| f.control_point_capacity);
    match (needed, used, limit) {
        (Some(needed), Some(used), Some(limit)) => {
            let cost = |used| control_points::influence_a_month(used, limit);
            let own = nation.control_points.iter();
            let own = own.filter(|p| is_mine(s, p) && p.benefits_disabled).count();
            // Those of this nation are in `needed` already.
            let own = nation.control_point_cost.unwrap_or(0.0) * own as f64;
            let others = control_points::use_of_disabled(s).map(|all| (all - own).max(0.0));
            let now = needed == 0.0 || used + needed <= limit;
            let later =
                others.map(|others| needed == 0.0 || used + needed + others <= limit + 1e-6);
            Taking {
                needed: Some(needed),
                lost: Some(cost(used + needed) - cost(used)),
                capacity: match (now, later) {
                    (false, _) | (_, Some(false)) => Capacity::Above,
                    (_, Some(true)) => Capacity::Fits,
                    (_, None) => Capacity::NotKnown,
                },
                for_now: now && later == Some(false),
            }
        }
        _ => Taking {
            needed,
            lost: None,
            capacity: Capacity::NotKnown,
            for_now: false,
        },
    }
}

/// What both the table and the answer for one nation have.
fn basics(s: &Snapshot, nation: &Nation, goal: Goal) -> Map<String, Value> {
    let all = nation.control_points.len();
    let mut held: BTreeMap<&str, usize> = BTreeMap::new();
    for point in &nation.control_points {
        let holder = match &point.faction {
            Some(_) if is_mine(s, point) => "you",
            Some(faction) => faction.name.as_str(),
            None => "nobody",
        };
        *held.entry(holder).or_default() += 1;
    }
    let mut row = Map::new();
    row.insert("name".into(), json!(nation.name));
    row.insert("control_points_held_by".into(), json!(held));
    let capacity = nation.control_point_cost.map(|cost| cost * all as f64);
    row.insert("capacity_for_all_points".into(), or_not_known(capacity));
    let taking = taking(s, nation);
    row.insert("capacity_still_needed".into(), or_not_known(taking.needed));
    row.insert(
        "extra_influence_lost_a_month".into(),
        or_not_known(taking.lost),
    );
    if taking.for_now {
        row.insert(
            "capacity_note".into(),
            json!(
                "Fits only until the player's disabled points recover, and then costs Influence too: \
                 see `use_after_disabled_points_recover`."
            ),
        );
    }
    if let Some(more) = returns(s, nation, goal) {
        row.insert(
            "returns_when_your_disabled_points_recover".into(),
            json!(round4(more)),
        );
    }
    row.insert("unrest".into(), json!(round2(nation.unrest)));
    let points = nation.investment_points_month;
    row.insert("investment_points_month".into(), or_not_known(points));
    match goal {
        Goal::Boost => {
            if let Some(program) = nation.space_program {
                row.insert("space_program".into(), json!(program));
            }
        }
        Goal::Money => {}
        Goal::Research => {
            row.insert("education".into(), json!(round2(nation.education)));
            row.insert("cohesion".into(), json!(round2(nation.cohesion)));
        }
        Goal::Military => {
            row.insert("armies".into(), json!(nation.armies));
            let tech = nation.military_tech.map(round2);
            let tech = match tech {
                Some(tech) => json!(tech),
                None if hidden(nation, "military_tech") => json!("not known"),
                None => json!("no military"),
            };
            row.insert("military_tech".into(), tech);
            if let Some(navies) = nation.navies {
                row.insert("navies".into(), json!(navies));
            }
            if let Some(most) = nation.navies_max {
                row.insert("navies_max".into(), json!(most));
            }
            row.insert("nuclear_weapons".into(), json!(nation.nuclear_weapons));
            if !nation.wars.is_empty() {
                let wars = nation.wars.iter().map(|w| w.name.as_str());
                row.insert("at_war_with".into(), wars.collect());
            }
        }
    }
    row
}

const AT_ONCE: &str = "taking_all_points_adds_at_once";

fn at_once_shown(plan: &Plan) -> Value {
    let amount = plan.at_once.map(round4);
    amount.map_or(json!("not known"), |amount| json!(amount))
}

fn result(plan: &Plan, aim: Aim) -> Map<String, Value> {
    let mut row = Map::new();
    let gain = |x: f64| json!(round4(x));
    match aim {
        Aim::Target(target) => {
            let Some(points) = plan.points_for(target, false) else {
                match &plan.each {
                    Each::Same { at_most, .. } => {
                        row.insert("months".into(), json!("cannot reach it"));
                        let most = plan.at_once.unwrap_or(0.0) + at_most;
                        row.insert("most_it_can_add_for_you".into(), gain(most));
                    }
                    Each::Rising(sums) => {
                        let months = format!("more than {LONGEST}");
                        row.insert("months".into(), json!(months));
                        let most = sums.last().copied().unwrap_or(0.0);
                        let most = gain(plan.at_once.unwrap_or(0.0) + most);
                        row.insert(format!("adds_for_you_in_{LONGEST}_months"), most);
                    }
                }
                return row;
            };
            row.insert("investment_points".into(), json!(round2(points)));
            row.insert(
                "months".into(),
                or_not_known(plan.months_for(target, false)),
            );
            if plan.has_worst() {
                let months = plan.months_for(target, true);
                row.insert("months_if_in_its_worst_region".into(), or_not_known(months));
            }
        }
        Aim::Months(months) => {
            let points = round2(plan.points_a_month * months);
            row.insert("investment_points".into(), json!(points));
            row.insert("adds_for_you".into(), gain(plan.after(months, false)));
            if plan.has_worst() {
                row.insert(
                    "adds_if_in_its_worst_region".into(),
                    gain(plan.after(months, true)),
                );
            }
        }
    }
    row
}

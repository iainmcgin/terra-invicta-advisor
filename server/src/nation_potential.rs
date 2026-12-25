//! `nation_potential`: what it takes to raise a nation to a useful contribution.

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

use rmcp::model::JsonObject;
use serde_json::{Map, Value, json};

use crate::campaign::player;
use crate::contract::{Nation, Snapshot};
use crate::control_points::{self, is_mine};
use crate::nation_value::{
    arguments, influence_income, influence_of_one_point, mine, named, or_not_known,
    sharing_not_known,
};
use crate::priorities::{
    FROM_A_NEW_PROGRAM, Priorities, funding_limit_month, progress, research_by_rule,
};
use crate::rounding::{round2, round4};
use crate::shares::{self, Holding, Pooled, after_sharing, made, of_amount, of_one_more};

pub(crate) const DESCRIPTION: &str = "How many investment points and months a `goal` takes in a nation, with what taking its \
    points gives at once. With `nation`: also the price by direct investment. Without: where it \
    is quickest, and small nations. `columns` names the values in each row; null: none. \
    `extra_influence_lost_a_month`: what taking all its points costs on top of today's loss. \
    `one_more_point`: where ONE more point brings the most now. It assumes that the player holds \
    ALL control points there, all on this one priority: first find out what taking them costs \
    (`plan_missions`), and compare with `best_you_hold`, the best nation with the points held \
    now. Founding a missing space program is included.";

const GOALS: [&str; 4] = ["boost", "money", "research", "military"];

/// Rows with the quickest nations in each group, and with others.
const ROWS: usize = 6;
const OTHERS: usize = 5;
/// Nations where one more point brings the most.
const ONE_POINT: usize = 6;
/// Far above what any nation can give, and small enough to count with.
const MOST_TARGET: f64 = 10_000.0;
/// A nation that needs longer is only counted.
const LONGEST: f64 = 120.0;
/// To be named for its small use of capacity, a nation must be this quick.
const SOON: f64 = 60.0;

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

    /// If neither `target` nor `months` is given. Only a start, and the answer names it.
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

/// What investment points turn into for the player.
#[derive(Clone, Debug)]
struct Plan {
    /// What taking the points gives the player before any investment. `None`: not known, and
    /// then counted as nothing.
    at_once: Option<f64>,
    /// What must be founded first, with the points still missing.
    first: Option<(&'static str, f64)>,
    /// What that gives the player at once.
    first_gives: f64,
    /// Points for one completion, and those already gathered. `None`: not known.
    cost: f64,
    gathered: Option<f64>,
    each: Each,
    points_a_month: f64,
}

#[derive(Clone, Debug)]
enum Each {
    /// Every completion gives the same, up to a limit. `worst` if it could be in the region
    /// furthest from the equator.
    Same {
        gives: f64,
        worst: Option<f64>,
        at_most: f64,
    },
    /// What the player gets more after 1, 2, 3… completions.
    Rising(Vec<f64>),
}

impl Plan {
    /// What is still missing once the points are taken.
    fn missing(&self, target: f64) -> f64 {
        target - self.at_once.unwrap_or(0.0)
    }

    fn completions_for(&self, target: f64, worst: bool) -> Option<f64> {
        let need = self.missing(target) - self.first_gives;
        if need <= 0.0 {
            return Some(0.0);
        }
        match &self.each {
            Each::Same {
                gives,
                worst: low,
                at_most,
            } => {
                let gives = if worst { low.unwrap_or(*gives) } else { *gives };
                let possible = gives > 0.0 && need <= *at_most + 1e-9;
                possible.then(|| (need / gives - 1e-9).ceil())
            }
            Each::Rising(sums) => {
                let at = sums.iter().position(|sum| *sum >= need)?;
                Some(at as f64 + 1.0)
            }
        }
    }

    /// Points still needed. `None`: the target cannot be reached.
    fn points_for(&self, target: f64, worst: bool) -> Option<f64> {
        if self.missing(target) <= 0.0 {
            return Some(0.0);
        }
        let completions = self.completions_for(target, worst)?;
        let first = self.first.map_or(0.0, |(_, points)| points);
        let rest = completions * self.cost - self.gathered.unwrap_or(0.0);
        Some(
            first
                + if completions > 0.0 {
                    rest.max(0.0)
                } else {
                    0.0
                },
        )
    }

    fn months_for(&self, target: f64, worst: bool) -> Option<f64> {
        let points = self.points_for(target, worst)?;
        if points == 0.0 {
            return Some(0.0);
        }
        (self.points_a_month > 0.0).then_some(points / self.points_a_month)
    }

    fn after(&self, months: f64, worst: bool) -> f64 {
        let at_once = self.at_once.unwrap_or(0.0);
        let first = self.first.map_or(0.0, |(_, points)| points);
        let left = self.points_a_month * months - first;
        if left < 0.0 {
            return at_once;
        }
        let completions = (left + self.gathered.unwrap_or(0.0)) / self.cost;
        let completions = (completions + 1e-9).floor();
        at_once
            + self.first_gives
            + match &self.each {
                Each::Same {
                    gives,
                    worst: low,
                    at_most,
                } => {
                    let gives = if worst { low.unwrap_or(*gives) } else { *gives };
                    (completions * gives).min(*at_most)
                }
                Each::Rising(sums) => match completions as usize {
                    0 => 0.0,
                    n => sums.get(n - 1).or(sums.last()).copied().unwrap_or(0.0),
                },
            }
    }

    fn has_worst(&self) -> bool {
        matches!(self.each, Each::Same { worst: Some(_), .. })
    }
}

/// The part of the nation's points that count with `holding`.
fn invested(s: &Snapshot, nation: &Nation, holding: Holding) -> f64 {
    let points = nation.control_points.len().max(1) as f64;
    if holding == Holding::AllOf(nation.id) {
        return 1.0;
    }
    // A disabled point gives its owner nothing, but it still invests:
    // `ControlPointWeightsTotalToPriorityIP` does not ask for `benefitsDisabled`.
    mine(s, nation) as f64 / points
}

/// What the player gets a month from the nation, before any investment.
fn receives(s: &Snapshot, nation: &Nation, goal: Goal, holding: Holding) -> Option<f64> {
    let pooled = |kind| {
        let amount = after_sharing(s, nation, kind)?;
        Some(of_amount(s, nation, kind, holding, amount))
    };
    match goal {
        Goal::Boost => pooled(Pooled::Boost),
        Goal::Money => pooled(Pooled::Funding),
        Goal::Research => shares::research(s, nation, holding),
        Goal::Military => None,
    }
}

/// How much more that is with the points of `holding`. What the player's own points give once
/// they are no longer disabled is not gained by taking points: see `returns`.
fn at_once(s: &Snapshot, nation: &Nation, goal: Goal, holding: Holding) -> Option<f64> {
    if goal == Goal::Military || holding == Holding::AsNow {
        return Some(0.0);
    }
    let of = |holding| receives(s, nation, goal, holding);
    Some(of(holding)? - of(Holding::Recovered)?)
}

/// What the player gets again once their disabled points there recover. `None`: nothing, or not
/// known.
fn returns(s: &Snapshot, nation: &Nation, goal: Goal) -> Option<f64> {
    let of = |holding| receives(s, nation, goal, holding);
    let more = of(Holding::Recovered)? - of(Holding::AsNow)?;
    Some(more).filter(|more| *more > 1e-9)
}

fn hidden(nation: &Nation, field: &str) -> bool {
    nation.unknown.iter().any(|u| u == field)
}

/// `Err` says what is not known.
fn plan(
    s: &Snapshot,
    nation: &Nation,
    goal: Goal,
    holding: Holding,
    rules: &Priorities,
) -> Result<Plan, String> {
    let points = nation.investment_points_month;
    let points = points.filter(|_| !hidden(nation, "investment_points_month"));
    let points = points.ok_or("its investment points")?;
    let priority = goal.priority();
    let cost = |name: &str| {
        let cost = rules.cost(name);
        cost.ok_or_else(|| format!("what {name} costs in investment points"))
    };
    let founding = |name: &'static str| {
        // `not_gathered` says so if this is not known.
        let gathered = progress(nation, name).unwrap_or(0.0);
        Ok::<_, String>((name, (cost(name)? - gathered).max(0.0)))
    };
    let mut plan = Plan {
        at_once: at_once(s, nation, goal, holding),
        first: None,
        first_gives: 0.0,
        cost: cost(priority)?,
        gathered: progress(nation, priority),
        each: Each::Rising(Vec::new()),
        points_a_month: points * invested(s, nation, holding),
    };
    let share = |kind| {
        let parts = of_one_more(s, nation, kind, holding);
        let parts = parts.ok_or("whether it shares in a federation")?;
        Ok::<f64, String>(parts.values().sum())
    };
    match goal {
        Goal::Boost => {
            let share = share(Pooled::Boost)?;
            let program = nation.space_program;
            if !program.ok_or("whether it has a space program")? {
                plan.first = Some(founding("Found Space Program")?);
                plan.first_gives = FROM_A_NEW_PROGRAM * share;
            }
            let gain = rules.boost_gain(nation);
            let gain = gain.ok_or("how much Boost one priority gives there")?;
            // The first facility goes to the best region.
            let elsewhere = gain.low < gain.high && nation.boost_month > 0.0;
            plan.each = Each::Same {
                gives: gain.high * share,
                worst: elsewhere.then_some(gain.low * share),
                at_most: f64::INFINITY,
            };
        }
        Goal::Money => {
            let share = share(Pooled::Funding)?;
            let now = made(nation, Pooled::Funding).ok_or("its space funding")?;
            plan.each = Each::Same {
                gives: rules.funding_gain(nation) * share,
                worst: None,
                at_most: (funding_limit_month(nation) - now).max(0.0) * share,
            };
        }
        Goal::Research => {
            let now = shares::research(s, nation, holding).ok_or("its research")?;
            let most = (plan.points_a_month * LONGEST / plan.cost).ceil() as usize;
            let education = nation.education;
            let by_rule =
                |education| research_by_rule(nation, education, nation.cohesion, nation.unrest);
            let rule = by_rule(education);
            // More than the rule is an adviser. Anything else means that the rule has changed.
            let made = nation.research_month.unwrap_or(0.0);
            if rule <= 0.0 || !(0.95..1.6).contains(&(made / rule)) {
                return Err("its research by the known rule".to_string());
            }
            let mut education = education;
            let sums = (0..most).map(|_| {
                education += rules.education_gain(nation.population, education);
                now * (by_rule(education) / rule - 1.0)
            });
            plan.each = Each::Rising(sums.collect());
        }
        Goal::Military => {
            if nation.military_tech.is_none() {
                if hidden(nation, "military_tech") {
                    return Err("whether it has a military".to_string());
                }
                plan.first = Some(founding("Found Military")?);
            }
            plan.each = Each::Same {
                gives: 1.0,
                worst: None,
                at_most: f64::INFINITY,
            };
        }
    }
    Ok(plan)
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
    /// More than the player uses now. Points that are disabled use none for now.
    needed: Option<f64>,
    /// Influence a month, more than now.
    lost: Option<f64>,
    /// With the use of all disabled points of the player once they recover.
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

fn one(
    s: &Snapshot,
    nation: &Nation,
    goal: Goal,
    aim: Aim,
    rules: &Priorities,
    not_known: &mut Vec<String>,
) -> Value {
    let all = Holding::AllOf(nation.id);
    let mut row = basics(s, nation, goal);
    let taking = taking(s, nation);
    if taking.capacity == Capacity::Above && !taking.for_now {
        row.insert(
            "capacity_warning".into(),
            json!(
                "The player has no free capacity for all its points: see \
                 `extra_influence_lost_a_month` against `influence_income_month`. Points above capacity \
                 also make rivals' Purge and Crackdown easier."
            ),
        );
    }
    let receives = |holding| receives(s, nation, goal, holding);
    if goal != Goal::Military {
        row.insert(
            "you_receive_month".into(),
            json!({
                "now": or_not_known(receives(Holding::AsNow)),
                "with_all_points_and_no_investment": or_not_known(receives(all)),
            }),
        );
    }
    let plan = match plan(s, nation, goal, all, rules) {
        Ok(plan) => plan,
        Err(what) => {
            not_known.push(format!("The time: this server does not know {what}."));
            not_known.extend(sharing_not_known(s, &[nation]));
            return Value::Object(row);
        }
    };
    if goal != Goal::Military {
        row.insert(AT_ONCE.into(), at_once_shown(&plan));
        if plan.at_once.is_none() {
            not_known.push(
                "What taking the points gives at once: counted as nothing, so it can be quicker."
                    .to_string(),
            );
        }
    }
    if let Some((name, points)) = plan.first {
        row.insert(
            "first".into(),
            json!({
                "priority": name,
                "investment_points": round2(points),
                "months": or_not_known(
                    (plan.points_a_month > 0.0).then_some(points / plan.points_a_month)
                ),
                "adds_for_you": round4(plan.first_gives),
            }),
        );
        if goal == Goal::Boost && nation.priority_progress.is_some() {
            not_known.push(
                "Investment points already gathered for Boost: the game does not show them \
                 without a space program. They would make it quicker."
                    .to_string(),
            );
        }
    }
    let mut each = Map::new();
    each.insert("priority".into(), json!(goal.priority()));
    each.insert("investment_points".into(), json!(plan.cost));
    if let Some(gathered) = plan.gathered.filter(|points| *points > 0.0) {
        each.insert("already_gathered".into(), json!(round2(gathered)));
    }
    if nation.priority_progress.is_none() {
        each.insert("already_gathered".into(), json!("not known"));
        let first = plan.first.map(|(name, _)| format!(" and {name}"));
        not_known.push(format!(
            "Investment points already gathered for {}{}: counted as none, so it can be quicker.",
            goal.priority(),
            first.unwrap_or_default()
        ));
    }
    match &plan.each {
        Each::Same {
            gives,
            worst,
            at_most,
        } => {
            each.insert("adds_for_you".into(), json!(round4(*gives)));
            if let Some(worst) = worst {
                each.insert("adds_in_its_worst_region".into(), json!(round4(*worst)));
            }
            if at_most.is_finite() {
                let limit = json!(round2(funding_limit_month(nation)));
                row.insert("money_month_limit_of_the_nation".into(), limit);
                row.insert(
                    "money_month_it_makes_now".into(),
                    json!(round2(nation.funding_month)),
                );
                let most = json!(round2(*at_most));
                row.insert("most_that_investment_can_add_for_you".into(), most);
            }
        }
        Each::Rising(sums) => {
            let first = sums.first().copied().unwrap_or(0.0);
            each.insert("the_first_adds_for_you".into(), json!(round4(first)));
        }
    }
    if goal == Goal::Boost && rules.boost_gain(nation).is_some_and(|gain| gain.worked_out) {
        each.insert(
            "source".into(),
            json!(
                "Worked out by this server from the latitude of its regions: the game shows it \
                   only with a space program."
            ),
        );
    }
    row.insert("each_completion".into(), Value::Object(each));
    if goal == Goal::Research {
        let now = |cohesion, unrest| research_by_rule(nation, nation.education, cohesion, unrest);
        let base = now(nation.cohesion, nation.unrest);
        let with = receives(all).unwrap_or(0.0);
        let more = |rule: f64| json!(round2(with * (rule / base - 1.0)));
        row.insert(
            "other_ways_add_for_you".into(),
            json!({
                "cohesion_at_5": more(now(5.0, nation.unrest)),
                "unrest_at_0": more(now(nation.cohesion, 0.0)),
            }),
        );
    }
    if goal == Goal::Military {
        let room = nation.navies.zip(nation.navies_max);
        if let (Some(cost), true) = (
            rules.cost("Build Navy"),
            room.is_some_and(|(now, most)| now < most),
        ) {
            let left = (cost - progress(nation, "Build Navy").unwrap_or(0.0)).max(0.0);
            let months = (plan.points_a_month > 0.0).then_some(left / plan.points_a_month);
            row.insert(
                "one_more_navy".into(),
                json!({
                    "investment_points": round2(left),
                    "months": or_not_known(months),
                    "note": "Needs an army without a navy.",
                }),
            );
        }
    }
    row.extend(result(&plan, aim));
    let needed = match aim {
        Aim::Target(target) => plan.points_for(target, false),
        Aim::Months(months) => Some(plan.points_a_month * months),
    };
    if let Some(needed) = needed.filter(|points| *points > 0.0) {
        let direct = direct_investment(nation, goal, &plan, needed);
        row.insert("the_same_by_direct_investment".into(), direct);
    }
    Value::Object(row)
}

/// The price of `points` at the price of today, and how long the yearly limit makes it take.
fn direct_investment(nation: &Nation, goal: Goal, plan: &Plan, points: f64) -> Value {
    let Some(prices) = &nation.direct_investment else {
        return json!(
            "The price is not known: the mod shows it only where the player holds a control point."
        );
    };
    let (first, start) = plan.first.unwrap_or(("", 0.0));
    let start = start.min(points).ceil();
    let rest = (points - start).max(0.0).ceil();
    let price_of = |priority: &str, points: f64| {
        let one = prices.iter().find(|p| p.priority == priority)?;
        let all = one.cost.iter().map(|(what, x)| (what.clone(), x * points));
        Some(all.collect::<BTreeMap<String, f64>>())
    };
    let shown = |price: &BTreeMap<String, f64>| {
        let price = price.iter().map(|(what, x)| (what.clone(), round2(*x)));
        price.collect::<BTreeMap<_, _>>()
    };
    let closed = |priority: &str| {
        json!(format!(
            "{priority} is not open to direct investment there now."
        ))
    };
    let mut price = BTreeMap::new();
    let mut row = json!({ "investment_points": start + rest });
    if start > 0.0 {
        let Some(of_first) = price_of(first, start) else {
            return closed(first);
        };
        row["first"] = json!({
            "priority": first,
            "investment_points": start,
            "price_at_todays_prices": shown(&of_first),
        });
        price = of_first;
    }
    match price_of(goal.priority(), rest) {
        _ if rest == 0.0 => row["price_at_todays_prices"] = json!(shown(&price)),
        Some(more) => {
            for (what, amount) in more {
                *price.entry(what).or_default() += amount;
            }
            row["price_at_todays_prices"] = json!(shown(&price));
        }
        // The game gives no price for a priority that is not open yet.
        None if start > 0.0 => {
            row["then"] = json!(format!(
                "{rest} for {}, which has no price yet: it opens after {first}.",
                goal.priority()
            ));
        }
        None => return closed(goal.priority()),
    }
    row["note"] = json!(
        "Counts for the nation whoever holds the points, but the player receives only the share of \
         the points held."
    );
    let points = start + rest;
    if let Some(limit) = nation.direct_investment_limit {
        row["points_a_year_at_most_for_all_factions"] = json!(limit);
        if limit > 0 {
            row["years_by_that_limit"] = json!((points / limit as f64).ceil());
        }
    }
    if let Some(left) = nation.direct_investment_left {
        row["points_left_this_year"] = json!(left);
    }
    row
}

/// The best nation that the player holds, with only the points held now.
fn best_held(s: &Snapshot, goal: Goal, aim: Aim, rules: &Priorities) -> Value {
    let held = s.nations.iter().filter(|n| mine(s, n) > 0);
    // Only the holder of the executive commands an army.
    let commands = |n: &&Nation| {
        goal != Goal::Military
            || n.control_points
                .iter()
                .any(|p| p.executive && is_mine(s, p))
    };
    let (mut unclear, mut known) = (Vec::new(), Vec::new());
    for nation in held.filter(commands) {
        match plan(s, nation, goal, Holding::AsNow, rules) {
            Ok(plan) => known.push((nation, plan)),
            Err(_) => unclear.push(nation.name.as_str()),
        }
    }
    if known.is_empty() && !unclear.is_empty() {
        return json!("not known");
    }
    let known = known
        .into_iter()
        .filter(|(_, plan)| plan.points_a_month > 0.0);
    let mut plans: Vec<Candidate> = known
        .filter_map(|(nation, plan)| Candidate::new(nation, plan, aim))
        .collect();
    plans.sort_by(|a, b| {
        a.order
            .total_cmp(&b.order)
            .then(a.nation.name.cmp(&b.nation.name))
    });
    let Some(best) = plans.first() else {
        let mut none = "None of the nations that the player holds can do it.".to_string();
        if !unclear.is_empty() {
            none = format!("{none} Not known for: {}.", unclear.join(", "));
        }
        return json!(none);
    };
    let mut row = Map::new();
    row.insert("name".into(), json!(best.nation.name));
    let points = best.nation.control_points.len();
    let your = format!("{} of {points}", mine(s, best.nation));
    row.insert("your_points".into(), json!(your));
    let month = json!(round2(best.plan.points_a_month));
    row.insert("investment_points_month_of_your_points".into(), month);
    row.extend(result(&best.plan, aim));
    if best.nation.priority_progress.is_none() {
        row.insert("already_gathered".into(), json!("not known"));
    }
    if !unclear.is_empty() {
        row.insert("not_known_for".into(), json!(unclear));
    }
    Value::Object(row)
}

struct Candidate<'a> {
    nation: &'a Nation,
    plan: Plan,
    /// The least is the best: months to the target, or less than zero for what is gained.
    order: f64,
}

impl<'a> Candidate<'a> {
    fn new(nation: &'a Nation, plan: Plan, aim: Aim) -> Option<Self> {
        let order = match aim {
            Aim::Target(target) => plan.months_for(target, false)?,
            Aim::Months(months) => -plan.after(months, false),
        };
        Some(Self {
            nation,
            plan,
            order,
        })
    }
}

/// The nations where ONE more control point brings the most now.
fn from_one_point(s: &Snapshot, goal: Goal) -> Option<Value> {
    let adds = |n: &Nation| match goal {
        Goal::Boost => shares::from_one_point(s, n, Pooled::Boost),
        Goal::Money => shares::from_one_point(s, n, Pooled::Funding),
        Goal::Research => shares::research_from_one_point(s, n),
        Goal::Military => None,
    };
    let open = s
        .nations
        .iter()
        .filter(|n| mine(s, n) < n.control_points.len());
    let mut list: Vec<(f64, &Nation)> = open
        .filter_map(|n| Some((adds(n)?, n)))
        .filter(|(adds, _)| *adds > 0.0)
        .collect();
    list.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.name.cmp(&b.1.name)));
    let rows: Vec<Value> = list
        .iter()
        .take(ONE_POINT)
        .map(|(adds, n)| {
            let (now, later) = influence_of_one_point(s, n);
            let mut row = json!({
                "name": n.name,
                "adds_month": match goal {
                    // A point often brings only thousandths of it.
                    Goal::Boost => round4(*adds),
                    Goal::Money | Goal::Research | Goal::Military => round2(*adds),
                },
                "capacity_use": or_not_known(n.control_point_cost),
                "extra_influence_lost_a_month": or_not_known(now),
            });
            if let Some(later) = later {
                row["extra_influence_lost_a_month_once_your_disabled_points_recover"] =
                    or_not_known(later.map(|later| later.point));
            }
            row
        })
        .collect();
    (!rows.is_empty()).then(|| {
        let mut table = in_columns("adds_month, the most first", &rows);
        table["about"] = json!(
            "What ONE more control point there brings now, without investment. `nation_value` has \
             the rest."
        );
        table
    })
}

/// A table with the names of its own columns, so that no value is read under the name of another.
fn in_columns(sorted_by: &str, rows: &[Value]) -> Value {
    let columns = columns(rows);
    let rows: Vec<Value> = rows.iter().map(|row| cells(&columns, row)).collect();
    json!({ "sorted_by": sorted_by, "columns": columns, "nations": rows })
}

/// What a reader compares first.
const FIRST: [&str; 4] = ["name", "months", "adds_month", control_points::EXTRA];

/// The names of all fields in `rows`, those of `FIRST` first.
fn columns(rows: &[Value]) -> Vec<String> {
    let fields = rows.iter().filter_map(|row| row.as_object());
    let names: BTreeSet<&String> = fields.flat_map(Map::keys).collect();
    let first = FIRST.iter().map(|name| (*name).to_string());
    let first = first.filter(|name| names.contains(name));
    let rest = names.iter().filter(|name| !FIRST.contains(&name.as_str()));
    first.chain(rest.map(|name| (*name).clone())).collect()
}

/// The values of a row in the order of `columns`. A field that it does not have is null.
fn cells(columns: &[String], row: &Value) -> Value {
    let cell = |name: &String| match &row[name.as_str()] {
        // Such as who holds how many points.
        Value::Object(counts) => {
            let counts = counts.iter().map(|(who, count)| format!("{who} {count}"));
            json!(counts.collect::<Vec<_>>().join(", "))
        }
        value => value.clone(),
    };
    columns.iter().map(cell).collect()
}

/// By what the second list is sorted, the least first.
type Key<'a> = dyn Fn(&Candidate) -> Option<f64> + 'a;

fn table(
    s: &Snapshot,
    goal: Goal,
    aim: Aim,
    rules: &Priorities,
    answer: &mut Map<String, Value>,
    not_known: &mut Vec<String>,
) {
    let (mut unclear, mut never, mut slow) = (Vec::new(), 0, 0);
    let mut list: Vec<Candidate> = Vec::new();
    for nation in &s.nations {
        let Ok(plan) = plan(s, nation, goal, Holding::AllOf(nation.id), rules) else {
            unclear.push(nation);
            continue;
        };
        match (Candidate::new(nation, plan, aim), aim) {
            // Education could still rise after that.
            (None, _) if goal == Goal::Research => slow += 1,
            (None, _) => never += 1,
            (Some(c), Aim::Target(_)) if c.order > LONGEST => slow += 1,
            (Some(c), Aim::Months(_)) if c.order >= 0.0 => never += 1,
            (Some(c), _) => list.push(c),
        }
    }
    // Many can give enough at once. Of these, the cheapest is the best.
    let needed = |c: &Candidate| taking(s, c.nation).needed.unwrap_or(f64::INFINITY);
    list.sort_by(|a, b| {
        a.order
            .total_cmp(&b.order)
            .then_with(|| needed(a).total_cmp(&needed(b)))
            .then(a.nation.name.cmp(&b.nation.name))
    });
    let row = |c: &Candidate| {
        let mut row = basics(s, c.nation, goal);
        if goal != Goal::Military {
            row.insert(AT_ONCE.into(), at_once_shown(&c.plan));
        }
        if goal == Goal::Research {
            let now = shares::research(s, c.nation, Holding::AllOf(c.nation.id));
            row.insert(
                "research_month_with_all_points_now".into(),
                or_not_known(now),
            );
        }
        row.extend(result(&c.plan, aim));
        Value::Object(row)
    };
    let sorted_by = match aim {
        Aim::Target(_) => {
            "months, the fewest first; with equal months, capacity_still_needed, the least first"
        }
        Aim::Months(_) => "adds_for_you, the most first",
    };
    let capacity = |c: &Candidate| {
        let cost = c.nation.control_point_cost?;
        Some(cost * c.nation.control_points.len() as f64).filter(|all| *all > 0.0)
    };
    // The large nations always lead the first list. This one shows what the small ones can do.
    let (by, key): (&str, &Key) = match (goal, aim) {
        (Goal::Military, _) => ("armies, the most first", &|c| {
            Some(-(c.nation.armies as f64))
        }),
        (Goal::Research, _) => (
            "research_month_with_all_points_now for each point of capacity_for_all_points, the \
             most first",
            &|c| {
                let now = shares::research(s, c.nation, Holding::AllOf(c.nation.id))?;
                Some(-now / capacity(c)?)
            },
        ),
        (_, Aim::Target(_)) => (
            "capacity_for_all_points, the least first, of those that need at most 60 months",
            &|c| capacity(c).filter(|_| c.order <= SOON),
        ),
        (_, Aim::Months(_)) => (
            "adds_for_you for each point of capacity_for_all_points, the most first",
            &|c| Some(c.order / capacity(c)?),
        ),
    };
    let of_group = |group: Capacity| {
        let list = list.iter();
        list.filter(move |c| taking(s, c.nation).capacity == group)
    };
    let held = |c: &Candidate| taking(s, c.nation).needed == Some(0.0);
    let any_held = of_group(Capacity::Fits).any(held);
    let mut fits = Vec::new();
    if any_held {
        fits.push("Those with `capacity_still_needed` 0 are already the player's.");
    }
    // Of those whose use is not known, one could fit.
    if of_group(Capacity::Fits).all(held) && of_group(Capacity::NotKnown).next().is_none() {
        fits.push(match any_held {
            true => "No other nation that is known to do it fits within the free capacity.",
            false => "No nation that is known to do it fits within the free capacity.",
        });
    }
    let fits = fits.join(" ");
    if !list.is_empty() && !fits.is_empty() && !any_held {
        answer.insert("fits_capacity".into(), json!(fits));
    }
    let mut shown = 0;
    let mut groups = Vec::new();
    for (name, group, note) in [
        (
            "fits_capacity",
            Capacity::Fits,
            Some(fits.as_str()).filter(|note| !note.is_empty()),
        ),
        (
            "needs_more_capacity",
            Capacity::Above,
            Some(
                "The player has no free capacity for all points of these: weigh \
                 `extra_influence_lost_a_month` against `influence_income_month` first.",
            ),
        ),
        (
            "capacity_not_known",
            Capacity::NotKnown,
            Some("Not known whether the player has the capacity for them."),
        ),
    ] {
        let list: Vec<&Candidate> = of_group(group).collect();
        if list.is_empty() {
            continue;
        }
        let top: Vec<Value> = list.iter().take(ROWS).map(|c| row(c)).collect();
        let mut others: Vec<(f64, &Candidate)> = list
            .iter()
            .skip(ROWS)
            .filter_map(|c| Some((key(c)?, *c)))
            .collect();
        others.sort_by(|a, b| {
            a.0.total_cmp(&b.0)
                .then(a.1.nation.name.cmp(&b.1.nation.name))
        });
        let more: Vec<Value> = others.iter().take(OTHERS).map(|(_, c)| row(c)).collect();
        shown += top.len() + more.len();
        groups.push((name, note, top, more));
    }
    for (name, note, top, more) in &groups {
        let mut group = json!({ "quickest": in_columns(sorted_by, top) });
        if let Some(note) = note {
            group["note"] = json!(note);
        }
        if !more.is_empty() {
            group["others"] = in_columns(by, more);
        }
        answer.insert((*name).into(), group);
    }
    if list.is_empty() {
        // Of a nation that is not known, nothing can be said.
        let none = match slow + never {
            0 => "not known",
            _ if unclear.is_empty() => "None of them can do it.",
            _ => "None of those that are known can do it.",
        };
        answer.insert("nations".into(), json!(none));
    }
    if let Some(points) = from_one_point(s, goal) {
        answer.insert("one_more_point".into(), points);
    }
    let without = list.iter().filter(|c| c.plan.at_once.is_none()).count();
    if without > 0 {
        not_known.push(format!(
            "What taking the points gives at once in {without} of the nations that can do it: counted \
             as nothing, so they can be quicker."
        ));
    }
    let unread = list.iter().map(|c| c.nation);
    let unread = unread.filter(|n| n.priority_progress.is_none()).count();
    if unread > 0 {
        not_known.push(format!(
            "Investment points already gathered in {unread} of the nations that can do it: counted as \
             none, so they can be quicker."
        ));
    }
    if slow + never == 0 && list.is_empty() {
        not_known.push("What this needs or gives, for every nation.".to_string());
        if matches!(goal, Goal::Boost | Goal::Money) {
            not_known.extend(sharing_not_known(s, &unclear));
        }
        return;
    }
    let mut left_out = Vec::new();
    for (count, why) in [
        (
            list.len() - shown,
            "can do it too: pass `nation` for one of them",
        ),
        (slow, "need more than 120 months"),
        (never, "cannot do it"),
        (unclear.len(), "are left out because something is not known"),
    ] {
        if count > 0 {
            left_out.push(format!("{count} {why}"));
        }
    }
    if !left_out.is_empty() {
        let left_out = format!("Nations: {}.", left_out.join("; "));
        answer.insert("left_out".into(), json!(left_out));
    }
    if matches!(goal, Goal::Boost | Goal::Money) {
        not_known.extend(sharing_not_known(s, &unclear));
    }
}

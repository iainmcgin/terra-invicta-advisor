//! What investment points turn into, for the player.

use super::{Goal, LONGEST};
use crate::contract::{Nation, Snapshot};
use crate::nation_value::mine;
use crate::priorities::{
    FROM_A_NEW_PROGRAM, Priorities, funding_limit_month, progress, research_by_rule,
};
use crate::shares::{self, Holding, Pooled, after_sharing, made, of_amount, of_one_more};

/// What investment points turn into for the player.
#[derive(Clone, Debug)]
pub(super) struct Plan {
    /// What taking the points gives the player before any investment. `None`: not known, and
    /// then counted as nothing.
    pub at_once: Option<f64>,
    /// The priority that must be completed first to found something, with the points still missing.
    pub first: Option<(&'static str, f64)>,
    /// What that gives the player at once.
    pub first_gives: f64,
    /// Points for one completion.
    pub cost: f64,
    /// Points already gathered for the next completion. `None`: not known.
    pub gathered: Option<f64>,
    /// What each completion gives.
    pub each: Each,
    pub points_a_month: f64,
}

#[derive(Clone, Debug)]
pub(super) enum Each {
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
    /// What is still missing after taking the points.
    fn missing(&self, target: f64) -> f64 {
        target - self.at_once.unwrap_or(0.0)
    }

    /// Whole completions, rounded up. `None`: the target cannot be reached.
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
                // 1e-9 absorbs the error of the floats, which could add a completion.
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
    pub fn points_for(&self, target: f64, worst: bool) -> Option<f64> {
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

    pub fn months_for(&self, target: f64, worst: bool) -> Option<f64> {
        let points = self.points_for(target, worst)?;
        if points == 0.0 {
            return Some(0.0);
        }
        (self.points_a_month > 0.0).then_some(points / self.points_a_month)
    }

    /// What the player gets more a month after `months`.
    pub fn after(&self, months: f64, worst: bool) -> f64 {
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

    pub fn has_worst(&self) -> bool {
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
    // `ControlPointWeightsTotalToPriorityIP` ignores `benefitsDisabled`.
    mine(s, nation) as f64 / points
}

/// What the player gets a month from the nation, before any investment.
pub(super) fn received_a_month(
    s: &Snapshot,
    nation: &Nation,
    goal: Goal,
    holding: Holding,
) -> Option<f64> {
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

/// How much more that is with the points of `holding`. Without what the player's own disabled
/// points give after they recover, because taking points does not bring that: see `returns`.
fn at_once(s: &Snapshot, nation: &Nation, goal: Goal, holding: Holding) -> Option<f64> {
    if goal == Goal::Military || holding == Holding::AsNow {
        return Some(0.0);
    }
    let of = |holding| received_a_month(s, nation, goal, holding);
    Some(of(holding)? - of(Holding::Recovered)?)
}

/// What the player gets again when their disabled points there recover. `None`: nothing, or not
/// known.
pub(super) fn returns(s: &Snapshot, nation: &Nation, goal: Goal) -> Option<f64> {
    let of = |holding| received_a_month(s, nation, goal, holding);
    let more = of(Holding::Recovered)? - of(Holding::AsNow)?;
    Some(more).filter(|more| *more > 1e-9)
}

pub(super) fn hidden(nation: &Nation, field: &str) -> bool {
    nation.unknown.iter().any(|u| u == field)
}

/// `Err` says what is not known.
pub(super) fn plan(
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
        // If this is not known, the answer for one nation says so.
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
        Goal::Research => plan.each = by_education(s, nation, holding, rules, &plan)?,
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

/// What the Knowledge priority adds, up to the months in `LONGEST`.
fn by_education(
    s: &Snapshot,
    nation: &Nation,
    holding: Holding,
    rules: &Priorities,
    plan: &Plan,
) -> Result<Each, String> {
    let now = shares::research(s, nation, holding).ok_or("its research")?;
    let most = (plan.points_a_month * LONGEST / plan.cost).ceil() as usize;
    let by_rule = |education| research_by_rule(nation, education, nation.cohesion, nation.unrest);
    let rule = by_rule(nation.education);
    // More than the rule is an adviser. Anything else means that the rule has changed.
    let made = nation.research_month.unwrap_or(0.0);
    if rule <= 0.0 || !(0.95..1.6).contains(&(made / rule)) {
        return Err("its research by the known rule".to_string());
    }
    let mut education = nation.education;
    let sums = (0..most).map(|_| {
        education += rules.education_gain(nation.population, education);
        now * (by_rule(education) / rule - 1.0)
    });
    Ok(Each::Rising(sums.collect()))
}

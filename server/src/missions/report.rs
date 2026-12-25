//! The answer of `plan_missions`: the plan with the highest score, its alternatives, and what is
//! not in them.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use super::model::{Model, Source, Step};
use super::solve::{Choice, Demand, EQUAL, EXTRA_STEPS, Effort, Plan, Solver, add_alternatives};
use super::{Member, Planner, Refund};
use crate::contract::{Entry, Ref};
use crate::control_points::{self, Standing};
use crate::no_odds;
use crate::odds::date_warning;
use crate::rounding::round4;
use crate::steps;

/// Steps of the search for the plan with the highest score. The tables that `solve` builds for
/// each search are not counted. The limit can stop a search before its plan is proven, and the
/// answer then says so. Without prices for spends, that was 2 of 250 random large questions, and
/// 117 of 420 made to be slow.
const STEPS: usize = 500_000;

/// For the row of a mission with a slider that its councilor already has.
const ASSIGNED_WITH_SLIDER: &str = "The spend already made on it is not known. Leaving it as it is \
    costs nothing more. `spend` and `chance` apply only if it is assigned again.";

/// The most characters in an answer, less what the wrapper adds.
pub(super) const MOST_CHARACTERS: usize = 5_600;

const MOST_ALTERNATIVES: usize = 2;

const ASSUMPTIONS: &str = "Score: the sum of weight x (chance - price x spend), with `prices` per unit; \
    `score_without_prices`: of weight x chance. Each councilor, each entry of `wanted`, and each mission on one target \
    is used at most once, with the spends in the odds only. Chances are rounded down, and the game works them out \
    again when the missions resolve. Missions of one plan can change each other's chances (a Crackdown before a \
    Purge), which is not counted.";

/// How much of an answer to show.
struct Detail {
    /// Of a mission that could have any target.
    other_targets: usize,
    chances: bool,
    alternatives: Alternatives,
    /// Of the entries that are not in the plan.
    left_out: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Alternatives {
    All,
    /// The first that fits the control point capacity if the plan does not, or else the first.
    One,
    /// The same, but none if the plan fits.
    OnlyThatFits,
}

/// Each leaves out more. An answer has the first that keeps it under `MOST_CHARACTERS`, or else
/// the last.
const DETAILS: [Detail; 6] = [
    Detail {
        other_targets: 3,
        chances: true,
        alternatives: Alternatives::All,
        left_out: 20,
    },
    Detail {
        other_targets: 1,
        chances: true,
        alternatives: Alternatives::All,
        left_out: 20,
    },
    Detail {
        other_targets: 0,
        chances: true,
        alternatives: Alternatives::All,
        left_out: 20,
    },
    Detail {
        other_targets: 0,
        chances: false,
        alternatives: Alternatives::All,
        left_out: 10,
    },
    Detail {
        other_targets: 0,
        chances: false,
        alternatives: Alternatives::One,
        left_out: 6,
    },
    Detail {
        other_targets: 0,
        chances: false,
        alternatives: Alternatives::OnlyThatFits,
        left_out: 4,
    },
];

impl Detail {
    /// What an answer with less than the first of `DETAILS` lacks.
    fn shortened(&self, plans: usize, left_out: usize) -> String {
        let mut cut = vec!["`other_targets`".to_string()];
        if !self.chances {
            cut.push("`chances`".to_string());
        }
        if self.alternatives != Alternatives::All && plans > 1 {
            cut.push("alternatives".to_string());
        }
        if left_out > self.left_out {
            cut.push(format!(
                "{} more entries of `not_in_plan`",
                left_out - self.left_out
            ));
        }
        format!(
            "To keep the answer short, it leaves out some or all of: {}. Ask for fewer \
             missions to see them.",
            cut.join(", ")
        )
    }
}

impl<'a> Planner<'a> {
    /// Whether the unknown refunds could pay for a better plan: whether there is
    /// one when the resources that they can return have no limit.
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

    pub fn answer(&self, model: &Model) -> Value {
        let solver = Solver::new(&model.problem);
        let mut effort = Effort::new(STEPS);
        let mut plans: Vec<Plan> = solver
            .best(&Demand::default(), 0.0, &mut effort)
            .into_iter()
            .collect();
        let proven = !effort.exhausted;
        let mut others = Effort::new(EXTRA_STEPS);
        if !plans.is_empty() {
            add_alternatives(&solver, &mut plans, MOST_ALTERNATIVES, &mut others);
        }
        let left_out = self.left_out(model, &solver, plans.first());

        let mut answer = json!({
            "odds_game_date": self.o.game_date.to_string(),
            "prices": self.prices,
            "assumptions": ASSUMPTIONS,
        });
        self.add_warnings(&mut answer);
        if !plans.is_empty() || !proven {
            answer["proven_best"] = json!(proven);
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
        let gaps = self.gaps(model, plans.first());
        if !gaps.is_empty() {
            answer["may_be_missing"] = json!(gaps);
        }
        if plans.is_empty() {
            answer["plan"] = Value::Null;
            answer["not_in_plan"] = json!(left_out);
            return answer;
        }
        self.add_plans(model, &plans, &left_out, &mut answer);
        answer
    }

    fn add_warnings(&self, answer: &mut Value) {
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
    }

    /// Why a better plan than `best` can exist, or why this one is not as good as it looks.
    fn gaps(&self, model: &Model, best: Option<&Plan>) -> Vec<String> {
        let mut gaps = model.gaps.clone();
        if self.refunds_could_help(model, best.map_or(0.0, |plan| plan.value)) {
            let people = model.problem.people.iter().zip(&model.unknown_refund);
            let names: Vec<&str> = self
                .team
                .iter()
                .zip(people)
                .filter(|(_, (person, unknown))| **unknown && !person.choices.is_empty())
                .map(|(member, _)| member.name())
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
        gaps
    }

    /// Adds the plan, its alternatives and what is not in it, with as much detail as there is
    /// room for.
    fn add_plans(&self, model: &Model, plans: &[Plan], left_out: &[Value], answer: &mut Value) {
        let standings: Vec<Standing> = plans
            .iter()
            .map(|plan| self.control_points(model, plan).0)
            .collect();
        // The alternatives that do, if the plan does not.
        let within_capacity: Vec<usize> = if standings[0] == Standing::Exceeds {
            (1..plans.len())
                .filter(|i| matches!(standings[*i], Standing::Fits | Standing::MayExceed))
                .collect()
        } else {
            Vec::new()
        };
        if !within_capacity.is_empty() {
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
        let alternative = |i: usize| {
            let mut outline = what_differs(&first, self.outline(model, &plans[i]));
            if within_capacity.contains(&i) {
                outline["within_capacity"] = json!(true);
            }
            outline
        };
        for (step, detail) in DETAILS.iter().enumerate() {
            answer["plan"] = self.describe(model, &plans[0], detail);
            let that_fits = within_capacity.first().copied();
            let shown: Vec<usize> = match detail.alternatives {
                Alternatives::All => (1..plans.len()).collect(),
                Alternatives::One => that_fits
                    .or((plans.len() > 1).then_some(1))
                    .into_iter()
                    .collect(),
                Alternatives::OnlyThatFits => that_fits.into_iter().collect(),
            };
            answer["alternatives"] = shown.into_iter().map(alternative).collect();
            answer["not_in_plan"] = left_out.iter().take(detail.left_out).cloned().collect();
            if step > 0 {
                answer["shortened"] = json!(detail.shortened(plans.len(), left_out.len()));
            }
            if answer.to_string().chars().count() <= MOST_CHARACTERS {
                break;
            }
        }
    }

    /// The missions that resolve if this plan is followed: its own, and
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

    pub fn score(&self, model: &Model, plan: &Plan) -> f64 {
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

    pub fn choice<'b, 'c>(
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
            match self.choice(model, plan, i) {
                None => idle.push(self.idle_row(member)),
                Some(choice) => {
                    let mut row = self.mission_row(model, member, choice, detail);
                    if self.wants[choice.want].target.is_none() {
                        let most = detail.other_targets;
                        self.add_other_targets(model, plan, i, choice, most, &mut row);
                    }
                    missions.push(row);
                }
            }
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

    /// A councilor without a mission in the plan.
    fn idle_row(&self, member: &Member) -> Value {
        let mut row = json!({"councilor": member.name()});
        if let Some(current) = current_mission(member) {
            row["keeps"] = current;
        }
        if no_odds::has_none(self.o, member.record.id) {
            row["note"] = json!("No odds for any mission: may be detained or unable to act.");
        }
        row
    }

    fn mission_row(
        &self,
        model: &Model,
        member: &Member,
        choice: &Choice,
        detail: &Detail,
    ) -> Value {
        let Source { entry, chance, .. } = model.sources[choice.source];
        let spent = choice.spend.map_or(0.0, |(_, amount)| amount);
        let mut row = json!({
            "councilor": entry.councilor,
            "mission": entry.mission,
            "mission_name": entry.mission_name,
            "target": entry.target,
            "spend": spent,
            "resource": entry.resource,
            "chance": chance,
            "weight": self.wants[choice.want].weight,
        });
        add_assigned(&mut row, member, entry, current_mission(member));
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
        row
    }

    /// For a mission that could have any target: how many there were, and the
    /// next ones by worth for this councilor at no higher spend.
    fn add_other_targets(
        &self,
        model: &Model<'a>,
        plan: &Plan,
        person: usize,
        choice: &Choice,
        most: usize,
        row: &mut Value,
    ) {
        let want = &self.wants[choice.want];
        let considered: BTreeSet<i64> = self
            .team
            .iter()
            .flat_map(|m| self.entries_for(want, m))
            .map(|e| e.target.id)
            .collect();
        let others = self.other_targets(model, plan, person, choice);
        let chosen = model.sources[choice.source];
        let as_good = others.iter().filter(|(_, s)| s.worth >= chosen.worth);
        row["targets_considered"] = json!(considered.len());
        row["other_targets_as_good"] = json!(as_good.count());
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

    /// The targets that the plan leaves free for the mission of `choice`, by descending worth.
    /// Each has the step that is worth the most at no higher spend.
    fn other_targets(
        &self,
        model: &Model<'a>,
        plan: &Plan,
        person: usize,
        choice: &Choice,
    ) -> Vec<(&'a Ref, Step)> {
        let limit = choice.spend.map_or(0.0, |(_, amount)| amount);
        let mut taken: BTreeSet<usize> = BTreeSet::new();
        for i in 0..self.team.len() {
            match self.choice(model, plan, i) {
                Some(choice) => _ = taken.insert(choice.key),
                None => taken.extend(&model.problem.people[i].holds),
            }
        }
        // From the odds, as the search drops choices that it can do without.
        let mut others: Vec<(&Ref, Step)> = self
            .entries_for(&self.wants[choice.want], &self.team[person])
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
        others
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
                let choice = self.choice(model, plan, i)?;
                let member = &self.team[i];
                let mut row = brief(model, choice);
                row["councilor"] = json!(member.name());
                row["mission"] = json!(self.wants[choice.want].mission_name);
                let entry = model.sources[choice.source].entry;
                add_assigned(&mut row, member, entry, member.current.map(Value::from));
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
}

/// The target of a choice, with its spend and chance.
pub(super) fn brief(model: &Model, choice: &Choice) -> Value {
    let Source { entry, chance, .. } = model.sources[choice.source];
    let mut row = json!({"target": entry.target, "chance": chance});
    if let Some((_, amount)) = choice.spend {
        row["spend"] = json!(amount);
        row["resource"] = json!(entry.resource);
    }
    row
}

/// The mission that `member` already has, if it can still be changed.
fn current_mission(member: &Member) -> Option<Value> {
    let mission = member.current?;
    Some(json!({"mission": mission, "target": member.record.mission_target}))
}

/// Says whether `member` already has the mission of `entry`, or that it replaces `current`.
fn add_assigned(row: &mut Value, member: &Member, entry: &Entry, current: Option<Value>) {
    if member.already_has(entry) {
        row["already_assigned"] = json!(true);
        if !entry.certain {
            row["assigned_note"] = json!(ASSIGNED_WITH_SLIDER);
        }
    } else if let Some(current) = current {
        row["replaces"] = current;
    }
}

/// An alternative without what it has in common with the first plan. A field that differs in part
/// is given whole, so that a reader takes only equal parts for equal.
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

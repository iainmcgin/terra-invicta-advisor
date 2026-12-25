//! Why wanted entries are not in the plan.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use super::Planner;
use super::model::Model;
use super::report::brief;
use super::solve::{Demand, EQUAL, EXTRA_STEPS, Effort, Plan, Solver};
use super::want::Want;
use crate::rounding::round4;
use crate::steps;

/// Why an entry is not in the plan.
enum Reason {
    BetterElsewhere,
    Other(String),
}

/// What a search for a plan that has the entry gives.
struct Trial {
    reason: Reason,
    /// The best plan with the entry, for its row. Empty if none was found.
    fields: Map<String, Value>,
}

impl<'a> Planner<'a> {
    /// The wanted entries that the plan does not fulfil, and why.
    pub fn left_out(&self, model: &Model<'a>, solver: &Solver, plan: Option<&Plan>) -> Vec<Value> {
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
                Some(reason) => Reason::Other(reason.clone()),
                None => match self.reason_without_search(model, plan, w, &used) {
                    Some(reason) => reason,
                    None => {
                        let trial = self.try_with(model, solver, plan, w, &mut effort);
                        for (field, value) in trial.fields {
                            row[field] = value;
                        }
                        trial.reason
                    }
                },
            };
            row["reason"] = json!(match reason {
                Reason::BetterElsewhere => self.better_elsewhere(model, plan, w).to_string(),
                Reason::Other(reason) => reason,
            });
            rows.push(row);
        }
        rows
    }

    /// `None`: only another search can tell.
    fn reason_without_search(
        &self,
        model: &Model<'a>,
        plan: Option<&Plan>,
        w: usize,
        used: &BTreeSet<usize>,
    ) -> Option<Reason> {
        let want = &self.wants[w];
        if self.able(model, w).next().is_none() {
            return Some(Reason::Other(self.why_no_choice(want)));
        }
        if let (Some(plan), Some(target)) = (plan, &want.target) {
            let in_plan = (0..self.team.len())
                .filter_map(|i| self.choice(model, plan, i))
                .map(|c| model.sources[c.source].entry)
                .any(|e| e.mission == want.mission && e.target.id == target.id);
            if in_plan {
                let reason = "Another entry already puts this mission on this target in the plan.";
                return Some(Reason::Other(reason.to_string()));
            }
        }
        // An entry like this one is in the plan, so a plan that fulfils one of
        // them says nothing about fulfilling both.
        let same = &model.problem.same;
        let is_doubled = used.iter().any(|u| same[*u] == same[w]);
        is_doubled.then_some(Reason::BetterElsewhere)
    }

    /// The people with a choice for an entry.
    fn able(&self, model: &Model, w: usize) -> impl Iterator<Item = usize> {
        let people = model.problem.people.iter().enumerate();
        people
            .filter(move |(_, person)| person.choices.iter().any(|c| c.want == w))
            .map(|(i, _)| i)
    }

    fn better_elsewhere(&self, model: &Model, plan: Option<&Plan>, w: usize) -> &'static str {
        if plan.is_some_and(|plan| self.able(model, w).all(|i| plan.picks[i].is_some())) {
            "Every councilor who could do it is better used elsewhere in the plan."
        } else {
            "The resources or targets that it needs are better used elsewhere in the plan."
        }
    }

    /// Searches for the best plan that has the entry.
    fn try_with(
        &self,
        model: &Model<'a>,
        solver: &Solver,
        plan: Option<&Plan>,
        w: usize,
        effort: &mut Effort,
    ) -> Trial {
        let demand = Demand {
            want: Some(w),
            people: Vec::new(),
        };
        effort.exhausted = false;
        let with_it = solver.best(&demand, f64::NEG_INFINITY, effort);
        let Some(with_it) = with_it else {
            let reason = if effort.exhausted {
                "The search stopped before it found a plan with this mission.".to_string()
            } else {
                self.why_not_affordable(model, w)
            };
            return Trial {
                reason: Reason::Other(reason),
                fields: Map::new(),
            };
        };
        let mut fields = Map::new();
        let same = &model.problem.same;
        let mut choices =
            (0..self.team.len()).filter_map(|i| Some((i, self.choice(model, &with_it, i)?)));
        if let Some((doer, choice)) = choices.find(|(_, c)| same[c.want] == same[w]) {
            let mut best_try = brief(model, choice);
            best_try["councilor"] = json!(self.team[doer].name());
            fields.insert("best_with_it".into(), best_try);
        }
        let score = self.score(model, &with_it);
        fields.insert("score_with_it".into(), json!(round4(score)));
        if effort.exhausted {
            let note = "The search stopped at its limit, so it may be higher.";
            fields.insert("score_note".into(), json!(note));
        }
        let best = plan.map_or(0.0, |p| self.score(model, p));
        let reason = if score >= best - EQUAL {
            Reason::Other("An equally good plan includes it.".to_string())
        } else {
            Reason::BetterElsewhere
        };
        Trial { reason, fields }
    }

    /// Why an entry has no choices.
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

    /// Why an entry with choices is in none of the possible plans.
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

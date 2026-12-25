//! The question as the search of `solve` takes it.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::solve::{Choice, MOST_PEOPLE, Person, Problem};
use super::want::{Want, may_be_unable};
use super::{Member, Planner, Refund, refund};
use crate::contract::Entry;
use crate::names::same_target;
use crate::no_odds;
use crate::odds::WHY_NO_ODDS;
use crate::steps;

/// Taken off the value of a choice that replaces an assigned mission, to decide between plans of
/// equal score. Even for a full council, it outweighs `SPENDING_ALL`. Both are far below the
/// least that a mission can be worth: a weight of 0.001 at a chance of 1%.
const REPLACING: f64 = 2e-7;
/// The same for a choice that spends the whole stock of a resource, and in proportion for less.
const SPENDING_ALL: f64 = 1e-8;

/// The least that the cheapest step of a mission is worth, however high the price.
/// At the smallest weight it is still more than `REPLACING` and `SPENDING_ALL`.
const LEAST_WORTH: f64 = 0.001;

/// Where a `Choice` came from.
#[derive(Clone, Copy)]
pub(super) struct Source<'a> {
    pub entry: &'a Entry,
    pub chance: f64,
    /// The chance less the price of the spend.
    pub worth: f64,
}

/// One spend in the odds that `min_chance` and the stock do not rule out.
pub(super) struct Step {
    pub spend: f64,
    pub chance: f64,
    pub worth: f64,
}

/// By mission and target: the `key` of a `Choice`.
type Keys<'a> = HashMap<(&'a str, i64), usize>;

/// What reading the choices of all councilors collects.
#[derive(Default)]
struct Found<'a> {
    sources: Vec<Source<'a>>,
    keys: Keys<'a>,
    /// By mission, and target if an entry asks for that target by name.
    kinds: HashMap<(&'a str, Option<i64>), usize>,
    /// Resources that a choice would spend, but whose stock is not known.
    unknown_stock: BTreeSet<&'a String>,
}

impl<'a> Found<'a> {
    /// The key and kind of an entry, new ones if it is the first with them.
    fn number(&mut self, entry: &'a Entry, is_named: bool) -> (usize, usize) {
        let (mission, target) = (entry.mission.as_str(), entry.target.id);
        let next = self.keys.len();
        let key = *self.keys.entry((mission, target)).or_insert(next);
        let next = self.kinds.len();
        let kind = (mission, is_named.then_some(target));
        (key, *self.kinds.entry(kind).or_insert(next))
    }
}

/// The question as the search takes it. Its people are the team, in order, and
/// its resources those of `Stock::amounts`, in order.
pub(super) struct Model<'a> {
    pub problem: Problem,
    pub sources: Vec<Source<'a>>,
    pub keys: Keys<'a>,
    /// Why a better plan may exist than the odds and the stock can show.
    pub gaps: Vec<String>,
    /// By person: whether reassigning them returns an amount that is not known.
    pub unknown_refund: Vec<bool>,
}

impl<'a> Planner<'a> {
    fn entries_of(&self, member: &Member, mission: &str) -> impl Iterator<Item = &'a Entry> {
        let id = member.record.id;
        let mine = self.o.entries.iter().filter(move |e| e.councilor.id == id);
        mine.filter(move |e| e.mission == mission)
    }

    pub fn refund(&self, member: &Member<'a>) -> Refund<'a> {
        refund(self.o, member)
    }

    /// Whether a councilor can be used for an entry.
    fn may_do(&self, want: &Want, member: &Member) -> bool {
        let id = member.record.id;
        want.impossible.is_none() && want.councilor.as_ref().is_none_or(|c| c.id == id)
    }

    /// The odds an entry can use: any target, or the one it names.
    pub fn entries_for<'b>(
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
                // For those without any odds, `may_be_unable` says it.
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

    /// The spends of an entry that can be used, cheapest first. These leave out each spend of a
    /// resource whose stock is not known.
    pub fn steps(&self, entry: &Entry) -> Vec<Step> {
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
    pub fn model(&self) -> Result<Model<'a>, String> {
        if self.team.len() > MOST_PEOPLE {
            return Err(format!(
                "plan_missions can plan for at most {MOST_PEOPLE} councilors. You have {}.",
                self.team.len()
            ));
        }
        let mut gaps = self.missing_odds();
        let mut found = Found::default();
        let mut people: Vec<Person> = self
            .team
            .iter()
            .map(|member| Person {
                choices: self.choices(member, &mut found),
                ..Person::default()
            })
            .collect();
        for resource in &found.unknown_stock {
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
            person.holds = self.held(member, &found.keys, &mut gaps);
            if member.record.unknown.iter().any(|u| u == "current_mission") {
                gaps.push(format!(
                    "It is not known whether {} already has a mission.",
                    member.name()
                ));
            }
        }

        let first_like = |want: &Want| self.wants.iter().position(|other| other.is_same(want));
        let stock = self.stock.amounts.iter();
        let mut problem = Problem {
            people,
            same: self
                .wants
                .iter()
                .map(|want| first_like(want).unwrap_or(0))
                .collect(),
            available: stock
                .map(|(name, amount)| amount - self.stock.kept(name))
                .collect(),
        };
        problem.prune();
        Ok(Model {
            problem,
            sources: found.sources,
            keys: found.keys,
            gaps,
            unknown_refund,
        })
    }

    /// What `member` can do for each wanted entry, at each spend.
    fn choices(&self, member: &Member, found: &mut Found<'a>) -> Vec<Choice> {
        let mut choices = Vec::new();
        for (w, want) in self.wants.iter().enumerate() {
            for entry in self.entries_for(want, member) {
                let (key, kind) = found.number(entry, self.is_named(entry));
                let resource = entry.resource.as_ref();
                let stocked =
                    resource.and_then(|r| self.stock.amounts.keys().position(|known| known == r));
                if let Some(r) = resource
                    && stocked.is_none()
                    && steps::payable(entry).any(|c| c.spend > 0.0)
                {
                    found.unknown_stock.insert(r);
                }
                for step in self.steps(entry) {
                    let spend = stocked
                        .filter(|_| step.spend > 0.0)
                        .map(|r| (r, step.spend));
                    choices.push(Choice {
                        want: w,
                        kind,
                        key,
                        value: want.weight * step.worth - self.taken_off(member, entry, spend),
                        spend,
                        source: found.sources.len(),
                    });
                    found.sources.push(Source {
                        entry,
                        chance: step.chance,
                        worth: step.worth,
                    });
                }
            }
        }
        choices
    }

    /// Whether some wanted entry asks for this mission on this target by name.
    fn is_named(&self, entry: &Entry) -> bool {
        self.wants.iter().any(|want| {
            let target = want.target.as_ref();
            want.mission == entry.mission && target.is_some_and(|t| t.id == entry.target.id)
        })
    }

    /// What decides between plans of equal score: see `REPLACING`.
    fn taken_off(&self, member: &Member, entry: &Entry, spend: Option<(usize, f64)>) -> f64 {
        let replaces = member.current.is_some() && !member.already_has(entry);
        let share = spend.map_or(0.0, |(r, amount)| {
            let stock = self.stock.amounts.values().nth(r).copied();
            (amount / stock.unwrap_or(0.0).max(amount)).min(1.0)
        });
        let replacing = if replaces { REPLACING } else { 0.0 };
        replacing + share * SPENDING_ALL
    }

    /// The keys that `member` occupies while they keep their mission.
    fn held(&self, member: &Member, keys: &Keys, gaps: &mut Vec<String>) -> Vec<usize> {
        let Some(current) = member.current else {
            return Vec::new();
        };
        let target = member.record.mission_target.as_deref();
        let entries = self.o.entries.iter().filter(|e| e.mission_name == current);
        let matching: Vec<&Entry> = entries
            .filter(|e| target.is_some_and(|t| same_target(t, &e.target.name)))
            .collect();
        // A target that is in the odds but not wanted has no key, and needs none.
        if matching.is_empty() && self.wants.iter().any(|w| w.mission_name == current) {
            gaps.push(format!(
                "{} already has {current}, but its target could not be matched with one \
                 in the odds. A plan may give another councilor the same target.",
                member.name()
            ));
        }
        let held: BTreeSet<usize> = matching
            .iter()
            .filter_map(|e| keys.get(&(e.mission.as_str(), e.target.id)).copied())
            .collect();
        held.into_iter().collect()
    }
}

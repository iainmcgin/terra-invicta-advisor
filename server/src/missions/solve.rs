//! The search behind `plan_missions`: who does what, at what spend, for the
//! highest total value. The game does not appear here, only people, choices and
//! budgets.
//!
//! Branch and bound over the wanted entries. The upper bound prices each
//! resource (a Lagrangian relaxation) instead of limiting it, and then matches
//! people to entries exactly. Any price of zero or more gives a valid bound, so
//! the choice of prices affects only the speed.

use std::collections::{BTreeSet, HashMap, HashSet};

/// Absorbs rounding when a cost is compared with a stock.
const TOLERANCE: f64 = 1e-9;

/// Steps of the search for the alternatives, for all entries left out together, and for unknown
/// refunds. As with `STEPS` in `report`, the tables are not counted.
pub(super) const EXTRA_STEPS: usize = 200_000;

/// Scores closer than this are equal. It is more than `REPLACING` and `SPENDING_ALL` take off a
/// whole plan.
pub(super) const EQUAL: f64 = 5e-6;

/// The table of bounds has one row for each set of people.
pub(super) const MOST_PEOPLE: usize = 12;

/// One way for one person to fulfil one wanted entry.
#[derive(Clone, Debug)]
pub(super) struct Choice {
    pub want: usize,
    /// What makes two plans different: the mission, and the target if an entry
    /// asks for that target by name.
    pub kind: usize,
    /// The mission and target. Only one person can take each.
    pub key: usize,
    pub value: f64,
    /// The resource and how much of it, if that is more than zero.
    pub spend: Option<(usize, f64)>,
    /// Where the caller finds this choice again.
    pub source: usize,
}

impl Choice {
    fn amount(&self) -> f64 {
        self.spend.map_or(0.0, |(_, amount)| amount)
    }

    /// At least as good, for no more of the same resource.
    fn covers(&self, other: &Choice) -> bool {
        self.value >= other.value
            && match (self.spend, other.spend) {
                (None, _) => true,
                (Some((a, amount)), Some((b, limit))) => a == b && amount <= limit,
                (Some(_), None) => false,
            }
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct Person {
    /// By resource: what comes back when this person gets a new mission.
    pub refund: Vec<f64>,
    /// The keys this person keeps occupied without a new mission.
    pub holds: Vec<usize>,
    pub choices: Vec<Choice>,
}

#[derive(Clone, Debug)]
pub(super) struct Problem {
    pub people: Vec<Person>,
    /// By wanted entry: equal numbers for entries that are the same in all
    /// respects, so that the search tries them in one order only.
    pub same: Vec<usize>,
    /// By resource: the stock less what must be kept. Can be below zero.
    pub available: Vec<f64>,
}

/// By person: the index of their choice.
pub(super) type Picks = Vec<Option<usize>>;

#[derive(Clone, Debug)]
pub(super) struct Plan {
    pub picks: Picks,
    pub value: f64,
}

/// What a plan must have, beyond the rules of the problem.
#[derive(Default)]
pub(super) struct Demand {
    pub want: Option<usize>,
    /// People who must get a mission, of a kind not in the set beside them.
    pub people: Vec<(usize, HashSet<usize>)>,
}

/// How many steps the search may still take. When none are left it stops with
/// what it has.
pub(super) struct Effort {
    pub steps: usize,
    pub exhausted: bool,
}

impl Effort {
    pub fn new(steps: usize) -> Self {
        Self {
            steps,
            exhausted: false,
        }
    }
}

impl Problem {
    /// Whether the choices of this plan can all be made together.
    fn allows(&self, picks: &Picks) -> bool {
        let mut taken = HashSet::new();
        for (person, pick) in self.people.iter().zip(picks) {
            if let Some(pick) = pick
                && !taken.insert(person.choices[*pick].key)
            {
                return false;
            }
        }
        // Two people who already hold the same key may keep it.
        let mut idle = self.people.iter().zip(picks).filter(|(_, p)| p.is_none());
        if idle.any(|(person, _)| person.holds.iter().any(|key| taken.contains(key))) {
            return false;
        }
        (0..self.available.len()).all(|r| {
            let (spent, returned) = self.flow(picks, r);
            // With less in stock than is to be kept, a plan may still spend nothing,
            // or what comes back: a mission already paid for can stay.
            spent == 0.0 || spent - returned <= self.available[r].max(0.0) + TOLERANCE
        })
    }

    /// How much of a resource a plan spends, and how much comes back.
    pub fn flow(&self, picks: &Picks, resource: usize) -> (f64, f64) {
        let mut flow = (0.0, 0.0);
        for (person, pick) in self.people.iter().zip(picks) {
            let Some(pick) = pick else { continue };
            if let Some((r, amount)) = person.choices[*pick].spend
                && r == resource
            {
                flow.0 += amount;
            }
            flow.1 += person.refund[resource];
        }
        flow
    }

    /// The person and kind of each mission in a plan.
    pub fn signature(&self, picks: &Picks) -> BTreeSet<(usize, usize)> {
        let pairs = self.people.iter().zip(picks).enumerate();
        pairs
            .filter_map(|(i, (person, pick))| Some((i, person.choices[(*pick)?].kind)))
            .collect()
    }

    /// Drops choices that some best plan does without, whatever is demanded.
    ///
    /// The other people can occupy only so many keys. If more choices than that,
    /// each with its own key, cover this one, then one of them is always free to
    /// take its place. They must be of the same person, entry and kind, so that
    /// the swap changes neither who does what nor what a `Demand` asks for.
    pub fn prune(&mut self) {
        let occupied: Vec<usize> = self.people.iter().map(|p| p.holds.len().max(1)).collect();
        let total: usize = occupied.iter().sum();
        for (person, own) in self.people.iter_mut().zip(&occupied) {
            let others = total - own;
            let mut groups: HashMap<(usize, usize), Vec<Choice>> = HashMap::new();
            // In this order nothing is covered only by what comes after it.
            person.choices.sort_by(|a, b| {
                a.amount()
                    .total_cmp(&b.amount())
                    .then(b.value.total_cmp(&a.value))
                    .then(a.key.cmp(&b.key))
            });
            for choice in person.choices.drain(..) {
                let kept = groups.entry((choice.want, choice.kind)).or_default();
                let mut keys = HashSet::new();
                let mut same_key = false;
                for better in kept.iter().filter(|k| k.covers(&choice)) {
                    same_key |= better.key == choice.key;
                    keys.insert(better.key);
                }
                if !same_key && keys.len() <= others {
                    kept.push(choice);
                }
            }
            person.choices = groups.into_values().flatten().collect();
            // A hash map has no fixed order, and equal plans must not vary
            // between calls.
            person.choices.sort_by(|a, b| {
                (a.want, a.kind)
                    .cmp(&(b.want, b.kind))
                    .then(a.amount().total_cmp(&b.amount()))
                    .then(b.value.total_cmp(&a.value))
                    .then(a.key.cmp(&b.key))
            });
        }
    }
}

/// A problem with prices for its resources.
pub(super) struct Solver<'a> {
    problem: &'a Problem,
    prices: Vec<f64>,
}

impl<'a> Solver<'a> {
    pub fn new(problem: &'a Problem) -> Self {
        assert!(problem.people.len() <= MOST_PEOPLE, "too many people");
        let mut solver = Self {
            problem,
            prices: vec![0.0; problem.available.len()],
        };
        solver.set_prices();
        solver
    }

    /// Lowers the bound on the whole problem, one price at a time. The bound is
    /// convex in each price, so a ternary search finds the lowest point.
    fn set_prices(&mut self) {
        let choices = || self.problem.people.iter().flat_map(|p| &p.choices);
        let mut limits = vec![0.0_f64; self.prices.len()];
        for choice in choices() {
            if let Some((r, amount)) = choice.spend {
                limits[r] = limits[r].max(choice.value / amount);
            }
        }
        let bound = |solver: &Self| {
            let search = Search::new(solver, &Demand::default());
            search.ceiling + search.best_from[0][search.everyone()]
        };
        for _ in 0..2 {
            for (r, limit) in limits.iter().enumerate() {
                if *limit == 0.0 {
                    continue;
                }
                let (mut low, mut high) = (0.0, *limit);
                for _ in 0..25 {
                    let third = (high - low) / 3.0;
                    let mut at = |price| {
                        self.prices[r] = price;
                        bound(self)
                    };
                    if at(low + third) <= at(high - third) {
                        high -= third;
                    } else {
                        low += third;
                    }
                }
                // Zero is common, when there is enough of the resource, and the
                // search only comes close to it.
                self.prices[r] = 0.0;
                let free = bound(self);
                self.prices[r] = low;
                if free <= bound(self) {
                    self.prices[r] = 0.0;
                }
            }
        }
    }

    /// The best plan that meets the demand and is worth more than `floor`.
    pub fn best(&self, demand: &Demand, floor: f64, effort: &mut Effort) -> Option<Plan> {
        let mut search = Search::new(self, demand);
        search.floor = floor;
        search.visit(0, search.everyone(), 0.0, effort);
        let mut plan = search.best?;
        self.spend_less(&mut plan);
        Some(plan)
    }

    /// Takes a cheaper choice of the same person, entry and kind if the plan stays as good. The
    /// search stops at the first of several equal plans, so it can miss one.
    fn spend_less(&self, plan: &mut Plan) {
        for (i, person) in self.problem.people.iter().enumerate() {
            let Some(pick) = plan.picks[i] else { continue };
            let current = &person.choices[pick];
            let mut better: Vec<usize> = (0..person.choices.len())
                .filter(|c| {
                    let c = &person.choices[*c];
                    (c.want, c.kind) == (current.want, current.kind)
                        && c.covers(current)
                        && c.amount() < current.amount()
                })
                .collect();
            better.sort_by(|a, b| {
                let amount = |c: &usize| person.choices[*c].amount();
                amount(a).total_cmp(&amount(b))
            });
            for choice in better {
                plan.picks[i] = Some(choice);
                if self.problem.allows(&plan.picks) {
                    break;
                }
                plan.picks[i] = Some(pick);
            }
        }
        plan.value = value(self.problem, &plan.picks);
    }
}

fn value(problem: &Problem, picks: &Picks) -> f64 {
    let pairs = problem.people.iter().zip(picks);
    pairs
        .filter_map(|(person, pick)| Some(person.choices[(*pick)?].value))
        .sum()
}

/// All that decides which choices are still open, and what they can add.
#[derive(PartialEq, Eq, Hash)]
struct State {
    at: usize,
    free: usize,
    /// The first person who can take the next entry: see `turn`.
    first: usize,
    /// By resource, as bits. What came back follows from `free`.
    spent: Vec<u64>,
    /// The taken keys that someone still free could want or holds.
    taken: Vec<usize>,
}

/// By person and place in the order: choices with their priced value, and their index.
type Priced = Vec<Vec<Vec<(f64, usize)>>>;

struct Search<'a> {
    problem: &'a Problem,
    /// The wanted entries in the order they are decided. Equal ones are adjacent.
    order: Vec<usize>,
    /// The first entry must be fulfilled.
    forced: bool,
    /// By person and place in `order`: allowed choices with their value less the
    /// price of what they spend, plus that of what comes back, best first.
    priced: Priced,
    /// By place in `order` and set of people still free: the most priced value
    /// that they can add from there on. Minus infinity if a person who must
    /// get a mission cannot get one from there.
    best_from: Vec<Vec<f64>>,
    /// By person and key: the last place in `order` where they have a choice with
    /// that key. For a key they hold, past every place.
    last_use: Vec<HashMap<usize, usize>>,
    /// The highest priced value with which each state was searched.
    seen: HashMap<State, f64>,
    /// By person: one past the last place in `order` where they have a choice.
    end: Vec<usize>,
    /// The price of everything available, which every bound includes.
    ceiling: f64,
    margin: f64,
    floor: f64,
    picks: Picks,
    best: Option<Plan>,
}

fn everyone(people: usize) -> usize {
    (1 << people) - 1
}

/// The wanted entries, the forced one first and then those worth the most. Equal ones are
/// adjacent.
fn decision_order(problem: &Problem, forced: Option<usize>) -> Vec<usize> {
    let mut worth = vec![0.0_f64; problem.same.len()];
    for choice in problem.people.iter().flat_map(|p| &p.choices) {
        worth[choice.want] = worth[choice.want].max(choice.value);
    }
    let mut order: Vec<usize> = (0..problem.same.len()).collect();
    // Entries that are the same have the same worth.
    order.sort_by(|a, b| {
        let is_forced = |want: &usize| Some(problem.same[*want]) == forced;
        is_forced(b)
            .cmp(&is_forced(a))
            .then(worth[*b].total_cmp(&worth[*a]))
            .then(problem.same[*a].cmp(&problem.same[*b]))
            .then(a.cmp(b))
    });
    order
}

/// The choices that `demand` allows, by descending priced value.
fn priced_choices(solver: &Solver, demand: &Demand, order: &[usize]) -> Priced {
    let people = &solver.problem.people;
    let mut place = vec![0; order.len()];
    for (at, want) in order.iter().enumerate() {
        place[*want] = at;
    }
    let mut priced = vec![vec![Vec::new(); order.len()]; people.len()];
    for (i, person) in people.iter().enumerate() {
        let refund = person.refund.iter().zip(&solver.prices);
        let returned: f64 = refund.map(|(amount, price)| amount * price).sum();
        for (c, choice) in person.choices.iter().enumerate() {
            let barred = demand
                .people
                .iter()
                .any(|(who, kinds)| *who == i && kinds.contains(&choice.kind));
            if !barred {
                let cost = choice.spend.map_or(0.0, |(r, n)| n * solver.prices[r]);
                priced[i][place[choice.want]].push((choice.value - cost + returned, c));
            }
        }
        for choices in &mut priced[i] {
            choices.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        }
    }
    priced
}

/// `Search::best_from`, from the last of the `places` back to the first.
fn best_from(priced: &Priced, places: usize, forced: bool, demand: &Demand) -> Vec<Vec<f64>> {
    let needed = demand.people.iter().fold(0, |set, (i, _)| set | 1 << i);
    let sets = 1_usize << priced.len();
    let mut best_from = vec![vec![0.0; sets]; places + 1];
    for (set, best) in best_from[places].iter_mut().enumerate() {
        if set & needed != 0 {
            *best = f64::NEG_INFINITY;
        }
    }
    for at in (0..places).rev() {
        for set in 0..sets {
            let mut best = if at == 0 && forced {
                f64::NEG_INFINITY
            } else {
                best_from[at + 1][set]
            };
            for (i, choices) in priced.iter().enumerate() {
                if set & 1 << i != 0
                    && let Some((worth, _)) = choices[at].first()
                {
                    best = best.max(worth + best_from[at + 1][set & !(1 << i)]);
                }
            }
            best_from[at][set] = best;
        }
    }
    best_from
}

/// `Search::last_use`.
fn last_use(problem: &Problem, priced: &Priced) -> Vec<HashMap<usize, usize>> {
    let mut last_use = vec![HashMap::new(); problem.people.len()];
    for (i, person) in problem.people.iter().enumerate() {
        for (at, choices) in priced[i].iter().enumerate() {
            for (_, choice) in choices {
                last_use[i].insert(person.choices[*choice].key, at);
            }
        }
        for key in &person.holds {
            last_use[i].insert(*key, usize::MAX);
        }
    }
    last_use
}

impl<'a> Search<'a> {
    fn new(solver: &Solver<'a>, demand: &Demand) -> Self {
        let problem = solver.problem;
        let people = problem.people.len();

        let forced = demand.want.map(|want| problem.same[want]);
        let order = decision_order(problem, forced);
        let priced = priced_choices(solver, demand, &order);
        let best_from = best_from(&priced, order.len(), forced.is_some(), demand);
        let end = priced
            .iter()
            .map(|places| {
                let last = places.iter().rposition(|choices| !choices.is_empty());
                last.map_or(0, |place| place + 1)
            })
            .collect();
        let last_use = last_use(problem, &priced);
        let ceiling: f64 = problem
            .available
            .iter()
            .zip(&solver.prices)
            .map(|(amount, price)| amount.max(0.0) * price)
            .sum();
        let root = ceiling + best_from[0][everyone(people)];
        Self {
            problem,
            order,
            forced: forced.is_some(),
            priced,
            best_from,
            end,
            last_use,
            seen: HashMap::new(),
            ceiling,
            // Far above the rounding of these sums, far below any real gain.
            margin: if root.is_finite() { root * 1e-13 } else { 0.0 },
            floor: f64::NEG_INFINITY,
            picks: vec![None; people],
            best: None,
        }
    }

    /// The set of all people.
    fn everyone(&self) -> usize {
        everyone(self.problem.people.len())
    }

    /// Whether plans worth at most `bound` cannot be improvements.
    fn hopeless(&self, bound: f64) -> bool {
        bound <= self.floor + self.margin
    }

    /// Decides the entry at `at` and those after it. `free` is the set of people
    /// without a mission, and `priced` the priced value so far.
    fn visit(&mut self, at: usize, free: usize, priced: f64, effort: &mut Effort) {
        if self.hopeless(self.ceiling + priced + self.best_from[at][free]) {
            return;
        }
        if effort.steps == 0 {
            effort.exhausted = true;
            return;
        }
        effort.steps -= 1;
        if at == self.order.len() {
            let value = value(self.problem, &self.picks);
            if value > self.floor && self.problem.allows(&self.picks) {
                self.floor = value;
                self.best = Some(Plan {
                    picks: self.picks.clone(),
                    value,
                });
            }
            return;
        }
        if !self.affordable(free) || self.stuck(at, free) {
            return;
        }

        let (first, skippable) = self.turn(at);
        // The same state can be reached in many ways, above all when targets are
        // much alike. Only a higher value than before can lead to a better plan.
        let state = self.state(at, free, first);
        match self.seen.get(&state) {
            Some(before) if *before >= priced => return,
            _ => _ = self.seen.insert(state, priced),
        }

        let mut next: Vec<(f64, f64, usize, Option<usize>)> = Vec::new();
        if skippable {
            next.push((self.best_from[at + 1][free], 0.0, 0, None));
        }
        for i in (first..self.picks.len()).filter(|i| free & 1 << i != 0) {
            let rest = self.best_from[at + 1][free & !(1 << i)];
            for (worth, choice) in &self.priced[i][at] {
                if self.hopeless(self.ceiling + priced + worth + rest) {
                    break;
                }
                next.push((worth + rest, *worth, i, Some(*choice)));
            }
        }
        // Stable, so that equal ones stay in order: cheapest first.
        next.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (bound, worth, i, choice) in next {
            if self.hopeless(self.ceiling + priced + bound) {
                break;
            }
            let Some(choice) = choice else {
                self.visit(at + 1, free, priced, effort);
                continue;
            };
            let key = self.problem.people[i].choices[choice].key;
            if self.taken_keys().any(|taken| taken == key) {
                continue;
            }
            self.picks[i] = Some(choice);
            self.visit(at + 1, free & !(1 << i), priced + worth, effort);
            self.picks[i] = None;
        }
    }

    /// The first person who can take the entry at `at`, and whether it can be left out. Of entries
    /// that are the same, later ones go to later people, and none is fulfilled after one is not.
    fn turn(&self, at: usize) -> (usize, bool) {
        let group = |at: usize| self.problem.same[self.order[at]];
        if at == 0 || group(at) != group(at - 1) {
            return (0, !(self.forced && at == 0));
        }
        let previous = self.order[at - 1];
        let holder = (0..self.picks.len()).find(|i| {
            self.picks[*i].is_some_and(|c| self.problem.people[*i].choices[c].want == previous)
        });
        (holder.map_or(self.picks.len(), |i| i + 1), true)
    }

    /// The keys of the choices made so far.
    fn taken_keys(&self) -> impl Iterator<Item = usize> {
        let picked = self.picks.iter().zip(&self.problem.people);
        picked.filter_map(|(pick, person)| Some(person.choices[(*pick)?].key))
    }

    fn state(&self, at: usize, free: usize, first: usize) -> State {
        let picked = self.picks.iter().zip(&self.problem.people);
        let picked: Vec<&Choice> = picked
            .filter_map(|(pick, person)| Some(&person.choices[(*pick)?]))
            .collect();
        let mut spent = vec![0.0; self.problem.available.len()];
        for (r, amount) in picked.iter().filter_map(|c| c.spend) {
            spent[r] += amount;
        }
        let matters = |key: &usize| {
            let people = self.last_use.iter().enumerate();
            people
                .filter(|(i, _)| free & 1 << i != 0)
                .any(|(_, last)| last.get(key).is_some_and(|last| *last >= at))
        };
        let mut taken: Vec<usize> = picked.iter().map(|c| c.key).filter(matters).collect();
        taken.sort_unstable();
        State {
            at,
            free,
            first,
            spent: spent.into_iter().map(f64::to_bits).collect(),
            taken,
        }
    }

    /// Whether someone holds a key that is now taken, and can no longer get
    /// another mission.
    fn stuck(&self, at: usize, free: usize) -> bool {
        let people = self.problem.people.iter().enumerate();
        people
            .filter(|(i, person)| {
                free & 1 << i != 0 && self.end[*i] <= at && !person.holds.is_empty()
            })
            .any(|(_, person)| self.taken_keys().any(|key| person.holds.contains(&key)))
    }

    /// Whether the missions so far could be paid for, if everyone still free
    /// were to return what they can.
    fn affordable(&self, free: usize) -> bool {
        (0..self.problem.available.len()).all(|r| {
            let (spent, returned) = self.problem.flow(&self.picks, r);
            let more: f64 = (0..self.picks.len())
                .filter(|i| free & 1 << i != 0)
                .map(|i| self.problem.people[i].refund[r])
                .sum();
            spent == 0.0
                || spent - returned - more <= self.problem.available[r].max(0.0) + TOLERANCE
        })
    }
}

/// Adds up to `more` plans to `plans`, whose first is the best one. Each new one is the best of
/// those that differ from every plan before it. Two plans differ if some person has another kind
/// of mission.
pub(super) fn add_alternatives(
    solver: &Solver,
    plans: &mut Vec<Plan>,
    more: usize,
    effort: &mut Effort,
) {
    let people = solver.problem.people.len();
    for _ in 0..more {
        // A plan is new to each earlier one through some person. Try every
        // combination of such persons, one for each earlier plan.
        let signatures: Vec<_> = plans
            .iter()
            .map(|p| solver.problem.signature(&p.picks))
            .collect();
        let mut best: Option<Plan> = None;
        let combinations = people.pow(plans.len() as u32);
        for combination in 0..combinations {
            let mut demand: HashMap<usize, HashSet<usize>> = HashMap::new();
            let mut rest = combination;
            for signature in &signatures {
                let person = rest % people;
                rest /= people;
                let old = signature.iter().filter(|(i, _)| *i == person);
                demand
                    .entry(person)
                    .or_default()
                    .extend(old.map(|(_, kind)| *kind));
            }
            let demand = Demand {
                want: None,
                people: demand.into_iter().collect(),
            };
            let floor = best.as_ref().map_or(f64::NEG_INFINITY, |p| p.value);
            // A fair share, so that one hard combination does not use it all.
            let share = effort.steps / (combinations - combination);
            let mut part = Effort::new(share);
            if let Some(plan) = solver.best(&demand, floor, &mut part) {
                best = Some(plan);
            }
            effort.steps -= share - part.steps;
            effort.exhausted |= part.exhausted;
        }
        match best {
            Some(plan) => plans.push(plan),
            None => break,
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Marsaglia's xorshift64, so that a failure can be repeated from its seed.
    pub(in crate::missions) struct Random(pub u64);

    impl Random {
        pub fn below(&mut self, n: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) as usize % n
        }
    }

    /// Up to 3 people, 4 entries and 6 targets, with few distinct numbers so
    /// that ties and exact fits are common.
    fn problem(random: &mut Random) -> Problem {
        const TARGETS: usize = 6;
        let resources = 1 + random.below(2);
        let entries = 1 + random.below(4);
        // Of each entry: its mission, its target if it names one, its weight.
        let mut wanted: Vec<(usize, Option<usize>, usize)> = Vec::new();
        for _ in 0..entries {
            let again = !wanted.is_empty() && random.below(4) == 0;
            wanted.push(if again {
                wanted[random.below(wanted.len())]
            } else {
                let target = (random.below(2) == 0).then(|| random.below(TARGETS));
                (random.below(2), target, 1 + random.below(3))
            });
        }
        let same = wanted
            .iter()
            .map(|entry| wanted.iter().position(|e| e == entry).expect("itself"))
            .collect();
        let people = (0..1 + random.below(3))
            .map(|_| {
                let refund = (0..resources).map(|_| [0.0, 0.0, 2.0][random.below(3)]);
                let mut person = Person {
                    refund: refund.collect(),
                    ..Person::default()
                };
                if random.below(3) == 0 {
                    person.holds.push(random.below(2 * TARGETS));
                }
                for mission in 0..2 {
                    if random.below(5) == 0 {
                        continue;
                    }
                    let resource = random.below(resources + 1);
                    for target in 0..TARGETS {
                        if random.below(4) == 0 {
                            continue;
                        }
                        let mut chance = random.below(5);
                        for step in 0..3 {
                            chance += random.below(4);
                            let spend = [0.0, 1.0, 4.0][step];
                            for (want, (m, t, weight)) in wanted.iter().enumerate() {
                                if *m != mission || t.is_some_and(|t| t != target) || chance == 0 {
                                    continue;
                                }
                                let named = wanted.iter().any(|w| w.1 == Some(target) && w.0 == *m);
                                person.choices.push(Choice {
                                    want,
                                    kind: mission + if named { 2 * (target + 1) } else { 0 },
                                    key: mission + 2 * target,
                                    value: (weight * chance) as f64 / 10.0,
                                    spend: (resource < resources && spend > 0.0)
                                        .then_some((resource, spend)),
                                    source: 0,
                                });
                            }
                            if resource == resources {
                                break;
                            }
                        }
                    }
                }
                person
            })
            .collect();
        Problem {
            people,
            same,
            available: (0..resources)
                .map(|_| random.below(9) as f64 - 1.0)
                .collect(),
        }
    }

    /// Every plan there is, by the rules as the tool states them.
    fn all_plans(problem: &Problem) -> Vec<Plan> {
        fn extend(problem: &Problem, picks: &mut Picks, found: &mut Vec<Plan>) {
            if picks.len() == problem.people.len() {
                let mut chosen: Vec<(&Person, &Choice)> = Vec::new();
                let mut kept: Vec<usize> = Vec::new();
                for (person, pick) in problem.people.iter().zip(picks.iter()) {
                    match pick {
                        Some(c) => chosen.push((person, &person.choices[*c])),
                        None => kept.extend(&person.holds),
                    }
                }
                let mut keys: Vec<usize> = chosen.iter().map(|(_, c)| c.key).collect();
                if keys.iter().any(|key| kept.contains(key)) {
                    return;
                }
                let mut wants: Vec<usize> = chosen.iter().map(|(_, c)| c.want).collect();
                for list in [&mut keys, &mut wants] {
                    let before = list.len();
                    list.sort_unstable();
                    list.dedup();
                    if list.len() < before {
                        return;
                    }
                }
                for (r, available) in problem.available.iter().enumerate() {
                    let spends = chosen.iter().filter_map(|(_, c)| c.spend);
                    let spent: f64 = spends.filter(|s| s.0 == r).map(|s| s.1).sum();
                    let returned: f64 = chosen.iter().map(|(p, _)| p.refund[r]).sum();
                    if spent > 0.0 && spent > available.max(0.0) + returned {
                        return;
                    }
                }
                found.push(Plan {
                    picks: picks.clone(),
                    value: chosen.iter().map(|(_, c)| c.value).sum(),
                });
                return;
            }
            let choices = problem.people[picks.len()].choices.len();
            for pick in std::iter::once(None).chain((0..choices).map(Some)) {
                picks.push(pick);
                extend(problem, picks, found);
                picks.pop();
            }
        }
        let mut found = Vec::new();
        extend(problem, &mut Vec::new(), &mut found);
        found
    }

    fn highest<'a>(plans: impl Iterator<Item = &'a Plan>) -> Option<f64> {
        plans.map(|p| p.value).max_by(f64::total_cmp)
    }

    fn close(a: Option<f64>, b: Option<f64>) -> bool {
        match (a, b) {
            (Some(a), Some(b)) => (a - b).abs() < 1e-7,
            (a, b) => a == b,
        }
    }

    #[test]
    fn it_finds_what_trying_every_plan_finds() {
        let (mut second, mut third, mut limited) = (0, 0, 0);
        for seed in 1..=1500_u64 {
            let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let full = problem(&mut random);
            let combinations: usize = full.people.iter().map(|p| p.choices.len() + 1).product();
            if combinations > 60_000 {
                continue;
            }
            let every = all_plans(&full);
            let mut pruned = full.clone();
            pruned.prune();
            let solver = Solver::new(&pruned);
            let mut effort = Effort::new(usize::MAX);
            let mut plans: Vec<Plan> = solver
                .best(&Demand::default(), 0.0, &mut effort)
                .into_iter()
                .collect();
            if !plans.is_empty() {
                add_alternatives(&solver, &mut plans, 2, &mut effort);
            }

            // Doing nothing is not a plan.
            let real = |p: &&Plan| p.picks.iter().any(Option::is_some);
            let mut earlier: Vec<BTreeSet<_>> = Vec::new();
            for place in 0..3 {
                let expected = highest(every.iter().filter(real).filter(|p| {
                    let signature = full.signature(&p.picks);
                    earlier.iter().all(|e| !signature.is_subset(e))
                }));
                let found = plans.get(place);
                assert!(
                    close(found.map(|p| p.value), expected),
                    "seed {seed}, plan {place}: found {found:?}, expected {expected:?}\n{full:?}"
                );
                let Some(found) = found else { break };
                assert!(pruned.allows(&found.picks), "seed {seed}: {found:?}");
                earlier.push(pruned.signature(&found.picks));
                second += usize::from(place == 1);
                third += usize::from(place == 2);
            }

            for want in 0..full.same.len() {
                let demand = Demand {
                    want: Some(want),
                    people: Vec::new(),
                };
                let found = solver.best(&demand, f64::NEG_INFINITY, &mut effort);
                let expected = highest(every.iter().filter(|p| {
                    let pairs = full.people.iter().zip(&p.picks);
                    pairs
                        .filter_map(|(person, pick)| Some(person.choices[(*pick)?].want))
                        .any(|w| full.same[w] == full.same[want])
                }));
                assert!(
                    close(found.as_ref().map(|p| p.value), expected),
                    "seed {seed}, entry {want}: found {found:?}, expected {expected:?}\n{full:?}"
                );
            }

            let mut rich = full.clone();
            rich.available.fill(1e6);
            let unlimited = highest(all_plans(&rich).iter().filter(real));
            limited += usize::from(!close(unlimited, plans.first().map(|p| p.value)));
        }
        // Otherwise the cases test less than they seem to.
        for (what, count) in [("second", second), ("third", third), ("limited", limited)] {
            assert!(count > 200, "only {count} cases with a {what}");
        }
    }

    #[test]
    fn a_search_without_steps_says_that_it_stopped() {
        let mut random = Random(77);
        let problem = problem(&mut random);
        let mut effort = Effort::new(0);
        let plan = Solver::new(&problem).best(&Demand::default(), 0.0, &mut effort);
        assert!(plan.is_none());
        assert!(effort.exhausted);
    }
}

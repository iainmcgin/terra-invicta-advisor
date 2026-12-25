//! Every combination of what the player cannot see, and what the game's scores say of a deal in
//! each.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;

use super::appetite::Wants;
use super::model::{OrgFacts, SPARE_A_DAY, Side, Strongest, distrust, least_part, their_part};
use crate::contract::Snapshot;
use crate::ledger::Payment;
use crate::trade_window::{
    BOOST, COUNT, FISSILES, INFLUENCE, MONEY, OPERATIONS, RESOURCES, Standing, WATER, in_order,
};

/// By how much Operations can count for more, and whether an org's Investigation and Espionage do
/// (`Side::searching`).
///
/// The story decides when they do, so all three are tried. With the highest factor both always
/// count for more.
///
/// The middle one counts them for more, because of a real window. It refused an org with two points
/// of Investigation and four missions, worth 1,100 without this, for one that is worth 2,190.
const SEARCHES: [(f64, bool); 3] = [(1.5, true), (1.0, false), (2.0, true)];
pub(super) const DAYS_PER_MONTH: f64 = 365.242_187_5 / 12.0;
/// `TradeAI.GetResourceTradeData` looks back 1.5 years.
pub(super) const WINDOW_DAYS: f64 = 547.863_281_25;

/// Returns the resources in the game's `basicSpaceResources`.
fn space() -> RangeInclusive<usize> {
    WATER..=FISSILES
}

/// One combination of what is not known.
pub(super) struct Case {
    pub(super) them: Side,
    pub(super) player: Side,
    pub(super) their_distrust: f64,
    pub(super) players_distrust: f64,
    /// How well the case agrees with what they answered: 1 for those that agree best.
    pub(super) weight: f64,
}

/// What the scores say of a deal in one case.
pub(super) struct Outcome {
    pub(super) theirs: f64,
    pub(super) players: f64,
    /// Their part of the gain of both, or `None` if they lose.
    pub(super) part: Option<f64>,
    pub(super) least: f64,
}

impl Case {
    /// Returns what the scores say. `come` is what they get of each resource, below 0 for what they
    /// give.
    pub(super) fn outcome(
        &self,
        come: &[f64; COUNT],
        orgs: &[OrgFacts],
        their_orgs: &[OrgFacts],
    ) -> Outcome {
        let go = come.map(|x| -x);
        let worth =
            |side: &Side, orgs: &[OrgFacts]| orgs.iter().map(|org| side.org(org)).sum::<f64>();
        let both = |side: &Side| (worth(side, orgs), worth(side, their_orgs));
        let (come_in, go_out) = both(&self.them);
        let theirs = self.them.score(come, come_in, go_out, self.their_distrust);
        let (go_out, come_in) = both(&self.player);
        let players = self
            .player
            .score(&go, come_in, go_out, self.players_distrust);
        Outcome {
            theirs,
            players,
            part: their_part(theirs, players),
            least: least_part(self.their_distrust),
        }
    }
}

impl Outcome {
    pub(super) fn accepts(&self) -> bool {
        self.part.is_some_and(|part| part >= self.least)
    }
}

/// Returns what a rival uses a day: a low, a middle and a high value, with the middle one first.
///
/// The game counts what is spent, what comes in once (Spoils and the like) and the costs in the
/// income. Over 1.5 years a faction spends about what it earns, so the income is the measure.
/// One-off gains bring Money too, and those count twice: as a gain, and when they are spent.
///
/// The middle values agree with 61 of 63 answers of real windows with one faction, on three days in
/// two months (`docs/decisions.md`). They were fitted to these answers, so the agreement is no
/// proof. Settings that fit as well have Money at 3.4 to 4.3 times the income, Influence at 1.1 to
/// 1.6 and Boost at 1.5 to 2.4.
pub(super) fn use_a_day(r: usize, income: Option<f64>) -> [f64; 3] {
    let a_day = income.map(|income| income / DAYS_PER_MONTH);
    match r {
        MONEY => match a_day.filter(|income| *income > 0.0) {
            Some(income) => [4.25 * income, 2.0 * income, 7.0 * income],
            None => [8.0, 2.5, 15.0].map(|x| x * SPARE_A_DAY[r]),
        },
        INFLUENCE | OPERATIONS | BOOST => match a_day.filter(|income| *income > 0.0) {
            Some(income) if r == BOOST => [2.3, 1.0, 4.0].map(|x| x * income),
            Some(income) if r == INFLUENCE => [1.45, 0.7, 2.5].map(|x| x * income),
            Some(income) => [1.5, 0.75, 2.5].map(|x| x * income),
            None => [1.5, 0.3, 3.5].map(|x| x * SPARE_A_DAY[r]),
        },
        _ => {
            let costs = a_day.map_or(0.0, |income| (-income).max(0.0));
            [0.4, 0.0, 1.5].map(|x| costs + x * SPARE_A_DAY[r])
        }
    }
}

/// Returns what the player used a day, by their own ledger, with the middle value first.
///
/// The game counts more than the ledger has, such as the costs in the income. The middle value fits
/// the answers of real windows better than the ledger alone.
pub(super) fn own_use(
    s: &Snapshot,
    payments: &[Payment],
    income: &[f64; COUNT],
) -> [[f64; COUNT]; 3] {
    let age = |p: &Payment| (s.game_date - p.date).num_days() as f64;
    let recent: Vec<&Payment> = payments
        .iter()
        .filter(|p| (0.0..=WINDOW_DAYS).contains(&age(p)))
        .collect();
    // The ledger can begin later than the window.
    let days = recent.iter().map(|p| age(p)).fold(30.0, f64::max);
    [(1.3, 0.5), (1.0, 0.0), (1.6, 1.0)].map(|(more, of_income)| {
        std::array::from_fn(|r| {
            let rows = recent.iter().filter(|p| p.resource == RESOURCES[r]);
            let moved: f64 = rows.map(|p| p.amount.abs()).sum();
            let income = income[r] / DAYS_PER_MONTH;
            more * moved / days + (-income).max(0.0) + of_income * income.abs()
        })
    })
}

/// What the player cannot see of either side, or only in part. It is the same at each moment.
pub(super) struct Hidden {
    pub(super) theirs: Wants,
    pub(super) mine: Wants,
    pub(super) own_use: [[f64; COUNT]; 3],
    pub(super) boost: f64,
}

impl Hidden {
    /// Returns each combination at one moment, for each stock that they can have. At another
    /// moment, a combination has the same place among those of one stock.
    pub(super) fn cases(&self, at: &Standing) -> Vec<Case> {
        let stocks = at.their_stocks();
        let cases = stocks.iter().map(|stock| self.cases_with(at, stock));
        cases.flatten().collect()
    }

    /// Returns each combination for one stock, with the middle value of each assumption first. So
    /// the first case is the middle one, and the order is the same at each moment.
    fn cases_with(&self, at: &Standing, their_stock: &[Option<f64>; COUNT]) -> Vec<Case> {
        let distrusts = self.distrusts(at);
        let mut cases = Vec::new();
        for (them, player) in self.both_sides(at, their_stock) {
            for (operations, is_searching) in SEARCHES {
                let now = |side: &Side| {
                    let side = side.clone().with_operations(operations);
                    side.searching(is_searching)
                };
                for (their_distrust, players_distrust) in &distrusts {
                    cases.push(Case {
                        them: now(&them),
                        player: now(&player),
                        their_distrust: *their_distrust,
                        players_distrust: *players_distrust,
                        weight: 1.0,
                    });
                }
            }
        }
        cases
    }

    /// Returns their distrust and the player's, for each assumption on how near a war is and on
    /// which faction is the strongest.
    fn distrusts(&self, at: &Standing) -> Vec<(f64, f64)> {
        let distance = self.theirs.distance(&self.mine);
        let wars = match (at.has("Truce"), at.has("NAP")) {
            (true, _) => [0.0; 3],
            (_, true) => [0.0, 0.0, 0.3],
            _ => [0.3, 0.0, 1.0],
        };
        let sides = [
            (Strongest::Neither, Strongest::Neither),
            (Strongest::Itself, Strongest::TheOther),
            (Strongest::TheOther, Strongest::Itself),
        ];
        wars.iter()
            .zip(sides)
            .map(|(war, (they, we))| (distrust(distance, *war, they), distrust(distance, *war, we)))
            .collect()
    }

    /// Returns them and the player, for each assumption on what both use a day, on what they want
    /// and on whether Boost counts twice for them.
    fn both_sides(&self, at: &Standing, their_stock: &[Option<f64>; COUNT]) -> Vec<(Side, Side)> {
        let their_income = in_order(&at.their_income);
        let their_stock = their_stock.map(|x| x.unwrap_or(f64::NAN));
        let own = |of: &BTreeMap<String, f64>| in_order(of).map(|x| x.unwrap_or(0.0));
        let (stock, income) = (own(&at.stock), own(&at.income));
        let own_twice = space().all(|r| income[r] >= 0.0);
        let uses: [[f64; 3]; COUNT] = std::array::from_fn(|r| use_a_day(r, their_income[r]));
        let mut sides = Vec::new();
        for money in 0..3 {
            for rest in 0..3 {
                let a_day = std::array::from_fn(|r| uses[r][if r == MONEY { money } else { rest }]);
                let (own_use, wants) = (self.own_use[rest], self.mine.sets[0]);
                let player = Side::new(stock, own_use, wants, self.boost, own_twice);
                for appetite in &self.theirs.sets {
                    for twice in boost_twice(&their_income) {
                        let them = Side::new(their_stock, a_day, *appetite, self.boost, *twice);
                        sides.push((them, player.clone()));
                    }
                }
            }
        }
        sides
    }
}

/// Returns the possible answers to whether Boost counts twice for them, which it does if no space
/// resource shrinks.
fn boost_twice(income: &[Option<f64>; COUNT]) -> &'static [bool] {
    let mut incomes = space().map(|r| income[r]);
    if incomes.clone().flatten().any(|x| x < 0.0) {
        &[false]
    } else if incomes.all(|x| x.is_some()) {
        &[true]
    } else {
        &[false, true]
    }
}

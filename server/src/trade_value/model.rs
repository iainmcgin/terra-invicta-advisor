//! How a computer player prices a trade: a port of the game's `TradeAI`, version 1.0.65, read
//! from the disassembly. Each function names its method.
//!
//! Three things there look like mistakes. They are kept because they decide the price:
//!
//! - The last part of an amount is priced by the size of the next part (`GetTradeValue`).
//! - An amount added to a stock of 0 is worth close to 0, because `GetResourceStorageModifier`
//!   divides by the stock.
//! - A factor of 1.5 is worked out and not used (`GetTradeValue_Segment`).

use crate::trade_window::{BOOST, COUNT, FISSILES, INFLUENCE, MONEY, OPERATIONS};

/// `AIEvaluators._AIRelativeValuation`.
pub(super) const BASE: [f64; COUNT] = [
    5.0, 10.0, 10.0, 30.0, 5.0, 5.0, 5.0, 20.0, 50.0, 500.0, 500.0,
];
/// `GetAIRelativeValuation`: once Mars has more than `BASES_ON_MARS` bases.
pub(super) const LATE_BOOST: f64 = 5.0;
pub(super) const BASES_ON_MARS: usize = 15;
const RESEARCH: f64 = 15.0;
const PROJECTS: f64 = 1000.0;
const MISSION_CONTROL: f64 = 200.0;

/// `GetResourceTradeData` adds these to the stock and to the use a day.
const SPARE: [f64; COUNT] = [
    3000.0, 120.0, 60.0, 30.0, 500.0, 500.0, 300.0, 150.0, 50.0, 1.0, 1.0,
];
pub(super) const SPARE_A_DAY: [f64; COUNT] =
    [10.0, 1.2, 0.5, 0.8, 3.0, 3.0, 2.3, 1.2, 0.6, 1e-6, 1e-6];

/// `IsAgreementAcceptable`: what must be left of an income.
pub(super) const INCOME_LEFT: f64 = 0.6;
/// `IsAgreementAcceptable`: how many more orgs a side can give than it gets.
pub(super) const MOST_ORGS_MORE: usize = 2;
/// `GetCategoryScore`: how much more an org counts that is given away.
pub(super) const OWN_ORG: f64 = 1.07;
/// `ScoreAgreement`: a kind of thing in which a side loses.
const LOSS: f64 = 3.0;

/// What a faction wants (`AIValues` in `TIFactionTemplate.json`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Appetite {
    pub money: f64,
    pub influence: f64,
    pub operations: f64,
    pub science: f64,
    pub facilities: f64,
    pub space_war: f64,
    pub councilors: f64,
    pub human_life: f64,
    pub popularity: f64,
    pub earth_war: f64,
    /// `TIFactionState.cynical`, which goes by the ideology.
    pub cynical: bool,
}

/// A faction as `TradeAI` sees it at one moment.
#[derive(Clone, Debug)]
pub(super) struct Side {
    stock: [f64; COUNT],
    days: [f64; COUNT],
    usual_days: f64,
    worth: [f64; COUNT],
    appetite: Appetite,
    is_searching: bool,
}

impl Side {
    /// Builds a side.
    ///
    /// A hidden `stock` is not a number. It then does not count for the usual days, and what an org
    /// brings of it has the usual need.
    ///
    /// `a_day` is what is spent, plus what comes in once, plus the costs in the income.
    /// `boost_twice` is set if no space resource shrinks (`GetMiscResourceModifier`).
    pub fn new(
        stock: [f64; COUNT],
        a_day: [f64; COUNT],
        appetite: Appetite,
        boost: f64,
        boost_twice: bool,
    ) -> Self {
        // `GetResourceTradeData`.
        let days: [f64; COUNT] =
            std::array::from_fn(|r| (stock[r] + SPARE[r]) / (a_day[r] + SPARE_A_DAY[r]));
        // `GetResourceStorageModifier` takes the usual days between the median and the average,
        // without Boost and the two that the game shows late.
        let mut others: Vec<f64> = (0..COUNT)
            .filter(|r| *r != BOOST && *r <= FISSILES && !stock[*r].is_nan())
            .map(|r| days[r])
            .collect();
        others.sort_by(f64::total_cmp);
        let middle = others.len() / 2;
        let median = match others.len() % 2 {
            0 if others.is_empty() => 180.0,
            0 => f64::midpoint(others[middle - 1], others[middle]),
            _ => others[middle],
        };
        let average = others.iter().sum::<f64>() / others.len().max(1) as f64;
        let usual_days = median + (average - median) * 0.35;

        let space = appetite.facilities * appetite.space_war;
        let worth = std::array::from_fn(|r| {
            let (base, wanted) = match r {
                MONEY => (BASE[r], 0.7 * appetite.money),
                INFLUENCE => (BASE[r], appetite.influence),
                OPERATIONS => (BASE[r], appetite.operations),
                BOOST => (boost, 3.0 * space * if boost_twice { 2.0 } else { 1.0 }),
                _ => (BASE[r], space),
            };
            0.6 * base * wanted
        });
        Self {
            stock,
            days,
            usual_days,
            worth,
            appetite,
            is_searching: false,
        }
    }

    /// `GetMiscResourceModifier` has one more factor for Operations, which can be above 1.
    pub fn with_operations(mut self, factor: f64) -> Self {
        self.worth[OPERATIONS] *= factor;
        self
    }

    /// `EvaluateOrgForTrade`: at times Investigation counts five times and Espionage four times.
    pub fn searching(mut self, is_searching: bool) -> Self {
        self.is_searching = is_searching;
        self
    }

    /// `GetResourceStorageModifier`: how much a side needs a resource. Above 1, it is short of it.
    /// `more` is on top of the stock.
    pub fn need(&self, r: usize, more: f64) -> f64 {
        let stock = self.stock[r];
        if stock.is_nan() {
            return 1.0;
        }
        let days = if more == 0.0 {
            // In the game this is 0 / 0, which is not a number and passes for "no data".
            if stock == 0.0 {
                return 1.0;
            }
            self.days[r]
        } else if stock == 0.0 {
            return 0.0;
        } else {
            self.days[r] * (stock + more) / stock
        };
        if days <= 0.0 {
            return 1.0;
        }
        ((180.0 / days).powf(0.4) * (self.usual_days / days).powf(0.7)).powf(0.8)
    }

    /// `GetTradeValue` of an amount that comes (above 0) or goes. `from` is on top of the stock.
    pub fn value(&self, r: usize, amount: f64, from: f64) -> f64 {
        let stock = self.stock[r];
        let stock = if stock.is_nan() { SPARE[r] } else { stock };
        self.worth[r] * in_parts(stock, amount, |more| self.need(r, from + more))
    }

    /// `EvaluateMonthlyResourceIncome_Trade`.
    fn income(&self, r: usize, a_month: f64) -> f64 {
        let half_a_year = a_month * 6.0;
        self.value(r, half_a_year, half_a_year.abs())
    }

    /// `EvaluateOrgForTrade`, without the project that it may bring: a tenth of its cost, times 2,
    /// if they do not have it.
    pub fn org(&self, org: &OrgFacts) -> f64 {
        let a = &self.appetite;
        let incomes: f64 = (0..COUNT).map(|r| self.income(r, org.income[r])).sum();
        let flat = |amount: f64| in_parts(0.0, amount, |_| 1.0);
        let other = 0.6
            * (RESEARCH * a.science * flat(6.0 * org.research)
                + PROJECTS * a.science * flat(org.projects)
                + MISSION_CONTROL * a.facilities * a.space_war * flat(org.mission_control));
        let (investigation, espionage) = match self.is_searching {
            true => (5.0, 4.0),
            false => (1.0, 1.0),
        };
        let attributes = 50.0
            * (org.persuasion * a.influence
                + org.investigation * investigation
                + org.command * a.operations
                + org.espionage * espionage
                + org.security * a.councilors)
            + org.administration * (400.0 + 50.0 * a.money)
            + 100.0 * org.science * a.science;
        let priorities: f64 = org
            .priorities
            .iter()
            .map(|(name, x)| x * a.priority(name))
            .sum();
        2.0 * (50.0
            + incomes
            + other
            + attributes
            + 100.0 * org.missions
            + 1000.0 * org.research_bonuses
            + priorities
            + 2000.0 * org.mining)
    }

    /// `ScoreAgreement`: resources and orgs are two kinds, and a loss in one counts three times.
    /// `gets` is below 0 for what goes. `distrust` makes what goes count for more.
    pub fn score(&self, gets: &[f64; COUNT], orgs_in: f64, orgs_out: f64, distrust: f64) -> f64 {
        let value = |r: usize| {
            let value = self.value(r, gets[r], 0.0);
            if value < 0.0 { value * distrust } else { value }
        };
        let resources: f64 = (0..COUNT).map(value).sum();
        let orgs = orgs_in - orgs_out * distrust * OWN_ORG;
        let weighed = |net: f64| if net < 0.0 { LOSS * net } else { net };
        weighed(resources) + weighed(orgs)
    }
}

impl Appetite {
    /// The value of a whole 1 of a priority bonus. The bonuses are fractions such as 0.05.
    fn priority(&self, name: &str) -> f64 {
        match name {
            "Knowledge" | "Government" => 100.0 * self.science,
            "Environment" => 100.0 * self.human_life,
            "Unity" | "Oppression" => 100.0 * self.popularity,
            "Military" => 100.0 * self.earth_war,
            "Spoils" => 50.0 * self.money * if self.cynical { 2.0 } else { 1.0 },
            "Funding" => 100.0 * self.money,
            "Boost" => 100.0 * self.facilities,
            "MissionControl" => 100.0 * self.space_war,
            _ => 100.0,
        }
    }
}

/// What `EvaluateOrgForTrade` counts of an org.
#[derive(Clone, Debug, Default)]
pub(super) struct OrgFacts {
    pub income: [f64; COUNT],
    pub research: f64,
    pub projects: f64,
    pub mission_control: f64,
    pub persuasion: f64,
    pub investigation: f64,
    pub command: f64,
    pub espionage: f64,
    pub security: f64,
    pub administration: f64,
    pub science: f64,
    pub missions: f64,
    pub research_bonuses: f64,
    pub priorities: Vec<(String, f64)>,
    pub mining: f64,
}

/// The sum of the parts of `GetTradeValue`, each times its `price` at what came before it. What
/// comes is cut into growing parts, what goes into shrinking ones.
fn in_parts(stock: f64, amount: f64, price: impl Fn(f64) -> f64) -> f64 {
    if amount == 0.0 {
        return 0.0;
    }
    let (mut part, growth, most) = if amount > 0.0 {
        let part = (amount / 150.0).max(stock / 5.0).min(amount / 5.0);
        let most = (amount / (stock + 1.0)).ceil().clamp(0.0, 18.0) as i32 + 2;
        (part, 1.3, most)
    } else {
        let half = stock * 0.5 + 1.0;
        let most = (half / (half + amount).max(0.001)).ceil().clamp(0.0, 20.0) as i32 + 1;
        let growth: f64 = 0.7;
        (
            amount * (1.0 - growth) / (1.0 - growth.powi(most)),
            growth,
            most,
        )
    };
    let (mut total, mut before) = (0.0, 0.0);
    for _ in 0..most {
        total += part * price(before);
        before += part;
        part *= growth;
        if (part + before).abs() > amount.abs() {
            break;
        }
    }
    if (amount - before).abs() > 0.001 {
        // The game takes the size of the next part here, and not of what is left.
        total += part * price(before);
    }
    total
}

/// `GetMinimumAgreementFavorability`: their part of the gain of both.
pub(super) fn least_part(distrust: f64) -> f64 {
    0.30 + 0.19 * (distrust - 1.2).clamp(0.0, 1.0)
}

/// `GetAgreementFavorability`: `None` if they lose.
pub(super) fn their_part(theirs: f64, players: f64) -> Option<f64> {
    if theirs <= 0.0 {
        None
    } else if players <= 0.0 {
        Some(1.0)
    } else {
        Some(theirs / (theirs + players))
    }
}

/// `GetDistrust`. `war` says from 0 to 1 how near they are to a war.
pub(super) fn distrust(distance: f64, war: f64, strongest: Strongest) -> f64 {
    let distrust = (1.0 + 0.1 * distance) * (1.0 + war / 2.0);
    match strongest {
        Strongest::Itself => 1.0 + (distrust - 1.0) * 0.5,
        Strongest::TheOther => distrust * 1.2,
        Strongest::Neither => distrust,
    }
}

/// Which of the two is the strongest human faction.
#[derive(Clone, Copy, Debug)]
pub(super) enum Strongest {
    Itself,
    TheOther,
    Neither,
}

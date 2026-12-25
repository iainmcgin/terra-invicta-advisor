//! The open trade window, and all that a price depends on and the player can see at that moment.
//!
//! `trade_value` works out prices from it, and `history::answers` keeps it with each answer.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::campaign::player;
use crate::contract::{Faction, Snapshot, Trade, TradeOffers};

pub(crate) const COUNT: usize = 11;

/// The resources as the files name them. The game shows the last two only late, so no answer names
/// them before the player has a number for them (`is_shown`).
pub(crate) const RESOURCES: [&str; COUNT] = [
    "Money",
    "Influence",
    "Operations",
    "Boost",
    "Water",
    "Volatiles",
    "Metals",
    "NobleMetals",
    "Fissiles",
    "Antimatter",
    "Exotics",
];
pub(crate) const MONEY: usize = 0;
pub(crate) const INFLUENCE: usize = 1;
pub(crate) const OPERATIONS: usize = 2;
pub(crate) const BOOST: usize = 3;
pub(crate) const WATER: usize = 4;
pub(crate) const FISSILES: usize = 8;
const ANTIMATTER: usize = 9;
const EXOTICS: usize = 10;

/// Returns the part of a stock that a computer player offers, by `GetMaximumTradeQuantity`.
pub(crate) fn most_of_a_stock(r: usize) -> f64 {
    match r {
        ANTIMATTER => 0.25,
        EXOTICS => 0.15,
        _ => 0.4,
    }
}

/// The two lists of the open trade window.
#[derive(Clone, Copy)]
pub(crate) struct Window<'a> {
    offers: &'a TradeOffers,
}

impl<'a> Window<'a> {
    pub(crate) fn of(open: &'a Trade) -> Option<Self> {
        let offers = open.offers.as_ref()?;
        Some(Self { offers })
    }

    /// Returns whether the window lists this org of theirs. `None` if its list is not complete.
    pub(crate) fn lists(&self, org: i64) -> Option<bool> {
        Self::is_in(&self.offers.theirs, org)
    }

    pub(crate) fn lists_own(&self, org: i64) -> Option<bool> {
        Self::is_in(&self.offers.mine, org)
    }

    fn is_in(side: &crate::contract::TradeSide, org: i64) -> Option<bool> {
        let is_there = side.orgs.iter().any(|offered| offered.org.id == org);
        let is_partial = side.unknown.iter().any(|field| field == "orgs");
        (is_there || !is_partial).then_some(is_there)
    }

    /// Returns the most that they give, as the row on the table has it.
    pub(crate) fn row_limit(&self, r: usize) -> Option<f64> {
        let limits = self.offers.theirs.limits.as_ref()?;
        limits.get(RESOURCES[r]).copied()
    }

    pub(crate) fn shown(&self, r: usize) -> Option<f64> {
        let resources = self.offers.theirs.resources.as_ref()?;
        resources.get(RESOURCES[r]).copied()
    }

    /// Returns whether the list of their resources has the most that they give, and not the whole
    /// stock. `None` if it can be either.
    ///
    /// `DiplomacyController.LoadBankValues` writes the whole stock. The first event that a stock
    /// changed writes `GetMaximumTradeQuantity` over it (`OnResourcesUpdated`), for all resources
    /// at once and without what lies on the table. The file does not say which of the two it has.
    pub(crate) fn is_capped(&self, known: &BTreeMap<String, f64>) -> Option<bool> {
        let whole = |r: usize| {
            let known = known.get(RESOURCES[r]).copied();
            known.or(self.row_limit(r).map(|most| most / most_of_a_stock(r)))
        };
        // Boost can have a lower limit. Of a small stock, the rounding hides which it is.
        (0..COUNT).filter(|r| *r != BOOST).find_map(|r| {
            let (shown, whole) = self.shown(r).zip(whole(r))?;
            (whole >= 10.0).then_some(shown < 0.7 * whole)
        })
    }
}

/// What a price depends on and the player can see, at one moment. A resource that is not in a map
/// is hidden.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Standing {
    pub(crate) their_stock: BTreeMap<String, f64>,
    /// The part of `their_stock` that the window showed when it could be the whole stock or only
    /// the most that they give of it. `their_stock` then has the stock that fits the second.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    or_whole: BTreeMap<String, f64>,
    pub(crate) their_income: BTreeMap<String, f64>,
    pub(crate) stock: BTreeMap<String, f64>,
    pub(crate) income: BTreeMap<String, f64>,
    /// Mission control: used, and in all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) mission_control: Option<(f64, f64)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    treaties: Vec<String>,
}

impl Standing {
    /// Returns what the price depends on. `trade` is the open window with them.
    pub(crate) fn of(s: &Snapshot, them: &Faction, trade: Option<&Trade>) -> Option<Self> {
        let me = player(s)?;
        let known = |faction: &Faction, of: Of| -> BTreeMap<String, f64> {
            let known = amounts(faction, of);
            let known = (0..COUNT).filter(|r| is_shown(s, *r)).filter_map(|r| {
                // Fewer digits: it is kept in a file.
                let amount = (known(RESOURCES[r])? * 1000.0).round() / 1000.0;
                Some((RESOURCES[r].to_string(), amount))
            });
            known.collect()
        };
        let mut their_stock = known(them, Of::Stock);
        let mut or_whole = BTreeMap::new();
        if let Some(window) = trade.and_then(Window::of) {
            let is_capped = window.is_capped(&their_stock);
            for r in (0..COUNT).filter(|r| is_shown(s, *r)) {
                let name = RESOURCES[r].to_string();
                let Some(shown) = window.shown(r).filter(|_| !their_stock.contains_key(&name))
                else {
                    continue;
                };
                let share = if is_capped == Some(false) {
                    1.0
                } else {
                    most_of_a_stock(r)
                };
                if is_capped.is_none() {
                    or_whole.insert(name.clone(), shown);
                }
                their_stock.insert(name, shown / share);
            }
        }
        let used = them.mission_control_used;
        Some(Self {
            their_stock,
            or_whole,
            their_income: known(them, Of::Income),
            stock: known(me, Of::Stock),
            income: known(me, Of::Income),
            mission_control: used.zip(them.mission_control_capacity),
            treaties: them.treaties.clone().unwrap_or_default(),
        })
    }

    /// Returns the stocks that they can have, the likelier first. While the window is open, the
    /// list has the most that they give, except for a moment at the start.
    pub(crate) fn their_stocks(&self) -> Vec<[Option<f64>; COUNT]> {
        let mut stocks = vec![in_order(&self.their_stock)];
        if !self.or_whole.is_empty() {
            let mut whole = self.their_stock.clone();
            whole.extend(self.or_whole.clone());
            stocks.push(in_order(&whole));
        }
        stocks
    }

    /// Returns whether a price is the same, as far as it can be seen. A value that is hidden at one
    /// of the two moments does not count as a difference: only the open window shows some stocks.
    pub(crate) fn is_like(&self, other: &Self) -> bool {
        let agree = |a: &BTreeMap<String, f64>, b: &BTreeMap<String, f64>| {
            let mut both = a.iter().filter_map(|(name, x)| Some((x, b.get(name)?)));
            both.all(|(x, y)| x == y)
        };
        self.treaties == other.treaties
            && self.mission_control == other.mission_control
            && self.stock == other.stock
            && self.income == other.income
            && agree(&self.their_stock, &other.their_stock)
            && agree(&self.their_income, &other.their_income)
    }

    pub(crate) fn has(&self, treaty: &str) -> bool {
        self.treaties.iter().any(|t| t == treaty)
    }
}

pub(crate) fn in_order(of: &BTreeMap<String, f64>) -> [Option<f64>; COUNT] {
    RESOURCES.map(|name| of.get(name).copied())
}

/// Returns whether an answer can name the resource. The game shows two of them only late, so no
/// text names one before the player has a number for it.
pub(crate) fn is_shown(s: &Snapshot, r: usize) -> bool {
    let me = player(s);
    r <= FISSILES || me.is_some_and(|me| amounts(me, Of::Stock)(RESOURCES[r]).is_some())
}

/// What a faction has, or gains each month.
#[derive(Clone, Copy)]
pub(crate) enum Of {
    Stock,
    Income,
}

pub(crate) fn amounts(faction: &Faction, of: Of) -> impl Fn(&str) -> Option<f64> + '_ {
    let (field, map) = match of {
        Of::Stock => ("resources", &faction.resources),
        Of::Income => ("monthly_income", &faction.monthly_income),
    };
    let all_hidden = faction.unknown.iter().any(|unknown| unknown == field);
    move |name| {
        let hidden = faction.unknown.contains(&format!("{field}.{name}"));
        let amount = map.as_ref()?.get(name).copied();
        amount.filter(|_| !hidden && !all_hidden)
    }
}

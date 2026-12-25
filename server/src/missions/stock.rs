//! What can be spent, and what a unit of it is worth.

use std::collections::{BTreeMap, BTreeSet};

use super::request::Request;
use crate::campaign::player;
use crate::contract::Snapshot;

/// Chance per unit that a slider spend must buy, unless the caller says otherwise:
/// 64 Influence must buy at least 6.4 points. Money steps cost ten times as much.
const DEFAULT_PRICES: [(&str, f64); 3] = [
    ("Influence", 0.001),
    ("Operations", 0.001),
    ("Money", 0.0001),
];

/// The player's resources, and what to keep of them.
pub(super) struct Stock {
    /// Known amounts, by the game's `FactionResource` name.
    pub amounts: BTreeMap<String, f64>,
    keep: BTreeMap<String, f64>,
}

/// The player's stocks that are known, by resource.
pub(crate) fn known_stock(s: &Snapshot) -> BTreeMap<String, f64> {
    let me = player(s);
    let mut amounts: BTreeMap<String, f64> = me
        .and_then(|f| f.resources.clone())
        .unwrap_or_default()
        .into_iter()
        .collect();
    // A resource listed as unknown has no amount, whatever stands beside it.
    let hidden = me.map_or(&[][..], |f| &f.unknown);
    amounts.retain(|name, _| {
        let is = |field: &String| field == "resources" || field[..] == format!("resources.{name}");
        !hidden.iter().any(is)
    });
    amounts
}

impl Stock {
    pub fn new(s: &Snapshot, request: &Request) -> Result<Self, String> {
        let amounts = known_stock(s);
        let mut keep = BTreeMap::new();
        for (name, amount) in request.keep.iter().flatten() {
            let known = amounts.keys().find(|k| k.eq_ignore_ascii_case(name.trim()));
            let Some(known) = known else {
                let names: Vec<&str> = amounts.keys().map(String::as_str).collect();
                return Err(format!(
                    "`keep` has \"{name}\", which is not a resource whose stock is known. Those \
                     are: {}.",
                    names.join(", ")
                ));
            };
            if !amount.is_finite() || *amount < 0.0 {
                return Err(format!("`keep.{name}` must be zero or more."));
            }
            if keep.insert(known.clone(), *amount).is_some() {
                return Err(format!("`keep` has {known} twice."));
            }
        }
        Ok(Self { amounts, keep })
    }

    pub fn kept(&self, resource: &str) -> f64 {
        self.keep.get(resource).copied().unwrap_or(0.0)
    }
}

/// The price of each resource: the caller's, or else the default.
pub(super) fn prices(stock: &Stock, request: &Request) -> Result<BTreeMap<String, f64>, String> {
    let defaults = DEFAULT_PRICES.map(|(name, price)| (name.to_string(), price));
    let mut prices = BTreeMap::from(defaults);
    let names: BTreeSet<String> = stock.amounts.keys().chain(prices.keys()).cloned().collect();
    let mut given = BTreeSet::new();
    for (name, price) in request.price.iter().flatten() {
        let Some(known) = names.iter().find(|n| n.eq_ignore_ascii_case(name.trim())) else {
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            return Err(format!(
                "`price` has \"{name}\", which is not one of: {}.",
                names.join(", ")
            ));
        };
        if !price.is_finite() || *price < 0.0 {
            return Err(format!(
                "`price.{name}` must be zero or more: 0 makes it free to spend."
            ));
        }
        if !given.insert(known) {
            return Err(format!("`price` has {known} twice."));
        }
        prices.insert(known.clone(), *price);
    }
    Ok(prices)
}

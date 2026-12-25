//! Without a deal: what a faction lacks, good exchanges, and which orgs to swap.

use serde_json::{Value, json};

use super::cases::Case;
use super::deal::{Deal, facts, resource};
use super::market::Market;
use super::model::BASE;
use super::warnings::capacity_lost;
use crate::contract::{Org, OrgPlace};
use crate::rounding::round1;
use crate::trade_window::{COUNT, RESOURCES};

/// How many times its price in the game's table a thing is worth to them, to be far above it.
const FAR_ABOVE_THE_PRICE: f64 = 2.0;

impl Market<'_> {
    pub(super) fn overview(&self) -> Value {
        let them = &self.cases[0].them;
        let known: Vec<usize> = (0..COUNT)
            .filter(|r| self.their_stock[*r].is_some())
            .collect();
        let list = |fits: &dyn Fn(f64) -> bool, order: f64| -> Vec<String> {
            let mut found: Vec<(f64, usize)> = known
                .iter()
                .filter(|r| self.their_stock[**r] != Some(0.0))
                .map(|r| (them.need(*r, 0.0), *r))
                .filter(|(need, _)| fits(*need))
                .collect();
            found.sort_by(|a, b| (order * a.0).total_cmp(&(order * b.0)));
            let text = |(_, r): (f64, usize)| {
                let stock = round1(self.their_stock[r].unwrap_or(0.0));
                let need = self.range(|case| case.them.need(r, 0.0));
                format!("{}: has {stock}, pays {need} times the usual", RESOURCES[r])
            };
            found.into_iter().map(text).collect()
        };
        let none: Vec<&str> = known
            .iter()
            .filter(|r| self.their_stock[**r] == Some(0.0))
            .map(|r| RESOURCES[*r])
            .collect();
        let mut answer = json!({
            "short_of": list(&|need| need >= 1.15, -1.0),
            "plenty_of": list(&|need| need <= 0.87, 1.0),
            "good_exchanges": self.exchanges(),
            "orgs": self.orgs(),
            "their_orgs": self.their_orgs(),
        });
        if !none.is_empty() {
            answer["has_none_of"] = json!(format!(
                "{}: by a quirk of the formula they pay almost nothing for these.",
                none.join(", ")
            ));
        }
        answer
    }

    /// Returns for each resource of theirs the payment that gets the most, in small amounts.
    fn exchanges(&self) -> Vec<Value> {
        const SMALL: [f64; 9] = [1.0, 2.0, 3.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0];
        let mut found = Vec::new();
        for r in (0..COUNT).filter(|r| self.limit(*r) >= 1.0) {
            let mut best: Option<(f64, usize, f64)> = None;
            for g in (0..COUNT).filter(|g| *g != r && self.may_offer(*g)) {
                for amount in SMALL.into_iter().filter(|x| *x <= self.stock[g] / 8.0) {
                    let deal = Deal::default().giving(g, amount);
                    let most = self.most_while(&deal, r, |deal| self.middle_accepts(deal));
                    let times = most * BASE[r] / (amount * BASE[g]);
                    if most >= 1.0 && best.is_none_or(|(most, ..)| times > most) {
                        best = Some((times, g, amount));
                    }
                }
            }
            if let Some((times, g, amount)) = best {
                let deal = Deal::default().giving(g, amount);
                let mut exchange = self.ask(r, self.most_of(&deal, r));
                exchange["give"] = json!(format!("{amount} {}", RESOURCES[g]));
                exchange["times_the_base_price"] = json!(round1(times));
                found.push((times, exchange));
            }
        }
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        found
            .into_iter()
            .take(5)
            .map(|(_, exchange)| exchange)
            .collect()
    }

    /// Returns the orgs of the market that are worth far more to them than their price, and what
    /// the player's own are worth.
    fn orgs(&self) -> Value {
        const SHOWN: usize = 4;
        let all = self.s.orgs.iter().flatten();
        let (market, own): (Vec<&Org>, Vec<&Org>) =
            all.partition(|org| org.place == OrgPlace::Market);
        let mut market: Vec<(f64, String)> = market
            .into_iter()
            .filter_map(|org| self.on_the_market(org))
            .filter(|(times, _)| *times >= FAR_ABOVE_THE_PRICE)
            .collect();
        market.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut own: Vec<OwnOrg> = own.into_iter().map(|org| self.own_org(org)).collect();
        // An org to keep is never first, however much they would pay: it can bring a third of the
        // player's Money.
        own.sort_by(|a, b| {
            let keep = a.is_one_to_keep.cmp(&b.is_one_to_keep);
            keep.then(b.gain.total_cmp(&a.gain))
        });
        let kept = own.iter().skip(SHOWN).filter(|own| own.is_one_to_keep);
        let kept: Vec<&str> = kept.map(|own| own.name).collect();
        let own = own.iter().take(SHOWN).map(|own| &own.text);
        let market = market.iter().take(3).map(|(_, text)| text);
        let mut orgs = json!({
            "on_your_market": market.collect::<Vec<_>>(),
            "yours": own.collect::<Vec<_>>(),
            "note": "Set orgs against orgs: against resources they count at a third. The game may not let an \
                org go to them: the window lists those that can.",
        });
        if !kept.is_empty() {
            orgs["better_keep"] = json!(format!(
                "{}: each brings a large part of an income of yours, or capacity (control points, mission control) that you need.",
                kept.join(", ")
            ));
        }
        orgs
    }

    /// Returns how many times its price an org of the market is worth to them, and a line about it.
    fn on_the_market(&self, org: &Org) -> Option<(f64, String)> {
        let cost = org.cost.as_ref()?;
        let points = |(name, x): (&String, &f64)| Some(0.6 * BASE[resource(name)?] * x);
        let points: f64 = cost.iter().filter_map(points).sum();
        let price = cost
            .iter()
            .map(|(name, x)| format!("{} {name}", round1(*x)));
        let price: Vec<String> = price.collect();
        let facts = facts(org);
        let times = self.cases[0].them.org(&facts) / points.max(1.0);
        let text = format!(
            "{} ({}): {} to them, about {times:.1} times its price",
            org.name,
            price.join(", "),
            self.range(|case| case.them.org(&facts)),
        );
        Some((times, text))
    }

    fn own_org<'o>(&self, org: &'o Org) -> OwnOrg<'o> {
        let facts = facts(org);
        let Case { them, player, .. } = &self.cases[0];
        let holder = org.councilor.as_ref().map_or("pool", |c| c.name.as_str());
        let mut text = format!(
            "{} ({holder}): {} to them, {} to you",
            org.name,
            self.range(|case| case.them.org(&facts)),
            self.range(|case| case.player.org(&facts)),
        );
        let lost = self.income_lost(&[org]).into_iter();
        let lost: Vec<String> = lost
            .map(|(name, x, _)| format!("{} {name}", round1(x)))
            .collect();
        if !lost.is_empty() {
            text += &format!("; you lose {} a month", lost.join(", "));
        }
        let capacity = capacity_lost(&[org]);
        if capacity > 0.0 {
            text += &format!("; you lose {} control point capacity", round1(capacity));
        }
        let mission_control = self.mission_control_lost(&[org]).lost;
        if mission_control > 0.0 {
            text += &format!("; you lose {} mission control", round1(mission_control));
        }
        let is_one_to_keep = self.is_one_to_keep(org);
        if is_one_to_keep {
            text += "; better keep it";
        }
        OwnOrg {
            name: &org.name,
            is_one_to_keep,
            gain: them.org(&facts) / player.org(&facts).max(1.0),
            text,
        }
    }
}

struct OwnOrg<'a> {
    name: &'a str,
    is_one_to_keep: bool,
    /// What the org is worth to them for each point that it is worth to the player.
    gain: f64,
    text: String,
}

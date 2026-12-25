//! What to add to a deal, to keep, to pay with and to ask for.

use serde_json::{Value, json};

use super::deal::Deal;
use super::market::Market;
use super::model::BASE;
use super::warnings::{cannot_spare, texts};
use crate::query::rounded;
use crate::rounding::round1;
use crate::trade_window::{BOOST, COUNT, RESOURCES};

impl Market<'_> {
    /// Returns the least whole amount of `r` that must come on top: first so that they likely
    /// agree, then so that they agree in the middle case.
    fn least_more(&self, deal: &Deal, r: usize) -> Option<(f64, f64)> {
        let most = (self.stock[r] - deal.give[r]).floor();
        // The price depends on their stock.
        self.their_stock[r]?;
        // If they give some of it too, more of it would only cancel that.
        if deal.get[r] > 0.0 || most < 1.0 {
            return None;
        }
        let with = |more: f64| deal.giving(r, deal.give[r] + more);
        let likely = least(most, |x| self.is_likely(&with(x)))?;
        let middle = least(likely, |x| self.middle_accepts(&with(x))).unwrap_or(likely);
        Some((likely, middle))
    }

    /// Returns the most of `r` that they likely give, the most in the middle case and the most in
    /// the best case.
    pub(super) fn most_of(&self, deal: &Deal, r: usize) -> [f64; 3] {
        [
            self.most_while(deal, r, |deal| self.is_likely(deal)),
            self.most_while(deal, r, |deal| self.middle_accepts(deal)),
            self.most_while(deal, r, |deal| self.accepted(deal) > 0.0),
        ]
    }

    /// Returns the most of `r` that they give while the deal is `ok`.
    pub(super) fn most_while(&self, deal: &Deal, r: usize, ok: impl Fn(&Deal) -> bool) -> f64 {
        // They do not give a resource that they get in the same deal.
        let limit = if deal.give[r] > 0.0 {
            0.0
        } else {
            self.limit(r)
        };
        let too_much = least(limit, |x| !ok(&deal.getting(r, x)));
        too_much.map_or(limit, |x| x - 1.0)
    }

    /// Returns an amount as a part of what the player has with three months of income.
    fn weight(&self, r: usize, amount: f64) -> f64 {
        amount / (self.stock[r] + 3.0 * self.income[r].max(0.0)).max(0.001)
    }

    /// Returns the smallest changes that make the deal likely.
    pub(super) fn changes(&self, deal: &Deal) -> (&'static str, Vec<String>) {
        const NAME: &str = "to_make_it_likely";
        let (deal, first) = self.within_the_stocks(deal);
        if !first.is_empty() && self.is_likely(&deal) {
            return (NAME, vec![first]);
        }
        let and = |change: String| match first.is_empty() {
            true => change,
            false => format!("{first}, and {change}"),
        };
        let mut more: Vec<(bool, f64, String)> = (0..COUNT)
            .filter_map(|r| {
                let (likely, _) = self.least_more(&deal, r)?;
                let warnings = self.warnings_of_more(&deal, r, likely);
                let mut text = format!("give {likely} {} more", RESOURCES[r]);
                if !warnings.is_empty() {
                    text = format!("{text} (but: {})", texts(&warnings).join(" "));
                }
                Some((cannot_spare(&warnings), self.weight(r, likely), text))
            })
            .collect();
        more.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        more.truncate(2);
        let (warned, good): (Vec<_>, Vec<_>) = more.into_iter().partition(|(warned, ..)| *warned);
        let mut all: Vec<String> = good.into_iter().map(|(.., text)| and(text)).collect();
        for r in (0..COUNT).filter(|r| deal.get[*r] > 0.0) {
            let [likely, ..] = self.most_of(&deal, r);
            if likely >= 1.0 && likely < deal.get[r] {
                all.push(and(format!("take only {likely} {}", RESOURCES[r])));
            }
        }
        all.extend(warned.into_iter().map(|(.., text)| and(text)));
        if all.is_empty() {
            all.push("No single change of a resource is enough: ask for less.".to_string());
        }
        (NAME, all)
    }

    /// Returns the deal without what a side does not have, and in words what was changed for that.
    fn within_the_stocks<'d>(&self, deal: &Deal<'d>) -> (Deal<'d>, String) {
        let mut deal = deal.clone();
        let mut changes = Vec::new();
        for r in 0..COUNT {
            if self.is_too_much(&deal, r) {
                deal.get[r] = self.limit(r);
                changes.push(format!("take {} {} or less", self.limit(r), RESOURCES[r]));
            }
        }
        for r in 0..COUNT {
            if deal.give[r] > self.stock[r] {
                let all = self.stock[r].floor().max(0.0);
                // Takes the smallest amount that is still enough, not all that the player has.
                let enough = least(all, |x| self.is_likely(&deal.giving(r, x)));
                deal.give[r] = enough.unwrap_or(all);
                changes.push(match deal.give[r] > 0.0 {
                    true => format!("give only {} {}", deal.give[r], RESOURCES[r]),
                    false => format!("leave out {}", RESOURCES[r]),
                });
            }
        }
        (deal, changes.join(", and "))
    }

    /// Returns what the player could keep or ask for on top while the deal stays likely.
    pub(super) fn room(&self, deal: &Deal) -> (&'static str, Vec<String>) {
        let mut room = Vec::new();
        for r in (0..COUNT).filter(|r| deal.give[*r] > 1.0) {
            let least = least(deal.give[r].floor(), |x| self.is_likely(&deal.giving(r, x)));
            if let Some(least) = least.filter(|least| *least < deal.give[r]) {
                room.push(format!("give only {least} {}", RESOURCES[r]));
            }
        }
        for r in (0..COUNT).filter(|r| deal.get[*r] > 0.0) {
            let [likely, ..] = self.most_of(deal, r);
            if likely > deal.get[r] {
                room.push(format!("ask for {likely} {}", RESOURCES[r]));
            }
        }
        if room.is_empty() {
            room.push("Nothing: they give no more of it, or a smaller price is not likely.".into());
        }
        ("still_likely_if_you_change_one", room)
    }

    pub(super) fn what_to_pay(&self, deal: &Deal) -> Value {
        let barriers = self.barriers(deal);
        if !barriers.is_empty() {
            return json!({ "estimate": "refused", "why": barriers.texts() });
        }
        if let Some(why) = deal.not_known() {
            return json!({
                "estimate": why,
                "try": "Offer an org of yours that they rate highly (call this tool with only `faction`), \
                    since resources count at a third against an org.",
            });
        }
        let mut ways: Vec<(bool, f64, Value)> = (0..COUNT)
            .filter_map(|r| {
                let (likely, middle) = self.least_more(deal, r)?;
                let mut way = json!({
                    "give": format!("{likely} {}", RESOURCES[r]),
                    "perhaps_enough": format!("{middle} {}", RESOURCES[r]),
                    "you_have": rounded(round1(self.stock[r])),
                });
                let warnings = self.warnings_of_more(deal, r, likely);
                if !warnings.is_empty() {
                    way["warnings"] = json!(texts(&warnings));
                }
                Some((cannot_spare(&warnings), self.weight(r, likely), way))
            })
            .collect();
        ways.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let ways: Vec<Value> = ways.into_iter().take(3).map(|(.., way)| way).collect();
        let mut answer = json!({
            "pay_with": ways,
            "order": "Cheapest first, by the part of your stock and three months of income. Last: what you lose each month and have little of.",
            "worth_to_them": self.worth_to_them(deal),
        });
        if ways.is_empty() {
            answer["pay_with"] = json!("No single resource of yours is enough. Ask for less.");
        }
        if let [org] = &deal.their_orgs[..]
            && let Some(seen) = org.seen.filter(|_| deal.has_no_resources())
        {
            answer["or_give_one_org"] = self.orgs_for(seen);
        }
        answer
    }

    pub(super) fn what_to_ask(&self, deal: &Deal) -> Value {
        let barriers = self.barriers(deal);
        if !barriers.is_empty() {
            return json!({ "estimate": "refused", "why": barriers.texts() });
        }
        let mut asks: Vec<(f64, Value)> = (0..COUNT)
            .filter_map(|r| {
                let most = self.most_of(deal, r);
                (most[2] >= 1.0).then(|| (most[1] * BASE[r], self.ask(r, most)))
            })
            .collect();
        asks.sort_by(|a, b| b.0.total_cmp(&a.0));
        let asks: Vec<Value> = asks.into_iter().map(|(_, ask)| ask).collect();
        let mut answer = json!({
            "ask_for_one_of": asks,
            "worth_to_them": self.worth_to_them(deal),
        });
        if let [org] = deal.orgs[..]
            && deal.has_no_resources()
        {
            let theirs = self.theirs_for(org);
            if !theirs.is_empty() {
                answer["or_for_one_org"] = json!(theirs);
            }
        }
        answer
    }

    pub(super) fn ask(&self, r: usize, [likely, middle, best]: [f64; 3]) -> Value {
        let mut ask = json!({
            "resource": RESOURCES[r],
            "likely": rounded(likely),
            "middle": rounded(middle),
            "at_best": rounded(best),
        });
        if best >= self.limit(r) {
            ask["they_give_at_most"] = match r {
                // `GetMaximumTradeQuantity` has a second limit for it, by gains that are hidden.
                _ if self.is_capped.is_none() && self.from_the_window[r] => {
                    json!(format!("{}, can be less", self.limit(r)))
                }
                BOOST if self.window_limit(r).is_none() => {
                    json!(format!("{}, can be less", self.limit(r)))
                }
                _ => rounded(self.limit(r)),
            };
        }
        ask
    }
}

/// Returns the least whole number from 1 to `most` that is `ok`. If a number is `ok`, all larger
/// ones must be too.
pub(super) fn least(most: f64, ok: impl Fn(f64) -> bool) -> Option<f64> {
    let most = most.floor();
    if most < 1.0 || !ok(most) {
        return None;
    }
    let (mut no, mut yes) = (0.0, most);
    while yes - no > 1.0 {
        let middle = f64::midpoint(no, yes).floor();
        if middle <= no || middle >= yes {
            // Above 2^53 there is not always a number between two that are more than 1 apart.
            break;
        }
        if ok(middle) {
            yes = middle;
        } else {
            no = middle;
        }
    }
    Some(yes)
}

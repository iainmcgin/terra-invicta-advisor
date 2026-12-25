//! Both sides of a trade, as far as the player can see them.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::{Value, json};

use super::LIKELY;
use super::appetite::Files;
use super::cases::{Case, Hidden, Outcome, own_use};
use super::deal::{Deal, facts, resource};
use super::learned::{learn, of_now};
use super::model::{BASE, BASES_ON_MARS, LATE_BOOST, OrgFacts};
use super::their_orgs::TheirOrg;
use crate::campaign::player;
use crate::contract::{Faction, Snapshot, Trade};
use crate::history::answers::Answer;
use crate::history::orgs::Sightings;
use crate::ledger::Payment;
use crate::rounding::{round1, round2};
use crate::space_bodies::is_free;
use crate::trade_window::{
    BOOST, COUNT, INFLUENCE, MONEY, OPERATIONS, Of, RESOURCES, Standing, Window, amounts, in_order,
    is_shown, most_of_a_stock,
};

/// The base value from which on a resource is called rare.
const RARE: f64 = 20.0;

/// Both sides, as far as the player can see them.
pub(super) struct Market<'a> {
    pub(super) s: &'a Snapshot,
    pub(super) them: &'a Faction,
    /// Their stock of each resource, or `None` if it is hidden.
    pub(super) their_stock: [Option<f64>; COUNT],
    /// Whether only the window shows their stock.
    pub(super) from_the_window: [bool; COUNT],
    /// Whether the window lists the most that they give: see `Window::is_capped`.
    pub(super) is_capped: Option<bool>,
    pub(super) their_income: [Option<f64>; COUNT],
    pub(super) stock: [f64; COUNT],
    pub(super) income: [f64; COUNT],
    /// All combinations, the middle one first.
    pub(super) cases: Vec<Case>,
    pub(super) assumed: Vec<String>,
    /// The open trade window, if it is with them.
    pub(super) window: Option<Window<'a>>,
    pub(super) seen: &'a Sightings,
    /// What was learned from the answers of the window, in words.
    pub(super) learned: Option<String>,
    /// The answers that decide a deal by themselves.
    pub(super) said_now: Vec<&'a Answer>,
}

/// Counts the sites on Mars that are known to be taken.
pub(super) fn bases_on_mars(s: &Snapshot) -> usize {
    let mars = s
        .space_bodies
        .iter()
        .flatten()
        .find(|body| body.name == "Mars");
    mars.map_or(0, |mars| {
        let taken = mars
            .sites
            .iter()
            .filter(|site| is_free(site) == Some(false));
        taken.count()
    })
}

/// Says what was tried. `cases` are those of the `tried` that fit the answers of the window.
fn what_was_tried(tried: usize, cases: &[Case]) -> String {
    let distrusts = cases.iter().map(|case| case.their_distrust);
    format!(
        "Hidden, so {tried} combinations of low, middle and high were tried: what they spend and gain \
         once (for Money 2 to 7 times their income, for the rest about 1 to 4), their distrust ({} \
         to {}), and which of their sets of wants applies. Operations (up to twice) and an org's \
         Investigation (5 times) and Espionage (4 times) can count for more at times.",
        round2(distrusts.clone().fold(f64::MAX, f64::min)),
        round2(distrusts.fold(0.0, f64::max)),
    )
}

impl<'a> Market<'a> {
    pub(super) fn new(
        s: &'a Snapshot,
        them: &'a Faction,
        templates: &Path,
        payments: &[Payment],
        open: Option<&'a Trade>,
        seen: &'a Sightings,
        answers: &'a [Answer],
    ) -> Result<Self, String> {
        let standing = Standing::of(s, them, open);
        let standing = standing.ok_or("The player's own faction is not in the snapshot.")?;
        let me = player(s);
        let me = me.ok_or("The player's own faction is not in the snapshot.")?;
        let their_stock = in_order(&standing.their_stock);
        if their_stock.iter().all(Option::is_none) {
            return Err(format!(
                "The stocks of {} are hidden, and every price depends on them. They need more intel, \
                 or the open trade window tells what they accept.",
                them.name
            ));
        }
        let window = open.and_then(Window::of);
        let known = RESOURCES.map(amounts(them, Of::Stock));
        let is_capped = window.and_then(|window| {
            let known = known.iter().zip(RESOURCES);
            let known = known.filter_map(|(x, name)| Some((name.to_string(), (*x)?)));
            window.is_capped(&known.collect())
        });
        let own = |of: &BTreeMap<String, f64>| in_order(of).map(|x| x.unwrap_or(0.0));
        let (stock, income) = (own(&standing.stock), own(&standing.income));

        let files = Files::read(templates)?;
        let hidden = Hidden {
            theirs: files.of(&them.name)?,
            mine: files.of(&me.name)?,
            own_use: own_use(s, payments, &income),
            boost: if bases_on_mars(s) > BASES_ON_MARS {
                LATE_BOOST
            } else {
                BASE[BOOST]
            },
        };
        let mut cases = hidden.cases(&standing);
        let tried = cases.len();
        let today = s.game_date;
        let learned = learn(&mut cases, &hidden, &standing, them.id, today, answers);
        let assumed = vec![what_was_tried(tried, &cases)];
        let mut market = Self {
            s,
            them,
            their_stock,
            their_income: in_order(&standing.their_income),
            stock,
            income,
            from_the_window: std::array::from_fn(|r| {
                known[r].is_none() && their_stock[r].is_some()
            }),
            is_capped,
            cases,
            assumed,
            window,
            seen,
            learned,
            said_now: of_now(answers, &standing, them.id, today),
        };
        market.assumed.extend(market.general_assumptions());
        Ok(market)
    }

    /// Returns what every estimate depends on, apart from the combinations.
    fn general_assumptions(&self) -> Vec<String> {
        let mut assumed = vec![
            "Worth is in the game's own points, about 6 for 1 Influence at an average need."
                .to_string(),
            "The middle was fitted to real offers of one faction, The Initiative. Others can \
             differ more."
                .to_string(),
            "Your side of the count is a guess too: your own wants are those of your faction in \
             the game's files, and your spending is from the part of your ledger that is known."
                .to_string(),
        ];
        if self.from_the_window.contains(&true) {
            let text = match self.is_capped {
                Some(true) => {
                    "Stocks that are hidden elsewhere are worked out from the open window, which \
                     shows the most that they give: 40%, or less of the rarest things and of Boost."
                }
                Some(false) => "Stocks that are hidden elsewhere are from the open window.",
                None => {
                    "Stocks that are hidden elsewhere are from the open window. Its numbers can be \
                     the most that they give (40%) or, if it was only just opened, the whole stock: \
                     both were tried. One resource of theirs on the table tells which."
                }
            };
            assumed.push(text.to_string());
        }
        let hidden = (0..COUNT).filter(|r| self.their_stock[*r].is_none() && is_shown(self.s, *r));
        let hidden: Vec<&str> = hidden.map(|r| RESOURCES[r]).collect();
        if !hidden.is_empty() {
            assumed.push(format!(
                "Their stock of {} is hidden: it gets no price here, and what an org brings of it \
                 counts at the usual need.",
                hidden.join(", ")
            ));
        }
        let without = [MONEY, INFLUENCE, OPERATIONS, BOOST].into_iter();
        let without = without.filter(|r| self.their_income[*r].is_none());
        let without: Vec<&str> = without.map(|r| RESOURCES[r]).collect();
        if !without.is_empty() {
            assumed.push(format!(
                "Their income of {} is not known, so a usual one stands in for it.",
                without.join(", ")
            ));
        }
        let bases = bases_on_mars(self.s);
        if (10..=BASES_ON_MARS).contains(&bases) {
            assumed.push(format!(
                "You know of {bases} bases on Mars. Above {BASES_ON_MARS}, Boost counts for a sixth."
            ));
        }
        assumed
    }

    fn outcome(&self, case: &Case, deal: &Deal) -> Outcome {
        let come: [f64; COUNT] = std::array::from_fn(|r| deal.give[r] - deal.get[r]);
        let orgs: Vec<OrgFacts> = deal.orgs.iter().map(|org| facts(org)).collect();
        let their_orgs = deal.their_orgs.iter().filter_map(TheirOrg::facts);
        case.outcome(&come, &orgs, &their_orgs.collect::<Vec<_>>())
    }

    /// Returns the answer for a deal with something whose stock is hidden, because the price
    /// depends on the stock.
    pub(super) fn not_priced(&self, deal: &Deal) -> Option<Value> {
        let hidden: Vec<&str> = (0..COUNT)
            .filter(|r| self.their_stock[*r].is_none())
            .filter(|r| deal.give[*r] > 0.0 || deal.get[*r] > 0.0)
            .map(|r| RESOURCES[r])
            .collect();
        (!hidden.is_empty()).then(|| {
            json!({
                "estimate": format!("not known: their stock of {} is hidden", hidden.join(", ")),
                "try": "Leave it out here, or put the deal on the table: the window tells if they agree.",
            })
        })
    }

    /// Returns a note if the deal or the answer has a small amount of a rare resource.
    ///
    /// One Fissiles was refused for 3 Influence and taken for 4, and a month before it was taken
    /// for 3. The middle case agrees with all three, but four in five of the others refuse it at 4
    /// too.
    pub(super) fn least_certain(&self, deal: &Deal, answer: &Value) -> Option<&'static str> {
        let is_small = |r: usize, x: f64| BASE[r] >= RARE && r != BOOST && x > 0.0 && x <= 2.0;
        let asks = answer.get("ask_for_one_of").and_then(Value::as_array);
        let asked = asks.into_iter().flatten().any(|ask| {
            let r = ask["resource"].as_str().and_then(resource);
            let likely = ask["likely"].as_f64();
            r.zip(likely).is_some_and(|(r, x)| is_small(r, x.max(1.0)))
        });
        let is_there = (0..COUNT).any(|r| is_small(r, deal.get[r]) || is_small(r, deal.give[r]));
        (asked || is_there).then_some(
            "Amounts of 1 or 2 of a rare resource (NobleMetals, Fissiles) are least certain: one step decides, \
             and how much they use of it is hidden. Try it in the window.",
        )
    }

    /// Returns the part of the cases in which they accept, by weight. What they said today counts
    /// for more than any case.
    pub(super) fn accepted(&self, deal: &Deal) -> f64 {
        if let Some(said) = self.said(deal) {
            return if said.accepts { 1.0 } else { 0.0 };
        }
        self.part_of_cases(|_, case| self.outcome(case, deal).accepts())
    }

    /// Returns the part of the cases for which `is_so` is true, by weight.
    pub(super) fn part_of_cases(&self, is_so: impl Fn(usize, &Case) -> bool) -> f64 {
        let (mut yes, mut all) = (0.0, 0.0);
        for (i, case) in self.cases.iter().enumerate() {
            all += case.weight;
            if is_so(i, case) {
                yes += case.weight;
            }
        }
        yes / all
    }

    pub(super) fn is_likely(&self, deal: &Deal) -> bool {
        self.accepted(deal) >= LIKELY
    }

    pub(super) fn middle(&self, deal: &Deal) -> Outcome {
        self.outcome(&self.cases[0], deal)
    }

    pub(super) fn middle_accepts(&self, deal: &Deal) -> bool {
        match self.said(deal) {
            Some(said) => said.accepts,
            None => self.middle(deal).accepts(),
        }
    }

    /// Returns the most of a stock that they offer, in whole numbers as the window has them.
    pub(super) fn limit(&self, r: usize) -> f64 {
        // A stock that is worked out from this very limit must not fall below it.
        let by_rule = |stock: f64| (stock * most_of_a_stock(r) + 1e-6).floor();
        let rule = self.their_stock[r].map_or(0.0, by_rule);
        match self.window_limit(r) {
            // What the window shows can be the whole stock.
            Some(shown) if self.is_capped.is_none() => shown.min(rule),
            Some(limit) => limit,
            None => rule,
        }
    }

    /// Returns the most that they offer as the window shows it.
    pub(super) fn window_limit(&self, r: usize) -> Option<f64> {
        let window = self.window.filter(|_| is_shown(self.s, r))?;
        // If the list can be either, they give no more than this in any case.
        let listed = || window.shown(r).filter(|_| self.is_capped != Some(false));
        window.row_limit(r).or_else(listed)
    }

    pub(super) fn is_too_much(&self, deal: &Deal, r: usize) -> bool {
        deal.get[r] > self.limit(r)
    }

    /// Writes the middle value, and the lowest to the highest.
    pub(super) fn range(&self, value: impl Fn(&Case) -> f64) -> String {
        let all: Vec<f64> = self.cases.iter().map(value).collect();
        let low = all.iter().copied().fold(f64::MAX, f64::min);
        let high = all.iter().copied().fold(f64::MIN, f64::max);
        format!("{} ({} to {})", round1(all[0]), round1(low), round1(high))
    }
}

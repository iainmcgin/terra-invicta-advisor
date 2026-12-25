//! What the answers of a faction in the trade window tell about what is hidden.
//!
//! Each combination in `Market::cases` is asked for each deal that was on the table, with the
//! stocks of that day. Those that agree with the answers count for more.

use chrono::NaiveDate;

use super::barriers::cannot_let_go;
use super::cases::{Case, Hidden};
use super::deal::{Deal, facts, resource};
use super::market::Market;
use super::model::{MOST_ORGS_MORE, OWN_ORG, OrgFacts, least_part, their_part};
use crate::contract::DealItem;
use crate::history::answers::Answer;
use crate::rounding::round1;
use crate::trade_window::{COUNT, Standing, in_order};

/// The oldest answers that count, in days. What a faction uses a day is over 1.5 years, so it
/// changes slowly, but its wants change with the story.
const DAYS: i64 = 92;
/// The most answers that count, the newest first. Each needs a price from every combination.
const MOST: usize = 60;
/// The part of what they give by which a combination can be off without a miss. With three values
/// for each hidden thing, none has a limit that is right to the unit.
const SLACK: f64 = 0.1;
/// The factor on the weight of a combination for each miss more than the best has.
const A_MISS: f64 = 0.5;
/// The weight below which a combination is left out: more than three misses.
const LEAST_WEIGHT: f64 = 0.1;

/// A deal that was on the table, as both sides count it.
struct Table {
    /// What they get of each resource, below 0 for what they give.
    come: [f64; COUNT],
    orgs: Vec<OrgFacts>,
    their_orgs: Vec<OrgFacts>,
}

impl Table {
    fn of(answer: &Answer) -> Option<Self> {
        let mut table = Self {
            come: [0.0; COUNT],
            orgs: Vec::new(),
            their_orgs: Vec::new(),
        };
        for (items, sign) in [(&answer.give, 1.0), (&answer.get, -1.0)] {
            for item in items {
                if let Some(amount) = item.amount {
                    table.come[resource(&item.name)?] += sign * amount;
                    continue;
                }
                let org = answer.orgs.iter().find(|org| Some(org.id) == item.id)?;
                let side = match sign > 0.0 {
                    true => &mut table.orgs,
                    false => &mut table.their_orgs,
                };
                side.push(facts(org));
            }
        }
        Some(table)
    }

    /// Returns whether a rule refuses the deal whatever it is worth. Its answer is then no evidence
    /// of a price.
    fn is_barred(&self, at: &Standing) -> bool {
        let income = in_order(&at.their_income);
        let barred = cannot_let_go(&self.orgs, &self.their_orgs, &income, at.mission_control);
        self.their_orgs.len() > self.orgs.len() + MOST_ORGS_MORE || !barred.is_empty()
    }
}

impl Case {
    fn agrees(&self, table: &Table, accepts: bool) -> bool {
        let outcome = self.outcome(&table.come, &table.orgs, &table.their_orgs);
        let gone = (0..COUNT).filter(|r| table.come[*r] < 0.0);
        let gone: f64 = gone.map(|r| -self.them.value(r, table.come[r], 0.0)).sum();
        let orgs = table.their_orgs.iter().map(|org| self.them.org(org));
        let slack = SLACK * (gone + OWN_ORG * orgs.sum::<f64>());
        let theirs = outcome.theirs + if accepts { slack } else { -slack };
        let part = their_part(theirs, outcome.players);
        part.is_some_and(|part| part >= least_part(self.their_distrust)) == accepts
    }
}

/// Weighs `cases` by the answers, puts the one that agrees best first, and returns what was used.
///
/// `cases` are those of `now`. At least one is always left, because they are compared with the
/// best.
pub(super) fn learn(
    cases: &mut Vec<Case>,
    hidden: &Hidden,
    now: &Standing,
    them: i64,
    today: NaiveDate,
    answers: &[Answer],
) -> Option<String> {
    let is_like_now = |answer: &&Answer| {
        // A treaty changes how much they distrust.
        ["Truce", "NAP"]
            .iter()
            .all(|t| answer.at.has(t) == now.has(t))
            && (0..=DAYS).contains(&(today - answer.date).num_days())
    };
    let theirs = answers.iter().rev().filter(|a| a.faction.id == them);
    let stocks_now = now.their_stocks().len();
    let mut misses = vec![0; cases.len() / stocks_now];
    let (mut used, mut of_today) = (0, 0);
    let mut then: Option<(&Standing, Vec<Case>)> = None;
    for answer in theirs.filter(is_like_now).take(MOST) {
        let Some(table) = Table::of(answer) else {
            continue;
        };
        if !answer.accepts && table.is_barred(&answer.at) {
            continue;
        }
        if then.as_ref().is_none_or(|(at, _)| **at != answer.at) {
            then = Some((&answer.at, hidden.cases(&answer.at)));
        }
        let stocks_then = answer.at.their_stocks().len();
        // The number of combinations differs if an income is known at only one of the two moments.
        let is_like = |(_, cases): &&(_, Vec<Case>)| cases.len() == stocks_then * misses.len();
        let Some((_, then)) = then.as_ref().filter(is_like) else {
            continue;
        };
        let n = misses.len();
        for (i, misses) in misses.iter_mut().enumerate() {
            let mut each = (0..stocks_then).map(|stock| &then[stock * n + i]);
            *misses += usize::from(!each.any(|case| case.agrees(&table, answer.accepts)));
        }
        used += 1;
        of_today += usize::from(answer.date == today);
    }
    let fewest = misses.iter().copied().min().filter(|_| used > 0)?;
    for (case, misses) in cases.iter_mut().zip(misses.iter().cycle()) {
        case.weight = A_MISS.powi((misses - fewest) as i32);
    }
    let all = cases.len();
    // The middle one stays the middle one if none agrees better.
    let best = misses.iter().position(|x| *x == fewest)?;
    cases.swap(0, best);
    cases.retain(|case| case.weight >= LEAST_WEIGHT);
    Some(format!(
        "{used} answer(s) of their trade window were used, {of_today} of them of today. {} of {all} combinations are left, \
         and those that agree with more answers count for more. The best agree with {} of {used}, to about a tenth: a limit can be off by that much.",
        cases.len(),
        used - fewest,
    ))
}

/// Returns the answers that were given with all that the price depends on as it is now, the newest
/// first.
pub(super) fn of_now<'a>(
    answers: &'a [Answer],
    now: &Standing,
    them: i64,
    today: NaiveDate,
) -> Vec<&'a Answer> {
    let is_of_now = |answer: &&Answer| {
        answer.faction.id == them && answer.date == today && answer.at.is_like(now)
    };
    answers.iter().rev().filter(is_of_now).collect()
}

impl Market<'_> {
    /// Returns an answer of today that decides `deal`: they refused at least as much for at most as
    /// much, or accepted at most as much for at least as much.
    ///
    /// The orgs must be the same, because one that costs more than it brings makes a deal worse.
    pub fn said(&self, deal: &Deal) -> Option<&Answer> {
        let mut said = self.said_now.iter().copied();
        said.find(|answer| settles(answer, deal))
    }
}

/// The amount of each resource, and the IDs of the orgs in order.
type Items = ([f64; COUNT], Vec<i64>);

fn items_of(items: &[DealItem]) -> Items {
    let (mut amounts, mut orgs) = ([0.0; COUNT], Vec::new());
    for item in items {
        match (item.amount, resource(&item.name)) {
            (Some(amount), Some(r)) => amounts[r] += amount,
            _ => orgs.extend(item.id),
        }
    }
    orgs.sort_unstable();
    (amounts, orgs)
}

fn settles(answer: &Answer, deal: &Deal) -> bool {
    let mut mine: Vec<i64> = deal.orgs.iter().map(|org| org.id).collect();
    let theirs = deal.their_orgs.iter();
    let mut theirs: Vec<i64> = theirs
        .map(|org| org.seen.map_or(-1, |s| s.org.id))
        .collect();
    mine.sort_unstable();
    theirs.sort_unstable();
    let ((gave, my_orgs), (got, their_orgs)) = (items_of(&answer.give), items_of(&answer.get));
    if !deal.not_counted.is_empty() || (my_orgs, their_orgs) != (mine, theirs) {
        return false;
    }
    let covers = |a: &[f64; COUNT], b: &[f64; COUNT]| a.iter().zip(b).all(|(a, b)| a >= b);
    match answer.accepts {
        true => covers(&deal.give, &gave) && covers(&got, &deal.get),
        false => covers(&gave, &deal.give) && covers(&deal.get, &got),
    }
}

/// Writes an answer such as "20 Influence for 84 Money".
pub(super) fn in_words(answer: &Answer) -> String {
    let side = |items: &[DealItem]| -> String {
        let item = |item: &DealItem| match item.amount {
            Some(amount) => format!("{} {}", round1(amount), item.name),
            None => item.name.clone(),
        };
        items.iter().map(item).collect::<Vec<_>>().join(", ")
    };
    format!("{} for {}", side(&answer.give), side(&answer.get))
}

#[cfg(test)]
mod tests;

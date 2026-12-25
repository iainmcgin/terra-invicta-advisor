//! What the player traded with other factions, and what they paid and got.
//!
//! The game does not report a trade. The mod tells what was on the table, and has the rows of the
//! faction's own ledger. A row gives only a day and a reason. So what is said here of the mission
//! or event behind a row goes by those two, and not further.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::contract::{Deal, DealItem, MadeTrade};

pub(crate) const TRADE: &str = "trade";
const MISSION: &str = "mission";
const OTHER: &str = "other";
pub(crate) const EVENT_CHOICE: &str = "event_choice";

/// A row of the ledger.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Payment {
    pub session: String,
    pub date: NaiveDate,
    pub reason: String,
    pub resource: String,
    /// The amount: negative if it was paid.
    pub amount: f64,
}

/// What two rows of the same kind have in common.
pub(crate) type Key<'a> = (NaiveDate, &'a str, &'a str, i64);

impl Payment {
    pub fn key(&self) -> Key<'_> {
        let amount = (self.amount * 1000.0).round() as i64;
        (self.date, &self.reason, &self.resource, amount)
    }
}

/// A trade in the words of an answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Trade {
    pub with: String,
    pub gave: String,
    pub got: String,
    /// Whether it was made. `None` if it was on the table when the window closed, and nobody knows.
    pub completed: Option<bool>,
}

impl Trade {
    pub fn of(made: &MadeTrade) -> Self {
        let deal = &made.deal;
        let side = |items: &[DealItem]| -> Vec<String> { items.iter().map(item).collect() };
        let or_nothing = |parts: Vec<String>| match parts.is_empty() {
            true => "nothing".to_string(),
            false => parts.join(", "),
        };
        let mut got = side(&deal.get);
        got.extend(for_both(deal));
        Self {
            with: deal.faction.name.clone(),
            gave: or_nothing(side(&deal.give)),
            got: or_nothing(got),
            completed: made.completed,
        }
    }

    pub fn text(&self) -> String {
        let Self {
            with, gave, got, ..
        } = self;
        match self.completed {
            Some(true) => format!("traded with {with}: {gave} for {got}"),
            _ => format!("offered to {with}, not known if it was agreed: {gave} for {got}"),
        }
    }
}

fn round(x: f64) -> serde_json::Value {
    crate::query::rounded(x)
}

fn item(item: &DealItem) -> String {
    match item.amount {
        Some(amount) => format!("{} {}", round(amount), item.name),
        None => format!("{} ({})", item.name, item.kind),
    }
}

fn for_both(deal: &Deal) -> Vec<String> {
    let treaty = deal.treaty.as_deref().map(|treaty| match treaty {
        "Truce" => "a truce".to_string(),
        "NAP" => "a non-aggression pact".to_string(),
        "Intel" => "a treaty to share intel".to_string(),
        other => format!("a treaty ({other})"),
    });
    let intel = deal
        .exchange_intel
        .then(|| "an exchange of intel".to_string());
    let relations = deal
        .improves_relations
        .then(|| "better relations".to_string());
    [treaty, intel, relations].into_iter().flatten().collect()
}

/// Writes rows such as "paid 16 Influence, 10 Money; got 3 Boost". Empty without rows.
pub(crate) fn in_words<'a>(rows: impl Iterator<Item = &'a Payment>) -> String {
    let (mut paid, mut got) = (Vec::new(), Vec::new());
    for row in rows {
        let amount = format!("{} {}", round(row.amount.abs()), row.resource);
        if row.amount < 0.0 {
            &mut paid
        } else {
            &mut got
        }
        .push(amount);
    }
    let parts = [("paid", paid), ("got", got)];
    let parts = parts.into_iter().filter(|(_, amounts)| !amounts.is_empty());
    let parts: Vec<String> = parts
        .map(|(word, amounts)| format!("{word} {}", amounts.join(", ")))
        .collect();
    parts.join("; ")
}

/// Returns one text for each reason, with the sum of each resource.
pub(crate) fn sums<'a>(rows: impl Iterator<Item = &'a Payment>) -> Vec<String> {
    let mut sums: BTreeMap<(&str, bool, &str), f64> = BTreeMap::new();
    for row in rows {
        let key = (row.reason.as_str(), row.amount > 0.0, row.resource.as_str());
        *sums.entry(key).or_default() += row.amount;
    }
    let mut by_reason: BTreeMap<&str, Vec<Payment>> = BTreeMap::new();
    for ((reason, _, resource), amount) in sums {
        by_reason.entry(reason).or_default().push(Payment {
            session: String::new(),
            date: NaiveDate::MIN,
            reason: reason.to_string(),
            resource: resource.to_string(),
            amount,
        });
    }
    let text = |(reason, rows): (&str, Vec<Payment>)| {
        format!("{}: {}", spaced(reason), in_words(rows.iter()))
    };
    by_reason.into_iter().map(text).collect()
}

pub(crate) fn spaced(reason: &str) -> String {
    reason.replace('_', " ")
}

/// Returns all rows of a day with this reason.
pub(crate) fn on<'a>(
    payments: &'a [Payment],
    date: NaiveDate,
    reason: &'a str,
) -> impl Iterator<Item = &'a Payment> + Clone {
    payments
        .iter()
        .filter(move |p| p.date == date && p.reason == reason)
}

/// What the missions of a phase that began on `date` cost, by the ledger.
pub(crate) enum Spent {
    /// Nothing is known, or nothing is left to say.
    Nothing,
    /// The cost of the one mission whose price was open: its index, and what was paid.
    By(usize, String),
    /// A cost that more than one mission can have had.
    Together(String),
}

/// What is known of the price of a mission without the ledger.
pub(crate) struct Price<'a> {
    /// What it surely cost.
    pub spend: Option<f64>,
    pub resource: Option<&'a str>,
}

/// Returns what the missions of a phase cost. `confirmed` is set if they were seen when the player
/// could no longer change them.
pub(crate) fn spent(
    payments: &[Payment],
    date: NaiveDate,
    prices: &[Price],
    confirmed: bool,
) -> Spent {
    let rows = on(payments, date, MISSION).filter(|p| p.amount < 0.0);
    let text = in_words(rows.clone());
    if text.is_empty() || (!prices.is_empty() && prices.iter().all(|p| p.spend.is_some())) {
        return Spent::Nothing;
    }
    // The price of a mission that was taken back is among the rows, and comes back as another.
    let taken_back = on(payments, date, OTHER).any(|p| p.amount > 0.0);
    let open: Vec<usize> = (0..prices.len())
        .filter(|i| prices[*i].spend.is_none())
        .collect();
    let others_free = prices.iter().all(|p| p.spend.is_none_or(|x| x == 0.0));
    if let ([one], [row]) = (&open[..], &rows.collect::<Vec<_>>()[..])
        && confirmed
        && others_free
        && !taken_back
        && prices[*one].resource == Some(row.resource.as_str())
    {
        let price = format!("{} {}", round(row.amount.abs()), row.resource);
        return Spent::By(*one, price);
    }
    let taken_back = match taken_back {
        true => ", perhaps also for one that was taken back",
        false => "",
    };
    Spent::Together(format!(
        "{text} for missions, not known for which{taken_back}"
    ))
}

/// Returns what is known of the trade of a Contact mission with somebody of `faction` that ended on
/// `date`. `None` if that is not known. `others` are the factions of the other Contact missions of
/// that day.
pub(crate) fn contact(
    trades: &[&Trade],
    payments: &[Payment],
    date: NaiveDate,
    faction: Option<&str>,
    others: &[Option<String>],
) -> String {
    let paid = in_words(on(payments, date, TRADE));
    let texts = |trades: &mut dyn Iterator<Item = &&Trade>| {
        let texts: Vec<String> = trades.map(|trade| trade.text()).collect();
        texts.join("; ")
    };
    let is_theirs = |trade: &&&Trade| faction == Some(trade.with.as_str());
    let (text, is_open) = if trades.iter().any(|trade| is_theirs(&trade)) {
        let mut theirs = trades.iter().filter(is_theirs);
        let is_open = theirs.clone().any(|trade| trade.completed.is_none());
        let mut text = texts(&mut theirs);
        let same = |other: &&Option<String>| other.as_deref().is_none_or(|o| Some(o) == faction);
        let could_be = 1 + others.iter().filter(same).count();
        if could_be > 1 {
            text = format!("(by one of {could_be} Contact missions that day) {text}");
        }
        (text, is_open)
    } else {
        let known = match (trades.is_empty(), paid.is_empty()) {
            (true, true) => return "no trade known".to_string(),
            (true, false) => format!("{paid}, the rest of it is not known"),
            (false, _) => texts(&mut trades.iter()),
        };
        let text = format!("a trade that day, perhaps not from this mission: {known}");
        let is_open = trades.iter().any(|trade| trade.completed.is_none());
        (text, is_open)
    };
    match is_open && !paid.is_empty() {
        true => format!("{text}; {paid} in a trade that day"),
        false => text,
    }
}

#[cfg(test)]
mod tests;

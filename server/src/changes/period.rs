//! The two moments that are compared, and what the history says of the time between them.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use chrono::NaiveDate;
use serde_json::Value;

use super::{list, section};
use crate::contract::Snapshot;
use crate::history::{Content, Past, State};

/// The longest time without a record that an answer does not name.
const GAP_DAYS: i64 = 3;
const MOST_GAPS: usize = 5;

pub(super) struct Since {
    pub(super) date: NaiveDate,
    pub(super) session: String,
    pub(super) state: State,
    /// The stocks of the last day up to `date`, or of the first after it.
    pub(super) stocks: Option<(NaiveDate, State)>,
    /// The number of the record, to find those after it.
    index: usize,
}

/// What is known about the time from `Since` to now.
#[derive(Default)]
pub(super) struct Between {
    pub(super) records: usize,
    pub(super) days: BTreeSet<NaiveDate>,
    /// Things that were visible at the start and then not in every record.
    pub(super) interrupted: HashSet<Thing>,
    /// Fields of things, which were hidden for a while.
    pub(super) hidden_fields: HashSet<(Thing, String)>,
    /// The names of the alien factions.
    pub(super) aliens: HashSet<String>,
    /// Things that were visible in a record before the start.
    pub(super) seen_before: HashSet<Thing>,
    pub(super) first_seen: BTreeMap<Thing, NaiveDate>,
    /// The things that left the view, each with its last day in a record and as it was then.
    pub(super) last_seen: BTreeMap<Thing, (NaiveDate, Value)>,
    /// Faction and value of stocks that were hidden for a while.
    pub(super) hidden_stocks: HashSet<(String, String)>,
    pub(super) log: Vec<Value>,
    /// By nation, the first opinion from which on every record has one.
    pub(super) opinions: BTreeMap<String, (NaiveDate, Value)>,
    /// The first record with any opinion.
    pub(super) opinions_from: Option<NaiveDate>,
}

impl Between {
    /// Notes what was visible in `then` and is not in `later`: things, and their fields.
    fn notice_hidden(&mut self, then: &State, later: &State) {
        for ((name, key), _) in all_seen(then) {
            match section(later, name).get(&key) {
                None => {
                    self.interrupted.insert((name, key));
                }
                Some(record) => {
                    for field in list(record, "hidden") {
                        self.hidden_fields.insert(((name, key.clone()), field));
                    }
                }
            }
        }
    }

    /// Notes the opinions of a record. `before` is set for a record from before the start. The last
    /// of those counts only if the record at the start has no opinions.
    fn notice_opinions(&mut self, date: NaiveDate, state: &State, before: bool, first: bool) {
        let now = section(state, "opinions");
        // An older server, which can run beside this one on the same history, does not write
        // opinions. That does not mean that they were hidden.
        if now.is_empty() {
            return;
        }
        if before || first {
            self.opinions.clear();
            self.opinions_from = None;
        }
        // What was hidden for a while starts again.
        self.opinions.retain(|key, _| now.contains_key(key));
        self.opinions_from.get_or_insert(date);
        for (key, opinion) in now {
            let new = || (date, opinion.clone());
            self.opinions.entry(key.clone()).or_insert_with(new);
        }
    }

    fn notice_hidden_stocks(&mut self, base: &Since, later: &State) {
        for (faction, then) in base.stocks.iter().flat_map(|(_, stocks)| stocks) {
            for (field, _) in then.as_object().into_iter().flatten() {
                if later[faction.as_str()].get(field).is_none() {
                    self.hidden_stocks.insert((faction.clone(), field.clone()));
                }
            }
        }
    }
}

/// A section and a key in it.
pub(super) type Thing = (&'static str, String);

const SEEN: [&str; 4] = ["habs", "fleets", "councilors", "alien_sites"];

/// Returns the record to compare with: the last one up to `since`, or else the start of the last
/// mission phase that is over.
pub(super) fn start(past: &Past, s: &Snapshot, since: Option<NaiveDate>) -> Result<Since, String> {
    // The dates and phases first, without the states.
    let mut all = Vec::new();
    past.walk(|record| {
        if matches!(record.content, Content::State { .. }) {
            all.push((record.date, record.phase));
        }
    })?;
    let chosen = match since {
        Some(since) => all.iter().rposition(|(date, _)| *date <= since),
        None => {
            // The records of the phase that is active now are its start, not an earlier one.
            let rest = if s.mission_phase_active {
                all.iter()
                    .rposition(|(_, phase)| !phase)
                    .map_or(0, |i| i + 1)
            } else {
                all.len()
            };
            // The first record of the last phase before.
            all[..rest]
                .iter()
                .rposition(|(_, phase)| *phase)
                .map(|last| {
                    let before = all[..last].iter().rposition(|(_, phase)| !phase);
                    before.map_or(0, |i| i + 1)
                })
        }
    }
    .unwrap_or(0);

    let (mut base, mut stocks) = (None, None);
    let mut index = 0;
    past.walk(|record| match record.content {
        Content::State { state, .. } => {
            if index == chosen {
                base = Some((record.date, record.session.to_string(), state.clone()));
            }
            index += 1;
        }
        Content::Stocks(row) => {
            if base.is_none()
                || base
                    .as_ref()
                    .is_some_and(|(date, _, _)| record.date <= *date)
                || stocks.is_none()
            {
                stocks = Some((record.date, row.clone()));
            }
        }
    })?;
    let (date, session, state) = base.ok_or("The history has no complete record yet.")?;
    Ok(Since {
        date,
        session,
        state,
        stocks,
        index: chosen,
    })
}

pub(super) fn between(
    past: &Past,
    base: &Since,
    now: &State,
    stocks_now: &State,
) -> Result<Between, String> {
    let mut between = Between::default();
    let mut index = 0;
    let stocks_day = base.stocks.as_ref().map(|(date, _)| *date);
    past.walk(|record| match record.content {
        Content::State { state, log } => {
            for (thing, record_of_it) in all_seen(state) {
                if index < base.index {
                    between.seen_before.insert(thing.clone());
                }
                between
                    .first_seen
                    .entry(thing.clone())
                    .or_insert(record.date);
                let last = (record.date, record_of_it.clone());
                between.last_seen.insert(thing, last);
            }
            if index > base.index {
                between.records += 1;
                between.log.extend(log.iter().cloned());
                between.notice_hidden(&base.state, state);
            }
            if index >= base.index {
                between.days.insert(record.date);
            }
            between.notice_opinions(record.date, state, index < base.index, index == base.index);
            index += 1;
        }
        Content::Stocks(row) => {
            if record.date > base.date {
                between.days.insert(record.date);
            }
            if stocks_day.is_some_and(|day| record.date > day) {
                between.notice_hidden_stocks(base, row);
            }
        }
    })?;
    between.notice_hidden_stocks(base, stocks_now);
    between.notice_hidden(&base.state, now);
    Ok(between)
}

/// Returns everything in `state` that can come into view and leave it.
pub(super) fn all_seen(state: &State) -> impl Iterator<Item = (Thing, &Value)> {
    SEEN.iter().flat_map(move |name| {
        let records = section(state, name).iter();
        records.map(move |(key, record)| ((*name, key.clone()), record))
    })
}

pub(super) fn gaps(days: &BTreeSet<NaiveDate>, base: &Since, today: NaiveDate) -> Vec<String> {
    let mut days: Vec<NaiveDate> = days.iter().copied().collect();
    days.insert(0, base.date);
    days.push(today);
    let gaps: Vec<_> = days
        .windows(2)
        .filter(|pair| (pair[1] - pair[0]).num_days() > GAP_DAYS)
        .map(|pair| format!("no record between {} and {}", pair[0], pair[1]))
        .collect();
    let more = gaps.len().saturating_sub(MOST_GAPS);
    let mut shown: Vec<String> = gaps.into_iter().rev().take(MOST_GAPS).collect();
    if more > 0 {
        shown.push(format!("and {more} earlier ones"));
    }
    shown
}

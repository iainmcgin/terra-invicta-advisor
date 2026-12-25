//! What the history shows of the rivals in the last months, read in one pass.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use serde_json::{Map, Value};

use super::{DAYS_PER_MONTH, mission_control_of};
use crate::changes::{owner, pairs, section, text};
use crate::history::{Content, Past, State};

/// The least fall of a stock that counts. Stocks are rounded to 0.1, and a day of income can hide
/// in a fall.
const LEAST_FALL: f64 = 0.5;

/// The days of rises that a measured income needs, and how far back they are looked for. An income
/// changes with each nation gained or lost, so an older one is little evidence for the present.
const LEAST_DAYS: i64 = 7;
const INCOME_DAYS: i64 = 30;

/// A point that went from one owner to another.
pub(super) struct Taken {
    pub nation: String,
    pub executive: bool,
    /// The owner before, or "nobody".
    pub from: String,
    pub to: String,
}

/// A base that is in one record and not in the one before.
struct Founded {
    /// The records before and after.
    after: NaiveDate,
    by: NaiveDate,
    faction: String,
    name: String,
}

/// What a rival paid for a base, as its stocks show it.
pub(super) struct Paid {
    pub by: NaiveDate,
    pub name: String,
    pub boost: f64,
}

/// A fall of a stock between two days with a record.
pub(super) struct Fall {
    pub after: NaiveDate,
    pub by: NaiveDate,
    pub amount: f64,
}

#[derive(Default)]
pub(super) struct Watched {
    /// The first record of the whole history.
    pub from: Option<NaiveDate>,
    /// The first record that is compared here.
    pub compared_from: Option<NaiveDate>,
    /// What to tell about saves that were loaded since then.
    pub about_loads: Option<String>,
    rows: Vec<(NaiveDate, State)>,
    pub taken: Vec<Taken>,
    founded: Vec<Founded>,
    /// The first record compared, for what changed over the whole time.
    pub first: State,
    /// Points that lost their mission control for the owner: date and owner.
    pub mission_control_lost: Vec<(NaiveDate, String)>,
}

impl Watched {
    /// Reads the history since `from`, with the present as its last record.
    pub fn of(
        past: &Past,
        from: NaiveDate,
        today: NaiveDate,
        now: &State,
        stocks: &State,
    ) -> Result<Self, String> {
        let mut watched = Self::default();
        let mut before: Option<(NaiveDate, State)> = None;
        let mut session = String::new();
        past.walk(|record| {
            watched.from.get_or_insert(record.date);
            if record.date < from {
                return;
            }
            match record.content {
                Content::State { state, .. } => {
                    if let Some((date, then)) = &before {
                        watched.compare(*date, then, record.date, state);
                    } else {
                        watched.compared_from = Some(record.date);
                        session = record.session.to_string();
                        watched.first = state.clone();
                    }
                    before = Some((record.date, state.clone()));
                }
                Content::Stocks(row) => watched.rows.push((record.date, row.clone())),
            }
        })?;
        if let Some((date, then)) = &before {
            watched.compare(*date, then, today, now);
        }
        let from = watched.compared_from;
        watched.about_loads = from.and_then(|from| past.about_loads(from, &session));
        // The present is often from later on the day of the last row.
        watched.rows.push((today, stocks.clone()));
        Ok(watched)
    }

    fn compare(&mut self, after: NaiveDate, then: &State, by: NaiveDate, now: &State) {
        let old = section(then, "nations");
        for (key, new) in section(now, "nations") {
            let Some(old) = old.get(key) else { continue };
            let points = old["points"].as_array().map_or(&[][..], Vec::as_slice);
            for (i, (a, b)) in pairs(old, new).unwrap_or_default().into_iter().enumerate() {
                let (from, to) = (owner(a), owner(b));
                let was_disabled = a["benefits_disabled"] == true;
                let gone = from != to || b["benefits_disabled"] == true;
                if gone && !was_disabled && mission_control_of(old, points, i) > Some(0) {
                    self.mission_control_lost.push((by, from.to_string()));
                }
                if from != to {
                    self.taken.push(Taken {
                        nation: text(new, "name").to_string(),
                        executive: b["executive"] == true,
                        from: from.to_string(),
                        to: to.to_string(),
                    });
                }
            }
        }
        // Every human base is visible to all from the start (`TIHabState.OnHabCreated`), so one
        // that was not in the record before is new.
        let old = section(then, "habs");
        for (key, hab) in section(now, "habs") {
            if !old.contains_key(key) && text(hab, "type") == "Base" {
                self.founded.push(Founded {
                    after,
                    by,
                    faction: text(hab, "faction").to_string(),
                    name: text(hab, "name").to_string(),
                });
            }
        }
    }

    pub fn gained_and_lost(&self, name: &str) -> (usize, usize) {
        let gained = self.taken.iter().filter(|taken| taken.to == name).count();
        let lost = self.taken.iter().filter(|taken| taken.from == name).count();
        (gained, lost)
    }

    /// Returns each pair of days in a row on which this stock was visible, with both values.
    pub fn steps<'a>(
        &'a self,
        name: &'a str,
        field: &'a str,
    ) -> impl Iterator<Item = (NaiveDate, f64, NaiveDate, f64)> + 'a {
        self.rows.windows(2).filter_map(move |pair| {
            let value = |row: &State| row.get(name)?.get(field)?.as_f64();
            let [(after, a), (by, b)] = pair else {
                return None;
            };
            Some((*after, value(a)?, *by, value(b)?))
        })
    }

    /// Returns the Boost a month in the last weeks before `day`, from the times without a launch,
    /// and from when that is.
    pub fn boost_month(&self, name: &str, day: NaiveDate) -> Option<(f64, String)> {
        let rises: Vec<_> = self
            .steps(name, "Boost")
            .filter(|(after, a, by, b)| {
                let is_recent = *by <= day && (day - *after).num_days() <= INCOME_DAYS;
                is_recent && after < by && b >= a
            })
            .collect();
        let days: i64 = rises
            .iter()
            .map(|(after, _, by, _)| (*by - *after).num_days())
            .sum();
        if days < LEAST_DAYS {
            return None;
        }
        let rise: f64 = rises.iter().map(|(_, a, _, b)| b - a).sum();
        let (from, to) = (rises.first()?.0, rises.last()?.2);
        #[expect(clippy::cast_precision_loss, reason = "days of one campaign")]
        let month = rise / days as f64 * DAYS_PER_MONTH;
        let basis = format!("measured {from} to {to}, without the days on which it fell");
        Some((month, basis))
    }

    /// Returns the falls of a stock. To a fall of Boost, the income of those days is added.
    pub fn falls(&self, name: &str, field: &str) -> Vec<Fall> {
        let falls = self.steps(name, field).filter_map(|(after, a, by, b)| {
            #[expect(clippy::cast_precision_loss, reason = "days of one campaign")]
            let days = (by - after).num_days() as f64;
            (a - b >= LEAST_FALL).then(|| {
                let income = Some(field).filter(|field| *field == "Boost");
                let income = income.and_then(|_| self.boost_month(name, by));
                let income = income.map_or(0.0, |(income, _)| income);
                Fall {
                    after,
                    by,
                    amount: a - b + income * days / DAYS_PER_MONTH,
                }
            })
        });
        falls.collect()
    }

    /// Returns the bases that came with a fall in Boost and 2 more mission control in use.
    pub fn paid(&self, name: &str) -> Vec<Paid> {
        let falls = self.falls(name, "Boost");
        let mut paid = Vec::new();
        for founded in self.founded.iter().filter(|base| base.faction == name) {
            // The base came at some time after the one record and by the other.
            let within =
                |after: NaiveDate, by: NaiveDate| by >= founded.after && after <= founded.by;
            let used = self.steps(name, "mission_control_used");
            let used: f64 = used
                .filter(|(after, _, by, _)| within(*after, *by))
                .map(|(_, a, _, b)| b - a)
                .sum();
            let bases = self
                .founded
                .iter()
                .filter(|other| other.faction == name && other.by == founded.by);
            let largest = falls
                .iter()
                .filter(|fall| within(fall.after, fall.by))
                .max_by(|a, b| a.amount.total_cmp(&b.amount));
            // With two bases at once, no price can be told.
            if let Some(fall) = largest
                && used >= 2.0
                && bases.count() == 1
            {
                paid.push(Paid {
                    by: founded.by,
                    name: founded.name.clone(),
                    boost: fall.amount,
                });
            }
        }
        paid
    }

    /// Returns the last price of a base that a faction of `which` paid.
    pub fn last_paid(&self, which: impl Fn(&str) -> bool) -> Option<(NaiveDate, f64)> {
        let mut factions: Vec<&str> = self.founded.iter().map(|b| b.faction.as_str()).collect();
        factions.sort_unstable();
        factions.dedup();
        let paid = factions
            .into_iter()
            .filter(|name| which(name))
            .flat_map(|name| self.paid(name));
        paid.max_by_key(|paid| paid.by)
            .map(|paid| (paid.by, paid.boost))
    }

    /// Returns the last stocks that were visible, and when.
    pub fn last_stocks(&self, name: &str) -> Option<(NaiveDate, &Map<String, Value>)> {
        self.rows.iter().rev().find_map(|(date, row)| {
            let stocks = row.get(name)?.as_object()?;
            (!stocks.is_empty()).then_some((*date, stocks))
        })
    }

    /// Returns how often a faction took points from each other one.
    pub fn taken_from(&self, name: &str) -> BTreeMap<&str, usize> {
        let mut count = BTreeMap::new();
        for taken in self.taken.iter().filter(|taken| taken.to == name) {
            *count.entry(taken.from.as_str()).or_default() += 1;
        }
        count
    }

    /// Returns whether this resource was visible and 0 all the time, over at least `days`.
    pub fn stayed_at_zero(&self, name: &str, field: &str, days: i64) -> bool {
        let mut values = self.rows.iter().map(|(date, row)| {
            let value = row.get(name).and_then(|row| row.get(field));
            (*date, value.and_then(Value::as_f64))
        });
        let (Some((first, _)), Some((last, _))) = (self.rows.first(), self.rows.last()) else {
            return false;
        };
        (*last - *first).num_days() >= days && values.all(|(_, value)| value == Some(0.0))
    }
}

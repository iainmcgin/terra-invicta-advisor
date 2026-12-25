//! What happened in a campaign, as the game told it, and what the player was seen to do.
//!
//! A file of JSON lines beside the history, which only grows. An older server does not know it, and
//! what an older server reads does not depend on it.
//!
//! - `log`: the format.
//! - `entry`: one line of the game's logs. `more`: what became known of it later.
//! - `phase`: the missions of a planning phase as they stood when it ended.
//! - `seen`: what the player holds and has set, with what differs from the last such line.
//! - `paid`: a row of the ledger of the player's faction.
//! - `covered`: the mod keeps the whole log of this session, also while no server runs.
//!
//! Every line names its session, so that `Timeline` can tell which are from a future that was
//! given up. None is ever deleted.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::folder::{Campaign, Folder, HISTORY, LOG};
use super::journal::{Journal, MOST_BYTES};
use super::own::{Mission, Standing};
use super::timeline::{Fate, Timeline};
use crate::contract::{Log, Snapshot};
use crate::events;
use crate::ledger::{Payment, Trade};

/// The format of the file. Raise it when an older server would misread the file.
const FORMAT: i64 = 1;

/// The most characters of a report. The longest that the game writes are a few hundred.
const LONGEST_REPORT: usize = 2000;

/// The mod's name for a line of an unknown kind, also given to lines of older records.
pub(crate) const OTHER: &str = "other";
pub(crate) const MISSION: &str = "mission";

/// The days without a record after which something can be missing, unless the mod kept the log
/// itself.
const GAP_DAYS: i64 = 14;

/// One line of the game's logs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Told {
    /// Its place in the file. A line of the same day with a higher one is later. 0 for a line from
    /// a record of the history.
    pub id: u64,
    pub session: String,
    pub date: NaiveDate,
    /// The mod's number for it in that session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    number: Option<i64>,
    pub kind: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trade: Option<Trade>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Phase {
    pub session: String,
    /// The day on which it began.
    pub date: NaiveDate,
    /// The day on which it was seen to be over.
    pub seen: NaiveDate,
    /// Whether the screen was seen when the player could no longer change them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub confirmed: bool,
    pub missions: Vec<Mission>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Seen {
    pub session: String,
    pub date: NaiveDate,
    /// The day of the line that it was compared with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<NaiveDate>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<String>,
    pub standing: Standing,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub(super) enum Line {
    Log {
        format: i64,
    },
    Entry(Told),
    More {
        id: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        report: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        outcome: Option<String>,
    },
    Phase(Phase),
    Seen(Seen),
    Paid(Payment),
    Covered {
        session: String,
        date: NaiveDate,
    },
}

/// The game's log as the files have it now, oldest first.
#[derive(Default)]
pub(super) struct Present {
    pub session: String,
    entries: Vec<Told>,
    payments: Vec<Payment>,
    /// Whether the mod keeps the whole log.
    pub covered: bool,
}

impl Present {
    /// Reads the game's log from the snapshot and `log`, which counts only if it is of the same
    /// session. The two files are written at different moments, so what `log` has from later than
    /// the snapshot waits.
    pub fn of(s: &Snapshot, log: Option<&Log>) -> Self {
        let log = log.filter(|log| log.session.as_str() == s.session);
        let new = |date: NaiveDate, text: &str, kind: &str, report: Option<&String>| Told {
            id: 0,
            session: s.session.clone(),
            date,
            number: None,
            kind: kind.to_string(),
            text: text.to_string(),
            report: report.and_then(|report| shortened(report)),
            outcome: None,
            trade: None,
        };
        // Each list is newest first.
        let kept = log.iter().flat_map(|log| log.entries.iter().rev());
        let kept = kept.map(|entry| Told {
            number: Some(entry.number),
            outcome: entry.outcome.clone(),
            trade: entry.trade.as_ref().map(Trade::of),
            ..new(entry.date, &entry.text, &entry.kind, entry.report.as_ref())
        });
        let missions = s.mission_log.iter().flatten().rev().map(|entry| {
            let kind = entry.outcome.as_ref().map_or(OTHER, |_| MISSION);
            Told {
                outcome: entry.outcome.clone(),
                ..new(entry.date, &entry.text, kind, entry.report.as_ref())
            }
        });
        let news = s.events.iter().flatten().rev().map(|entry| {
            let kind = entry.kind.to_string();
            new(entry.date, &entry.text, &kind, entry.report.as_ref())
        });

        let lists = [kept.collect(), missions.collect(), news.collect()];
        let mut entries = merged(lists, s.game_date);
        entries.sort_by_key(|told| told.date);
        let payments = log
            .iter()
            .flat_map(|log| log.payments.iter().flatten().rev());
        let payments = payments.map(|row| Payment {
            session: s.session.clone(),
            date: row.date,
            reason: row.reason.clone(),
            resource: row.resource.clone(),
            amount: row.amount,
        });
        Self {
            session: s.session.clone(),
            entries,
            payments: payments.filter(|row| row.date <= s.game_date).collect(),
            covered: log.is_some(),
        }
    }
}

/// Merges the entries of all lists until `today`. The same message can be in several lists, and
/// twice in one if it happened twice.
fn merged(lists: [Vec<Told>; 3], today: NaiveDate) -> Vec<Told> {
    let mut entries: Vec<Told> = Vec::new();
    let mut places: HashMap<(NaiveDate, String), Vec<usize>> = HashMap::new();
    for list in lists {
        let mut count: HashMap<(NaiveDate, String), usize> = HashMap::new();
        for told in list.into_iter().filter(|told| told.date <= today) {
            let key = (told.date, told.text.clone());
            let nth = count.entry(key.clone()).or_default();
            let places = places.entry(key).or_default();
            match places.get(*nth) {
                Some(place) => entries[*place].learn(told),
                None => {
                    places.push(entries.len());
                    entries.push(told);
                }
            }
            *nth += 1;
        }
    }
    entries
}

impl Present {
    pub fn phase_days(&self) -> impl Iterator<Item = NaiveDate> {
        let opens = self.entries.iter();
        let opens = opens.filter(|told| events::says_nothing(&told.text));
        opens.map(|told| told.date)
    }
}

fn shortened(report: &str) -> Option<String> {
    let report = report.trim();
    let mut short: String = report.chars().take(LONGEST_REPORT).collect();
    if short.len() < report.len() {
        short.push('…');
    }
    (!short.is_empty()).then_some(short)
}

impl Told {
    /// Fills in what is not known here from another look at the same line.
    fn learn(&mut self, other: Told) {
        if self.kind == OTHER {
            self.kind = other.kind;
        }
        self.report = self.report.take().or(other.report);
        self.outcome = self.outcome.take().or(other.outcome);
    }

    /// Returns the line to add if this has what the same line in the book, `known`, lacks.
    fn more_than(&self, known: &Told) -> Option<Line> {
        let new =
            |new: &Option<String>, known: &Option<String>| new.clone().filter(|_| known.is_none());
        let kind = known.kind == OTHER && self.kind != OTHER;
        let kind = kind.then(|| self.kind.clone());
        let report = new(&self.report, &known.report);
        let outcome = new(&self.outcome, &known.outcome);
        let is_more = kind.is_some() || report.is_some() || outcome.is_some();
        is_more.then_some(Line::More {
            id: known.id,
            kind,
            report,
            outcome,
        })
    }

    /// Returns the text without the date with which the game begins it.
    pub fn line(&self) -> &str {
        without_date(&self.text)
    }
}

pub(crate) fn without_date(text: &str) -> &str {
    match text.split_once(": ") {
        Some((date, rest)) if date.len() < 30 && date.ends_with(|c: char| c.is_ascii_digit()) => {
            rest
        }
        _ => text,
    }
}

#[derive(Clone)]
pub(super) struct Book {
    campaign: Campaign,
    /// The end of the last whole line that was read.
    end: u64,
    torn: bool,
    pub damaged: usize,
    too_new: bool,
    has_format: bool,
    last_id: u64,
    entries: Vec<Told>,
    phases: Vec<Phase>,
    seen: Vec<Seen>,
    payments: Vec<Payment>,
    covered: BTreeSet<String>,
}

impl Book {
    pub fn empty(campaign: Campaign) -> Self {
        Self {
            campaign,
            end: 0,
            torn: false,
            damaged: 0,
            too_new: false,
            has_format: false,
            last_id: 0,
            entries: Vec::new(),
            phases: Vec::new(),
            seen: Vec::new(),
            payments: Vec::new(),
            covered: BTreeSet::new(),
        }
    }

    pub fn open(folder: &Folder, campaign: Campaign) -> io::Result<Self> {
        let mut book = Self::empty(campaign);
        book.refresh(folder)?;
        Ok(book)
    }

    pub fn is_of(&self, campaign: Campaign) -> bool {
        self.campaign == campaign
    }

    /// Reads what another server added.
    pub fn refresh(&mut self, folder: &Folder) -> io::Result<()> {
        let (mut bytes, length) = folder.read_from(self.campaign, LOG, self.end, MOST_BYTES)?;
        if length < self.end {
            // Another program replaced the file.
            *self = Self::open(folder, self.campaign)?;
            return Ok(());
        }
        let whole = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
        self.torn = whole < bytes.len();
        bytes.truncate(whole);
        for line in bytes.split(|b| *b == b'\n') {
            if line.trim_ascii().is_empty() {
                continue;
            }
            match serde_json::from_slice(line) {
                Ok(line) => self.take(line),
                Err(_) => self.damaged += 1,
            }
        }
        self.end += whole as u64;
        Ok(())
    }

    pub fn take(&mut self, line: Line) {
        match line {
            Line::Log { format } => {
                self.too_new |= format > FORMAT;
                self.has_format = true;
            }
            Line::Entry(told) => {
                self.last_id = self.last_id.max(told.id);
                self.entries.push(told);
            }
            Line::More {
                id,
                kind,
                report,
                outcome,
            } => {
                let known = self.entries.iter_mut().rev().find(|told| told.id == id);
                if let Some(told) = known {
                    told.kind = kind.unwrap_or_else(|| std::mem::take(&mut told.kind));
                    told.report = report.or(told.report.take());
                    told.outcome = outcome.or(told.outcome.take());
                }
            }
            Line::Phase(phase) => self.phases.push(phase),
            Line::Seen(seen) => self.seen.push(seen),
            Line::Paid(payment) => self.payments.push(payment),
            Line::Covered { session, .. } => {
                self.covered.insert(session);
            }
        }
    }

    /// Returns the lines to add for what the files have: entries that are new, and what became
    /// known of others.
    pub fn due(&self, timeline: &Timeline, present: &Present, today: NaiveDate) -> Vec<Line> {
        let mut lines = Vec::new();
        if !self.has_format {
            lines.push(Line::Log { format: FORMAT });
        }
        if present.covered && !self.covered.contains(&present.session) {
            lines.push(Line::Covered {
                session: present.session.clone(),
                date: today,
            });
        }
        let mut next_id = self.last_id;
        let found = self.found(timeline, present);
        for (told, found) in present.entries.iter().zip(found) {
            match found {
                Some((known, Fate::Kept)) => lines.extend(told.more_than(known)),
                other => {
                    next_id += 1;
                    let mut told = told.clone();
                    if let Some((known, _)) = other {
                        // The game forgets its reports with a load.
                        told.learn(known.clone());
                    }
                    told.id = next_id;
                    lines.push(Line::Entry(told));
                }
            }
        }
        lines.extend(self.new_payments(timeline, present));
        lines
    }

    /// Returns for each entry of `present` the line here that is the same, if there is one.
    fn found(&self, timeline: &Timeline, present: &Present) -> Vec<Option<(&Told, Fate)>> {
        let mut known: HashMap<(NaiveDate, &str), Vec<(&Told, Fate)>> = HashMap::new();
        for told in &self.entries {
            let fate = timeline.fate(&told.session, told.date);
            if fate != Fate::Gone {
                let key = (told.date, told.text.as_str());
                known.entry(key).or_default().push((told, fate));
            }
        }
        // Those with the same number or report choose first, so that of two equal lines each
        // finds its own.
        let mut found: Vec<Option<(&Told, Fate)>> = vec![None; present.entries.len()];
        for how in [Match::Number, Match::Report, Match::Any] {
            for (told, found) in present.entries.iter().zip(&mut found) {
                let Some(known) = known.get_mut(&(told.date, told.text.as_str())) else {
                    continue;
                };
                if found.is_none() {
                    // Those that surely happened before those in doubt.
                    let place = [Fate::Kept, Fate::Doubtful].iter().find_map(|fate| {
                        let fits =
                            |(other, of): &(&Told, Fate)| of == fate && how.fits(told, other);
                        known.iter().position(fits)
                    });
                    *found = place.map(|place| known.remove(place));
                }
            }
        }
        found
    }

    /// Returns the rows of the ledger that are not here yet.
    ///
    /// The game keeps the ledger in the save, so after a load it is right again: what was paid in
    /// doubt counts only if it is there now. Of equal rows the number counts.
    fn new_payments(&self, timeline: &Timeline, present: &Present) -> Vec<Line> {
        let kept = self.payments.iter();
        let kept = kept.filter(|row| timeline.fate(&row.session, row.date) == Fate::Kept);
        let mut known: HashMap<_, usize> = HashMap::new();
        for row in kept {
            *known.entry(row.key()).or_default() += 1;
        }
        let mut lines = Vec::new();
        for row in &present.payments {
            match known.get_mut(&row.key()).filter(|count| **count > 0) {
                Some(count) => *count -= 1,
                None => lines.push(Line::Paid(row.clone())),
            }
        }
        lines
    }

    /// Adds lines to the file. Call it only with the lock, and after `refresh`.
    pub fn append(&mut self, folder: &Folder, lines: &[Line]) -> io::Result<()> {
        if lines.is_empty() {
            return Ok(());
        }
        if self.too_new {
            return Err(io::Error::other(
                "the log of this campaign is from a newer server",
            ));
        }
        // Ends the half line that a server left when it was killed.
        let mut text = if self.torn { "\n" } else { "" }.to_string();
        for line in lines {
            text.push_str(&serde_json::to_string(line)?);
            text.push('\n');
        }
        let (_, history) = folder.read_from(self.campaign, HISTORY, u64::MAX, MOST_BYTES)?;
        if self.end + history + text.len() as u64 > MOST_BYTES {
            return Err(io::Error::other(format!(
                "the history of this campaign has reached its limit of {} MB",
                MOST_BYTES >> 20
            )));
        }
        folder.append(self.campaign, LOG, text.as_bytes())?;
        self.refresh(folder)
    }

    /// Returns the missions of the phase that began on `date`. After a load of a save of that day,
    /// they are only a hint.
    pub fn phase_on(&self, timeline: &Timeline, date: NaiveDate) -> Option<(&Phase, Fate)> {
        let of_day = self.phases.iter().rev().filter(|phase| phase.date == date);
        let with_fate = of_day.map(|phase| (phase, timeline.fate(&phase.session, date)));
        let mut usable = with_fate.filter(|(_, fate)| *fate != Fate::Gone);
        usable.next()
    }

    /// Returns the last line on what the player holds that surely happened.
    pub fn last_seen(&self, timeline: &Timeline) -> Option<&Seen> {
        let kept = |seen: &&Seen| timeline.fate(&seen.session, seen.date) == Fate::Kept;
        self.seen.iter().rev().find(kept)
    }

    /// Returns everything that happened, with the lines that only the records of the history have.
    pub fn read(&self, journal: Option<&Journal>, timeline: &Timeline) -> Chronicle {
        let is_kept = |session: &str, date| timeline.fate(session, date) == Fate::Kept;
        let entries = self.entries.iter();
        let mut entries: Vec<Told> = entries
            .filter(|told| is_kept(&told.session, told.date))
            .cloned()
            .collect();
        let kept: HashSet<(NaiveDate, &str)> = entries
            .iter()
            .map(|told| (told.date, told.text.as_str()))
            .collect();
        let in_doubt = self.entries.iter().filter(|told| {
            timeline.fate(&told.session, told.date) == Fate::Doubtful
                && !kept.contains(&(told.date, told.text.as_str()))
        });
        let lost_with_a_load = in_doubt.map(|told| told.date).collect();
        entries.extend(older_lines(journal, &entries));
        entries.sort_by_key(|told| std::cmp::Reverse((told.date, told.id)));
        let mut phase_days: BTreeSet<NaiveDate> = entries
            .iter()
            .filter(|told| events::says_nothing(&told.text))
            .map(|told| told.date)
            .collect();
        // If a phase was seen twice, the later line counts.
        let mut phases: BTreeMap<NaiveDate, Phase> = BTreeMap::new();
        for phase in &self.phases {
            if is_kept(&phase.session, phase.date) {
                phase_days.insert(phase.date);
                phases.insert(phase.date, phase.clone());
            }
        }
        let seen = self.seen.iter();
        let seen =
            seen.filter(|seen| is_kept(&seen.session, seen.date) && !seen.changes.is_empty());
        let payments = self.payments.iter();
        let payments = payments.filter(|row| is_kept(&row.session, row.date));
        let mut payments: Vec<Payment> = payments.cloned().collect();
        payments.sort_by_key(|row| std::cmp::Reverse(row.date));
        let mut days: Vec<(NaiveDate, &str, bool)> =
            journal.map(|j| j.days().collect()).unwrap_or_default();
        days.sort_by_key(|(date, ..)| *date);
        phase_days.extend(
            days.iter()
                .filter(|(.., phase)| *phase)
                .map(|(date, ..)| *date),
        );
        let gaps = days.windows(2).filter_map(|pair| {
            let ((from, before, _), (to, after, _)) = (pair[0], pair[1]);
            let covered = before == after && self.covered.contains(after);
            ((to - from).num_days() > GAP_DAYS && !covered).then_some((from, to))
        });
        Chronicle {
            entries,
            phases: phases.into_values().collect(),
            phase_days,
            seen: seen.cloned().collect(),
            payments,
            recorded_from: days.first().map(|(date, ..)| *date),
            gaps: gaps.collect(),
            lost_with_a_load,
            damaged: self.damaged > 0,
            problem: None,
        }
    }
}

enum Match {
    Number,
    Report,
    Any,
}

impl Match {
    /// Returns whether two lines with the same date and text are the same line.
    fn fits(&self, new: &Told, known: &Told) -> bool {
        let same_session = new.session == known.session;
        let numbers = new.number.zip(known.number).filter(|_| same_session);
        match (self, numbers) {
            // The mod counts them, so they are the same or surely not.
            (_, Some((new, known))) => new == known,
            (Self::Number, None) => false,
            (Self::Report, None) => new.report.is_some() && new.report == known.report,
            (Self::Any, None) => true,
        }
    }
}

/// Returns the lines in the records of the history that are not among `entries`. The history does
/// not have reports, and it has each line under both lists that had it.
fn older_lines(journal: Option<&Journal>, entries: &[Told]) -> Vec<Told> {
    type Key = (NaiveDate, String);
    let mut count: BTreeMap<Key, [usize; 2]> = BTreeMap::new();
    for line in journal.into_iter().flat_map(Journal::log_lines) {
        let line: Option<(String, NaiveDate, String)> = serde_json::from_str(line).ok();
        if let Some((from, date, text)) = line {
            count.entry((date, text)).or_default()[usize::from(from == "event")] += 1;
        }
    }
    for told in entries {
        if let Some(both) = count.get_mut(&(told.date, told.text.clone())) {
            both.iter_mut().for_each(|n| *n = n.saturating_sub(1));
        }
    }
    let mut lines = Vec::new();
    for ((date, text), [missions, news]) in count {
        let is_result = crate::endings::outcome_in(&text).is_some();
        let told = Told {
            id: 0,
            session: String::new(),
            date,
            number: None,
            kind: if is_result { MISSION } else { OTHER }.to_string(),
            text,
            report: None,
            outcome: None,
            trade: None,
        };
        lines.extend(vec![told; missions.max(news)]);
    }
    lines
}

/// What a tool gets to see of the book: what happened, without a future that was given up.
#[derive(Clone, Debug, Default)]
pub(crate) struct Chronicle {
    /// Newest first.
    pub entries: Vec<Told>,
    /// Oldest first, one for each day on which a phase began.
    pub phases: Vec<Phase>,
    /// All days on which one is known to have begun.
    pub phase_days: BTreeSet<NaiveDate>,
    pub seen: Vec<Seen>,
    /// What the player's faction paid and got, the newest day first.
    pub payments: Vec<Payment>,
    /// Since when a server records. Anything older is what the game still had then.
    pub recorded_from: Option<NaiveDate>,
    /// Times between two records in which something can be missing.
    pub gaps: Vec<(NaiveDate, NaiveDate)>,
    /// Days of a load with a line that may or may not have happened, and is left out.
    pub lost_with_a_load: BTreeSet<NaiveDate>,
    pub damaged: bool,
    /// Why the book is not kept, as a sentence.
    pub problem: Option<String>,
}

#[cfg(test)]
mod tests;

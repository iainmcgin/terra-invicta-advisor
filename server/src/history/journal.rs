//! One campaign's history: a file of JSON lines that only grows.
//!
//! - `campaign`: whose it is. The last one counts.
//! - `full`: everything that `record::state` keeps.
//! - `change`: what differs from the record before.
//! - `stocks`: the stocks of each faction, once per game day.
//! - `load`: another session begins, and a save was loaded on or before that `date`. Records
//!   that others made on that day can be from later on it. They stay, and no reader gets them.
//! - `rewind`: an older save was loaded. Everything `from` that date on was a future that did
//!   not happen. It stays in the file and is never read again.
//!
//! A line that cannot be read is skipped, and so is each `change` up to the next `full`.

use std::collections::HashMap;
use std::io;

use chrono::NaiveDate;
use serde_json::{Value, json};

use super::folder::{Campaign, Folder, HISTORY, LOG};
use super::record::{self, MissionLog, State, line_key};
use super::timeline::Timeline;

/// The format of the file. Raise it when an older server would misread the file.
const FORMAT: i64 = 1;

/// The most bytes that are read: far more than a campaign needs, about 2 MB for each game year.
pub(super) const MOST_BYTES: u64 = 64 << 20;

/// Days after which a change is recorded without a mission phase, and a full record.
const DAYS_BETWEEN_CHANGES: i64 = 7;
const DAYS_BETWEEN_FULL: i64 = 30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Full,
    Change,
    Stocks,
}

impl Kind {
    const ALL: [Self; 3] = [Self::Full, Self::Change, Self::Stocks];

    fn name(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Change => "change",
            Self::Stocks => "stocks",
        }
    }
}

/// Where a record is, and what decides about the next.
#[derive(Clone, Debug)]
struct Entry {
    kind: Kind,
    date: NaiveDate,
    /// Whether a mission phase was active.
    phase: bool,
    session: String,
    /// Whether it was made on the day of a load, before it, and so perhaps after the save.
    ambiguous: bool,
    start: u64,
    length: usize,
    log: Vec<String>,
}

/// One record, as a reader sees it: `state` is complete also for a change.
pub(crate) struct Record<'a> {
    pub date: NaiveDate,
    pub phase: bool,
    /// New each time that a save is loaded.
    pub session: &'a str,
    ambiguous: bool,
    pub content: Content<'a>,
}

pub(crate) enum Content<'a> {
    State { state: &'a State, log: &'a [Value] },
    Stocks(&'a State),
}

pub(super) struct Journal {
    pub campaign: Campaign,
    pub campaign_id: Option<String>,
    pub last_session: Option<String>,
    first_session: Option<String>,
    /// The sessions after the first, and whether the mod said when each was loaded.
    loads: Vec<(String, bool)>,
    pub timeline: Timeline,
    /// How many histories there were when this one was started.
    older: u64,
    entries: Vec<Entry>,
    /// The end of the last whole line that was read.
    end: u64,
    /// Whether there is half a line after it.
    torn: bool,
    /// Whether a line of a change could not be read, so that the next record must be a full one.
    broken: bool,
    pub damaged: usize,
    pub too_new: bool,
}

/// The present, as far as the history needs it.
pub(super) struct Now {
    pub session: String,
    pub date: NaiveDate,
    pub phase: bool,
    pub campaign_id: Option<String>,
    /// The latest date on which this session can have been loaded. The mod says it, unless it
    /// was switched on later or is an older one.
    pub loaded: NaiveDate,
    /// Whether the mod gave that date.
    pub load_is_known: bool,
    pub state: State,
    pub stocks: State,
    pub log: Vec<Value>,
    missions: MissionLog,
}

impl Now {
    pub fn of(snapshot: &Value) -> Option<Self> {
        let text = |field: &str| snapshot[field].as_str().map(str::to_string);
        let log = record::log(snapshot);
        let date = record::date(&snapshot["game_date"])?;
        let loaded = record::date(&snapshot["session_start_date"]);
        Some(Self {
            session: text("session")?,
            loaded: loaded.map_or(date, |loaded| loaded.min(date)),
            missions: MissionLog::of(snapshot, &log),
            load_is_known: loaded.is_some(),
            date,
            phase: snapshot["mission_phase_active"] == true,
            campaign_id: text("campaign_id").filter(|id| !id.is_empty()),
            state: record::state(snapshot),
            stocks: record::stocks(snapshot),
            log,
        })
    }
}

impl Journal {
    pub fn open(folder: &Folder, campaign: Campaign) -> io::Result<Self> {
        let mut journal = Self {
            campaign,
            campaign_id: None,
            last_session: None,
            first_session: None,
            loads: Vec::new(),
            timeline: Timeline::default(),
            older: 0,
            entries: Vec::new(),
            end: 0,
            torn: false,
            broken: false,
            damaged: 0,
            too_new: false,
        };
        journal.refresh(folder)?;
        Ok(journal)
    }

    /// Reads what another server added.
    pub fn refresh(&mut self, folder: &Folder) -> io::Result<()> {
        let (mut bytes, length) = folder.read_from(self.campaign, HISTORY, self.end, MOST_BYTES)?;
        if length < self.end {
            // Another program replaced the file.
            *self = Self::open(folder, self.campaign)?;
            return Ok(());
        }
        let whole = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
        self.torn = whole < bytes.len();
        bytes.truncate(whole);
        for line in bytes.split_inclusive(|b| *b == b'\n') {
            self.read_line(line, self.end);
            self.end += line.len() as u64;
        }
        Ok(())
    }

    fn read_line(&mut self, line: &[u8], start: u64) {
        if line.trim_ascii().is_empty() {
            return;
        }
        if self.understand(line, start).is_none() {
            self.damaged += 1;
            // The line can have been a change.
            self.broken = true;
        }
    }

    fn understand(&mut self, line: &[u8], start: u64) -> Option<()> {
        let line_length = line.len();
        let line: Value = serde_json::from_slice(line).ok()?;
        let kind = line["type"].as_str()?;
        if kind == "campaign" {
            self.too_new |= line["format"].as_i64()? > FORMAT;
            self.older = self.older.max(line["older"].as_u64().unwrap_or(0));
            if let Some(id) = line["campaign_id"].as_str() {
                self.campaign_id = Some(id.to_string());
            }
            return Some(());
        }
        let session = line["session"].as_str()?.to_string();
        if kind == "load" {
            let date = record::date(&line["date"])?;
            self.doubt(date);
            self.timeline.cut(&session, date);
            self.enter(session, line["known"] == true);
            return Some(());
        }
        if kind == "rewind" {
            let from = record::date(&line["from"])?;
            self.forget_from(from);
            self.timeline.cut(&session, from.pred_opt()?);
            self.enter(session, false);
            return Some(());
        }
        let kind = Kind::ALL.into_iter().find(|k| k.name() == kind)?;
        let entry = Entry {
            kind,
            date: record::date(&line["date"])?,
            phase: line["phase"].as_bool()?,
            session: session.clone(),
            ambiguous: false,
            start,
            length: line_length,
            log: line["log"]
                .as_array()
                .into_iter()
                .flatten()
                .map(line_key)
                .collect(),
        };
        line["content"].as_object()?;
        // Dates go back only at a rewind. If they do without one, its line is damaged.
        if self
            .entries
            .last()
            .is_some_and(|last| last.date > entry.date)
        {
            self.forget_from(entry.date);
            self.timeline.cut(&session, entry.date.pred_opt()?);
        }
        match kind {
            Kind::Full => self.broken = false,
            Kind::Change if self.broken || !self.has_state() => return None,
            Kind::Change | Kind::Stocks => {}
        }
        self.first_session.get_or_insert_with(|| session.clone());
        self.enter(session, false);
        self.entries.push(entry);
        Some(())
    }

    /// Removes the records from this date on, which are never used again.
    pub fn forget_from(&mut self, date: NaiveDate) {
        self.entries.retain(|entry| entry.date < date);
    }

    /// Notes that the next lines are of this session. `known` is set if the mod said when it was
    /// loaded.
    pub fn enter(&mut self, session: String, known: bool) {
        self.timeline.enter(&session);
        if self.last_session.as_ref() != Some(&session) {
            if self.last_session.is_some() {
                self.loads.push((session.clone(), known));
            }
            self.last_session = Some(session);
        } else if let Some((_, was_known)) = self.loads.last_mut() {
            *was_known |= known;
        }
    }

    /// Returns `None` if no save was loaded since a record of this session, else whether the mod
    /// said the date of every load.
    pub fn loads_since(&self, session: &str) -> Option<bool> {
        let of_session = self.loads.iter().rposition(|(name, _)| name == session);
        let later = &self.loads[of_session.map_or(0, |i| i + 1)..];
        (!later.is_empty()).then(|| later.iter().all(|(_, known)| *known))
    }

    /// Marks the records of this day as ambiguous: a save was loaded on it, after them.
    pub fn doubt(&mut self, day: NaiveDate) {
        let of_day = self.entries.iter_mut().filter(|entry| entry.date == day);
        of_day.for_each(|entry| entry.ambiguous = true);
    }

    fn has_state(&self) -> bool {
        self.states().next().is_some()
    }

    fn states(&self) -> impl DoubleEndedIterator<Item = &Entry> {
        self.entries
            .iter()
            .filter(|entry| entry.kind != Kind::Stocks)
    }

    pub fn is_ahead_of(&self, date: NaiveDate) -> bool {
        self.entries.last().is_some_and(|last| last.date > date)
    }

    /// Returns whether something was here, but no readable record says whose it was. Notes are a
    /// sign of that, because they are written only after a record.
    pub fn is_lost(&self, has_notes: bool) -> bool {
        (self.damaged > 0 || has_notes) && !self.has_state()
    }

    /// Returns whether nothing was ever recorded here, as when the disk was full.
    pub fn is_unused(&self) -> bool {
        self.last_session.is_none() && self.damaged == 0 && !self.too_new
    }

    /// Returns since when there is this history beside older ones, as long as that is news.
    pub fn started_beside_others(&self) -> Option<NaiveDate> {
        let is_news = self.older > 0 && self.first_session == self.last_session;
        self.entries
            .first()
            .filter(|_| is_news)
            .map(|first| first.date)
    }

    /// Returns the days with a record, each with its session and whether a mission phase was
    /// active.
    pub fn days(&self) -> impl Iterator<Item = (NaiveDate, &str, bool)> {
        let certain = self.entries.iter().filter(|entry| !entry.ambiguous);
        certain.map(|entry| (entry.date, entry.session.as_str(), entry.phase))
    }

    /// Returns the lines of the game's logs in the records, each as `[from, date, text]`.
    pub fn log_lines(&self) -> impl Iterator<Item = &String> {
        let certain = self.entries.iter().filter(|entry| !entry.ambiguous);
        certain.flat_map(|entry| &entry.log)
    }

    /// Returns whether every state here is kept from the reader, or there is none.
    pub fn is_empty(&self) -> bool {
        self.states().all(|entry| entry.ambiguous)
    }

    /// Returns the last day of which records are kept from the reader.
    pub fn last_ambiguous_day(&self) -> Option<NaiveDate> {
        let days = self.entries.iter().filter(|entry| entry.ambiguous);
        days.map(|entry| entry.date).next_back()
    }

    /// Like `walk`, without the ambiguous records.
    pub fn walk_certain(&self, folder: &Folder, mut visit: impl FnMut(Record)) -> io::Result<()> {
        self.walk(folder, |record| {
            if !record.ambiguous {
                visit(record);
            }
        })
    }

    /// Calls `visit` with each record, oldest first.
    pub fn walk(&self, folder: &Folder, mut visit: impl FnMut(Record)) -> io::Result<()> {
        let Some(first) = self.entries.first() else {
            return Ok(());
        };
        let (bytes, _) = folder.read_from(self.campaign, HISTORY, first.start, MOST_BYTES)?;
        let mut state = State::new();
        for entry in &self.entries {
            let start = usize::try_from(entry.start - first.start).unwrap_or(usize::MAX);
            let line = bytes.get(start..).and_then(|rest| rest.get(..entry.length));
            let line: Option<Value> = line.and_then(|line| serde_json::from_slice(line).ok());
            let changed = || io::Error::other("the history changed while it was read");
            let mut line = line.ok_or_else(changed)?;
            let Value::Object(content) = line["content"].take() else {
                return Err(changed());
            };
            let log = line["log"].as_array().cloned().unwrap_or_default();
            let content = match entry.kind {
                Kind::Stocks => Content::Stocks(&content),
                Kind::Full => {
                    state = content;
                    Content::State {
                        state: &state,
                        log: &log,
                    }
                }
                Kind::Change => {
                    record::apply(&mut state, &content);
                    Content::State {
                        state: &state,
                        log: &log,
                    }
                }
            };
            visit(Record {
                date: entry.date,
                phase: entry.phase,
                session: &entry.session,
                ambiguous: entry.ambiguous,
                content,
            });
        }
        Ok(())
    }

    fn last_state(&self, folder: &Folder) -> io::Result<State> {
        let mut last = State::new();
        self.walk(folder, |record| {
            if let Content::State { state, .. } = record.content {
                last.clone_from(state);
            }
        })?;
        Ok(last)
    }

    /// Returns whether this can be the history of the campaign that is loaded: the same player, and
    /// the first record can be its past. Later records may be from a future that was given up.
    ///
    /// If the campaign has an ID and this history does not, the history gets that ID for good. In
    /// that case the first record must agree: it is not enough that it cannot be compared.
    pub fn fits(&self, folder: &Folder, now: &Now) -> io::Result<bool> {
        if self.too_new || !self.has_state() {
            return Ok(false);
        }
        let takes_id = self.campaign_id.is_none() && now.campaign_id.is_some();
        let mut same_player = false;
        let mut first_agrees = None;
        self.walk(folder, |record| {
            if let Content::State { state, log } = record.content {
                same_player |= state.get("me") == now.state.get("me")
                    && record::shares_a_councilor(state, &now.state);
                // One of the same day can be from later on that day, so it proves only the best.
                if record.date < now.date || takes_id && record.date == now.date {
                    first_agrees.get_or_insert_with(|| !contradicts(state, log, now));
                }
            }
        })?;
        // If the save is from before the first record, little can be compared.
        Ok(same_player && first_agrees.unwrap_or(!takes_id))
    }

    /// Returns the first date of the records that belong to a future that was given up. `None` if
    /// all can stay.
    ///
    /// The records after the day of the load belong to it, because another session wrote them. An
    /// older mod does not say which day it was, and there can have been sessions that no server
    /// saw. So everything after the last record before the first contradiction goes too.
    pub fn abandoned_from(&self, folder: &Folder, now: &Now) -> io::Result<Option<NaiveDate>> {
        if self.last_session.as_ref() == Some(&now.session) {
            return Ok(None);
        }
        let (mut agree, mut disagree) = (None, None);
        self.walk(folder, |record| {
            if let Content::State { state, log } = record.content
                && record.date <= now.loaded
                && disagree.is_none()
            {
                if contradicts(state, log, now) {
                    disagree = Some(record.date);
                } else {
                    agree = Some(record.date);
                }
            }
        })?;
        if let Some(first) = disagree {
            let after = agree.and_then(|date: NaiveDate| date.succ_opt());
            return Ok(Some(after.map_or(first, |after| after.min(first))));
        }
        let is_later = self.entries.iter().any(|entry| entry.date > now.loaded);
        Ok(now.loaded.succ_opt().filter(|_| is_later))
    }

    /// Returns the lines to add for the present, in this order. Empty if nothing is due.
    pub fn due(&self, folder: &Folder, now: &Now) -> io::Result<Vec<Value>> {
        let mut lines = Vec::new();
        let line = |kind: Kind, content: State| {
            json!({
                "type": kind.name(),
                "date": now.date,
                "session": now.session,
                "phase": now.phase,
                "content": content,
            })
        };
        let last = self.states().next_back();
        let full = self.states().rfind(|entry| entry.kind == Kind::Full);
        let days = |entry: &Entry| (now.date - entry.date).num_days();
        let is_due = last
            .is_none_or(|last| last.phase != now.phase || days(last) >= DAYS_BETWEEN_CHANGES)
            || self.last_session.as_ref() != Some(&now.session);
        if is_due || self.broken || self.torn {
            let must_be_full =
                self.broken || self.torn || full.is_none_or(|full| days(full) >= DAYS_BETWEEN_FULL);
            let mut record = if must_be_full {
                line(Kind::Full, now.state.clone())
            } else {
                let before = self.last_state(folder)?;
                line(Kind::Change, record::difference(&before, &now.state))
            };
            let new = self.new_log_entries(&now.log);
            if !new.is_empty() {
                record["log"] = json!(new);
            }
            lines.push(record);
        }
        let today = |entry: &Entry| {
            entry.kind == Kind::Stocks && entry.date == now.date && !entry.ambiguous
        };
        if !self.entries.iter().rev().any(today) {
            lines.push(line(Kind::Stocks, now.stocks.clone()));
        }
        Ok(lines)
    }

    /// Returns the lines of `log` that no record has. Two equal lines are two events.
    pub fn new_log_entries(&self, log: &[Value]) -> Vec<Value> {
        let mut kept: HashMap<&str, usize> = HashMap::new();
        let certain = self.entries.iter().filter(|entry| !entry.ambiguous);
        for key in certain.flat_map(|entry| &entry.log) {
            *kept.entry(key).or_default() += 1;
        }
        let is_new = |entry: &&Value| match kept.get_mut(line_key(entry).as_str()) {
            Some(count) if *count > 0 => {
                *count -= 1;
                false
            }
            _ => true,
        };
        log.iter().filter(is_new).cloned().collect()
    }

    /// Adds lines to the file. Call it only with the lock, and after `refresh`.
    pub fn append(&mut self, folder: &Folder, lines: &[Value]) -> io::Result<()> {
        if lines.is_empty() {
            return Ok(());
        }
        // Ends the half line that a server left when it was killed.
        let mut text = if self.torn { "\n" } else { "" }.to_string();
        for line in lines {
            text.push_str(&line.to_string());
            text.push('\n');
        }
        let (_, log) = folder.read_from(self.campaign, LOG, u64::MAX, MOST_BYTES)?;
        if self.end + log + text.len() as u64 > MOST_BYTES {
            return Err(io::Error::other(format!(
                "the history of this campaign has reached its limit of {} MB",
                MOST_BYTES >> 20
            )));
        }
        folder.append(self.campaign, HISTORY, text.as_bytes())?;
        self.refresh(folder)
    }

    pub fn campaign_line(id: Option<&str>, older: usize) -> Value {
        json!({ "type": "campaign", "format": FORMAT, "campaign_id": id, "older": older })
    }

    pub fn load_line(now: &Now) -> Value {
        json!({ "type": "load", "date": now.loaded, "known": now.load_is_known,
            "session": now.session })
    }

    pub fn rewind_line(from: NaiveDate, now: &Now) -> Value {
        json!({ "type": "rewind", "from": from, "session": now.session })
    }
}

fn contradicts(state: &State, log: &[Value], now: &Now) -> bool {
    record::contradicts(state, &now.state) || log.iter().any(|line| now.missions.lacks(line))
}

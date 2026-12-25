//! What the server remembers of a campaign between calls and between runs: a history of
//! what the player could see, and notes. See `folder` for where, and `journal` for how.
//!
//! Nothing here can stop a tool: what fails is said in the answer, and tried again later.

pub(crate) mod answers;
pub(crate) mod book;
mod folder;
mod journal;
mod lines;
pub(crate) mod notes;
pub(crate) mod orgs;
pub(crate) mod own;
pub(crate) mod record;
mod timeline;

use std::io;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use chrono::NaiveDate;

use crate::contract::{Screen, Snapshot};
use crate::store::{Stamp, Store};
use answers::{Answers, Watch};
use book::{Book, Chronicle, Line, Phase, Present, Seen};
use folder::{Campaign, Folder, NOTES, PLANS};
use journal::{Journal, Now};
use notes::Notes;
use orgs::{Look, Memory, Sightings};
use own::{Mission, Standing};
use timeline::{Fate, Timeline};

pub(crate) use journal::{Content, Record};
pub(crate) use record::State;

/// How often the snapshot is checked. The mod writes every few seconds, and a game day takes longer
/// than this at most speeds.
const CHECK_EVERY: Duration = Duration::from_secs(30);
/// How often the screen is checked. It shows what a mission costs only until the phase ends, and
/// what another faction offers only while the trade window is open.
const CHECK_THE_SCREEN_EVERY: Duration = Duration::from_secs(5);
/// How often the screen is checked while a trade window is open. The player tries an amount in a
/// second or two, and each try has an answer.
const CHECK_A_TRADE_EVERY: Duration = Duration::from_secs(1);

const LOG_OF_THE_MOD: &str = "log.dat";

/// The history and the notes of all campaigns, in the state folder.
///
/// Create it with [`History::new`], call [`History::watch`] to record in the background, and
/// [`History::stop`] before the program ends.
pub struct History {
    inner: Mutex<Inner>,
}

struct Inner {
    folder: Result<Folder, String>,
    journal: Option<Journal>,
    /// The file that was looked at last, and the moment that it is from. Unless both
    /// change, there is nothing to do.
    seen: Option<Stamp>,
    book: Option<Book>,
    /// The snapshot and the mod's log that the book has.
    told: Option<(Option<Stamp>, Option<Stamp>)>,
    /// The day on which the player's things were compared last.
    compared: Option<(String, NaiveDate)>,
    /// Why the book could not be written the last time.
    book_problem: Option<String>,
    screen_seen: Option<Stamp>,
    /// The last screen that was seen while a phase was open.
    on_screen: Option<OnScreen>,
    /// The last trade window that was seen, until its orgs are written down.
    window: Option<Look>,
    table: Watch,
    /// Why the last answer of a trade window could not be written down.
    table_problem: Option<String>,
    orgs: Option<Memory>,
    /// The snapshot whose orgs are written down.
    orgs_of: Option<Option<Stamp>>,
    orgs_problem: Option<String>,
    moment: Option<(String, NaiveDate, bool)>,
    /// Why the last attempt did not work.
    problem: Option<String>,
    /// The date after which notes of other sessions are not shown. It is set only while they could
    /// not be set aside in the file.
    notes_until: Option<NaiveDate>,
    /// The folder with the notes of a session, found by the ID of its campaign. It is used while a
    /// list that could not be read keeps the history from being used.
    notes_in: Option<(String, Campaign)>,
    stopped: bool,
    /// Makes a look at the screen panic, for a test.
    #[cfg(test)]
    panics: bool,
}

struct OnScreen {
    session: String,
    date: NaiveDate,
    /// Whether the player can no longer change the missions.
    confirmed: bool,
    assigned: Vec<crate::contract::AssignedMission>,
}

/// What a tool gets to see of the history.
pub(crate) struct Past<'a> {
    folder: &'a Folder,
    journal: &'a Journal,
}

impl Past<'_> {
    /// Calls `visit` with each record, oldest first. The error says what to tell the reader.
    pub fn walk(&self, visit: impl FnMut(Record)) -> Result<(), String> {
        let walked = self.journal.walk_certain(self.folder, visit);
        walked.map_err(|error| format!("The history could not be read: {error}."))
    }

    /// Returns the lines of the game's logs that no record has yet.
    pub fn new_log_entries(&self, s: &Snapshot) -> Vec<serde_json::Value> {
        let log = serde_json::to_value(s).map(|s| record::log(&s));
        self.journal.new_log_entries(&log.unwrap_or_default())
    }

    /// Returns what to say about older histories, as long as this one is new.
    pub fn about_the_start(&self) -> Option<String> {
        let date = self.journal.started_beside_others()?;
        Some(format!(
            "This history was started on {date}, because no older one fits this campaign. If the \
             campaign is not new, its older records and notes are not used."
        ))
    }

    /// Returns what to say if records since `from` are compared, the first of them made in
    /// `session`.
    pub fn about_loads(&self, from: NaiveDate, session: &str) -> Option<String> {
        if self.journal.loads_since(session)? {
            return Some(format!(
                "A save was loaded since {from}: what was recorded before that, on its date or \
                 later, is not used."
            ));
        }
        let day = self.journal.last_ambiguous_day().filter(|day| *day >= from);
        let mut note = format!(
            "A save was loaded since {from}. If it was an older save, something told here can be \
             from a time that did not happen: not every such record can be recognised."
        );
        if let Some(day) = day {
            note.push_str(&format!(
                " Records made on {day} before the load were left out, since they can be from \
                 after the save."
            ));
        }
        Some(note)
    }

    pub fn damaged(&self) -> usize {
        self.journal.damaged
    }
}

impl History {
    /// Opens the history in the state folder `root`. The server never writes inside `keep_out`.
    ///
    /// Never fails: without a folder that can be used, nothing is kept, and the answers say why.
    pub fn new(root: Option<&Path>, keep_out: &[PathBuf]) -> Self {
        let folder = match root {
            Some(root) => Folder::open(root, keep_out),
            None => Err("no folder for it is known. Pass --state-dir.".to_string()),
        };
        Self {
            inner: Mutex::new(Inner {
                folder,
                journal: None,
                seen: None,
                book: None,
                told: None,
                compared: None,
                book_problem: None,
                screen_seen: None,
                on_screen: None,
                window: None,
                table: Watch::default(),
                table_problem: None,
                orgs: None,
                orgs_of: None,
                orgs_problem: None,
                moment: None,
                problem: None,
                notes_until: None,
                notes_in: None,
                stopped: false,
                #[cfg(test)]
                panics: false,
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // After a panic, what is in memory is read from the files again.
        self.inner.lock().unwrap_or_else(|poisoned| {
            self.inner.clear_poison();
            let mut inner = PoisonError::into_inner(poisoned);
            inner.forget();
            inner
        })
    }

    /// Records the present if something is due. It costs little if the snapshot is the same.
    pub fn observe(&self, store: &Store) {
        self.guarded(|inner| inner.observe(store));
    }

    /// Runs `act`, and notes a panic as a problem. A panic must end neither a call nor the thread
    /// that watches.
    fn guarded<R: Default>(&self, act: impl FnOnce(&mut Inner) -> R) -> R {
        let mut inner = self.lock();
        let done = panic::catch_unwind(AssertUnwindSafe(|| act(&mut inner)));
        done.unwrap_or_else(|_| {
            inner.forget();
            // What was on the table can be half taken in.
            (inner.window, inner.table) = (None, Watch::default());
            inner.problem = Some("the server failed to keep it. This is a bug.".to_string());
            R::default()
        })
    }

    /// Returns whether the screen has something to record, and whether a trade window is open.
    fn look_at_the_screen(&self, store: &Store) -> (bool, bool) {
        self.guarded(|inner| {
            inner.look_at_the_screen(store);
            let has_news = inner.window.is_some() || inner.table.is_waiting();
            (has_news, inner.table.is_open)
        })
    }

    /// Starts a thread that records also when no tool is called. It checks the snapshot every 30
    /// seconds, and the screen every 5, or every second while a trade window is open.
    ///
    /// Call it once. The thread ends within 5 seconds of [`History::stop`].
    pub fn watch(self: &Arc<Self>, store: Store) {
        let history = Arc::clone(self);
        thread::spawn(move || {
            let mut waited = CHECK_EVERY;
            while !history.lock().stopped {
                if waited >= CHECK_EVERY {
                    history.observe(&store);
                    waited = Duration::ZERO;
                }
                let (has_news, is_trading) = history.look_at_the_screen(&store);
                if has_news {
                    history.observe(&store);
                }
                let pause = match is_trading {
                    true => CHECK_A_TRADE_EVERY,
                    false => CHECK_THE_SCREEN_EVERY,
                };
                thread::sleep(pause);
                waited += pause;
            }
        });
    }

    /// Stops recording, and waits for a record that is being written.
    pub fn stop(&self) {
        self.lock().stopped = true;
    }

    /// Calls `read` with the history of the campaign of `s`, or with the reason why there is none.
    /// The second argument is what the reader must know if the history is not kept.
    pub(crate) fn read<R>(
        &self,
        s: &Snapshot,
        read: impl FnOnce(Result<Past, String>, Option<String>) -> R,
    ) -> R {
        let inner = self.lock();
        let problem = inner.problem_text();
        if let Some(unread) = unread(s) {
            // Compared with it, everything in the list would seem to be gone.
            let why = problem
                .clone()
                .unwrap_or_else(|| format!("Not known: {unread}."));
            return read(Err(why), problem);
        }
        let past = match (&inner.folder, &inner.journal) {
            (Ok(folder), Some(journal)) if journal.last_session.as_ref() == Some(&s.session) => {
                if journal.is_empty() {
                    Err(problem
                        .clone()
                        .unwrap_or_else(|| "The history is empty.".into()))
                } else {
                    Ok(Past { folder, journal })
                }
            }
            _ => Err(problem.clone().unwrap_or_else(|| {
                "There is no history of this campaign yet. Ask again in a few seconds.".into()
            })),
        };
        read(past, problem)
    }

    /// Returns what happened, from all that was kept and from the present files.
    pub(crate) fn chronicle(&self, store: &Store, s: &Snapshot) -> Chronicle {
        self.lock().chronicle(store, s)
    }

    /// Returns the orgs of other factions that are remembered, with what the screens show.
    pub(crate) fn orgs(&self, s: &Snapshot, screen: Option<&Screen>) -> Sightings {
        self.lock().sightings(s, screen)
    }

    /// Returns what other factions answered in the trade window.
    pub(crate) fn answers(&self, s: &Snapshot) -> Answers {
        self.lock().answers(s)
    }

    /// Returns the notes of the campaign of `s`.
    pub(crate) fn notes(&self, s: &Snapshot) -> Result<Notes, String> {
        let inner = self.lock();
        let (folder, campaign) = inner.campaign_of(s)?;
        let mut notes = read_notes(folder, campaign)?;
        inner.leave_out_later(&mut notes, s);
        Ok(notes)
    }

    /// Changes the notes, and keeps them if `change` succeeds.
    pub(crate) fn change_notes<R>(
        &self,
        s: &Snapshot,
        change: impl FnOnce(&mut Notes) -> Result<R, String>,
    ) -> Result<R, String> {
        let inner = self.lock();
        if inner.stopped {
            return Err("The server is stopping.".to_string());
        }
        let (folder, campaign) = inner.campaign_of(s)?;
        let failed = |error: io::Error| format!("The notes could not be saved: {error}.");
        let _lock = folder.lock().map_err(failed)?;
        let before = read_notes(folder, campaign)?;
        let mut notes = before.clone();
        inner.leave_out_later(&mut notes, s);
        let result = change(&mut notes)?;
        write_notes(folder, campaign, &before, &notes).map_err(failed)?;
        Ok(result)
    }
}

/// Reads the notes of all kinds from their two files.
fn read_notes(folder: &Folder, campaign: Campaign) -> Result<Notes, String> {
    let read = |name: &str| {
        let read = folder.read_from(campaign, name, 0, notes::MOST_BYTES);
        let (bytes, _) = read.map_err(|error| format!("The notes could not be read: {error}."))?;
        Notes::parse(&bytes).ok_or_else(|| {
            format!(
                "The file with the notes of this campaign, {name} in the server's state folder, is \
                 damaged or from a newer server. It was left as it is. Move it away to start again."
            )
        })
    };
    // Goals and predictions do not depend on the other file.
    Ok(read(NOTES)?.with_plans(read(PLANS)))
}

/// Writes the notes. A file is written only if something in it is different from `before`.
fn write_notes(
    folder: &Folder,
    campaign: Campaign,
    before: &Notes,
    notes: &Notes,
) -> io::Result<()> {
    let files = before.in_files().into_iter().zip(notes.in_files());
    for (name, (before, notes)) in [NOTES, PLANS].iter().zip(files) {
        let contents = serde_json::to_vec_pretty(&notes)?;
        if contents.len() as u64 > notes::MOST_BYTES {
            return Err(io::Error::other(
                "there are too many. Delete those that are no longer of use",
            ));
        }
        if contents != serde_json::to_vec_pretty(&before)? {
            folder.replace(campaign, name, &contents)?;
        }
    }
    Ok(())
}

impl Inner {
    fn forget(&mut self) {
        (self.journal, self.seen, self.moment) = (None, None, None);
        (self.book, self.told, self.compared) = (None, None, None);
        (self.orgs, self.orgs_of) = (None, None);
    }

    fn leave_out_later(&self, notes: &mut Notes, s: &Snapshot) {
        if let Some(last) = self.notes_until {
            notes.set_aside_after(last, &s.session);
        }
        // An older server that handled a load did not do it for the plans.
        if let Some(journal) = self.journal_of(s) {
            let is_gone = |session: &str, on| journal.timeline.fate(session, on) == Fate::Gone;
            notes.set_aside(|version| {
                version.session != s.session && is_gone(&version.session, version.on)
            });
        }
    }

    fn journal_of(&self, s: &Snapshot) -> Option<&Journal> {
        let journal = self.journal.as_ref()?;
        (journal.last_session.as_ref() == Some(&s.session)).then_some(journal)
    }

    fn problem_text(&self) -> Option<String> {
        let problem = self.folder.as_ref().err().or(self.problem.as_ref())?;
        Some(format!(
            "No history is kept now: {}.",
            problem.trim_end_matches('.')
        ))
    }

    fn campaign_of(&self, s: &Snapshot) -> Result<(&Folder, Campaign), String> {
        if let (Ok(folder), Some((session, campaign))) = (&self.folder, &self.notes_in)
            && *session == s.session
        {
            return Ok((folder, *campaign));
        }
        match (&self.folder, &self.journal) {
            (Ok(folder), Some(journal)) if journal.last_session.as_ref() == Some(&s.session) => {
                Ok((folder, journal.campaign))
            }
            _ => Err(match self.problem_text() {
                Some(problem) => format!("The notes cannot be reached. {problem}"),
                None => "This campaign was loaded just now. Ask again in a few seconds.".into(),
            }),
        }
    }

    fn observe(&mut self, store: &Store) {
        let Ok(folder) = self.folder.clone() else {
            return;
        };
        if self.stopped {
            return;
        }
        self.look_at_the_screen(store);
        self.record(&folder, store);
        let stamps = (store.stamp(), store.stamp_of(LOG_OF_THE_MOD));
        if self.problem.is_none() && self.told.as_ref() != Some(&stamps) {
            let told = self.tell(&folder, store);
            self.book_problem = told.err().map(|error| error.to_string());
            if self.book_problem.is_none() {
                self.told = Some(stamps);
            } else {
                // What is in memory may not be what is in the file.
                self.book = None;
            }
        }
        if self.problem.is_none() && (self.orgs_of != Some(stamps.0) || self.window.is_some()) {
            let kept = self.keep_orgs(&folder, store);
            self.orgs_problem = kept.err().map(|error| error.to_string());
            if self.orgs_problem.is_none() {
                (self.orgs_of, self.window) = (Some(stamps.0), None);
            } else {
                self.orgs = None;
            }
        }
        if self.problem.is_none() && self.table.is_waiting() {
            let kept = self.keep_answers(&folder, store);
            self.table_problem = kept.err().map(|error| error.to_string());
        }
    }

    fn keep_answers(&mut self, folder: &Folder, store: &Store) -> io::Result<()> {
        let Some(journal) = &self.journal else {
            return Ok(());
        };
        let Some(session) = &journal.last_session else {
            return Ok(());
        };
        let log = store.log().ok().map(|log| log.value);
        let table = &mut self.table;
        answers::Memory::keep(folder, journal.campaign, session, table, log.as_ref())
    }

    fn answers(&self, s: &Snapshot) -> Answers {
        let (Ok(folder), Some(journal)) = (&self.folder, self.journal_of(s)) else {
            return Answers::default();
        };
        let mut answers = match answers::Memory::open(folder, journal.campaign) {
            Ok(memory) => memory.answers(&journal.timeline),
            Err(error) => Answers::not_read(&error.to_string()),
        };
        if let Some(problem) = &self.table_problem {
            answers.is_not_written(problem);
        }
        answers
    }

    fn keep_orgs(&mut self, folder: &Folder, store: &Store) -> io::Result<()> {
        let s = store.snapshot().map_err(io::Error::other)?.value;
        let Some(campaign) = self.journal_of(&s).map(|journal| journal.campaign) else {
            return Ok(());
        };
        let mut orgs = match self.orgs.take().filter(|orgs| orgs.is_of(campaign)) {
            Some(orgs) => orgs,
            None => Memory::open(folder, campaign)?,
        };
        orgs.refresh(folder)?;
        if let Some(journal) = self.journal_of(&s) {
            orgs.keep(folder, &journal.timeline, self.window.as_slice(), &s)?;
        }
        self.orgs = Some(orgs);
        Ok(())
    }

    fn sightings(&self, s: &Snapshot, screen: Option<&Screen>) -> Sightings {
        let journal = self.journal_of(s);
        let known = match (&self.folder, journal, &self.orgs) {
            (_, Some(journal), Some(orgs)) if orgs.is_of(journal.campaign) && !orgs.is_torn() => {
                orgs.sightings(&journal.timeline, s.game_date)
            }
            (Ok(folder), Some(journal), _) => match Memory::open_whole(folder, journal.campaign) {
                Ok(orgs) => orgs.sightings(&journal.timeline, s.game_date),
                Err(error) => Sightings::not_read(&error),
            },
            _ => Sightings::default(),
        };
        let mut known = known.with_the_present(screen, s);
        let problem = self.orgs_problem.as_ref();
        let not_kept = self.problem_text().or_else(|| {
            let problem = problem?.trim_end_matches('.');
            Some(format!(
                "Orgs of other factions are not remembered now: {problem}."
            ))
        });
        let problems: Vec<String> = known.problem.into_iter().chain(not_kept).collect();
        known.problem = (!problems.is_empty()).then(|| problems.join(" "));
        known
    }

    /// Keeps the missions that the player assigns now, with what they cost, and what an open trade
    /// window lists.
    fn look_at_the_screen(&mut self, store: &Store) {
        #[cfg(test)]
        assert!(!self.panics, "a test asked for this panic");
        let stamp = store.stamp_of("screen.dat");
        if self.folder.is_err() || stamp.is_none() {
            return;
        }
        self.table.pass();
        if stamp == self.screen_seen {
            return;
        }
        if let Ok(screen) = store.screen() {
            self.screen_seen = stamp;
            let screen = screen.value;
            self.window = Look::in_window(&screen).or(self.window.take());
            let has_table = screen.trade.is_some();
            let s = has_table.then(|| store.snapshot().ok()).flatten();
            self.table.look(&screen, s.as_ref().map(|s| &s.value));
            if let Some(phase) = &screen.mission_phase {
                self.on_screen = Some(OnScreen {
                    session: screen.session.to_string(),
                    date: screen.game_date,
                    confirmed: phase == "confirmed",
                    assigned: screen.assigned_missions,
                });
            }
        }
    }

    /// Adds to the book what the files have and the book lacks.
    fn tell(&mut self, folder: &Folder, store: &Store) -> io::Result<()> {
        let s = store.snapshot().map_err(io::Error::other)?.value;
        let Some(campaign) = self.journal_of(&s).map(|journal| journal.campaign) else {
            return Ok(());
        };
        let mut book = match self.book.take().filter(|book| book.is_of(campaign)) {
            Some(mut book) => {
                book.refresh(folder)?;
                book
            }
            None => Book::open(folder, campaign)?,
        };
        let log = store.log().ok().map(|log| log.value);
        let present = Present::of(&s, log.as_ref());
        if !self.lines_due(&book, &s, &present, store).is_empty() {
            let _lock = folder.lock()?;
            if let Some(journal) = &mut self.journal {
                journal.refresh(folder)?;
            }
            book.refresh(folder)?;
            if self.journal_of(&s).is_some() {
                let lines = self.lines_due(&book, &s, &present, store);
                book.append(folder, &lines)?;
            }
        }
        self.compared = Some((s.session.clone(), s.game_date));
        self.book = Some(book);
        Ok(())
    }

    fn lines_due(&self, book: &Book, s: &Snapshot, present: &Present, store: &Store) -> Vec<Line> {
        let Some(journal) = self.journal_of(s) else {
            return Vec::new();
        };
        let timeline = &journal.timeline;
        let mut lines = book.due(timeline, present, s.game_date);
        lines.extend(
            self.phase_due(book, journal, s, present, store)
                .map(Line::Phase),
        );
        let today = (s.session.clone(), s.game_date);
        if self.compared.as_ref() != Some(&today)
            && let Some(standing) = Standing::of(s)
        {
            let last = book.last_seen(timeline);
            let changes = last.map(|last| standing.since(&last.standing));
            // What came or went is kept too, so that the next change of it is seen.
            if last.is_none_or(|last| last.standing != standing) {
                lines.push(Line::Seen(Seen {
                    session: s.session.clone(),
                    date: s.game_date,
                    from: last.map(|last| last.date),
                    changes: changes.unwrap_or_default(),
                    standing,
                }));
            }
        }
        lines
    }

    /// Returns the missions of the last phase, once it is over.
    fn phase_due(
        &self,
        book: &Book,
        journal: &Journal,
        s: &Snapshot,
        present: &Present,
        store: &Store,
    ) -> Option<Phase> {
        if s.mission_phase_active {
            return None;
        }
        let recorded = journal.days().filter(|(_, _, phase)| *phase);
        let recorded = recorded.map(|(date, ..)| date);
        let date = recorded.chain(present.phase_days()).max()?;
        let known = book.phase_on(&journal.timeline, date);
        if known.is_some_and(|(_, fate)| fate == Fate::Kept) {
            return None;
        }
        let seen = self.on_screen.as_ref();
        // Time stands still in a phase, so its screen has its date.
        let seen = seen.filter(|seen| seen.session == s.session && seen.date == date);
        let before: Vec<Mission> = match seen {
            Some(seen) => {
                let odds = store.odds().ok().map(|odds| odds.value);
                let odds = odds.filter(|o| o.session == s.session && o.game_date == date);
                own::on_screen(&seen.assigned, seen.confirmed, odds.as_ref())
            }
            None => known
                .map(|(phase, _)| phase.missions.clone())
                .unwrap_or_default(),
        };
        Some(Phase {
            session: s.session.clone(),
            date,
            seen: s.game_date,
            confirmed: seen.is_some_and(|seen| seen.confirmed),
            missions: own::missions(s, &before, seen.is_some()),
        })
    }

    fn chronicle(&self, store: &Store, s: &Snapshot) -> Chronicle {
        let log = store.log().ok().map(|log| log.value);
        let present = Present::of(s, log.as_ref());
        let none = Timeline::default();
        let journal = self.journal_of(s);
        let timeline = journal.map_or(&none, |journal| &journal.timeline);
        let mut book = match (&self.folder, journal, &self.book) {
            (_, Some(journal), Some(book)) if book.is_of(journal.campaign) => book.clone(),
            (Ok(folder), Some(journal), _) => Book::open(folder, journal.campaign)
                .unwrap_or_else(|_| Book::empty(journal.campaign)),
            _ => Book::empty(Campaign::default()),
        };
        // This adds also what could not be written.
        let due = book.due(timeline, &present, s.game_date);
        due.into_iter().for_each(|line| book.take(line));
        let mut chronicle = book.read(journal, timeline);
        if s.mission_phase_active {
            // Time stands still in a phase, and the line for it may not be in the log yet.
            chronicle.phase_days.insert(s.game_date);
        }
        chronicle.damaged |= journal.is_some_and(|journal| journal.damaged > 0);
        let book_problem = self.book_problem.as_ref();
        chronicle.problem = self.problem_text().or_else(|| {
            let problem = book_problem?.trim_end_matches('.');
            Some(format!("The log is not kept now: {problem}."))
        });
        chronicle
    }

    fn record(&mut self, folder: &Folder, store: &Store) {
        let stamp = store.stamp();
        if stamp.is_none() || (stamp == self.seen && self.problem.is_none()) {
            return;
        }
        // Without a snapshot, the tools say why themselves.
        let Ok(loaded) = store.snapshot() else { return };
        let s = &loaded.value;
        let moment = (s.session.clone(), s.game_date, s.mission_phase_active);
        if self.moment.as_ref() == Some(&moment) && self.problem.is_none() {
            self.seen = stamp;
            return;
        }
        if let Some(unread) = unread(s) {
            // A file without a list can look like another campaign or an older save, so nothing is
            // decided from it. `seen` stays, so that the next file is looked at.
            self.problem = Some(unread);
            if let Ok(now) = now(s) {
                self.find_notes(folder, &now);
            }
            return;
        }
        if self.problem.is_some() {
            // What is in memory may not be what is in the file.
            self.journal = None;
        }
        let kept = folder.lock().and_then(|_lock| self.keep(folder, store));
        if kept.is_err() {
            self.journal = None;
            // The history can still be read, but not what is from a future that was given up.
            let read = now(s).and_then(|now| self.find(folder, &now).map(|_| now));
            if let (Ok(now), Some(journal)) = (read, &mut self.journal) {
                let from = journal.abandoned_from(folder, &now);
                let from = from.unwrap_or(Some(NaiveDate::MIN));
                if journal.last_session.as_ref() != Some(&now.session) {
                    let last = last_of_notes(from, &now);
                    self.notes_until = Some(last);
                    journal.timeline.cut(&now.session, last);
                    journal.doubt(now.loaded);
                }
                if let Some(from) = from {
                    journal.forget_from(from);
                }
                journal.enter(now.session, now.load_is_known);
            }
        }
        self.problem = kept.err().map(|error| error.to_string());
        if self.problem.is_none() {
            (self.notes_until, self.notes_in) = (None, None);
            (self.seen, self.moment) = (stamp, Some(moment));
        }
    }

    /// Finds the notes by the ID of the campaign alone. That works without the lists, and the notes
    /// depend only on the date of the load.
    fn find_notes(&mut self, folder: &Folder, now: &Now) {
        let is_known = |session: Option<&String>| session == Some(&now.session);
        let journal = self.journal.as_ref();
        if is_known(journal.and_then(|journal| journal.last_session.as_ref()))
            || is_known(self.notes_in.as_ref().map(|(session, _)| session))
        {
            return;
        }
        self.notes_in = None;
        let Some(id) = &now.campaign_id else { return };
        let campaigns = folder.campaigns().unwrap_or_default().into_iter().rev();
        let mut journals = campaigns.filter_map(|campaign| Journal::open(folder, campaign).ok());
        let found = journals.find(|j| !j.too_new && j.campaign_id.as_ref() == Some(id));
        if let Some(journal) = found {
            self.notes_in = Some((now.session.clone(), journal.campaign));
            self.notes_until = Some(now.loaded);
        }
    }

    /// Records what is due. Call it only with the lock.
    fn keep(&mut self, folder: &Folder, store: &Store) -> io::Result<()> {
        // The snapshot is read again, because nobody else writes now. One that was read before
        // could be older than the last record of another server, and would look like a future that
        // was given up.
        let loaded = store.snapshot().map_err(io::Error::other)?;
        if let Some(unread) = unread(&loaded.value) {
            return Err(io::Error::other(unread));
        }
        let now = now(&loaded.value)?;
        let id = now.campaign_id.as_deref();
        // Everything goes in one write, so that a full disk leaves no half of it.
        let mut lines = Vec::new();
        let is_new = !self.find(folder, &now)?;
        if is_new {
            let (unused, older) = unused_and_older(folder)?;
            let campaign = unused.map_or_else(|| folder.add_campaign(), Ok)?;
            self.journal = Some(Journal::open(folder, campaign)?);
            lines.push(Journal::campaign_line(id, older));
        }
        let Some(journal) = &mut self.journal else {
            return Err(io::Error::other("no campaign was found"));
        };
        if !is_new && journal.campaign_id.is_none() && id.is_some() {
            lines.push(Journal::campaign_line(id, 0));
        }
        if !is_new && journal.last_session.as_ref() != Some(&now.session) {
            let from = journal.abandoned_from(folder, &now)?;
            let last = last_of_notes(from, &now);
            // This comes first, so that a server that is killed in between does it again.
            if let Ok(before) = read_notes(folder, journal.campaign) {
                let mut notes = before.clone();
                if notes.set_aside_after(last, &now.session) {
                    write_notes(folder, journal.campaign, &before, &notes)?;
                }
            }
            if let Some(from) = from {
                lines.push(Journal::rewind_line(from, &now));
                journal.forget_from(from);
            }
            lines.push(Journal::load_line(&now));
            journal.doubt(now.loaded);
        }
        if journal.is_ahead_of(now.date) {
            // The date goes back only after a load, which is a new session.
            return Ok(());
        }
        lines.extend(journal.due(folder, &now)?);
        journal.append(folder, &lines)
    }

    /// Finds the history of the campaign that is loaded, and returns whether there is one.
    fn find(&mut self, folder: &Folder, now: &Now) -> io::Result<bool> {
        if let Some(journal) = &mut self.journal {
            journal.refresh(folder)?;
            if journal.last_session.as_ref() == Some(&now.session) && !journal.too_new {
                return Ok(true);
            }
        }
        self.journal = None;
        let (mut all, mut unreadable) = (Vec::new(), None);
        for campaign in folder.campaigns()?.into_iter().rev() {
            // One that cannot be read must not hide the others.
            match Journal::open(folder, campaign) {
                Ok(journal) if journal.too_new => {
                    unreadable = Some((campaign, "it is from a newer server".to_string()));
                }
                Ok(journal) if journal.is_lost(has_notes(folder, campaign)) => {
                    unreadable = Some((campaign, "it is damaged".to_string()));
                }
                Ok(journal) => all.push(journal),
                Err(error) => unreadable = Some((campaign, error.to_string())),
            }
        }
        let same_session = |j: &Journal| j.last_session.as_ref() == Some(&now.session);
        let same_id = |j: &Journal| j.campaign_id.is_some() && j.campaign_id == now.campaign_id;
        let mut found = all.iter().position(same_session);
        if found.is_none() {
            found = all.iter().position(same_id);
        }
        if found.is_none() {
            for (i, journal) in all.iter().enumerate() {
                let other_id = journal.campaign_id.is_some() && now.campaign_id.is_some();
                if !other_id && journal.fits(folder, now)? {
                    found = Some(i);
                    break;
                }
            }
        }
        if let (None, Some((campaign, why))) = (found, unreadable) {
            // That history can be the right one. A second history would hide it, with its notes.
            return Err(io::Error::other(format!(
                "a history in {} cannot be read: {why}. If it is not needed, move that folder away",
                folder.path(campaign).display()
            )));
        }
        self.journal = found.map(|i| all.swap_remove(i));
        Ok(self.journal.is_some())
    }
}

/// Returns what to say if the file lacks a list that the history is made of.
fn unread(s: &Snapshot) -> Option<String> {
    let snapshot = serde_json::to_value(s).ok()?;
    let lists = record::unread_lists(&snapshot);
    (!lists.is_empty()).then(|| format!("the mod could not read: {}", lists.join(", ")))
}

/// Returns the last day from which notes of other sessions stay. After a load, those of the same
/// day do: the player may have saved, closed the game and come back.
fn last_of_notes(abandoned_from: Option<NaiveDate>, now: &Now) -> NaiveDate {
    let before = abandoned_from.and_then(|from| from.pred_opt());
    before.map_or(now.loaded, |before| before.min(now.loaded))
}

/// Returns whether there is a file of notes, readable or not.
fn has_notes(folder: &Folder, campaign: Campaign) -> bool {
    let notes = folder.read_from(campaign, NOTES, 0, notes::MOST_BYTES);
    !notes.is_ok_and(|(_, length)| length == 0)
}

/// Returns a folder in which nothing was ever recorded, and how many others there are.
fn unused_and_older(folder: &Folder) -> io::Result<(Option<Campaign>, usize)> {
    let campaigns = folder.campaigns()?;
    let is_unused = |campaign: Campaign| {
        !has_notes(folder, campaign)
            && Journal::open(folder, campaign).is_ok_and(|journal| journal.is_unused())
    };
    let unused: Vec<Campaign> = campaigns
        .iter()
        .copied()
        .filter(|c| is_unused(*c))
        .collect();
    Ok((unused.first().copied(), campaigns.len() - unused.len()))
}

fn now(s: &Snapshot) -> io::Result<Now> {
    let snapshot = serde_json::to_value(s)?;
    Now::of(&snapshot).ok_or_else(|| io::Error::other("the snapshot has no date or session"))
}

#[cfg(test)]
pub(crate) mod tests;

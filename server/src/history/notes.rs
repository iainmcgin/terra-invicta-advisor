//! Goals of the player, predictions of the advisor, and what both decided.
//!
//! Strategies and decisions are in a file of their own, `plans.json`, so that a server that does
//! not know these kinds can still read the goals and predictions.
//!
//! Each note keeps its earlier versions with the game date of the change. After an older save
//! is loaded, what was written later than that is set aside, and the version of that time
//! counts again.

use std::collections::BTreeSet;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

pub(super) const FORMAT: i64 = 1;
/// The most open notes, so that they stay something to read, and not a diary.
pub(crate) const MOST: usize = 40;
pub(crate) const LONGEST: usize = 300;
pub(crate) const LONGEST_STRATEGY: usize = 1200;
/// The numbers of strategies and decisions start here, so that no goal ever has the same.
pub(crate) const FIRST_PLAN: u64 = 1001;
/// Days without a change after which an open decision without a later date is old.
const OLD_AFTER: i64 = 90;
/// The most bytes that are read. It is more than the limits here allow.
pub(super) const MOST_BYTES: u64 = 8 << 20;
const MOST_VERSIONS: usize = 20;
const MOST_SET_ASIDE: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Kind {
    Goal,
    Prediction,
    Strategy,
    Decision,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Goal => "goal",
            Self::Prediction => "prediction",
            Self::Strategy => "strategy",
            Self::Decision => "decision",
        }
    }

    pub fn is_plan(self) -> bool {
        matches!(self, Self::Strategy | Self::Decision)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Version {
    /// The game date on which this was written.
    pub on: NaiveDate,
    /// The session in which this was written. A load starts another one.
    pub session: String,
    pub text: String,
    pub check_by: Option<NaiveDate>,
    /// The condition or date that would change it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revisit: Option<String>,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Note {
    pub number: u64,
    pub kind: Kind,
    /// The versions, oldest first. There is always at least one.
    pub versions: Vec<Version>,
}

impl Note {
    pub fn now(&self) -> &Version {
        self.versions.last().expect("a note has a version")
    }

    pub fn made_on(&self) -> NaiveDate {
        self.versions[0].on
    }

    pub fn is_open(&self) -> bool {
        self.now().state == "open"
    }

    pub fn is_due(&self, today: NaiveDate) -> bool {
        let date = self.now().check_by.or(self.revisit_on());
        self.is_open() && date.is_some_and(|date| date <= today)
    }

    /// Returns `revisit`, if it is a date.
    pub fn revisit_on(&self) -> Option<NaiveDate> {
        self.now().revisit.as_ref()?.parse().ok()
    }

    /// Returns whether it takes one of the places for open notes.
    pub fn counts(&self, today: NaiveDate) -> bool {
        let is_old = self.kind == Kind::Decision
            && (today - self.now().on).num_days() > OLD_AFTER
            && self.revisit_on().is_none_or(|date| date <= today);
        matches!(self.now().state.as_str(), "open" | "proposed") && !is_old
    }

    /// Adds a version. It replaces one of the same day, so that corrections do not pile up.
    pub fn change(&mut self, version: Version) {
        if self.versions.len() > 1 && self.now().on == version.on {
            self.versions.pop();
        }
        self.versions.push(version);
        if self.versions.len() > MOST_VERSIONS {
            self.versions.remove(1);
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Notes {
    pub format: i64,
    pub next_number: u64,
    pub notes: Vec<Note>,
    /// Notes from a future that was given up. An answer can have only their count.
    set_aside: Vec<SetAside>,
    /// The next number of a strategy or decision. In their file, it is `next_number`.
    #[serde(skip)]
    next_plan: u64,
    /// Why the strategies and decisions are not here. Then none can be added.
    #[serde(skip)]
    pub plans_problem: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct SetAside {
    note: Note,
    /// Whether it was dismissed (`dismiss_set_aside`), and so is not counted again.
    told: bool,
}

impl Default for Notes {
    fn default() -> Self {
        Self {
            format: FORMAT,
            next_number: 1,
            notes: Vec::new(),
            set_aside: Vec::new(),
            next_plan: FIRST_PLAN,
            plans_problem: None,
        }
    }
}

impl Notes {
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.is_empty() {
            return Some(Self::default());
        }
        let notes: Self = serde_json::from_slice(bytes).ok()?;
        let whole = notes.notes.iter().all(|note| !note.versions.is_empty());
        (notes.format == FORMAT && whole).then_some(notes)
    }

    /// Returns these notes with the strategies and decisions of the other file.
    pub fn with_plans(mut self, plans: Result<Self, String>) -> Self {
        let plans = match plans {
            Ok(plans) => plans,
            Err(why) => {
                self.plans_problem = Some(format!("Strategies and decisions: {why}"));
                return self;
            }
        };
        self.next_plan = plans.next_number.max(FIRST_PLAN);
        self.notes.extend(plans.notes);
        self.set_aside.extend(plans.set_aside);
        self
    }

    /// Returns the contents of the two files: goals and predictions, strategies and decisions.
    pub fn in_files(&self) -> [Self; 2] {
        [false, true].map(|plans| {
            let mut file = self.clone();
            file.notes.retain(|note| note.kind.is_plan() == plans);
            file.set_aside
                .retain(|aside| aside.note.kind.is_plan() == plans);
            if plans {
                file.next_number = self.next_plan;
            }
            file
        })
    }

    /// Returns a number that no note ever had.
    pub fn new_number(&mut self, kind: Kind) -> u64 {
        let next = match kind.is_plan() {
            true => &mut self.next_plan,
            false => &mut self.next_number,
        };
        *next += 1;
        *next - 1
    }

    /// Puts a changed note in the place of the one with its number.
    pub fn replace(&mut self, changed: Note) -> Note {
        for note in &mut self.notes {
            if note.number == changed.number {
                note.clone_from(&changed);
            }
        }
        changed
    }

    /// Removes a note, and also what was set aside of it, so that nothing of its text stays.
    pub fn delete(&mut self, number: u64) {
        self.notes.retain(|note| note.number != number);
        self.set_aside.retain(|aside| aside.note.number != number);
    }

    /// Returns how many notes were set aside, whole or a later change of them, and not dismissed
    /// yet.
    pub fn count_set_aside(&self) -> usize {
        let new = self.set_aside.iter().filter(|aside| !aside.told);
        new.map(|aside| aside.note.number)
            .collect::<BTreeSet<u64>>()
            .len()
    }

    /// Returns whether a strategy is among those, so that the player had one.
    pub fn strategy_was_set_aside(&self) -> bool {
        let mut new = self.set_aside.iter().filter(|aside| !aside.told);
        new.any(|aside| aside.note.kind == Kind::Strategy)
    }

    /// Dismisses the notes that are set aside, so that they are not counted again. Returns how many
    /// there were.
    pub fn dismiss_set_aside(&mut self) -> usize {
        let count = self.count_set_aside();
        self.set_aside
            .iter_mut()
            .for_each(|aside| aside.told = true);
        count
    }

    /// Sets aside what another session than `session` wrote after `last`. Returns whether there was
    /// any.
    pub fn set_aside_after(&mut self, last: NaiveDate, session: &str) -> bool {
        self.set_aside(|version| version.on > last && version.session != session)
    }

    /// Sets aside each version for which `is_later` is true. Returns whether there was any.
    pub fn set_aside(&mut self, is_later: impl Fn(&Version) -> bool) -> bool {
        let later = |note: &Note| note.versions.iter().any(&is_later);
        let (changed, mut kept): (Vec<Note>, Vec<Note>) =
            std::mem::take(&mut self.notes).into_iter().partition(later);
        let any = !changed.is_empty();
        for mut note in changed {
            self.set_aside.push(SetAside {
                note: note.clone(),
                told: false,
            });
            note.versions.retain(|version| !is_later(version));
            if !note.versions.is_empty() {
                kept.push(note);
            }
        }
        kept.sort_by_key(|note| note.number);
        self.notes = kept;
        for plans in [false, true] {
            let of_file = |aside: &SetAside| aside.note.kind.is_plan() == plans;
            let count = self.set_aside.iter().filter(|a| of_file(a)).count();
            let mut extra = count.saturating_sub(MOST_SET_ASIDE);
            self.set_aside.retain(|aside| {
                let goes = extra > 0 && of_file(aside);
                extra -= usize::from(goes);
                !goes
            });
        }
        any
    }
}

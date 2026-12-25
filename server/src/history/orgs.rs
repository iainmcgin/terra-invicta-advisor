//! Which orgs of other factions the player has seen, where and when.
//!
//! The game shows them only at times: in a trade window, in the panel of a councilor, in the list
//! of targets for a takeover.
//!
//! They are JSON lines in a file beside the history, which only grows, so that a loaded save can
//! take back what came after it. The file is their own, because an older server counts a line that
//! it does not know as damage.
//!
//! - `orgs`: the format.
//! - `look`: orgs of one faction that a screen showed.
//! - `left`: orgs that the player's own lists have now: they are no longer another faction's.

use std::collections::{BTreeMap, BTreeSet};
use std::io;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::folder::{Campaign, Folder, ORGS};
use super::lines::Lines;
use super::timeline::{Fate, Timeline};
use crate::contract::{Org, Ref, Screen, Snapshot};

/// The format of the file. Raise it when an older server would misread the file.
const FORMAT: i64 = 1;
const POOL_EVERY_DAYS: i64 = 30;
/// The game days for which an answer tells about a line that cannot be read. Later looks have the
/// orgs again by then, and each answer has the day on which an org was seen.
const DAMAGE_DAYS: i64 = 90;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SeenIn {
    TradeWindow,
    CouncilorPanel,
    TakeoverTargets,
    /// `pool_orgs`, which has only names.
    Pool,
}

impl SeenIn {
    pub fn text(self) -> &'static str {
        match self {
            Self::TradeWindow => "in a trade window",
            Self::CouncilorPanel => "in a councilor's panel",
            Self::TakeoverTargets => "among the targets of a takeover",
            Self::Pool => "by its name, among their orgs without a councilor",
        }
    }
}

/// Orgs of one faction that one screen showed on one day.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Look {
    session: String,
    date: NaiveDate,
    faction: Ref,
    seen_in: SeenIn,
    /// Orgs that are new or have changed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    orgs: Vec<Org>,
    /// The IDs of the orgs that have not changed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    same: Vec<i64>,
    /// Whether an org of a trade window could not be read.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    partial: bool,
    /// The councilors of whom every org is in this look.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    councilors: BTreeSet<i64>,
    /// The names in `pool_orgs`, which never has all: an org that is missing there can still be in
    /// the pool.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    names: BTreeSet<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Line {
    Orgs {
        format: i64,
    },
    Look(Look),
    Left {
        session: String,
        date: NaiveDate,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        orgs: Vec<i64>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        names: Vec<String>,
    },
}

/// An org of another faction, as it was seen last.
#[derive(Clone, Debug)]
pub(crate) struct Sighting {
    pub org: Org,
    pub faction: Ref,
    pub date: NaiveDate,
    pub seen_in: SeenIn,
    /// Whether it was seen on the day of a load, before it, and so perhaps after the save.
    pub in_doubt: bool,
    /// A later list that did not have it. It can still be theirs.
    ///
    /// The trade window lists only what can be traded (`TIFactionState.CanTradeOrg`: the player may
    /// have it, and no councilor needs it). An org that left its councilor might be in the pool. So
    /// only a look at it elsewhere takes it from the faction.
    pub missed: Option<(NaiveDate, SeenIn)>,
}

/// All orgs of other factions that are remembered.
#[derive(Clone, Debug, Default)]
pub(crate) struct Sightings {
    orgs: BTreeMap<i64, Sighting>,
    /// The last trade window with each faction.
    windows: BTreeMap<i64, NaiveDate>,
    /// Orgs of which only the name was seen, with the faction and the day.
    names: BTreeMap<String, (i64, NaiveDate)>,
    /// The last pool of each faction that is written down.
    pools: BTreeMap<i64, (NaiveDate, BTreeSet<String>)>,
    /// Why the orgs are not kept or not all known, in sentences.
    pub problem: Option<String>,
}

impl Sightings {
    pub(super) fn not_read(error: &io::Error) -> Self {
        Self {
            problem: Some(format!(
                "What was seen of the orgs of other factions cannot be read: {error}."
            )),
            ..Self::default()
        }
    }

    pub fn all(&self) -> impl Iterator<Item = &Sighting> {
        self.orgs.values()
    }

    pub fn of(&self, faction: i64) -> impl Iterator<Item = &Sighting> {
        self.all().filter(move |seen| seen.faction.id == faction)
    }

    /// Returns the day of the last trade window with the faction. Its list had all that could be
    /// traded then.
    pub fn last_window(&self, faction: i64) -> Option<NaiveDate> {
        self.windows.get(&faction).copied()
    }

    /// Returns the orgs of the faction of which only the name was seen, with the day.
    pub fn names_of(&self, faction: i64) -> impl Iterator<Item = (&str, NaiveDate)> {
        let names = self.names.iter();
        let names = names.filter(move |(_, (holder, _))| *holder == faction);
        names.map(|(name, (_, date))| (name.as_str(), *date))
    }

    fn take(&mut self, line: &Line, timeline: &Timeline) {
        match line {
            Line::Orgs { .. } => {}
            Line::Look(look) => match timeline.fate(&look.session, look.date) {
                Fate::Gone => {}
                Fate::Kept => self.look(look),
                Fate::Doubtful => self.glance(look),
            },
            Line::Left {
                session,
                date,
                orgs,
                names,
            } => {
                if timeline.fate(session, *date) == Fate::Kept {
                    self.leave(orgs, names, *date);
                }
            }
        }
    }

    fn leave(&mut self, orgs: &[i64], names: &[String], date: NaiveDate) {
        for id in orgs {
            if self.orgs.get(id).is_some_and(|seen| seen.date <= date) {
                self.orgs.remove(id);
            }
        }
        for name in names {
            if self.names.get(name).is_some_and(|(_, seen)| *seen <= date) {
                self.names.remove(name);
            }
        }
    }

    /// Takes in the names of a pool. What such an org gives is known only if it was seen before.
    fn pool(&mut self, look: &Look, in_doubt: bool) {
        for name in &look.names {
            let namesakes = self.orgs.values().filter(|seen| seen.org.name == *name);
            let namesakes: Vec<(i64, i64)> = namesakes.map(|k| (k.org.id, k.faction.id)).collect();
            let theirs = namesakes
                .iter()
                .find(|(_, holder)| *holder == look.faction.id);
            // If two orgs have one name, it is not known which has moved.
            let only = namesakes.first().filter(|_| namesakes.len() == 1);
            if let Some((id, _)) = theirs.or(only) {
                let is_told = |known: &Sighting| {
                    // A list of the same day has it by its ID, which says more than a name.
                    known.date > look.date || known.date == look.date && !known.in_doubt
                };
                if let Some(known) = self.orgs.get_mut(id)
                    && !is_told(known)
                    && !in_doubt
                {
                    known.faction = look.faction.clone();
                    known.org.councilor = None;
                    (known.date, known.seen_in, known.missed) = (look.date, look.seen_in, None);
                    known.in_doubt = false;
                }
                continue;
            }
            let known = self.names.get(name);
            if known.is_none_or(|(_, seen)| *seen <= look.date && !in_doubt) {
                self.names
                    .insert(name.clone(), (look.faction.id, look.date));
            }
        }
        if !in_doubt {
            self.pools
                .insert(look.faction.id, (look.date, look.names.clone()));
        }
    }

    fn look(&mut self, look: &Look) {
        if look.seen_in == SeenIn::Pool {
            return self.pool(look, false);
        }
        let is_newer = |known: Option<&Sighting>| known.is_none_or(|k| k.date <= look.date);
        for org in &look.orgs {
            let known = self.orgs.get(&org.id);
            if is_newer(known) {
                let missed = known.filter(|known| known.faction.id == look.faction.id);
                let missed = missed.and_then(|known| known.missed);
                self.orgs.insert(org.id, look.sighting(org, missed, false));
                self.names.remove(&org.name);
            }
        }
        for id in &look.same {
            if let Some(known) = self.orgs.get_mut(id).filter(|k| k.date <= look.date) {
                (known.date, known.seen_in) = (look.date, look.seen_in);
            }
        }
        // Without the damaged line that had it in full, the list has a gap.
        let has_all = look.same.iter().all(|id| self.orgs.contains_key(id));
        let is_window = look.seen_in == SeenIn::TradeWindow && !look.partial;
        if is_window && has_all {
            let last = self.windows.entry(look.faction.id).or_insert(look.date);
            *last = look.date.max(*last);
        }
        let shown: BTreeSet<i64> = look.ids().collect();
        for (id, known) in &mut self.orgs {
            if known.faction.id != look.faction.id || known.date > look.date {
                continue;
            }
            let holder = known.org.councilor.as_ref().map(|holder| holder.id);
            let is_listed = is_window || holder.is_some_and(|id| look.councilors.contains(&id));
            if !shown.contains(id) {
                if is_listed {
                    known.missed = Some((look.date, look.seen_in));
                }
            } else if is_window || known.missed.is_some_and(|(_, by)| by == look.seen_in) {
                known.missed = None;
            }
        }
    }

    /// Takes in a look that perhaps never happened. It adds only what no other look has.
    fn glance(&mut self, look: &Look) {
        if look.seen_in == SeenIn::Pool {
            return self.pool(look, true);
        }
        for org in &look.orgs {
            let known = self.orgs.entry(org.id);
            known.or_insert_with(|| look.sighting(org, None, true));
        }
    }

    /// Returns what to write so that `look` is remembered, or `None` if all of it is known.
    fn news(&self, look: &Look) -> Option<Look> {
        if look.seen_in == SeenIn::Pool {
            // The pool is there on each day, so only a change is written, or one line a month.
            let is_new = self
                .pools
                .get(&look.faction.id)
                .is_none_or(|(date, names)| {
                    *names != look.names || (look.date - *date).num_days() > POOL_EVERY_DAYS
                });
            // Unchanged, it can still move an org that was seen elsewhere since: without the
            // line, the org would go back once the pool is hidden.
            let mut after = self.clone();
            after.look(look);
            let holder = |known: &Sighting| (known.org.id, known.faction.id);
            let is_new = is_new || !after.all().map(holder).eq(self.all().map(holder));
            return is_new.then(|| look.clone());
        }
        let mut news = look.clone();
        (news.orgs, news.same) = (Vec::new(), Vec::new());
        let mut is_new = false;
        for org in &look.orgs {
            let known = self.orgs.get(&org.id);
            if known.is_some_and(|known| known.date > look.date) {
                continue;
            }
            let is_same = |known: &&Sighting| {
                !known.in_doubt
                    && known.faction.id == look.faction.id
                    && json!(known.org) == json!(org)
            };
            match known.filter(is_same) {
                Some(known) => {
                    is_new |= known.date < look.date;
                    news.same.push(org.id);
                }
                None => {
                    is_new = true;
                    news.orgs.push(org.clone());
                }
            }
        }
        let mut after = self.clone();
        after.look(look);
        let missed = |known: &Sighting| known.missed;
        is_new |=
            !after.all().map(missed).eq(self.all().map(missed)) || after.windows != self.windows;
        is_new.then_some(news)
    }
}

impl Look {
    fn ids(&self) -> impl Iterator<Item = i64> {
        let new = self.orgs.iter().map(|org| org.id);
        new.chain(self.same.iter().copied())
    }

    fn sighting(&self, org: &Org, missed: Option<(NaiveDate, SeenIn)>, in_doubt: bool) -> Sighting {
        Sighting {
            org: org.clone(),
            faction: self.faction.clone(),
            date: self.date,
            seen_in: self.seen_in,
            in_doubt,
            missed,
        }
    }

    /// Returns what an open trade window lists of the other faction.
    pub fn in_window(screen: &Screen) -> Option<Self> {
        let trade = screen.trade.as_ref()?;
        let offers = &trade.offers.as_ref()?.theirs;
        let orgs = offers
            .orgs
            .iter()
            .map(|offered| without_strangers(&offered.org));
        // What lies on the table is left out: when a window opens, it can still be that of the last
        // one.
        Some(Self {
            session: screen.session.clone(),
            date: screen.game_date,
            faction: trade.deal.faction.clone(),
            seen_in: SeenIn::TradeWindow,
            orgs: orgs.collect(),
            same: Vec::new(),
            partial: offers.unknown.iter().any(|field| field == "orgs"),
            councilors: BTreeSet::new(),
            names: BTreeSet::new(),
        })
    }

    /// Returns what the other screens show.
    fn in_snapshot(s: &Snapshot) -> Vec<Self> {
        let mut looks: BTreeMap<(i64, SeenIn), Self> = BTreeMap::new();
        let empty = |faction: &Ref, seen_in| Self {
            session: s.session.clone(),
            date: s.game_date,
            faction: faction.clone(),
            seen_in,
            orgs: Vec::new(),
            same: Vec::new(),
            partial: false,
            councilors: BTreeSet::new(),
            names: BTreeSet::new(),
        };
        let pools = s.factions.iter().filter_map(|faction| {
            let names = faction.pool_orgs.as_ref()?;
            let holder = Ref {
                id: faction.id,
                name: faction.name.clone(),
            };
            let mut look = empty(&holder, SeenIn::Pool);
            look.names = names.iter().cloned().collect();
            Some(look)
        });
        let pools: Vec<Self> = pools.collect();
        let Some(others) = &s.other_orgs else {
            return pools;
        };
        for other in others {
            let seen_in = match other.seen_in {
                crate::contract::OtherOrgSeenIn::CouncilorPanel => SeenIn::CouncilorPanel,
                crate::contract::OtherOrgSeenIn::TakeoverTargets => SeenIn::TakeoverTargets,
            };
            let look = looks.entry((other.faction.id, seen_in));
            let look = look.or_insert_with(|| empty(&other.faction, seen_in));
            look.orgs.push(without_strangers(&other.org));
        }
        for councilor in s.councilors.iter().filter(|c| !c.is_mine && c.id >= 0) {
            let is_known = !councilor.unknown.iter().any(|field| field == "orgs");
            let (Some(faction), Some(orgs)) = (&councilor.faction, &councilor.orgs) else {
                continue;
            };
            let look = looks.entry((faction.id, SeenIn::CouncilorPanel));
            let look = look.or_insert_with(|| empty(faction, SeenIn::CouncilorPanel));
            // The names are there also if an org itself could not be read.
            let read = look.orgs.iter().filter(|org| {
                org.councilor
                    .as_ref()
                    .is_some_and(|holder| holder.id == councilor.id)
            });
            if is_known && read.count() == orgs.len() {
                look.councilors.insert(councilor.id);
            }
        }
        // The names last: the lists with IDs say which of two with one name it is.
        looks.into_values().chain(pools).collect()
    }
}

/// Returns the org without its holder, if that is a councilor whom the player cannot identify.
///
/// The holder would have the temporary number of an unidentified councilor. That says that the two
/// are one person, and the org's faction would then give away the councilor's. The mod names a
/// holder only if the player can identify them, so this is a second safeguard.
pub(super) fn without_strangers(org: &Org) -> Org {
    let mut org = org.clone();
    if org.councilor.as_ref().is_some_and(|holder| holder.id < 0) {
        org.councilor = None;
        org.unknown.push("councilor".to_string());
    }
    org
}

/// The file of one campaign.
pub(super) struct Memory {
    lines: Lines<Line>,
}

impl Memory {
    pub fn open(folder: &Folder, campaign: Campaign) -> io::Result<Self> {
        let lines = Lines::open(folder, campaign, ORGS)?;
        Ok(Self { lines })
    }

    /// Opens the file. If it ends in half a line, another server can be writing it, so it is read
    /// again with the lock.
    pub fn open_whole(folder: &Folder, campaign: Campaign) -> io::Result<Self> {
        let memory = Self::open(folder, campaign)?;
        if !memory.is_torn() {
            return Ok(memory);
        }
        let _lock = folder.lock()?;
        Self::open(folder, campaign)
    }

    pub fn is_of(&self, campaign: Campaign) -> bool {
        self.lines.campaign == campaign
    }

    pub fn is_torn(&self) -> bool {
        self.lines.torn
    }

    /// Reads what another server added. A line that cannot be read costs itself, and what later
    /// lines have by ID only: see `problem`.
    pub fn refresh(&mut self, folder: &Folder) -> io::Result<()> {
        self.lines.refresh(folder)
    }

    fn is_too_new(&self) -> bool {
        let is_newer = |line: &Line| matches!(line, Line::Orgs { format } if *format > FORMAT);
        self.lines.all.iter().any(is_newer)
    }

    fn remembered(&self, timeline: &Timeline) -> Sightings {
        let mut sightings = Sightings::default();
        if !self.is_too_new() {
            for line in &self.lines.all {
                sightings.take(line, timeline);
            }
        }
        sightings
    }

    /// Returns what is remembered, without what is from a future that was given up.
    pub fn sightings(&self, timeline: &Timeline, today: NaiveDate) -> Sightings {
        let mut sightings = self.remembered(timeline);
        sightings.problem = self.problem(today);
        sightings
    }

    /// Returns the day of a line, or of the last one before it.
    fn day_of(&self, line: usize) -> Option<NaiveDate> {
        let day = |line: &Line| match line {
            Line::Orgs { .. } => None,
            Line::Look(look) => Some(look.date),
            Line::Left { date, .. } => Some(*date),
        };
        let (before, after) = self.lines.all.split_at(line);
        before.iter().rev().chain(after).find_map(day)
    }

    /// Returns why not all that was seen is known.
    fn problem(&self, today: NaiveDate) -> Option<String> {
        if self.is_too_new() {
            let text = "What was seen of the orgs of other factions is in a file of a newer server, \
                which this one cannot read.";
            return Some(text.to_string());
        }
        let is_recent = |line: &&usize| {
            let day = self.day_of(**line);
            day.is_none_or(|day| (today - day).num_days() <= DAMAGE_DAYS)
        };
        // A crash leaves half a line at the end.
        let damaged = self.lines.damaged.iter().filter(is_recent).count();
        let damaged = damaged + usize::from(self.lines.torn);
        (damaged > 0).then(|| {
            format!(
                "Of what was seen of the orgs of other factions, {damaged} line(s) of the file could not be \
                 read. So orgs can be missing here, or have moved since."
            )
        })
    }

    fn due(&self, timeline: &Timeline, windows: &[Look], s: &Snapshot) -> Vec<Line> {
        let mut now = self.remembered(timeline);
        let mut lines = now.learn(windows, s);
        if !lines.is_empty() && self.lines.all.is_empty() {
            lines.insert(0, Line::Orgs { format: FORMAT });
        }
        lines
    }

    /// Adds what the screens show and is not remembered yet. Takes the lock only if there is
    /// something.
    pub fn keep(
        &mut self,
        folder: &Folder,
        timeline: &Timeline,
        windows: &[Look],
        s: &Snapshot,
    ) -> io::Result<()> {
        if self.due(timeline, windows, s).is_empty() {
            return Ok(());
        }
        let _lock = folder.lock()?;
        self.refresh(folder)?;
        if self.is_too_new() {
            return Err(io::Error::other("their file is from a newer server"));
        }
        let due = self.due(timeline, windows, s);
        self.lines.append(folder, &due)
    }
}

impl Sightings {
    /// Takes in what the screens show now, and returns the lines that say so.
    fn learn(&mut self, windows: &[Look], s: &Snapshot) -> Vec<Line> {
        let mut lines = Vec::new();
        let windows = windows.iter().filter(|look| look.session == s.session);
        let own: Vec<&Org> = s.orgs.iter().flatten().collect();
        // The window comes last, because it also says what is not on offer.
        for mut look in Look::in_snapshot(s).into_iter().chain(windows.cloned()) {
            // Both files are written apart, and the player's own orgs are certain.
            look.orgs
                .retain(|org| own.iter().all(|own| own.id != org.id));
            look.names
                .retain(|name| own.iter().all(|own| own.name != *name));
            if let Some(news) = self.news(&look) {
                self.look(&news);
                lines.push(Line::Look(news));
            }
        }
        // Such an org was bought, traded or is for sale.
        let is_theirs = |org: &&&Org| {
            let known = self.orgs.get(&org.id);
            known.is_some_and(|known| known.date <= s.game_date)
        };
        let left: Vec<i64> = own.iter().filter(is_theirs).map(|org| org.id).collect();
        let is_named = |org: &&&Org| {
            let known = self.names.get(&org.name);
            known.is_some_and(|(_, seen)| *seen <= s.game_date)
        };
        let names = own.iter().filter(is_named).map(|org| org.name.clone());
        let names: Vec<String> = names.collect();
        if !left.is_empty() || !names.is_empty() {
            self.leave(&left, &names, s.game_date);
            lines.push(Line::Left {
                session: s.session.clone(),
                date: s.game_date,
                orgs: left,
                names,
            });
        }
        lines
    }

    /// Adds what the screens show, also if it could not be written.
    pub(crate) fn with_the_present(mut self, screen: Option<&Screen>, s: &Snapshot) -> Self {
        let window = screen.and_then(Look::in_window);
        self.learn(window.as_slice(), s);
        // A pool that has not changed is not written each day, but it is of today.
        for mut look in Look::in_snapshot(s) {
            if look.seen_in == SeenIn::Pool {
                let is_own = |name: &String| s.orgs.iter().flatten().any(|own| own.name == *name);
                look.names.retain(|name| !is_own(name));
                self.look(&look);
            }
        }
        self
    }
}

#[cfg(test)]
mod tests;

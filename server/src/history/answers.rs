//! What other factions answered in the trade window, with what the price depended on then.
//!
//! The window answers while the player changes the table, and each answer tells something about
//! what is hidden. They are JSON lines in a file of their own, because an older server counts a
//! line that it does not know as damage.

use std::io;
use std::time::{Duration, Instant};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::folder::{ANSWERS, Campaign, Folder};
use super::lines::Lines;
use super::orgs::without_strangers;
use super::timeline::{Fate, Timeline};
use crate::contract::{Deal, DealItem, Log, Org, Ref, Screen, Snapshot, Trade, TradeSide};
use crate::trade_window::Standing;

/// The format of the file. Raise it when an older server would misread the file.
const FORMAT: i64 = 1;
/// How long the log can take to show a completed trade. The mod writes it within some seconds.
const CLOSES: Duration = Duration::from_secs(60);

/// A deal that was on the table, and what they said.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Answer {
    pub session: String,
    pub date: NaiveDate,
    pub faction: Ref,
    pub give: Vec<DealItem>,
    pub get: Vec<DealItem>,
    /// The orgs in the deal, of both sides.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub orgs: Vec<Org>,
    pub accepts: bool,
    pub at: Standing,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Line {
    Answers { format: i64 },
    Answer(Box<Answer>),
}

/// The answers that are remembered, oldest first.
#[derive(Clone, Debug, Default)]
pub(crate) struct Answers {
    pub all: Vec<Answer>,
    /// Why the answers are not kept or cannot be read, in a sentence.
    pub problem: Option<String>,
}

impl Answer {
    /// Returns the answer to what lies on the table, or `None` if it is no evidence of a price.
    ///
    /// An offer of their own is none: `DiplomacyController.EvaluateTrade` enables the button
    /// without a look at what it is worth to them. The same goes for a file that does not say whose
    /// offer it is.
    fn of(screen: &Screen, s: &Snapshot) -> Option<Self> {
        let trade = screen
            .trade
            .as_ref()
            .filter(|trade| screen.session == s.session && trade.their_offer == Some(false))?;
        let deal = &trade.deal;
        let is_simple = deal.treaty.is_none() && !deal.exchange_intel;
        if !is_simple || deal.give.is_empty() || deal.get.is_empty() {
            return None;
        }
        let offers = trade.offers.as_ref()?;
        // An amount is empty: the button still shows the answer to the table before.
        if offers.mine.limits.is_none() || offers.theirs.limits.is_none() {
            return None;
        }
        let offered = offers.mine.orgs.iter().chain(&offers.theirs.orgs);
        let listed: Vec<&Org> = offered.map(|offered| &offered.org).collect();
        let mut orgs = Vec::new();
        for item in deal.give.iter().chain(&deal.get) {
            match (item.kind.as_str(), item.amount) {
                ("resource", Some(_)) => {}
                ("org", _) => {
                    let org = listed.iter().find(|org| Some(org.id) == item.id)?;
                    orgs.push(without_strangers(org));
                }
                _ => return None,
            }
        }
        let them = s.factions.iter().find(|f| f.id == deal.faction.id)?;
        Some(Self {
            session: screen.session.clone(),
            date: screen.game_date,
            faction: deal.faction.clone(),
            give: deal.give.clone(),
            get: deal.get.clone(),
            orgs,
            accepts: trade.can_accept,
            at: Standing::of(s, them, Some(trade))?,
        })
    }

    fn is_same_deal(&self, deal: &Deal) -> bool {
        self.faction.id == deal.faction.id && self.give == deal.give && self.get == deal.get
    }

    /// Returns whether `other` is the same answer on the same day, so that one of them is enough.
    fn repeats(&self, other: &Self) -> bool {
        self.date == other.date
            && self.faction.id == other.faction.id
            && self.give == other.give
            && self.get == other.get
            && self.accepts == other.accepts
    }

    /// Returns whether the mod's log has the deal as a trade that was made.
    fn was_made(&self, log: &Log) -> bool {
        let trades = log.entries.iter();
        let mut trades = trades.filter_map(|entry| Some((entry.date, entry.trade.as_ref()?)));
        trades.any(|(date, made)| {
            date == self.date && made.completed == Some(true) && self.is_same_deal(&made.deal)
        })
    }
}

/// Follows what lies on the table, until it is written down.
#[derive(Default)]
pub(super) struct Watch {
    now: Option<Table>,
    /// An answer to which they agreed, and that was gone before a second read had it. It was the
    /// last table of its window, so a trade that was made can only be this one.
    closed: Option<(Answer, Instant)>,
    due: Vec<Answer>,
    /// The table of the last read, whatever it was.
    last: Option<Deal>,
    /// Whether an org left its faction while it was on the table, and nothing changed since.
    /// `RevalidateOrgsInTrade` judges the table with that org, and then takes it off.
    lost_an_org: bool,
    /// Whether the window is open.
    pub is_open: bool,
}

struct Table {
    answer: Answer,
    /// Whether a second read had it too.
    stayed: bool,
}

impl Watch {
    /// Takes in a new `screen.dat`, which the mod writes once a second.
    pub fn look(&mut self, screen: &Screen, s: Option<&Snapshot>) {
        self.is_open = screen.trade.is_some();
        self.look_for_a_lost_org(screen.trade.as_ref());
        let answer = s.and_then(|s| Answer::of(screen, s));
        let answer = answer.filter(|_| !self.lost_an_org);
        let before = self.now.take();
        if let (Some(before), Some(answer)) = (&before, &answer)
            && before.answer.session == answer.session
            && before.answer.repeats(answer)
        {
            // The newer one counts: just after a window opens, its list can still have the whole
            // stock.
            if !before.stayed {
                self.queue(answer.clone());
            }
            self.now = Some(Table {
                answer: answer.clone(),
                stayed: true,
            });
            return;
        }
        let deal = screen.trade.as_ref().map(|trade| &trade.deal);
        let is_empty = |deal: &Deal| deal.give.is_empty() && deal.get.is_empty();
        if deal.is_some_and(|deal| !is_empty(deal)) {
            self.closed = None;
        } else if let Some(gone) = before.filter(|gone| !gone.stayed && gone.answer.accepts) {
            self.closed = Some((gone.answer, Instant::now()));
        }
        let stayed = false;
        self.now = answer.map(|answer| Table { answer, stayed });
    }

    fn look_for_a_lost_org(&mut self, trade: Option<&Trade>) {
        let last = std::mem::replace(&mut self.last, trade.map(|trade| trade.deal.clone()));
        if last == self.last {
            return;
        }
        let pair = last.as_ref().zip(trade);
        let pair = pair.filter(|(last, trade)| last.faction.id == trade.deal.faction.id);
        self.lost_an_org = pair.is_some_and(|(last, trade)| {
            let offers = trade.offers.as_ref();
            let lost = |before: &[DealItem], now: &[DealItem], side: Option<&TradeSide>| {
                let is_offered = |id: Option<i64>| {
                    side.is_some_and(|side| side.orgs.iter().any(|o| Some(o.org.id) == id))
                };
                let orgs = before.iter().filter(|item| item.kind.as_str() == "org");
                let mut gone = orgs.filter(|org| now.iter().all(|item| item.id != org.id));
                gone.any(|org| !is_offered(org.id))
            };
            lost(&last.give, &trade.deal.give, offers.map(|o| &o.mine))
                || lost(&last.get, &trade.deal.get, offers.map(|o| &o.theirs))
        });
    }

    /// Adds an answer to those that are due. If the file cannot be written, the same answer still
    /// waits only once.
    fn queue(&mut self, answer: Answer) {
        let is_same = |due: &Answer| due.session == answer.session && due.repeats(&answer);
        if !self.due.iter().any(is_same) {
            self.due.push(answer);
        }
    }

    /// Gives up on the closed table after `CLOSES`.
    pub fn pass(&mut self) {
        self.closed.take_if(|(_, since)| since.elapsed() >= CLOSES);
    }

    /// Queues the closed table as accepted if the log has it as a trade that was made.
    fn close(&mut self, log: Option<&Log>) {
        let Some(log) = log else { return };
        if let Some((answer, _)) = self.closed.take_if(|(answer, _)| answer.was_made(log)) {
            self.queue(answer);
        }
    }

    pub fn is_waiting(&self) -> bool {
        !self.due.is_empty() || self.closed.is_some()
    }
}

pub(super) struct Memory {
    lines: Lines<Line>,
}

impl Memory {
    pub fn open(folder: &Folder, campaign: Campaign) -> io::Result<Self> {
        let lines = Lines::open(folder, campaign, ANSWERS)?;
        Ok(Self { lines })
    }

    fn is_too_new(&self) -> bool {
        let is_newer = |line: &Line| matches!(line, Line::Answers { format } if *format > FORMAT);
        self.lines.all.iter().any(is_newer)
    }

    fn all(&self) -> impl Iterator<Item = &Answer> {
        self.lines.all.iter().filter_map(|line| match line {
            Line::Answer(answer) => Some(&**answer),
            Line::Answers { .. } => None,
        })
    }

    /// Returns the answers, without those of a future that was given up, or perhaps was.
    pub fn answers(&self, timeline: &Timeline) -> Answers {
        if self.is_too_new() {
            return Answers::not_read("their file is from a newer server");
        }
        let is_kept = |a: &&Answer| timeline.fate(&a.session, a.date) == Fate::Kept;
        Answers {
            all: self.all().filter(is_kept).cloned().collect(),
            problem: None,
        }
    }

    /// Writes down what is due of the session that `campaign` has now.
    pub fn keep(
        folder: &Folder,
        campaign: Campaign,
        session: &str,
        watch: &mut Watch,
        log: Option<&Log>,
    ) -> io::Result<()> {
        watch.close(log);
        watch.due.retain(|answer| answer.session == session);
        if watch.due.is_empty() {
            return Ok(());
        }
        let _lock = folder.lock()?;
        let mut memory = Self::open(folder, campaign)?;
        if memory.is_too_new() {
            return Err(io::Error::other("their file is from a newer server"));
        }
        let mut lines = Vec::new();
        if memory.lines.all.is_empty() {
            lines.push(Line::Answers { format: FORMAT });
        }
        let is_known = |answer: &Answer| {
            memory.all().any(|known| {
                // After a load, the same day can come again.
                known.session == answer.session && known.repeats(answer)
            })
        };
        let due = watch.due.iter().filter(|answer| !is_known(answer));
        lines.extend(due.map(|answer| Line::Answer(Box::new(answer.clone()))));
        if lines.iter().any(|line| matches!(line, Line::Answer(_))) {
            memory.lines.append(folder, &lines)?;
        }
        watch.due.clear();
        Ok(())
    }
}

impl Answers {
    /// Notes why the file cannot be written. What was written before can still be read.
    pub fn is_not_written(&mut self, why: &str) {
        self.problem.get_or_insert_with(|| {
            format!(
                "Their newest answers in the trade window could not be written down, so they are missing here: {}.",
                why.trim_end_matches('.')
            )
        });
    }

    pub fn not_read(why: &str) -> Self {
        Self {
            all: Vec::new(),
            problem: Some(format!(
                "What they answered in the trade window is not remembered now: {}.",
                why.trim_end_matches('.')
            )),
        }
    }
}

#[cfg(test)]
mod tests;

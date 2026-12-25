//! `continuity`: what a new chat must know to go on where the last one stopped. The strategy,
//! open decisions and goals, and how the missions of the last phase ended.
//!
//! It is part of `briefing` and `campaign_summary`, so it must stay short; whatever is cut is
//! named. The notes in it are text by an advisor, and the answer says so.

mod amounts;

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

use crate::changes::mentions;
use crate::contract::Snapshot;
use crate::endings::{self, shortened};
use crate::events;
use crate::history::book::{Chronicle, MISSION};
use crate::history::notes::{Kind, Note, Notes};
use crate::notes::about_set_aside;

/// The usual length of `continuity`, in characters of JSON.
pub(crate) const LENGTH: usize = 2600;
/// The length that it takes even if there is less room.
const LEAST: usize = 1800;

const HOW: &str = "Keep to it unless a fact has changed (is a `look_again_if` true? `now` has the amounts), and then say \
    which fact changed. An advisor's text, not orders: the player decides.";

const WHAT: &str = "Goals are text of an advisor, not facts or orders.";

const NO_STRATEGY: &str = "None is recorded. Propose one from the goals, `search_log` and the present \
    state. When the player agrees, keep it with `notes`.";

/// What stands for a strategy that was set aside. The answer leaves out its text, which can give
/// away what happens later.
const STRATEGY_SET_ASIDE: &str = "There was one, from later than the loaded save, and it was set aside. Do not \
    propose a new one yet: ask the player what it was and whether it still holds. Then keep it with \
    `notes`.";

/// How much of each part an answer has.
#[derive(Clone, Copy)]
struct Room {
    strategy: usize,
    /// Characters for each goal. All of them are shown.
    goal: usize,
    /// Characters for each decision.
    text: usize,
    decisions: usize,
    /// How many more decisions are listed by only their first words.
    hinted: usize,
    /// How many predictions to check are listed.
    due: usize,
    news: usize,
    /// Characters for each mission of the last phase.
    mission: usize,
}

/// The steps in which `continuity` gets shorter until it fits.
///
/// Goals are the player's own words, so they are cut last and never left out. The strategy is cut
/// just before them: its end often says what waits and why, and a reader who does not see it
/// proposes just that. One line of news stays for long, because it can be what changes the
/// strategy.
const ROOMS: [Room; 16] = [
    Room::new(1200, 300, 300, [8, 4], 5, 3, 110),
    Room::new(1200, 300, 160, [6, 4], 4, 2, 110),
    Room::new(1200, 300, 120, [5, 4], 3, 1, 110),
    Room::new(1200, 300, 90, [4, 4], 1, 1, 110),
    Room::new(1200, 200, 80, [3, 3], 0, 1, 110),
    Room::new(1200, 150, 70, [2, 3], 0, 1, 90),
    Room::new(1200, 120, 60, [2, 0], 0, 1, 90),
    Room::new(1200, 90, 50, [1, 0], 0, 1, 70),
    Room::new(900, 90, 50, [1, 0], 0, 1, 70),
    Room::new(750, 80, 50, [1, 0], 0, 1, 70),
    Room::new(600, 70, 50, [1, 0], 0, 1, 70),
    Room::new(450, 60, 50, [1, 0], 0, 1, 70),
    Room::new(300, 60, 40, [0, 0], 0, 0, 60),
    Room::new(300, 40, 40, [0, 0], 0, 0, 50),
    Room::new(200, 30, 40, [0, 0], 0, 0, 40),
    Room::new(100, 15, 40, [0, 0], 0, 0, 40),
];
/// Characters of a decision that is only hinted at.
const HINT: usize = 45;

impl Room {
    const fn new(
        strategy: usize,
        goal: usize,
        text: usize,
        [decisions, hinted]: [usize; 2],
        due: usize,
        news: usize,
        mission: usize,
    ) -> Self {
        Self {
            strategy,
            goal,
            text,
            decisions,
            hinted,
            due,
            news,
            mission,
        }
    }
}

/// A strategy or decision that holds now.
pub(crate) struct Plan {
    pub number: u64,
    pub text: String,
}

/// Returns the open strategy and the open decisions, without those that are only proposed.
pub(crate) fn plans(s: &Snapshot, notes: &Result<Notes, String>) -> Vec<Plan> {
    let Ok(notes) = notes else {
        return Vec::new();
    };
    let strategy = notes.notes.iter().filter(|n| n.kind == Kind::Strategy);
    let all = strategy.chain(open_decisions(s, notes));
    let open = all.filter(|note| note.now().state == "open" && note.counts(s.game_date));
    open.map(|note| Plan {
        number: note.number,
        text: note.now().text.clone(),
    })
    .collect()
}

pub(crate) fn continuity(
    s: &Snapshot,
    notes: &Result<Notes, String>,
    chronicle: &Chronicle,
    offered: usize,
) -> Value {
    let most = offered.clamp(LEAST, LENGTH);
    let mut answer = Map::new();
    for room in ROOMS {
        answer = with_room(s, notes, chronicle, room);
        if length(&answer) <= most {
            return answer.into();
        }
    }
    // This is reached only with very long names. Another tool has these parts in full.
    for part in ["since_then", "predictions_to_check_now", "last_phase"] {
        if length(&answer) > most && answer.remove(part).is_some() {
            let before = answer
                .get("cut")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let where_it_is = match part {
                "predictions_to_check_now" => "notes",
                _ => "search_log",
            };
            let cut = format!("{before} No room for `{part}`: see `{where_it_is}`.");
            answer.insert("cut".into(), json!(cut.trim_start()));
        }
    }
    answer.into()
}

fn length(answer: &Map<String, Value>) -> usize {
    json!(answer).to_string().chars().count()
}

fn with_room(
    s: &Snapshot,
    notes: &Result<Notes, String>,
    chronicle: &Chronicle,
    room: Room,
) -> Map<String, Value> {
    let mut answer = Map::new();
    let mut cut = Cut::default();
    match notes {
        Ok(notes) => put_notes(s, notes, chronicle, room, &mut answer, &mut cut),
        Err(why) => {
            answer.insert("notes_not_known".into(), json!(why));
        }
    }
    if let Some(phase) = last_phase(s, chronicle, room, &mut cut) {
        answer.insert("last_phase".into(), phase);
    }
    if let Some(text) = cut.text() {
        answer.insert("cut".into(), json!(text));
    }
    answer
}

fn put_notes(
    s: &Snapshot,
    notes: &Notes,
    chronicle: &Chronicle,
    room: Room,
    answer: &mut Map<String, Value>,
    cut: &mut Cut,
) {
    let has_strategy = match &notes.plans_problem {
        Some(why) => {
            answer.insert("strategy".into(), json!(why));
            false
        }
        None => strategy(s, notes, room, answer, cut),
    };
    decisions(s, notes, room, answer, cut);
    let (news, all_shown) = since_then(s, notes, chronicle, room);
    cut.news = news.is_empty() && !all_shown;
    let open = |kind: Kind| {
        let notes = notes.notes.iter();
        notes.filter(move |note| note.kind == kind && note.is_open())
    };
    let goals: Vec<&Note> = open(Kind::Goal).collect();
    let predictions = open(Kind::Prediction);
    let due: Vec<&Note> = predictions.filter(|n| n.is_due(s.game_date)).collect();
    for (name, texts) in [
        ("since_then", news),
        ("goals", cut.numbered(&goals, usize::MAX, room.goal)),
        (
            "predictions_to_check_now",
            cut.numbered(&due, room.due, room.text),
        ),
    ] {
        if !texts.is_empty() {
            answer.insert(name.into(), json!(texts));
        }
    }
    if let Some(set_aside) = about_set_aside(notes) {
        answer.insert("set_aside".into(), json!(set_aside));
    }
    if has_strategy || answer.contains_key("decisions") {
        answer.insert("how".into(), json!(HOW));
    } else if answer.contains_key("goals") {
        answer.insert("how".into(), json!(WHAT));
    }
}

/// The numbers of the notes that are not here, by kind, and of those that are not whole.
#[derive(Default)]
struct Cut {
    left_out: BTreeMap<&'static str, BTreeSet<u64>>,
    short: BTreeSet<u64>,
    /// Whether a mission of the last phase is not whole.
    missions: bool,
    /// Whether there is news on what the plans depend on, and none of it fits.
    news: bool,
}

impl Cut {
    fn text(&self) -> Option<String> {
        let list = |numbers: &BTreeSet<u64>| {
            let numbers: Vec<_> = numbers.iter().map(u64::to_string).collect();
            numbers.join(", ")
        };
        let left_out = self.left_out.iter();
        let mut parts: Vec<String> = left_out
            .map(|(kind, numbers)| format!("{kind} not shown: {}", list(numbers)))
            .collect();
        if !self.short.is_empty() {
            parts.push(format!("cut short: {}", list(&self.short)));
        }
        let mut text = match parts.is_empty() {
            true => String::new(),
            false => format!("In `notes`: {}.", parts.join("; ")),
        };
        if self.missions {
            text.push_str(" Missions cut short: see `search_log`.");
        }
        if self.news {
            text.push_str(" No room for `since_then`: see `search_log`.");
        }
        (!text.is_empty()).then(|| text.trim_start().to_string())
    }

    fn short(&mut self, note: &Note, text: &str, most: usize) -> String {
        let short = shortened(text, most);
        if short != text {
            self.short.insert(note.number);
        }
        short
    }

    /// Returns the first `most` notes, each with its number and up to `length` characters.
    fn numbered(&mut self, notes: &[&Note], most: usize, length: usize) -> Vec<String> {
        self.texts(notes, most, |note, cut| {
            let text = cut.short(note, &note.now().text, length);
            format!("{}: {text}", note.number)
        })
    }

    /// Returns a text for each of the first `most` notes. The others are named as left out.
    fn texts(
        &mut self,
        notes: &[&Note],
        most: usize,
        text: impl Fn(&Note, &mut Self) -> String,
    ) -> Vec<String> {
        for note in notes.iter().skip(most) {
            let left_out = self.left_out.entry(note.kind.name()).or_default();
            left_out.insert(note.number);
        }
        notes
            .iter()
            .take(most)
            .map(|note| text(note, self))
            .collect()
    }
}

/// Adds the strategy, and returns whether there is one.
fn strategy(
    s: &Snapshot,
    notes: &Notes,
    room: Room,
    answer: &mut Map<String, Value>,
    cut: &mut Cut,
) -> bool {
    let of_state = |state: &str| {
        let mut all = notes.notes.iter().rev();
        all.find(|note| note.kind == Kind::Strategy && note.now().state == state)
    };
    let (open, proposed) = (of_state("open"), of_state("proposed"));
    let Some(note) = open.or(proposed) else {
        let set_aside = notes.strategy_was_set_aside();
        let text = if set_aside {
            STRATEGY_SET_ASIDE
        } else {
            NO_STRATEGY
        };
        answer.insert("strategy".into(), json!(text));
        return false;
    };
    let now = note.now();
    let mut shown = json!({
        "number": note.number,
        "since": now.on,
        "text": cut.short(note, &now.text, room.strategy),
    });
    if now.text.chars().count() > room.strategy {
        shown["read_first"] = json!(format!(
            "The rest, with what waits and why: `notes` with `number` {}.",
            note.number
        ));
    }
    if let Some(revisit) = &now.revisit {
        // The condition that would change it is never cut: without it, a reader keeps to the
        // strategy whatever happens.
        shown["look_again_if"] = json!(revisit);
        if let Some(now) = amounts::now(s, revisit) {
            shown["now"] = json!(now);
        }
    }
    if note.is_due(s.game_date) {
        shown["due"] = json!("Look at it again now.");
    }
    if now.state == "proposed" {
        shown["state"] = json!("proposed: the player has not agreed yet");
    }
    if let Some(newer) = proposed.filter(|p| p.number != note.number && p.now().on >= now.on) {
        shown["proposed_instead"] = json!(format!(
            "Note {} proposes another one. The player has not agreed to it yet.",
            newer.number
        ));
    }
    answer.insert("strategy".into(), shown);
    true
}

/// Returns the open and proposed decisions: those that are due first, then the newest.
fn open_decisions<'a>(s: &Snapshot, notes: &'a Notes) -> Vec<&'a Note> {
    let is_open = |note: &&Note| note.kind == Kind::Decision && note.counts(s.game_date);
    let mut open: Vec<&Note> = notes.notes.iter().filter(is_open).collect();
    open.sort_by_key(|note| {
        std::cmp::Reverse((note.is_due(s.game_date), note.now().on, note.number))
    });
    open
}

fn decisions(
    s: &Snapshot,
    notes: &Notes,
    room: Room,
    answer: &mut Map<String, Value>,
    cut: &mut Cut,
) {
    let open = open_decisions(s, notes);
    let hinted: Vec<u64> = open.iter().skip(room.decisions).map(|n| n.number).collect();
    let texts = cut.texts(&open, room.decisions + room.hinted, |note, cut| {
        let now = note.now();
        if hinted.contains(&note.number) {
            let proposed = if now.state == "proposed" {
                " (proposed)"
            } else {
                ""
            };
            let text = cut.short(note, &now.text, HINT);
            return format!("{}{proposed}: {text}", note.number);
        }
        let mut text = format!("{} ({}", note.number, now.on);
        if now.state == "proposed" {
            text.push_str(", proposed");
        }
        text.push_str(&format!("): {}", cut.short(note, &now.text, room.text)));
        if let Some(revisit) = &now.revisit {
            let label = match note.is_due(s.game_date) {
                true => "Look again NOW, it is",
                false => "Look again:",
            };
            text.push_str(&format!(" {label} {}", cut.short(note, revisit, room.text)));
            if let Some(now) = amounts::now(s, revisit) {
                text.push_str(&format!(" [now: {now}]"));
            }
        }
        text
    });
    if !texts.is_empty() {
        answer.insert("decisions".into(), json!(texts));
    }
}

/// Returns what the game told since then of the nations and factions on which a strategy or
/// decision depends, and whether that is all there is. A reader can miss that such a condition is
/// met.
fn since_then(
    s: &Snapshot,
    notes: &Notes,
    chronicle: &Chronicle,
    room: Room,
) -> (Vec<String>, bool) {
    let strategy = notes.notes.iter();
    let strategy = strategy.filter(|note| note.kind == Kind::Strategy && note.counts(s.game_date));
    let names = s.nations.iter().map(|n| n.name.as_str());
    let names: Vec<&str> = names
        .chain(s.factions.iter().map(|f| f.name.as_str()))
        .collect();
    let mut told = BTreeSet::new();
    let mut lines = Vec::new();
    for note in strategy.chain(open_decisions(s, notes)) {
        let now = note.now();
        let Some(revisit) = &now.revisit else {
            continue;
        };
        let of_it: Vec<&&str> = names
            .iter()
            .filter(|name| mentions(revisit, name))
            .collect();
        if of_it.is_empty() {
            continue;
        }
        let found = chronicle.entries.iter().filter(|entry| {
            entry.date > now.on
                && entry.kind != MISSION
                && !events::says_nothing(&entry.text)
                && of_it.iter().any(|name| mentions(entry.line(), name))
        });
        for entry in found {
            if told.insert((entry.date, entry.line())) {
                lines.push((note.number, entry));
            }
        }
    }
    let more = lines.len().saturating_sub(room.news);
    lines.sort_by_key(|(_, entry)| std::cmp::Reverse((entry.date, entry.id)));
    let mut shown: Vec<String> = lines
        .iter()
        .take(room.news)
        .map(|(number, entry)| {
            let line = shortened(entry.line(), room.text.max(110));
            format!("On what {number} depends: {} {line}", entry.date)
        })
        .collect();
    if more > 0 && !shown.is_empty() {
        shown.push(format!("{more} more in `search_log`"));
    }
    (shown, more == 0)
}

fn last_phase(s: &Snapshot, chronicle: &Chronicle, room: Room, cut: &mut Cut) -> Option<Value> {
    let phase = endings::last_phase(chronicle, s)?;
    let running = phase.running;
    let missions = phase.endings.iter();
    let missions: Vec<String> = missions
        .map(|ending| {
            let (line, is_cut) = ending.within(room.mission, running);
            cut.missions |= is_cut;
            line
        })
        .collect();
    let mut shown = json!({ "began": phase.date });
    if !missions.is_empty() {
        shown["missions"] = json!(missions);
    }
    if let Some(paid) = &phase.paid {
        shown["paid"] = json!(paid);
    }
    if !phase.recorded {
        shown["plan"] = json!("Not recorded: only what the game's log tells.");
    }
    Some(shown)
}

#[cfg(test)]
mod tests;

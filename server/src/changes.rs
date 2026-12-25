//! The `changes` tool: what is different now from an earlier record of the history.
//!
//! The rules against telling too much:
//!
//! - What was not in the record and is now was "first seen", which is not the same as new.
//! - What is no longer in the snapshot was "last seen" on a date. It may still be there.
//! - Nothing is worked out across a time in which a value was hidden.
//! - No cause is given, except what the game's own logs say.
//! - No number by which the game or the history finds a thing is in an answer.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use chrono::NaiveDate;
use rmcp::model::JsonObject;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::campaign::find_faction;
use crate::contract::{Nation, Snapshot};
use crate::control_points::is_mine;
use crate::endings;
use crate::events;
use crate::history::book::Chronicle;
use crate::history::{Content, Past, State, record};
use crate::ledger;
use crate::names::fold;
use crate::query::rounded;
use crate::target;

pub(crate) const DESCRIPTION: &str = "What changed since an earlier date: control points, habs, fleets, stocks and mission control \
    of each faction, global techs, councilors, public opinion, the game's log, and how your \
    missions ended, with their chance. From this server's own history: `gaps` lists times without one, and `from` is \
    the date of the record that it compares with the present. `first_seen` is not the same as \
    new, and `last_seen` not the same as gone. Who caused a change is told only where the game's \
    log says it. \
    Only what your faction can see.";

/// Characters of JSON for the lines. With the rest, an answer stays under 6,000.
const LENGTH: usize = 5200;

/// Of these, what opinion has for sure: the largest falls. The rest of it takes what is left.
const OPINION_FIRST: usize = 600;

/// Longer times without a record are named.
const GAP_DAYS: i64 = 3;
const MOST_GAPS: usize = 5;

const KINDS: [&str; 7] = [
    "points",
    "opinion",
    "space",
    "stocks",
    "research",
    "councilors",
    "missions",
];

/// The groups of an answer in the order in which they get room, each with its kind.
const GROUPS: [(&str, &str); 17] = [
    ("you_lost", "points"),
    ("you_gained", "points"),
    ("your_missions", "missions"),
    ("space", "space"),
    ("executives", "points"),
    ("newly_disabled", "points"),
    ("points", "points"),
    ("stocks", "stocks"),
    ("opinion", "opinion"),
    ("wars_and_nations", "points"),
    ("research", "research"),
    ("councilors", "councilors"),
    ("aliens", "space"),
    ("game_log", "missions"),
    ("payments", "stocks"),
    ("defended", "points"),
    ("details", "points"),
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Question {
    since: Option<String>,
    faction: Option<String>,
    nation: Option<String>,
    #[serde(default)]
    kinds: Vec<String>,
    #[serde(default)]
    detail: bool,
}

pub(crate) fn schema() -> JsonObject {
    let schema = json!({
        "type": "object",
        "properties": {
            "since": {
                "type": "string",
                "description": "A game date such as \"2027-01-25\", or `last_phase` (default).",
            },
            "faction": {
                "type": "string",
                "description": "Only what concerns this one.",
            },
            "nation": {
                "type": "string",
                "description": "Only this one, small things included.",
            },
            "kinds": {
                "type": "array",
                "items": { "type": "string", "enum": KINDS },
                "description": "All if left out.",
            },
            "detail": {
                "type": "boolean",
                "description": "Also defended points, modules by name, moves of fleets, armies, \
                    unrest, opinion in every nation.",
            },
        },
        "required": [],
        "additionalProperties": false,
    });
    schema.as_object().cloned().unwrap_or_default()
}

/// One change, with the factions that it concerns.
struct Line {
    group: &'static str,
    factions: Vec<String>,
    /// The one nation that it is about.
    nation: Option<String>,
    /// How large the change is, to put the largest first among equals.
    size: i64,
    text: String,
}

struct Since {
    date: NaiveDate,
    session: String,
    state: State,
    /// The stocks of the last day up to `date`, or of the first after it.
    stocks: Option<(NaiveDate, State)>,
    /// The number of the record, so that those after it can be told.
    index: usize,
}

/// What is known about the time from `Since` to now.
#[derive(Default)]
struct Between {
    records: usize,
    days: BTreeSet<NaiveDate>,
    /// Things that were visible at the start and then not in every record.
    interrupted: HashSet<Thing>,
    /// Fields of things, which were hidden for a while.
    hidden_fields: HashSet<(Thing, String)>,
    /// The names of the alien factions.
    aliens: HashSet<String>,
    /// Things that were visible in a record before the start.
    seen_before: HashSet<Thing>,
    first_seen: BTreeMap<Thing, NaiveDate>,
    /// As they were then.
    last_seen: BTreeMap<Thing, (NaiveDate, Value)>,
    /// Faction and value of stocks that were hidden for a while.
    hidden_stocks: HashSet<(String, String)>,
    log: Vec<Value>,
    /// By nation, the first opinion since when it was in every record.
    opinions: BTreeMap<String, (NaiveDate, Value)>,
    /// The first record with any opinion.
    opinions_from: Option<NaiveDate>,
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

    /// `before`: the record is from before the start. The last of those counts only if the
    /// record at the start has no opinions.
    fn notice_opinions(&mut self, date: NaiveDate, state: &State, before: bool, first: bool) {
        let now = section(state, "opinions");
        // By an older server, which can run beside this one on the same history. It says nothing
        // about opinion, not that it was hidden.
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
type Thing = (&'static str, String);

const SEEN: [&str; 4] = ["habs", "fleets", "councilors", "alien_sites"];

pub(crate) fn changes(
    s: &Snapshot,
    given: &JsonObject,
    past: Result<Past, String>,
    problem: Option<String>,
    goals: &[String],
    chronicle: &Chronicle,
) -> Result<Value, String> {
    let question = parse(given)?;
    let nation = question.nation.as_deref();
    let nation = nation.map(|name| target::resolve_nation(s, name));
    let nation = nation.transpose()?;
    let faction = question.faction.as_deref();
    let faction = faction.map(|name| find_faction(s, name)).transpose()?;
    let since = match question.since.as_deref().map(str::trim) {
        None | Some("" | "last_phase") => None,
        Some(date) => Some(date.parse::<NaiveDate>().map_err(|_| {
            format!(
                "`since` must be a date such as \"2027-01-25\", or `last_phase`, not \"{date}\"."
            )
        })?),
    };
    if let Some(date) = since.filter(|date| *date > s.game_date) {
        return Err(format!(
            "`since` is {date}, but the game is at {}.",
            s.game_date
        ));
    }
    let past = match past {
        Ok(past) => past,
        Err(why) => {
            return Ok(json!({
                "changes": "not known",
                "why": why,
                "instead": "`search_log` has what the game itself still remembers.",
            }));
        }
    };
    let snapshot = serde_json::to_value(s).map_err(|error| error.to_string())?;
    let now = record::state(&snapshot);
    let stocks_now = record::stocks(&snapshot);
    let base = start(&past, s, since)?;
    let mut between = between(&past, &base, &now, &stocks_now)?;
    between.log.extend(past.new_log_entries(s));

    let aliens = s.factions.iter().filter(|faction| faction.is_alien);
    between.aliens = aliens.map(|faction| faction.name.clone()).collect();

    let mut lines = Lines::default();
    let me = s.player_faction.name.as_str();
    points(&mut lines, &base.state, &now, me);
    opinions(&mut lines, &base, &now, &between, me);
    things(&mut lines, &base, &now, &between, s.game_date);
    if let Some((_, then)) = &base.stocks {
        stocks(&mut lines, then, &stocks_now, &between, me);
    }
    research(&mut lines, &base.state, &now);
    // The mod's own log has more than the game's lists.
    let later = chronicle
        .entries
        .iter()
        .filter(|told| told.date > base.date);
    let later = later.map(|told| {
        // The text of a trade does not begin with its date.
        let text = match &told.trade {
            Some(trade) => format!("{}: {}", told.date, trade.text()),
            None => told.text.clone(),
        };
        json!({ "date": told.date, "text": text })
    });
    between.log.extend(later);
    let ended = your_missions(&mut lines, s, chronicle, base.date);
    // The newest first, as in the other tools.
    between
        .log
        .sort_by(|a, b| b["date"].as_str().cmp(&a["date"].as_str()));
    let mut told = HashSet::new();
    for entry in &between.log {
        let text = entry["text"].as_str().unwrap_or_default();
        // A line can be in the log of missions and among the events.
        if !events::says_nothing(text) && !ended.contains(text) && told.insert(text) {
            lines.add("game_log", &[], text.to_string());
        }
    }

    let paid = chronicle.payments.iter().filter(|row| row.date > base.date);
    for text in ledger::sums(paid) {
        lines.add("payments", &[me], text);
    }

    let mut lines = lines.0;
    let nations: Vec<&str> = s.nations.iter().map(|n| n.name.as_str()).collect();
    let about = nation.map(|nation| About::new(&nation.name, &nations));
    let kinds = &question.kinds;
    lines.retain(|line| {
        let kind = GROUPS.iter().find(|(group, _)| *group == line.group);
        let kind = kind.map_or("", |(_, kind)| kind);
        let small = matches!(line.group, "defended" | "details");
        let of_faction = faction.is_none_or(|faction| {
            line.factions.contains(&faction.name) || line.text.contains(&faction.name)
        });
        let of_nation = nation.is_none_or(|nation| match &line.nation {
            Some(name) => *name == nation.name,
            None => about.as_ref().is_some_and(|about| about.is_in(&line.text)),
        });
        (kinds.is_empty() || kinds.iter().any(|k| k == kind))
            && of_faction
            && of_nation
            && (question.detail || nation.is_some() || !small)
    });
    let order = Order::new(s, goals);
    lines.sort_by_cached_key(|line| {
        let nation = line.nation.as_deref();
        (
            nation.map_or(0, |name| match line.group {
                "opinion" => order.of_opinion(name),
                _ => order.of(name),
            }),
            std::cmp::Reverse(line.size),
        )
    });
    // Everywhere else it moves too, and nobody asked.
    let mut elsewhere = 0;
    if !question.detail && nation.is_none() {
        let before = lines.len();
        lines.retain(|line| {
            let name = line.nation.as_deref().unwrap_or_default();
            line.group != "opinion" || order.of(name) < Order::ELSEWHERE
        });
        elsewhere = before - lines.len();
    }
    let mut answer = json!({
        "from": base.date,
        "to": s.game_date,
        "records_between": between.records,
    });
    write(&mut answer, &lines, elsewhere, &order);
    if answer.get("game_log").is_some() || answer["not_shown"].get("game_log").is_some() {
        answer["game_log_more"] = json!(events::REPORTS);
    }
    let gaps = gaps(&between.days, &base, s.game_date);
    if !gaps.is_empty() {
        answer["gaps"] = json!(gaps);
    }
    let mut notes = vec![
        "Between two records something can have changed and changed back.".to_string(),
        "Who disabled or took a point is known only if `game_log` says so.".to_string(),
    ];
    if let Some(date) = since.filter(|date| *date < base.date) {
        notes.push(format!(
            "There is no record from {date} or before, so this starts later."
        ));
    }
    if let Some((date, _)) = &base.stocks
        && *date != base.date
    {
        notes.push(format!("Stocks are compared with those of {date}."));
    }
    if (question.detail || nation.is_some()) && section(&base.state, "society").is_empty() {
        let date = base.date;
        notes.push(format!(
            "The history of {date} does not have cohesion and research, so their changes are not known."
        ));
    }
    match between.opinions_from {
        None => notes.push("The history has no opinion of factions yet.".to_string()),
        Some(date) if date > base.date => notes.push(format!(
            "The opinion of factions is in the history from {date} on."
        )),
        Some(_) => {}
    }
    notes.extend(past.about_loads(base.date, &base.session));
    notes.extend(past.about_the_start());
    let unread = record::left_out(&s.errors);
    if !unread.is_empty() {
        notes.push(format!(
            "The mod left out a {} this time (see `errors`), so one that is missing here may only \
             be unread.",
            unread.join(" and a ")
        ));
    }
    if past.damaged() > 0 {
        notes.push("A part of the history is damaged and was left out.".to_string());
    }
    notes.extend(problem);
    answer["notes"] = json!(notes);
    Ok(answer)
}

/// How each mission of the phases since `from` ended, the newest phase first. Gives the game's
/// lines on that, which need not be told twice.
fn your_missions<'a>(
    lines: &mut Lines,
    s: &Snapshot,
    chronicle: &'a Chronicle,
    from: NaiveDate,
) -> HashSet<&'a str> {
    let mut ended = HashSet::new();
    let results = endings::Results::of(chronicle);
    for date in chronicle.phase_days.range(from..).rev() {
        // The missions of the phase that is open now are not decided yet.
        let phase = results.of_phase(s, *date);
        if s.mission_phase_active && phase.running {
            continue;
        }
        for ending in &phase.endings {
            let text = format!("{date}, {}", ending.text(phase.running));
            lines.add("your_missions", &[&s.player_faction.name], text);
            ended.extend(ending.result.map(|told| told.text.as_str()));
        }
        if let Some(paid) = &phase.paid {
            let text = format!("{date}, {paid}");
            lines.add("your_missions", &[&s.player_faction.name], text);
        }
    }
    ended
}

fn parse(given: &JsonObject) -> Result<Question, String> {
    // Some clients send null for what they leave out.
    let given: JsonObject = given
        .iter()
        .filter(|(_, value)| !value.is_null())
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    let question: Question = serde_json::from_value(given.into()).map_err(|error| {
        format!(
            "{error}. `changes` takes `since`, `faction`, `nation`, `kinds` (a list) and `detail`."
        )
    })?;
    match question
        .kinds
        .iter()
        .find(|kind| !KINDS.contains(&kind.as_str()))
    {
        Some(kind) => Err(format!(
            "`kinds` has no \"{kind}\". It can have {}.",
            KINDS.join(", ")
        )),
        None => Ok(question),
    }
}

/// The record to compare with: the last one up to `since`, or else the start of the last
/// mission phase that is over.
fn start(past: &Past, s: &Snapshot, since: Option<NaiveDate>) -> Result<Since, String> {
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

fn between(past: &Past, base: &Since, now: &State, stocks_now: &State) -> Result<Between, String> {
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

/// Everything in `state` that can come into view and leave it.
fn all_seen(state: &State) -> impl Iterator<Item = (Thing, &Value)> {
    SEEN.iter().flat_map(move |name| {
        let records = section(state, name).iter();
        records.map(move |(key, record)| ((*name, key.clone()), record))
    })
}

fn gaps(days: &BTreeSet<NaiveDate>, base: &Since, today: NaiveDate) -> Vec<String> {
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

/// Which nations matter most to the player: those of open goals, then those where they hold a
/// point or have a mission.
struct Order {
    points: BTreeSet<String>,
    goals: BTreeSet<String>,
    held: BTreeSet<String>,
}

impl Order {
    const ELSEWHERE: u8 = 2;

    fn new(s: &Snapshot, goals: &[String]) -> Self {
        let names = |of: &dyn Fn(&Nation) -> bool| -> BTreeSet<String> {
            let nations = s.nations.iter().filter(|n| of(n));
            nations.map(|n| n.name.clone()).collect()
        };
        let mine = s.councilors.iter().filter(|c| c.is_mine);
        let targets: Vec<&str> = mine.filter_map(|c| c.mission_target.as_deref()).collect();
        Self {
            points: names(&|n| n.control_points.iter().any(|p| is_mine(s, p))),
            goals: names(&|n| goals.iter().any(|goal| mentions(goal, &n.name))),
            held: names(&|n| {
                n.control_points.iter().any(|p| is_mine(s, p))
                    || targets.iter().any(|target| mentions(target, &n.name))
            }),
        }
    }

    fn of(&self, nation: &str) -> u8 {
        match () {
            () if self.goals.contains(nation) => 0,
            () if self.held.contains(nation) => 1,
            () => Self::ELSEWHERE,
        }
    }

    /// For opinion: where the player loses it, they lose their points next.
    fn of_opinion(&self, nation: &str) -> u8 {
        match self.points.contains(nation) {
            true => 0,
            false => self.of(nation) + 1,
        }
    }
}

/// Whether `text` has the name of a nation as whole words, or its initials, as "USA".
pub(crate) fn mentions(text: &str, name: &str) -> bool {
    let whole = |text: &str, part: &str| {
        text.match_indices(part).any(|(i, _)| {
            let before = text[..i].chars().next_back();
            let after = text[i + part.len()..].chars().next();
            ![before, after]
                .iter()
                .flatten()
                .any(|c| c.is_alphanumeric())
        })
    };
    let initials: String = name.chars().filter(|c| c.is_uppercase()).collect();
    whole(&fold(text), &fold(name)) || initials.chars().count() > 1 && whole(text, &initials)
}

/// Tells whether a text is about a nation, and not only about one of `all` whose name has its.
pub(crate) struct About<'a> {
    name: &'a str,
    longer: Vec<&'a str>,
}

impl<'a> About<'a> {
    pub fn new(name: &'a str, all: &[&'a str]) -> Self {
        let longer = all.iter().copied();
        let longer = longer.filter(|other| *other != name && mentions(other, name));
        Self {
            name,
            longer: longer.collect(),
        }
    }

    pub fn is_in(&self, text: &str) -> bool {
        let longer = self.longer.iter();
        let text = longer.fold(text.to_string(), |text, other| text.replace(other, ""));
        mentions(&text, self.name)
    }
}

/// Public opinion of each faction, with what it was.
fn opinions(lines: &mut Lines, base: &Since, now: &State, between: &Between, me: &str) {
    let nations = section(now, "nations");
    for (key, new) in section(now, "opinions") {
        let Some((date, old)) = between.opinions.get(key) else {
            continue;
        };
        let percent = |opinion: &Value, faction: &str| opinion[faction].as_i64().unwrap_or(0);
        let factions: BTreeSet<&String> = [old, new]
            .into_iter()
            .filter_map(Value::as_object)
            .flat_map(Map::keys)
            .collect();
        let mut moved: Vec<(&str, i64, i64)> = factions
            .into_iter()
            .map(|f| (f.as_str(), percent(old, f), percent(new, f)))
            .filter(|(_, old, new)| old != new)
            .collect();
        moved.sort_by_key(|(_, old, new)| std::cmp::Reverse((new - old).abs()));
        let Some((_, from, to)) = moved.first() else {
            continue;
        };
        let fall = percent(old, me) - percent(new, me);
        let size = (to - from).abs() + 1000 * fall.max(0);
        let since = match *date == base.date {
            true => String::new(),
            false => format!(", from {date}"),
        };
        let name = text(&nations[key], "name");
        let parts = moved
            .iter()
            .map(|(f, old, new)| format!("{f} {old}% to {new}%"));
        let parts = parts.collect::<Vec<_>>().join(", ");
        lines.0.push(Line {
            group: "opinion",
            factions: moved.iter().map(|(f, _, _)| (*f).to_string()).collect(),
            nation: Some(name.to_string()),
            size,
            text: format!("{name}{since}: {parts}"),
        });
    }
}

/// Puts the lines in their groups while there is room, and counts the rest. `elsewhere`:
/// nations whose opinion is not among the lines.
fn write(answer: &mut Value, lines: &[Line], elsewhere: usize, order: &Order) {
    let length = |line: &Line| json!(line.text).to_string().chars().count() + 1;
    // After months, the points alone can fill an answer. The stocks of all factions are a few
    // lines, and the largest falls of opinion where the player has points must be seen.
    let stocks = lines.iter().filter(|line| line.group == "stocks");
    let mut for_stocks = stocks.map(length).sum::<usize>().min(LENGTH / 4);
    let first = lines.iter().filter(|line| {
        let name = line.nation.as_deref().unwrap_or_default();
        line.group == "opinion" && order.points.contains(name)
    });
    let mut for_opinion = first.map(length).sum::<usize>().min(OPINION_FIRST);
    let mut left = LENGTH - for_stocks - for_opinion;
    let mut not_shown = Map::new();
    for (group, _) in GROUPS {
        let all: Vec<&Line> = lines.iter().filter(|line| line.group == group).collect();
        let mut shown = Vec::new();
        match group {
            "stocks" => left += std::mem::take(&mut for_stocks),
            "opinion" => left += std::mem::take(&mut for_opinion),
            _ => {}
        }
        for line in &all {
            let length = length(line);
            if length > left {
                break;
            }
            left -= length;
            shown.push(line.text.as_str());
        }
        let more = all.len() - shown.len() + if group == "opinion" { elsewhere } else { 0 };
        if !shown.is_empty() {
            answer[group] = json!(shown);
        }
        if more > 0 {
            not_shown.insert(group.to_string(), json!(more));
        }
    }
    if lines.is_empty() {
        answer["changes"] = json!("None that were asked for.");
    }
    if !not_shown.is_empty() {
        answer["not_shown"] = not_shown.into();
        answer["to_see_them"] = json!(
            "Ask with `nation`, `kinds` or `faction`, with `detail` for opinion everywhere, or for a later `since`."
        );
    }
}

/// The records of `section`, or none.
pub(crate) fn section<'a>(state: &'a State, section: &str) -> &'a Map<String, Value> {
    static NONE: std::sync::LazyLock<Map<String, Value>> = std::sync::LazyLock::new(Map::new);
    state
        .get(section)
        .and_then(Value::as_object)
        .unwrap_or(&NONE)
}

pub(crate) fn text<'a>(record: &'a Value, field: &str) -> &'a str {
    record[field].as_str().unwrap_or_default()
}

pub(crate) fn owner(record: &Value) -> &str {
    record["owner"].as_str().unwrap_or("nobody")
}

pub(crate) fn list(record: &Value, field: &str) -> Vec<String> {
    let items = record[field].as_array().into_iter().flatten();
    items
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}

fn is_hidden(record: &Value, field: &str) -> bool {
    list(record, "hidden").iter().any(|hidden| hidden == field)
}

/// The second is the nation that the lines added now are about.
#[derive(Default)]
struct Lines(Vec<Line>, Option<String>);

impl Lines {
    fn add(&mut self, group: &'static str, factions: &[&str], text: String) {
        let factions = factions.iter().map(|name| (*name).to_string()).collect();
        self.0.push(Line {
            group,
            factions,
            nation: self.1.clone(),
            size: 0,
            text,
        });
    }
}

fn points<'a>(lines: &mut Lines, then: &'a State, now: &'a State, me: &str) {
    // Older records have only the player's opinion, to the nearest 5%.
    let own_opinion = section(then, "opinions").is_empty();
    // By owner: the nations in which points were disabled.
    let mut disabled: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let (before, after) = (section(then, "society"), section(now, "society"));
    let (then, now) = (section(then, "nations"), section(now, "nations"));
    for (key, new) in now {
        let name = text(new, "name");
        lines.1 = Some(name.to_string());
        let Some(old) = then.get(key) else {
            let text = format!("{name}: not in the list of nations before");
            lines.add("wars_and_nations", &[], text);
            continue;
        };
        nation(lines, name, old, new, me);
        for (field, label) in [
            ("cohesion", "cohesion"),
            ("research_month", "Research a month"),
        ] {
            let of = |nation: Option<&'a Value>| nation.map_or(&Value::Null, |n| &n[field]);
            let (from, to) = (of(before.get(key)), of(after.get(key)));
            // A history of an older version does not have them.
            if from != to && from.is_number() && to.is_number() {
                let mine = new["points"].as_array().into_iter().flatten();
                let owners: BTreeSet<&str> = mine.map(owner).collect();
                let owners: Vec<&str> = owners.into_iter().collect();
                lines.add(
                    "details",
                    &owners,
                    format!("{name}: {label} {from} to {to}"),
                );
            }
        }
        if own_opinion && old["my_opinion"] != new["my_opinion"] {
            let (from, to) = (&old["my_opinion"], &new["my_opinion"]);
            let text = format!("{name}: opinion of you about {from} to {to}");
            lines.add("details", &[me], text);
        }
        for (owner, what) in newly_disabled(name, old, new) {
            disabled.entry(owner).or_default().push(what);
        }
    }
    lines.1 = None;
    for (key, old) in then {
        if !now.contains_key(key) {
            let text = format!("{}: not in the list of nations any more", text(old, "name"));
            lines.add("wars_and_nations", &[], text);
        }
    }
    for (faction, nations) in disabled {
        let text = format!("{faction}: {}", nations.join(", "));
        lines.add("newly_disabled", &[&faction], text);
    }
}

/// The control points of both moments side by side, or `None` if they are not the same ones.
pub(crate) fn pairs<'a>(old: &'a Value, new: &'a Value) -> Option<Vec<(&'a Value, &'a Value)>> {
    let (old, new) = (old["points"].as_array()?, new["points"].as_array()?);
    let pairs: Vec<_> = old.iter().zip(new).collect();
    let same = old.len() == new.len() && pairs.iter().all(|(a, b)| a["type"] == b["type"]);
    same.then_some(pairs)
}

fn newly_disabled(name: &str, old: &Value, new: &Value) -> Vec<(String, String)> {
    let mut count: BTreeMap<&str, (usize, bool)> = BTreeMap::new();
    for (a, b) in pairs(old, new).unwrap_or_default() {
        if b["benefits_disabled"] == true && a["benefits_disabled"] != true {
            let (points, executive) = count.entry(owner(b)).or_default();
            *points += 1;
            *executive |= b["executive"] == true;
        }
    }
    let describe = |(owner, (points, executive)): (&str, (usize, bool))| {
        let what = match (points, executive) {
            (1, false) => name.to_string(),
            (1, true) => format!("{name} (executive)"),
            (points, false) => format!("{name} ({points})"),
            (points, true) => format!("{name} ({points}, executive)"),
        };
        (owner.to_string(), what)
    };
    count.into_iter().map(describe).collect()
}

fn nation(lines: &mut Lines, name: &str, old: &Value, new: &Value, me: &str) {
    let same = pairs(old, new);
    if same.is_none() {
        let text = format!("{name}: it has other control points than before, so none is compared");
        lines.add("wars_and_nations", &[], text);
    }
    for (a, b) in same.unwrap_or_default() {
        let kind = text(b, "type");
        let (from, to) = (owner(a), owner(b));
        let was_disabled = a["benefits_disabled"] == true;
        if from != to {
            let executive = b["executive"] == true;
            let executive_note = if executive && kind != "Executive" {
                " (executive)"
            } else {
                ""
            };
            let point = format!("{name}, {kind}{executive_note}");
            let before = if was_disabled { " (was disabled)" } else { "" };
            let both = [from, to];
            if from == me {
                lines.add("you_lost", &both, format!("{point}: to {to}{before}"));
            } else if to == me {
                lines.add("you_gained", &both, format!("{point}: from {from}{before}"));
            } else {
                let group = if executive { "executives" } else { "points" };
                lines.add(group, &both, format!("{point}: {from} to {to}{before}"));
            }
            continue;
        }
        let point = format!("{name}, {kind} of {to}");
        if was_disabled && b["benefits_disabled"] != true {
            lines.add("details", &[to], format!("{point}: not disabled any more"));
        }
        if (a["defended"] == true) != (b["defended"] == true) {
            let now = if b["defended"] == true {
                "defended now"
            } else {
                "not defended any more"
            };
            lines.add("defended", &[to], format!("{point}: {now}"));
        }
    }
    for (field, came, went) in [
        ("wars", "at war with", "not at war any more with"),
        ("allies", "allied with", "not allied any more with"),
    ] {
        let (before, now) = (list(old, field), list(new, field));
        let not_in = |a: &[String], b: &[String]| -> Vec<String> {
            a.iter().filter(|name| !b.contains(name)).cloned().collect()
        };
        for (label, names) in [(came, not_in(&now, &before)), (went, not_in(&before, &now))] {
            if !names.is_empty() {
                let text = format!("{name}: {label} {}", names.join(", "));
                lines.add("wars_and_nations", &[], text);
            }
        }
    }
    for (field, label) in [
        ("mission_control", "mission control"),
        ("boost_month", "Boost a month"),
        ("armies", "armies"),
        ("nuclear_weapons", "nuclear weapons"),
        ("unrest", "unrest"),
    ] {
        if old[field] != new[field] {
            let text = format!("{name}: {label} {} to {}", old[field], new[field]);
            let mine = new["points"].as_array().into_iter().flatten();
            let owners: BTreeSet<&str> = mine.map(owner).collect();
            let owners: Vec<&str> = owners.into_iter().collect();
            lines.add("details", &owners, text);
        }
    }
}

/// Habs, fleets, councilors and alien sites, which can come into view and leave it.
fn things(lines: &mut Lines, base: &Since, now: &State, between: &Between, today: NaiveDate) {
    let group_of = |section: &str, faction: &str| match section {
        "councilors" => "councilors",
        "habs" | "fleets" if !between.aliens.contains(faction) => "space",
        _ => "aliens",
    };
    // The snapshot does not say whose a site is, but only the aliens have them.
    let alien = between.aliens.iter().next().map_or("", String::as_str);
    let faction_of = |section: &str, record: &'_ Value| match section {
        "alien_sites" => alien.to_string(),
        _ => text(record, "faction").to_string(),
    };
    for (thing, new) in all_seen(now) {
        let (name, key) = &thing;
        let faction = &*faction_of(name, new);
        let group = group_of(name, faction);
        let described = describe(name, new);
        match section(&base.state, name).get(key) {
            Some(old) if !between.interrupted.contains(&thing) => {
                moved(lines, &thing, group, old, new, between);
            }
            // What it did in the meantime is not known.
            None if !between.seen_before.contains(&thing) => {
                let first = between.first_seen.get(&thing).unwrap_or(&today);
                lines.add(
                    group,
                    &[faction],
                    format!("first seen {first}: {described}"),
                );
            }
            _ => lines.add(group, &[faction], format!("visible again: {described}")),
        }
    }
    for (thing, (last, old)) in &between.last_seen {
        let (name, key) = thing;
        // Those that were out of view already at the start are no change.
        if section(now, name).contains_key(key) || *last < base.date {
            continue;
        }
        let faction = &*faction_of(name, old);
        let text = format!("last seen {last}, not visible now: {}", describe(name, old));
        lines.add(group_of(name, faction), &[faction], text);
    }
}

fn describe(section: &str, record: &Value) -> String {
    let name = text(record, "name");
    let faction = match text(record, "faction") {
        "" if is_hidden(record, "faction") => "faction not known",
        "" => "no faction",
        faction => faction,
    };
    let place = match text(record, "location") {
        "" if is_hidden(record, "location") => "place not known".to_string(),
        "" => "in transit".to_string(),
        place => format!("at {place}"),
    };
    match section {
        "habs" => {
            let modules = record["under_construction"].as_array();
            let modules = modules.map_or(0, Vec::len);
            let building = match modules {
                0 => String::new(),
                1 => ", 1 module being built".to_string(),
                count => format!(", {count} modules being built"),
            };
            let kind = text(record, "type").to_lowercase();
            format!("{name}, {kind} of {faction}, {place}{building}")
        }
        "fleets" => {
            let to = match text(record, "destination") {
                "" => String::new(),
                to => format!(" to {to}"),
            };
            format!("{name}, fleet of {faction}, {place}{to}")
        }
        "councilors" => format!("{name} ({faction}), {place}"),
        _ => format!("{} in {}", text(record, "kind"), text(record, "region")),
    }
}

/// What a hab began to build, finished and gave up. Another date for the same module is left
/// out: only the module and not which of two alike is known.
fn building(old: &Value, new: &Value) -> String {
    let field = "under_construction";
    let mut ended: Vec<&Value> = old[field].as_array().into_iter().flatten().collect();
    let mut begun = Vec::new();
    for module in new[field].as_array().into_iter().flatten() {
        match ended
            .iter()
            .position(|other| other["module"] == module["module"])
        {
            Some(i) => {
                ended.remove(i);
            }
            None => begun.push(record::building(module)),
        }
    }
    let count =
        |hab: &Value, module: &str| list(hab, "modules").iter().filter(|m| *m == module).count();
    let ended = ended.iter().map(|module| text(module, "module"));
    let (finished, gone): (Vec<&str>, Vec<&str>) =
        ended.partition(|module| count(new, module) >= count(old, module));
    let parts = [
        ("building", begun.join(", ")),
        ("finished", finished.join(", ")),
        ("no longer building", gone.join(", ")),
    ];
    let parts = parts.iter().filter(|(_, modules)| !modules.is_empty());
    let parts: Vec<String> = parts
        .map(|(what, modules)| format!("{what} {modules}"))
        .collect();
    parts.join(", ")
}

/// What is different about something that was visible all the time.
fn moved(
    lines: &mut Lines,
    thing: &Thing,
    group: &'static str,
    old: &Value,
    new: &Value,
    between: &Between,
) {
    let section = thing.0;
    let name = text(new, "name");
    let (from, to) = (text(old, "faction"), text(new, "faction"));
    let differs = |field: &str| {
        let hidden = is_hidden(old, field)
            || between
                .hidden_fields
                .contains(&(thing.clone(), field.to_string()));
        !hidden && old[field] != new[field]
    };
    if differs("faction") {
        let or_nobody = |name: &str| {
            if name.is_empty() {
                "nobody".to_string()
            } else {
                name.to_string()
            }
        };
        let text = format!("{name}: {} to {}", or_nobody(from), or_nobody(to));
        lines.add(group, &[from, to], text);
    }
    if section == "habs" {
        if differs("tier") {
            let text = format!("{name} ({to}): tier {} to {}", old["tier"], new["tier"]);
            lines.add(group, &[to], text);
        }
        if differs("modules") {
            let (before, now) = (list(old, "modules"), list(new, "modules"));
            let text = format!("{name} ({to}): {} to {} modules", before.len(), now.len());
            lines.add(group, &[to], text);
            let mut left = before;
            let mut came = Vec::new();
            for module in now {
                match left.iter().position(|other| *other == module) {
                    Some(i) => {
                        left.remove(i);
                    }
                    None => came.push(module),
                }
            }
            for (label, modules) in [("new modules", came), ("without", left)] {
                if !modules.is_empty() {
                    lines.add(
                        "details",
                        &[to],
                        format!("{name}: {label} {}", modules.join(", ")),
                    );
                }
            }
        }
        if differs("under_construction") {
            let text = building(old, new);
            if !text.is_empty() {
                lines.add(group, &[to], format!("{name} ({to}): {text}"));
            }
        }
    } else if section != "alien_sites" && (differs("location") || differs("destination")) {
        let group = if section == "fleets" && group == "space" {
            "details"
        } else {
            group
        };
        let before = describe(section, old);
        let before = before.rsplit_once(", ").map_or("", |(_, place)| place);
        let text = format!("{}, before {before}", describe(section, new));
        lines.add(group, &[to], text);
    }
}

fn stocks(lines: &mut Lines, then: &State, now: &State, between: &Between, me: &str) {
    let mut factions: Vec<&String> = now.keys().collect();
    factions.sort_by_key(|name| *name != me);
    let labels = record::RESOURCES.map(|name| (name, name));
    let mission_control = [
        ("mission_control_used", "mission control in use"),
        ("mission_control_capacity", "mission control capacity"),
    ];
    for faction in factions {
        let (old, new) = (&then[faction.as_str()], &now[faction.as_str()]);
        let mut parts = Vec::new();
        for (field, label) in labels.iter().chain(&mission_control) {
            let hidden = between
                .hidden_stocks
                .contains(&(faction.clone(), (*field).to_string()));
            match (old[*field].as_f64(), new[*field].as_f64()) {
                (Some(old), Some(new)) if !hidden => {
                    if old != new {
                        parts.push(format!("{label} {} to {}", rounded(old), rounded(new)));
                    }
                }
                (Some(_), Some(new)) => {
                    parts.push(format!("{label} visible again, {}", rounded(new)));
                }
                (None, Some(new)) => parts.push(format!("{label} now visible, {}", rounded(new))),
                (Some(old), None) => {
                    parts.push(format!("{label} not visible now, was {}", rounded(old)));
                }
                (None, None) => {}
            }
        }
        if !parts.is_empty() {
            let text = format!("{faction}: {}", parts.join(", "));
            lines.add("stocks", &[faction], text);
        }
    }
}

fn research(lines: &mut Lines, then: &State, now: &State) {
    let finished = section(now, "finished_techs");
    let (then, now) = (section(then, "techs"), section(now, "techs"));
    let leader = |tech: &Value| match text(tech, "leader") {
        "" => "nobody leads".to_string(),
        name => format!("{name} leads"),
    };
    let points = |tech: &Value, field: &str| rounded(tech[field].as_f64().unwrap_or_default());
    for (key, new) in now {
        let name = text(new, "name");
        let cost = points(new, "cost");
        let line = match then.get(key) {
            None => format!(
                "{name}: started, {} of {cost}, {}",
                points(new, "progress"),
                leader(new)
            ),
            Some(old) if old == new => continue,
            Some(old) => {
                let led = if old["leader"] == new["leader"] {
                    leader(new)
                } else {
                    format!("{} now. Before, {}", leader(new), leader(old))
                };
                let (from, to) = (points(old, "progress"), points(new, "progress"));
                format!("{name}: {from} to {to} of {cost}, {led}")
            }
        };
        lines.add("research", &[text(new, "leader")], line);
    }
    for (key, old) in then {
        if !now.contains_key(key) {
            let how = if finished.contains_key(key) {
                "finished"
            } else {
                "not in progress any more"
            };
            let text = format!("{}: {how}. Before, {}", text(old, "name"), leader(old));
            lines.add("research", &[self::text(old, "leader")], text);
        }
    }
}

#[cfg(test)]
mod tests;

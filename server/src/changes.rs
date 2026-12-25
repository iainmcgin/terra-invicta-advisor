//! The `changes` tool: what is different now from an earlier record of the history.
//!
//! The rules against telling too much:
//!
//! - What was not in the record and is now was "first seen", which is not the same as new.
//! - What is no longer in the snapshot was "last seen" on a date. It may still be there.
//! - Nothing is worked out across a time in which a value was hidden.
//! - No cause is given, except what the game's own logs say.
//! - No number by which the game or the history finds a thing is in an answer.

use std::cmp::Reverse;
use std::collections::HashSet;

use chrono::NaiveDate;
use rmcp::model::JsonObject;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::campaign::find_faction;
use crate::contract::{Faction, Nation, Snapshot};
use crate::endings;
use crate::events;
use crate::history::book::Chronicle;
use crate::history::{Past, State, record};
use crate::ledger;
use crate::target;
pub(crate) use lines::{About, mentions};
use lines::{Line, Lines, Order, kind_of, write};
pub(crate) use nations::pairs;
use nations::{nations, opinions};
use period::{Between, Since, between, gaps, start};
use stocks::{research, stocks};
use things::things;

mod lines;
mod nations;
mod period;
mod stocks;
#[cfg(test)]
mod tests;
mod things;

pub(crate) const DESCRIPTION: &str = "What changed since an earlier date: control points, habs, fleets, stocks and mission control \
    of each faction, global techs, councilors, public opinion, the game's log, and how your \
    missions ended, with their chance. From this server's own history: `gaps` lists times without one, and `from` is \
    the date of the record that it compares with the present. `first_seen` is not the same as \
    new, and `last_seen` not the same as gone. Who caused a change is told only where the game's \
    log says it. \
    Only what your faction can see.";

const KINDS: [&str; 7] = [
    "points",
    "opinion",
    "space",
    "stocks",
    "research",
    "councilors",
    "missions",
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

impl Question {
    /// Returns the date to compare with, or `None` for the last phase.
    fn since(&self, today: NaiveDate) -> Result<Option<NaiveDate>, String> {
        let date = match self.since.as_deref().map(str::trim) {
            None | Some("" | "last_phase") => return Ok(None),
            Some(date) => date.parse::<NaiveDate>().map_err(|_| {
                format!(
                    "`since` must be a date such as \"2027-01-25\", or `last_phase`, not \"{date}\"."
                )
            })?,
        };
        if date > today {
            return Err(format!("`since` is {date}, but the game is at {today}."));
        }
        Ok(Some(date))
    }

    /// Returns whether small things are asked for, or everything about one nation.
    fn wants_details(&self) -> bool {
        self.detail || self.nation.is_some()
    }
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

/// Answers a call.
///
/// `past` is the history, or why there is none. `problem` is why it is not kept. `goals` are the
/// texts of the open goals, whose nations come first.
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
    let since = question.since(s.game_date)?;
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

    let mut lines = differences(s, &base, &now, &stocks_now, &between);
    from_the_logs(&mut lines, s, &between.log, chronicle, base.date);
    let mut lines = lines.all;
    let asked = Asked::new(s, &question, nation, faction);
    lines.retain(|line| asked.includes(line));
    let order = Order::new(s, goals);
    lines.sort_by_cached_key(|line| (order.of_line(line), Reverse(line.size)));
    // Opinion moves in every other nation too, but the call did not ask about them.
    let mut elsewhere = 0;
    if !question.wants_details() {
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
    let mut notes = about_the_period(&base, &between, since, question.wants_details());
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

/// Returns what is different in the things themselves.
fn differences(
    s: &Snapshot,
    base: &Since,
    now: &State,
    stocks_now: &State,
    between: &Between,
) -> Lines {
    let me = s.player_faction.name.as_str();
    let mut lines = Lines::default();
    nations(&mut lines, &base.state, now, me);
    opinions(&mut lines, base, now, between, me);
    things(&mut lines, base, now, between, s.game_date);
    if let Some((_, then)) = &base.stocks {
        stocks(&mut lines, then, stocks_now, between, me);
    }
    research(&mut lines, &base.state, now);
    lines
}

/// Adds how the missions ended, the game's log and the payments since `from`. `log` has the entries
/// of the records.
fn from_the_logs(
    lines: &mut Lines,
    s: &Snapshot,
    log: &[Value],
    chronicle: &Chronicle,
    from: NaiveDate,
) {
    let ended = your_missions(lines, s, chronicle, from);
    let of_records = log.iter().map(|entry| {
        let date = entry["date"].as_str().map(str::to_string);
        (date, text(entry, "text").to_string())
    });
    // The mod's own log has more than the game's lists.
    let later = chronicle.entries.iter().filter(|told| told.date > from);
    let of_the_mod = later.map(|told| {
        // The text of a trade does not begin with its date.
        let text = match &told.trade {
            Some(trade) => format!("{}: {}", told.date, trade.text()),
            None => told.text.clone(),
        };
        (Some(told.date.to_string()), text)
    });
    let mut entries: Vec<(Option<String>, String)> = of_records.chain(of_the_mod).collect();
    // The newest first, as in the other tools.
    entries.sort_by(|(a, _), (b, _)| b.cmp(a));
    let mut told = HashSet::new();
    for (_, text) in &entries {
        // A line can be in the log of missions and among the events.
        if !events::says_nothing(text) && !ended.contains(text.as_str()) && told.insert(text) {
            lines.add("game_log", &[], text.clone());
        }
    }
    let paid = chronicle.payments.iter().filter(|row| row.date > from);
    for text in ledger::sums(paid) {
        lines.add("payments", &[&s.player_faction.name], text);
    }
}

/// What the call asks for.
struct Asked<'a> {
    question: &'a Question,
    faction: Option<&'a Faction>,
    nation: Option<About<'a>>,
}

impl<'a> Asked<'a> {
    fn new(
        s: &'a Snapshot,
        question: &'a Question,
        nation: Option<&'a Nation>,
        faction: Option<&'a Faction>,
    ) -> Self {
        let nations: Vec<&str> = s.nations.iter().map(|n| n.name.as_str()).collect();
        Self {
            question,
            faction,
            nation: nation.map(|nation| About::new(&nation.name, &nations)),
        }
    }

    fn includes(&self, line: &Line) -> bool {
        let kinds = &self.question.kinds;
        let of_kind = kinds.is_empty() || kinds.iter().any(|kind| kind == kind_of(line.group));
        let of_faction = self.faction.is_none_or(|faction| {
            line.factions.contains(&faction.name) || line.text.contains(&faction.name)
        });
        let of_nation = self.nation.as_ref().is_none_or(|about| match &line.nation {
            Some(name) => name == about.name,
            None => about.is_in(&line.text),
        });
        let is_small = matches!(line.group, "defended" | "details");
        of_kind && of_faction && of_nation && (self.question.wants_details() || !is_small)
    }
}

/// Returns what a reader must know of the two moments and of the values that the history has.
fn about_the_period(
    base: &Since,
    between: &Between,
    since: Option<NaiveDate>,
    with_details: bool,
) -> Vec<String> {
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
    if with_details && section(&base.state, "society").is_empty() {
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
    notes
}

/// Adds how each mission of the phases since `from` ended, the newest phase first. Returns the
/// game's lines on that, so that they are not repeated.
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

/// Returns the records of `section`, or an empty map.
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

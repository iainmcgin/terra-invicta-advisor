//! `search_log`: everything that is known to have happened in the campaign, by words, time,
//! kind and nation.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::NaiveDate;
use rmcp::model::JsonObject;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::changes::About;
use crate::contract::Snapshot;
use crate::endings::{self, Ending, chance_in, target_in};
use crate::events;
use crate::history::book::{Chronicle, MISSION, OTHER, Told, without_date};
use crate::history::notes::Notes;
use crate::ledger::{self, Payment};
use crate::mod_version;
use crate::names::fold;
use crate::target;

pub(crate) const DESCRIPTION: &str = "What happened, newest first, all that was kept: results of your missions, crackdowns, purges, coups, control points lost and gained, \
    habs of rivals when detected (not when founded), the aliens (not proof that a mission has a target there), events with a choice, trades; also `payment` (paid and got, by day), `assigned` (your missions of a phase, \
    with spend and chance), `seen` (what differs in your priorities, orgs, projects and policies: \
    not by whose hand) and earlier notes. Look here for what was tried and why, \
    and before you advise on defence. Some news goes to every faction: read in `text` \
    whom it happened to. Do not guess a faction that it does not name. Only what your faction can see.";

/// Entries that an answer lists, if nothing else is asked for, and at most.
const LISTED: usize = 20;
const MOST: usize = 60;
/// Characters of JSON for them. With the rest, an answer stays under 8,000.
const ROOM: usize = 6600;
const SHORT_REPORT: usize = 130;

const ASSIGNED: &str = "assigned";
const SEEN: &str = "seen";
const PAYMENT: &str = "payment";
const CHOICE: &str = "choice";

const NO_REPORT: &str = "Results without `report`: the effect is not known. The target is known only where \
    the text says 'targeting ...' or `planned` has it; any other place is where the councilor was.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Question {
    containing: Option<String>,
    from: Option<String>,
    to: Option<String>,
    kind: Option<String>,
    nation: Option<String>,
    limit: Option<u64>,
    offset: Option<u64>,
}

pub(crate) fn schema() -> JsonObject {
    let schema = json!({
        "type": "object",
        "properties": {
            "containing": {
                "type": "string",
                "description": "Words that must all be there.",
            },
            "from": { "type": "string", "description": "A game date such as \"2027-03-01\"." },
            "to": { "type": "string", "description": "Both days included." },
            "kind": {
                "type": "string",
                "description": "Such as mission, assigned, seen, choice, trade, payment, purge, \
                    strategy, decision. A wrong one gets the list.",
            },
            "nation": { "type": "string", "description": "Only what names this one." },
            "limit": {
                "type": "integer",
                "minimum": 1,
                "maximum": MOST,
                "description": "20 if left out.",
            },
            "offset": { "type": "integer", "minimum": 0, "description": "Newest to pass over." },
        },
        "required": [],
        "additionalProperties": false,
    });
    schema.as_object().cloned().unwrap_or_default()
}

/// One thing that was found, whatever it comes from.
struct Row {
    date: NaiveDate,
    /// Among those of one day, the highest is the latest.
    order: u64,
    kind: String,
    text: String,
    report: Option<String>,
    /// What was planned, for the result of a mission.
    planned: Option<String>,
    /// For the result of a Contact mission: what is known of its trade.
    trade: Option<String>,
    /// For an event with a choice: what choices cost on that day.
    paid: Option<String>,
    is_result: bool,
}

/// `notes`: with those that are closed.
pub(crate) fn search_log(
    s: &Snapshot,
    given: &JsonObject,
    chronicle: &Chronicle,
    notes: Result<&Notes, &String>,
) -> Result<Value, String> {
    let question = parse(given)?;
    let from = date("from", question.from.as_deref())?;
    let to = date("to", question.to.as_deref())?;
    if let Some((from, to)) = from.zip(to).filter(|(from, to)| from > to) {
        return Err(format!("`from`, {from}, is after `to`, {to}."));
    }
    let nation = question
        .nation
        .as_deref()
        .map(|name| target::resolve_nation(s, name));
    let nation = nation.transpose()?.map(|nation| nation.name.clone());
    let nations: Vec<&str> = s.nations.iter().map(|n| n.name.as_str()).collect();
    let about = nation.as_ref().map(|name| About::new(name, &nations));
    let rows = rows(s, chronicle, notes.ok());
    let not_searched = not_searched(s, chronicle, notes);

    let kind = question
        .kind
        .as_deref()
        .map(|kind| fold(kind).replace(' ', "_"));
    let kinds: BTreeMap<&str, usize> = rows.iter().fold(BTreeMap::new(), |mut all, row| {
        *all.entry(row.kind.as_str()).or_default() += 1;
        all
    });
    if let Some(kind) = kind.as_deref()
        && !kinds.contains_key(kind)
    {
        let all: Vec<_> = kinds
            .iter()
            .map(|(kind, n)| format!("{kind} ({n})"))
            .collect();
        let mut answer = json!({
            "entries": [],
            "found": 0,
            "kinds": format!("There is nothing of kind \"{kind}\". There are: {}.", all.join(", ")),
            "known": known(chronicle, &rows),
        });
        if !not_searched.is_empty() {
            answer["notes"] = json!(not_searched);
        }
        return Ok(answer);
    }
    let words = Words::of(question.containing.as_deref().unwrap_or_default(), &nations);
    let asks_for_phases = words
        .0
        .iter()
        .any(|word| word.names.iter().any(|w| w == "assign"));
    let mut missing: Vec<bool> = vec![true; words.0.len()];
    let found: Vec<&Row> = rows
        .iter()
        .filter(|row| {
            let has = words.in_row(row);
            for (missing, has) in missing.iter_mut().zip(&has) {
                *missing &= !has;
            }
            let in_time =
                from.is_none_or(|from| row.date >= from) && to.is_none_or(|to| row.date <= to);
            let text = || {
                format!(
                    "{} {}",
                    row.text,
                    row.planned.as_deref().unwrap_or_default()
                )
            };
            let of_nation = |about: &About| {
                about.is_in(&text()) || row.report.as_deref().is_some_and(|text| about.is_in(text))
            };
            has.iter().all(|has| *has)
                && in_time
                && kind.as_deref().is_none_or(|kind| row.kind == kind)
                && about.as_ref().is_none_or(of_nation)
                // The plan and its result are one line, unless the plans are asked for.
                && (kind.is_some() || row.kind != ASSIGNED || !row.is_result)
                // One line for each day would hide the rest.
                && (kind.is_some() || row.kind != PAYMENT || !words.0.is_empty())
                && (asks_for_phases || !events::says_nothing(&row.text))
        })
        .collect();

    let limit = question
        .limit
        .map_or(LISTED, |limit| limit.clamp(1, MOST as u64) as usize);
    let offset = question.offset.unwrap_or(0).min(found.len() as u64) as usize;
    let page = &found[offset..];
    let page = &page[..page.len().min(limit)];
    let shown = |row: &Row, whole: bool| {
        let mut shown = json!({ "date": row.date, "kind": row.kind, "text": row.text });
        if let Some(planned) = row.planned.as_ref().filter(|_| row.kind != ASSIGNED) {
            shown["planned"] = json!(planned);
        }
        if let Some(trade) = &row.trade {
            shown["trade"] = json!(trade);
        }
        if let Some(paid) = &row.paid {
            shown["paid_for_choices_that_day"] = json!(paid);
        }
        if let Some(report) = &row.report {
            shown["report"] = match whole {
                true => json!(report),
                false => json!(in_a_line(report)),
            };
        }
        shown
    };
    let length = |row: &Value| row.to_string().chars().count() + 1;
    let whole: Vec<Value> = page.iter().map(|row| shown(row, true)).collect();
    let all_whole = whole.iter().map(length).sum::<usize>() <= ROOM;
    let mut left = ROOM;
    let rows_shown = whole
        .into_iter()
        .zip(page)
        .map(|(whole, row)| match all_whole {
            true => whole,
            false => shown(row, false),
        });
    let shown: Vec<Value> = rows_shown
        .take_while(|row| {
            let fits = length(row) <= left;
            left = left.saturating_sub(length(row));
            fits
        })
        .collect();

    let mut answer = json!({
        "found": found.len(),
        "known": known(chronicle, &rows),
    });
    let mut notes_on_it = Vec::new();
    let end = offset + shown.len();
    if end < found.len() {
        answer["not_listed"] = json!(format!(
            "{} older ones. Pass `offset`: {end}, or narrow the search.",
            found.len() - end
        ));
    }
    let listed = &page[..shown.len()];
    let is_cut = |row: &&Row| row.report.as_ref().is_some_and(|r| in_a_line(r) != *r);
    let cut_reports = !all_whole && listed.iter().any(is_cut);
    if listed
        .iter()
        .any(|row| row.is_result && row.report.is_none() && row.kind != ASSIGNED)
    {
        notes_on_it.push(NO_REPORT.to_string());
    }
    if cut_reports {
        notes_on_it.push(
            "Reports are cut. Ask for fewer entries (`limit`, `offset`) to have them whole.".into(),
        );
    }
    let nowhere = words
        .0
        .iter()
        .zip(&missing)
        .filter(|(_, missing)| **missing);
    let nowhere: Vec<_> = nowhere
        .map(|(word, _)| format!("\"{}\"", word.asked))
        .collect();
    if found.is_empty() && !nowhere.is_empty() {
        notes_on_it.push(format!("Nothing at any time has {}.", nowhere.join(" or ")));
    }
    if kind.is_some()
        && chronicle
            .entries
            .iter()
            .any(|told| told.id == 0 && told.kind == OTHER)
    {
        notes_on_it.push(
            "Lines that older versions recorded have no kind, except mission results: they are \
             `other`. Search those by words."
                .to_string(),
        );
    }
    notes_on_it.extend(not_searched);
    if !notes_on_it.is_empty() {
        answer["notes"] = json!(notes_on_it);
    }
    answer["entries"] = json!(shown);
    Ok(answer)
}

/// What could not be read, so that nothing found does not mean that nothing happened.
fn not_searched(
    s: &Snapshot,
    chronicle: &Chronicle,
    notes: Result<&Notes, &String>,
) -> Vec<String> {
    let mut all = Vec::new();
    if s.mission_log.is_none() || s.events.is_none() {
        let why = mod_version::why_missing(s).unwrap_or_default();
        let text = format!("What the game tells now is not known in full. {why}");
        all.push(text.trim_end().to_string());
    }
    match notes {
        Ok(notes) => {
            let why = notes.plans_problem.iter();
            all.extend(why.map(|why| format!("Not searched: {why}")));
        }
        Err(why) => all.push(format!(
            "Strategies and other notes were not searched. {why}"
        )),
    }
    all.extend(chronicle.problem.clone());
    if chronicle.damaged {
        all.push("A part of the log is damaged and was left out.".to_string());
    }
    all
}

fn parse(given: &JsonObject) -> Result<Question, String> {
    // Some clients send null for what they leave out.
    let given = given.iter().filter(|(_, value)| !value.is_null());
    let given: JsonObject = given
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    serde_json::from_value(given.into()).map_err(|error| {
        format!(
            "{error}. `search_log` takes `containing`, `from`, `to`, `kind`, `nation`, `limit` and \
             `offset` (numbers)."
        )
    })
}

fn date(name: &str, given: Option<&str>) -> Result<Option<NaiveDate>, String> {
    let given = given.map(str::trim).filter(|given| !given.is_empty());
    let parse = |given: &str| {
        given.parse().map_err(|_| {
            format!("`{name}` must be a date such as \"2027-03-01\", not \"{given}\".")
        })
    };
    given.map(parse).transpose()
}

/// Everything, newest first.
fn rows(s: &Snapshot, chronicle: &Chronicle, notes: Option<&Notes>) -> Vec<Row> {
    let days: Vec<NaiveDate> = chronicle.phases.iter().map(|phase| phase.date).collect();
    let results = endings::Results::of(chronicle);
    let overs: Vec<_> = days.iter().map(|day| results.of_phase(s, *day)).collect();
    // The plan of each result, by where the result is.
    let mut plans: HashMap<*const Told, &Ending> = HashMap::new();
    let mut rows = Vec::new();
    for over in &overs {
        for ending in over
            .endings
            .iter()
            .filter(|ending| ending.planned.is_some())
        {
            if let Some(told) = ending.result {
                plans.insert(std::ptr::from_ref(told), ending);
            }
            rows.push(Row {
                date: over.date,
                order: 0,
                kind: ASSIGNED.to_string(),
                text: ending.text(over.running),
                report: None,
                planned: None,
                paid: None,
                trade: None,
                is_result: ending.result.is_some(),
            });
        }
    }
    for told in &chronicle.entries {
        let plan = plans.get(&std::ptr::from_ref(told));
        let planned = plan.and_then(|ending| {
            let target = ending.planned?.target.clone();
            let parts = [target.unwrap_or_default(), ending.price()];
            let parts: Vec<_> = parts.into_iter().filter(|part| !part.is_empty()).collect();
            (!parts.is_empty()).then(|| parts.join(", "))
        });
        rows.push(Row {
            date: told.date,
            order: told.id + 1,
            kind: told.kind.clone(),
            text: match &told.trade {
                Some(trade) => trade.text(),
                None => told.line().to_string(),
            },
            // Some reports only repeat the line.
            report: told
                .report
                .clone()
                .filter(|report| without_date(report) != told.line()),
            planned,
            trade: results.trade(s, told),
            paid: (told.kind == CHOICE)
                .then(|| ledger::on(&chronicle.payments, told.date, ledger::EVENT_CHOICE))
                .map(ledger::in_words)
                .filter(|paid| !paid.is_empty()),
            is_result: told.kind == MISSION && endings::outcome_in(&told.text).is_some(),
        });
    }
    let mut days: BTreeMap<(NaiveDate, &str), Vec<&Payment>> = BTreeMap::new();
    for row in &chronicle.payments {
        days.entry((row.date, &row.reason)).or_default().push(row);
    }
    for ((date, reason), of_day) in days {
        rows.push(Row {
            date,
            order: 0,
            kind: PAYMENT.to_string(),
            text: format!(
                "{}: {}",
                ledger::spaced(reason),
                ledger::in_words(of_day.into_iter())
            ),
            report: None,
            planned: None,
            paid: None,
            trade: None,
            is_result: false,
        });
    }
    for seen in &chronicle.seen {
        let since = seen
            .from
            .map_or(String::new(), |from| format!("Since {from}: "));
        rows.extend(seen.changes.iter().map(|change| Row {
            date: seen.date,
            order: u64::MAX,
            kind: SEEN.to_string(),
            text: format!("{since}{change}"),
            report: None,
            planned: None,
            paid: None,
            trade: None,
            is_result: false,
        }));
    }
    for note in notes.iter().flat_map(|notes| &notes.notes) {
        let mut before = "";
        for version in &note.versions {
            let mut text = format!("Note {}, {}: ", note.number, version.state);
            // Only what is new in a later version.
            if version.text == before {
                text.push_str("the same text.");
            } else {
                text.push_str(&version.text);
            }
            if let Some(revisit) = &version.revisit {
                text.push_str(&format!(" (look again: {revisit})"));
            }
            before = &version.text;
            rows.push(Row {
                date: version.on,
                // After what the game told that day, and the newer note later.
                order: u64::MAX / 2 + note.number,
                kind: note.kind.name().to_string(),
                text,
                report: None,
                planned: None,
                paid: None,
                trade: None,
                is_result: false,
            });
        }
    }
    rows.sort_by_key(|row| std::cmp::Reverse((row.date, row.order)));
    rows
}

/// From when on the log is known, and which times have gaps.
fn known(chronicle: &Chronicle, rows: &[Row]) -> String {
    let oldest = rows.last().map(|row| row.date);
    let mut text = match (chronicle.recorded_from, oldest) {
        (Some(from), Some(oldest)) if oldest < from => {
            format!("Recorded since {from}. From {oldest} until then only what the game still had.")
        }
        (Some(from), _) => format!("Recorded since {from}."),
        (None, Some(oldest)) => format!("Only what the game still has, from {oldest} on."),
        (None, None) => "Nothing is known yet.".to_string(),
    };
    if !chronicle.gaps.is_empty() {
        const SHOWN: usize = 4;
        let gaps = chronicle.gaps.iter().rev().take(SHOWN);
        let gaps: Vec<_> = gaps.map(|(from, to)| format!("{from} to {to}")).collect();
        let more = match chronicle.gaps.len().saturating_sub(SHOWN) {
            0 => String::new(),
            more => format!(" and {more} earlier times"),
        };
        text.push_str(&format!(
            " The server did not run, so some can be missing: {}{more}.",
            gaps.join(", ")
        ));
    }
    if !chronicle.lost_with_a_load.is_empty() {
        let days = chronicle.lost_with_a_load.iter().rev().take(3);
        let days: Vec<_> = days.map(NaiveDate::to_string).collect();
        text.push_str(&format!(
            " Some lines of {} are left out: a save of that day was loaded, and the game does not \
             have them now, so perhaps they did not happen.",
            days.join(", ")
        ));
    }
    text
}

/// The start of a report, and its target, chance and roll wherever they are.
fn in_a_line(report: &str) -> String {
    if report.chars().count() <= SHORT_REPORT + 40 {
        return report.to_string();
    }
    let start: String = report.chars().take(SHORT_REPORT).collect();
    let mut line = format!("{}…", start.trim_end());
    let roll = report.split_once("Roll").map(|(_, rest)| {
        let rest = rest.trim_start_matches([':', ' ']);
        rest.split([' ', '.']).next().unwrap_or_default()
    });
    for (label, value) in [
        ("Target", target_in(report)),
        ("Success Chance", chance_in(report)),
        ("Roll", roll),
    ] {
        if let Some(value) = value.filter(|_| !start.contains(label)) {
            let percent = if label == "Success Chance" { "%" } else { "" };
            line.push_str(&format!(" {label}: {value}{percent}."));
        }
    }
    line
}

/// One word that was asked for, and what else stands for it.
struct Word {
    asked: String,
    names: HashSet<String>,
}

struct Words(Vec<Word>);

impl Words {
    fn of(asked: &str, nations: &[&str]) -> Self {
        let words = asked.split_whitespace().map(|asked| {
            let word = fold(asked);
            let word = word.trim_matches(|c: char| !c.is_alphanumeric());
            let mut names: HashSet<String> = HashSet::from([word.to_string()]);
            // The game writes "the United States of America", and the player "USA" or "US".
            for nation in nations {
                let initials: String = nation.chars().filter(|c| c.is_uppercase()).collect();
                let initials = fold(&initials);
                if initials.len() > 1 && word.len() > 1 && initials.starts_with(word) {
                    names.insert(fold(nation));
                }
            }
            match word {
                // The name of one kind of their activity does not have the word.
                "alien" | "aliens" => {
                    names.extend(["alien", "xenoforming"].map(str::to_string));
                    names.remove("aliens");
                }
                _ => {}
            }
            Word {
                asked: asked.to_string(),
                names,
            }
        });
        Self(words.filter(|word| !word.names.contains("")).collect())
    }

    /// Which of them the row has, each at the start of a word.
    fn in_row(&self, row: &Row) -> Vec<bool> {
        let parts = [
            &row.kind.replace('_', " "),
            &row.kind,
            &row.text,
            row.report.as_deref().unwrap_or_default(),
            row.planned.as_deref().unwrap_or_default(),
        ];
        let text = fold(&parts.join(" "));
        let has = |name: &String| {
            text.match_indices(name.as_str()).any(|(i, _)| {
                let before = text[..i].chars().next_back();
                before.is_none_or(|c| !c.is_alphanumeric())
            })
        };
        self.0
            .iter()
            .map(|word| word.names.iter().any(has))
            .collect()
    }
}

#[cfg(test)]
mod tests;

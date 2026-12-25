//! `search_log`: everything that is known to have happened in the campaign, by words, time,
//! kind and nation.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::NaiveDate;
use rmcp::model::JsonObject;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::changes::About;
use crate::contract::Snapshot;
use crate::endings::{self, Ending, Over, Results, chance_in, target_in};
use crate::events;
use crate::history::book::{Chronicle, MISSION, OTHER, Told, without_date};
use crate::history::notes::{Note, Notes};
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

/// The entries that an answer lists if the call does not say how many.
const LISTED: usize = 20;
/// The most entries that a call can ask for.
const MOST: usize = 60;
/// The room for the entries, in characters of JSON. With the rest, an answer stays under 8,000.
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
    /// The place among the rows of one day: the highest is the latest.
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

impl Row {
    /// Creates a row that has only a text.
    fn new(date: NaiveDate, order: u64, kind: &str, text: String) -> Self {
        Self {
            date,
            order,
            kind: kind.to_string(),
            text,
            report: None,
            planned: None,
            trade: None,
            paid: None,
            is_result: false,
        }
    }

    /// Returns the row as an answer has it. `whole` keeps all of its report.
    fn shown(&self, whole: bool) -> Value {
        let mut shown = json!({ "date": self.date, "kind": self.kind, "text": self.text });
        if let Some(planned) = self.planned.as_ref().filter(|_| self.kind != ASSIGNED) {
            shown["planned"] = json!(planned);
        }
        if let Some(trade) = &self.trade {
            shown["trade"] = json!(trade);
        }
        if let Some(paid) = &self.paid {
            shown["paid_for_choices_that_day"] = json!(paid);
        }
        if let Some(report) = &self.report {
            shown["report"] = match whole {
                true => json!(report),
                false => json!(in_a_line(report)),
            };
        }
        shown
    }
}

/// What a call asks for. `None`: any.
struct Search<'a> {
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    kind: Option<String>,
    nation: Option<About<'a>>,
    words: Words,
}

impl<'a> Search<'a> {
    fn of(s: &'a Snapshot, question: &Question) -> Result<Self, String> {
        let from = date("from", question.from.as_deref())?;
        let to = date("to", question.to.as_deref())?;
        if let Some((from, to)) = from.zip(to).filter(|(from, to)| from > to) {
            return Err(format!("`from`, {from}, is after `to`, {to}."));
        }
        let nation = question.nation.as_deref();
        let nation = nation.map(|name| target::resolve_nation(s, name));
        let nation = nation.transpose()?;
        let nations: Vec<&str> = s.nations.iter().map(|n| n.name.as_str()).collect();
        let kind = question.kind.as_deref();
        Ok(Self {
            from,
            to,
            kind: kind.map(|kind| fold(kind).replace(' ', "_")),
            nation: nation.map(|nation| About::new(&nation.name, &nations)),
            words: Words::of(question.containing.as_deref().unwrap_or_default(), &nations),
        })
    }

    /// Returns whether a row is asked for, apart from the words.
    fn includes(&self, row: &Row) -> bool {
        let in_time = self.from.is_none_or(|from| row.date >= from)
            && self.to.is_none_or(|to| row.date <= to);
        let of_nation = |about: &About| {
            let planned = row.planned.as_deref().unwrap_or_default();
            about.is_in(&format!("{} {planned}", row.text))
                || row.report.as_deref().is_some_and(|text| about.is_in(text))
        };
        let of_kind = match &self.kind {
            Some(kind) => row.kind == *kind,
            None => match row.kind.as_str() {
                // The plan and its result are one line, unless the plans are asked for.
                ASSIGNED => !row.is_result,
                // One line for each day would hide the rest.
                PAYMENT => !self.words.0.is_empty(),
                _ => true,
            },
        };
        in_time
            && of_kind
            && self.nation.as_ref().is_none_or(of_nation)
            && (self.words.ask_for_phases() || !events::says_nothing(&row.text))
    }
}

/// Answers a call. `notes` has also those that are closed.
pub(crate) fn search_log(
    s: &Snapshot,
    given: &JsonObject,
    chronicle: &Chronicle,
    notes: Result<&Notes, &String>,
) -> Result<Value, String> {
    let question = parse(given)?;
    let search = Search::of(s, &question)?;
    let rows = rows(s, chronicle, notes.ok());
    let not_searched = not_searched(s, chronicle, notes);
    if let Some(kind) = search.kind.as_deref()
        && !rows.iter().any(|row| row.kind == kind)
    {
        let mut answer = json!({
            "entries": [],
            "found": 0,
            "kinds": format!("There is nothing of kind \"{kind}\". There are: {}.", kinds(&rows)),
            "known": known(chronicle, &rows),
        });
        if !not_searched.is_empty() {
            answer["notes"] = json!(not_searched);
        }
        return Ok(answer);
    }
    let mut is_nowhere: Vec<bool> = vec![true; search.words.0.len()];
    let mut found: Vec<&Row> = Vec::new();
    for row in &rows {
        let has = search.words.in_row(row);
        for (is_nowhere, has) in is_nowhere.iter_mut().zip(&has) {
            *is_nowhere &= !has;
        }
        if has.iter().all(|has| *has) && search.includes(row) {
            found.push(row);
        }
    }

    let limit = question
        .limit
        .map_or(LISTED, |limit| limit.clamp(1, MOST as u64) as usize);
    let offset = question.offset.unwrap_or(0).min(found.len() as u64) as usize;
    let page = &found[offset..];
    let page = &page[..page.len().min(limit)];
    let (shown, all_whole) = what_fits(page);

    let mut answer = json!({
        "found": found.len(),
        "known": known(chronicle, &rows),
    });
    let end = offset + shown.len();
    if end < found.len() {
        answer["not_listed"] = json!(format!(
            "{} older ones. Pass `offset`: {end}, or narrow the search.",
            found.len() - end
        ));
    }
    let mut notes_on_it = about_reports(&page[..shown.len()], all_whole);
    let words = search.words.0.iter().zip(&is_nowhere);
    let nowhere: Vec<String> = words
        .filter(|(_, is_nowhere)| **is_nowhere)
        .map(|(word, _)| format!("\"{}\"", word.asked))
        .collect();
    if found.is_empty() && !nowhere.is_empty() {
        notes_on_it.push(format!("Nothing at any time has {}.", nowhere.join(" or ")));
    }
    let is_of_older_version = |told: &Told| told.id == 0 && told.kind == OTHER;
    if search.kind.is_some() && chronicle.entries.iter().any(is_of_older_version) {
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

/// Counts the rows of each kind, such as "mission (12), purge (3)".
fn kinds(rows: &[Row]) -> String {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for row in rows {
        *counts.entry(&row.kind).or_default() += 1;
    }
    let counts = counts.iter().map(|(kind, n)| format!("{kind} ({n})"));
    counts.collect::<Vec<_>>().join(", ")
}

/// Returns the first of `page` that fit in `ROOM`, and whether their reports are whole. Either all
/// reports are cut or none.
fn what_fits(page: &[&Row]) -> (Vec<Value>, bool) {
    let length = |row: &Value| row.to_string().chars().count() + 1;
    let whole: Vec<Value> = page.iter().map(|row| row.shown(true)).collect();
    if whole.iter().map(length).sum::<usize>() <= ROOM {
        return (whole, true);
    }
    let mut left = ROOM;
    let cut = page.iter().map(|row| row.shown(false));
    let fitting = cut.take_while(|row| {
        let length = length(row);
        let fits = length <= left;
        left = left.saturating_sub(length);
        fits
    });
    (fitting.collect(), false)
}

/// Returns what a reader must know of the reports of the rows that are listed.
fn about_reports(listed: &[&Row], all_whole: bool) -> Vec<String> {
    let mut notes = Vec::new();
    let has_no_report = |row: &&Row| row.is_result && row.report.is_none() && row.kind != ASSIGNED;
    if listed.iter().any(has_no_report) {
        notes.push(NO_REPORT.to_string());
    }
    let is_cut = |row: &&Row| row.report.as_ref().is_some_and(|r| in_a_line(r) != *r);
    if !all_whole && listed.iter().any(is_cut) {
        notes.push(
            "Reports are cut. Ask for fewer entries (`limit`, `offset`) to have them whole.".into(),
        );
    }
    notes
}

/// Returns what could not be read, so that an empty result is not taken for "it did not happen".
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

/// Returns a row for everything, newest first.
fn rows(s: &Snapshot, chronicle: &Chronicle, notes: Option<&Notes>) -> Vec<Row> {
    let results = Results::of(chronicle);
    let phases = chronicle.phases.iter();
    let phases: Vec<Over> = phases
        .map(|phase| results.of_phase(s, phase.date))
        .collect();
    let mut rows = assigned(&phases);
    rows.extend(told(s, chronicle, &results, &phases));
    rows.extend(payments(chronicle));
    rows.extend(seen(chronicle));
    rows.extend(
        notes
            .iter()
            .flat_map(|notes| &notes.notes)
            .flat_map(versions),
    );
    rows.sort_by_key(|row| Reverse((row.date, row.order)));
    rows
}

/// Returns the missions of the player in each phase.
fn assigned(phases: &[Over]) -> Vec<Row> {
    let mut rows = Vec::new();
    for phase in phases {
        for ending in phase.endings.iter().filter(|e| e.planned.is_some()) {
            let text = ending.text(phase.running);
            rows.push(Row {
                is_result: ending.result.is_some(),
                ..Row::new(phase.date, 0, ASSIGNED, text)
            });
        }
    }
    rows
}

/// Returns what the game's logs say, with the plan beside the result of a mission.
fn told(s: &Snapshot, chronicle: &Chronicle, results: &Results, phases: &[Over]) -> Vec<Row> {
    // The key is the address of the result.
    let mut plans: HashMap<*const Told, &Ending> = HashMap::new();
    for ending in phases.iter().flat_map(|phase| &phase.endings) {
        if let (Some(_), Some(told)) = (ending.planned, ending.result) {
            plans.insert(std::ptr::from_ref(told), ending);
        }
    }
    let planned = |told: &Told| {
        let ending = plans.get(&std::ptr::from_ref(told))?;
        let target = ending.planned?.target.clone();
        let parts = [target.unwrap_or_default(), ending.price()];
        let parts: Vec<_> = parts.into_iter().filter(|part| !part.is_empty()).collect();
        (!parts.is_empty()).then(|| parts.join(", "))
    };
    let paid = |told: &Told| {
        if told.kind != CHOICE {
            return None;
        }
        let paid = ledger::on(&chronicle.payments, told.date, ledger::EVENT_CHOICE);
        Some(ledger::in_words(paid)).filter(|paid| !paid.is_empty())
    };
    let row = |told: &Told| {
        let text = match &told.trade {
            Some(trade) => trade.text(),
            None => told.line().to_string(),
        };
        // Some reports only repeat the line.
        let report = told.report.as_ref();
        let report = report.filter(|report| without_date(report) != told.line());
        Row {
            report: report.cloned(),
            planned: planned(told),
            trade: results.trade(s, told),
            paid: paid(told),
            is_result: told.kind == MISSION && endings::outcome_in(&told.text).is_some(),
            ..Row::new(told.date, told.id + 1, &told.kind, text)
        }
    };
    chronicle.entries.iter().map(row).collect()
}

/// Returns a row for each day and reason.
fn payments(chronicle: &Chronicle) -> Vec<Row> {
    let mut days: BTreeMap<(NaiveDate, &str), Vec<&Payment>> = BTreeMap::new();
    for payment in &chronicle.payments {
        let of_day = days.entry((payment.date, &payment.reason));
        of_day.or_default().push(payment);
    }
    let row = |((date, reason), of_day): ((NaiveDate, &str), Vec<&Payment>)| {
        let sums = ledger::in_words(of_day.into_iter());
        let text = format!("{}: {sums}", ledger::spaced(reason));
        Row::new(date, 0, PAYMENT, text)
    };
    days.into_iter().map(row).collect()
}

/// Returns what was different in the player's own things.
fn seen(chronicle: &Chronicle) -> Vec<Row> {
    let mut rows = Vec::new();
    for seen in &chronicle.seen {
        let since = seen
            .from
            .map_or(String::new(), |from| format!("Since {from}: "));
        let row = |change| Row::new(seen.date, u64::MAX, SEEN, format!("{since}{change}"));
        rows.extend(seen.changes.iter().map(row));
    }
    rows
}

/// Returns a row for each version of a note.
fn versions(note: &Note) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut before = "";
    for version in &note.versions {
        let mut text = format!("Note {}, {}: ", note.number, version.state);
        // A later version is listed only with what is new in it.
        if version.text == before {
            text.push_str("the same text.");
        } else {
            text.push_str(&version.text);
        }
        if let Some(revisit) = &version.revisit {
            text.push_str(&format!(" (look again: {revisit})"));
        }
        before = &version.text;
        // A note comes after what the game told that day, and the newer note later.
        let order = u64::MAX / 2 + note.number;
        rows.push(Row::new(version.on, order, note.kind.name(), text));
    }
    rows
}

/// Says from when on the log is known, and which times have gaps.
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

/// Returns the start of a report, and its target, chance and roll wherever they are.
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

    /// Returns whether a word asks for the start and the end of a phase, which are listed only
    /// then.
    fn ask_for_phases(&self) -> bool {
        let mut names = self.0.iter().flat_map(|word| &word.names);
        names.any(|name| name == "assign")
    }

    /// Returns which of the words the row has, each at the start of a word.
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

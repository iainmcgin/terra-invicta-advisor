//! The `query` tool: filters, sorts and totals the records of one table.
//!
//! Fields and their kinds come from the contract's schema, so a new field can be
//! queried as soon as the contract has it. Rows come from the snapshot, which
//! has only what `docs/visibility.md` allows. Those of the `research` table
//! also come from the game's rules files, limited to what `templates::View` shows.
//!
//! A null that a record lists in `unknown` is not known. That includes what an
//! older mod did not write: `older_files` lists it when the file is loaded. Any
//! other null means none. The two never share a branch here: see `Cell`.

mod filter;
mod left_out;
mod records;
mod request;
mod rows;
#[cfg(test)]
mod tests;
mod values;

use std::collections::BTreeSet;

use rmcp::model::JsonObject;
use serde_json::{Value, json};

use crate::campaign::{INCOMPLETE, leader_who_can_refuse};
use crate::contract::Snapshot;
use crate::names::fold;
use crate::templates::Templates;
use filter::{Filter, Verdict, Wanted};
use left_out::{LeftOut, Why};
use records::{Cell, Field, Order, Records};
pub use request::input_schema;
use request::{Op, Table, parse};
pub(crate) use values::rounded;
use values::{is_temporary, name};

pub const DESCRIPTION: &str = "Filters, sorts and totals the records of a `table`; `research` is techs and projects. \
    Only what your faction can see.\nWhere I hold a control point, most unrest first: \
    {\"table\": \"nations\", \"where\": [{\"field\": \"my_control_points\", \"op\": \">=\", \
    \"value\": 1}], \"sort\": {\"field\": \"unrest\", \"descending\": true}}\nWhat raises my \
    control point capacity: `research` where `effects` contains \"control point \
    management\".\n`matched` and `totals` cover all matches, not only the rows listed. A null in \
    a row means none, unless the row's `unknown` lists the field. `left_out`: rows that could \
    not be judged or ranked: mention them. GDP is in dollars, population in people, \
    `public_opinion` from 0 to 1.";

/// Room for the rows, in characters of JSON. The rest of an answer is short, so
/// the default keeps it near 6,000.
const DEFAULT_ROOM: usize = 4500;
/// The same when the call sets `limit`, and so asked for a long answer.
const ASKED_ROOM: usize = 20_000;
const DEFAULT_LIMIT: usize = 10;
/// Up to this many left-out rows are named, not only counted.
const FEW: usize = 10;

/// The records of one table that meet every condition.
pub fn query(templates: &Templates, s: &Snapshot, given: &JsonObject) -> Result<Value, String> {
    let query = parse(given)?;
    let (records, mut notes) = Records::new(templates, s, query.table)?;
    let filters = query
        .conditions
        .iter()
        .map(|condition| records.filter(condition, &mut notes))
        .collect::<Result<Vec<_>, _>>()?;
    let order = match &query.sort {
        None => None,
        Some(sort) => Some(records.sort_order(sort)?),
    };
    let totals = records.amounts(&query.totals)?;
    let shown = if query.fields.is_empty() {
        let used = query.conditions.iter().map(|c| &c.field);
        let used = used.chain(query.sort.iter().map(|s| &s.field));
        records.fields(used.chain(&query.totals))?
    } else {
        records.fields(&query.fields)?
    };

    let mut left_out = LeftOut::default();
    let matches = matching(&records, &filters, &mut left_out);
    notes.extend(notes_on_none(&records, &filters));
    let undecided = left_out.count(Why::MayMatch);
    if undecided > 0 {
        notes.push(format!(
            "`matched` and any totals are for sure matches only: {undecided} more may match."
        ));
    }
    let ranked = match &order {
        None => matches.clone(),
        Some(order) => rank(&records, order, &matches, &mut left_out),
    };
    let rows = list(
        &records,
        &ranked,
        &shown,
        order.as_ref(),
        query.limit,
        &mut notes,
    );
    if left_out.has_temporary_id || matches.iter().any(|row| is_temporary(row)) {
        notes.push(
            "A negative id is temporary: it stands for someone you cannot identify, and can be \
             someone else in another answer."
                .to_string(),
        );
    }
    let mut used = shown.iter().chain(filters.iter().map(|f| &f.field));
    if query.table == Table::Nations && used.any(|f| f.base == "can_leave_federation") {
        notes.extend(note_on_leaving(s, &rows));
    }
    let is_exact = |f: &Filter| {
        matches!(f.op, Op::Equal | Op::NotEqual) && matches!(f.wanted, Wanted::Numbers(_))
    };
    if filters.iter().any(is_exact) {
        notes.push("Numbers are compared as shown, rounded to 6 digits.".to_string());
    }

    let mut echo = json!({
        "table": query.table,
        "where": filters.iter().map(|f| &f.echo).collect::<Vec<_>>(),
        "limit": query.limit.unwrap_or(DEFAULT_LIMIT),
    });
    if let Some(Order { field, descending }) = &order {
        let first = if *descending { "highest" } else { "lowest" };
        echo["sort"] = json!(format!("{}, {first} first", field.label));
    }
    let mut answer = json!({
        "query": echo,
        "your_faction": s.player_faction.name,
        "searched": records.rows.len(),
        "matched": matches.len(),
        "listed": rows.len(),
        "rows": rows,
        "left_out": left_out.show(),
    });
    if !totals.is_empty() {
        let sums = totals
            .iter()
            .map(|field| (field.label.clone(), records.total(field, &matches)));
        answer["totals"] = Value::Object(sums.collect());
        notes.push("Averages count each row once, whatever its size.".to_string());
    }
    answer["notes"] = json!(notes);
    if matches!(
        query.table,
        Table::Councilors | Table::Habs | Table::Fleets | Table::Research
    ) {
        answer["incomplete"] = json!(INCOMPLETE);
    }
    Ok(answer)
}

/// The rows that surely meet every condition. Those that may, or that have nothing to compare, go
/// to `left_out`.
fn matching<'r>(
    records: &'r Records,
    filters: &[Filter],
    left_out: &mut LeftOut,
) -> Vec<&'r Value> {
    let mut matches = Vec::new();
    for row in &records.rows {
        let verdicts: Vec<Verdict> = filters.iter().map(|f| records.judge(f, row)).collect();
        let because = |verdict| {
            let fields = filters.iter().zip(&verdicts);
            fields
                .filter(|(_, v)| **v == verdict)
                .map(|(f, _)| f.field.label.as_str())
                .collect::<BTreeSet<_>>()
        };
        // One condition that surely fails settles it, whatever else is unknown.
        if verdicts.contains(&Verdict::No) {
            continue;
        }
        if verdicts.contains(&Verdict::NothingToCompare) {
            let fields = because(Verdict::NothingToCompare);
            left_out.add(Why::NothingToCompare, &fields, row);
        } else if verdicts.contains(&Verdict::Unknown) {
            left_out.add(Why::MayMatch, &because(Verdict::Unknown), row);
        } else {
            matches.push(row);
        }
    }
    matches
}

/// For each `is_unknown`: how many rows it left out because the field is known to be none.
fn notes_on_none(records: &Records, filters: &[Filter]) -> Vec<String> {
    let mut notes = Vec::new();
    for (i, filter) in filters.iter().enumerate() {
        if !matches!(filter.wanted, Wanted::Unknown(true)) {
            continue;
        }
        let is_none = |row: &&Value| match records.cell(&filter.field, row) {
            Cell::Nothing => true,
            Cell::List { items, partial } => items.is_empty() && !partial,
            _ => false,
        };
        let others_hold = |row: &&Value| {
            let mut others = filters.iter().enumerate().filter(|(j, _)| *j != i);
            others.all(|(_, other)| records.judge(other, row) == Verdict::Yes)
        };
        let none = records.rows.iter().filter(is_none).filter(others_hold);
        let none = none.count();
        if none > 0 {
            notes.push(format!(
                "Rows where `{}` is none, which is known and so not matched: {none}. To find them, \
                 use = with null.",
                filter.field.label
            ));
        }
    }
    notes
}

/// The matches in order, equal ones by name. Those without a value to rank by go to `left_out`.
fn rank<'r>(
    records: &Records,
    order: &Order,
    matches: &[&'r Value],
    left_out: &mut LeftOut,
) -> Vec<&'r Value> {
    let label = BTreeSet::from([order.field.label.as_str()]);
    let mut ranked = Vec::new();
    for row in matches {
        match records.comparable(&order.field, row) {
            Cell::Unknown => left_out.add(Why::RankUnknown, &label, row),
            Cell::Nothing => left_out.add(Why::NothingToRank, &label, row),
            cell => ranked.push((cell, *row)),
        }
    }
    ranked.sort_by(|(a, row_a), (b, row_b)| {
        let by_value = a.compare(b);
        let by_value = if order.descending {
            by_value.reverse()
        } else {
            by_value
        };
        by_value.then_with(|| fold(name(row_a)).cmp(&fold(name(row_b))))
    });
    ranked.into_iter().map(|(_, row)| row).collect()
}

/// The first rows with the fields `shown`, as many as `limit` and the length allow.
fn list(
    records: &Records,
    ranked: &[&Value],
    shown: &[Field],
    order: Option<&Order>,
    limit: Option<usize>,
    notes: &mut Vec<String>,
) -> Vec<Value> {
    let room = limit.map_or(DEFAULT_ROOM, |_| ASKED_ROOM);
    let limit = limit.unwrap_or(DEFAULT_LIMIT);
    let mut rows: Vec<Value> = Vec::new();
    let mut used = 0;
    for row in ranked.iter().take(limit) {
        let row = records.show(row, shown);
        used += row.to_string().chars().count();
        if used > room && !rows.is_empty() {
            notes.push(
                "The list was cut for length. Ask for fewer fields or add a condition.".to_string(),
            );
            break;
        }
        rows.push(row);
    }
    if rows.len() == ranked.len() || limit == 0 {
        return rows;
    }
    let (listed, more) = ranked.split_at(rows.len());
    let mut note = format!(
        "{} more matches are not listed; `limit` sets how many are.",
        more.len()
    );
    match order {
        None => note.push_str(" They are in no useful order: use `sort` to choose."),
        Some(Order { field, .. }) => {
            let last = records.comparable(field, listed[listed.len() - 1]);
            let ties = more
                .iter()
                .filter(|row| records.comparable(field, row).compare(&last).is_eq())
                .count();
            if ties > 0 {
                note.push_str(&format!(" {ties} of them tie with the last row listed."));
            }
        }
    }
    notes.push(note);
    rows
}

/// A leader that can refuse makes a bare `can_leave_federation` of true wrong.
fn note_on_leaving(s: &Snapshot, rows: &[Value]) -> Option<String> {
    let listed: BTreeSet<_> = rows.iter().filter_map(|row| row["id"].as_i64()).collect();
    let can = s.nations.iter().filter(|n| {
        listed.contains(&n.id)
            && n.can_leave_federation == Some(true)
            && leader_who_can_refuse(s, n).is_some()
    });
    let can: Vec<&str> = can.map(|n| n.name.as_str()).collect();
    (!can.is_empty()).then(|| {
        format!(
            "`can_leave_federation` only means that the player can try. The leader of the \
             federation can still refuse for: {}.",
            can.join(", ")
        )
    })
}

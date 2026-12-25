//! The `query` tool: filters, sorts and totals the records of one table.
//!
//! Fields and their kinds come from the contract's schema, so a new field can be
//! queried as soon as the contract has it. Rows come from the snapshot, which
//! holds only what `docs/visibility.md` allows. Those of the `research` table
//! also come from the game's rules files, limited to what `templates::View` shows.
//!
//! A null that a record lists in `unknown` is not known. That includes what an
//! older mod did not write: `older_files` lists it when the file is loaded. Any
//! other null means none. The two never share a branch here: see `Cell`.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use rmcp::model::JsonObject;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value, json};

use crate::campaign::leader_who_can_refuse;
use crate::campaign::{INCOMPLETE, find_faction, own_faction};
use crate::contract::{HabSite, Nation, Snapshot, SpaceBody};
use crate::control_points::is_mine;
use crate::mod_version;
use crate::names::{Match, close_names, find, fold};
use crate::research;
use crate::space_bodies::{is_free, not_known};
use crate::target;
use crate::templates::Templates;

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

const SCHEMA: &str = include_str!("../../contract/snapshot.schema.json");

const HELD: &str = "control_points_held";
/// Worked out here, a list like those of the contract.
const PRIORITIES: &str = "my_priorities";
const DERIVED: [(&str, &str); 5] = [
    ("control_point_count", "all"),
    ("free_control_points", "nobody's"),
    ("my_control_points", "yours"),
    (
        HELD,
        "by faction, such as `control_points_held.Humanity First`",
    ),
    ("gdp_per_control_point", "by all, held or not"),
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Query {
    table: Table,
    #[serde(default, rename = "where")]
    conditions: Vec<Condition>,
    #[serde(default)]
    fields: Vec<String>,
    sort: Option<Sort>,
    limit: Option<usize>,
    #[serde(default)]
    totals: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Table {
    Nations,
    Councilors,
    Habs,
    Fleets,
    Factions,
    Research,
    Sites,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Condition {
    field: String,
    op: Op,
    /// The outer `None` is a missing value, which is not the same as null.
    #[serde(default, deserialize_with = "present")]
    value: Option<Value>,
}

fn present<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(value).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sort {
    field: String,
    /// Required: a forgotten direction would turn "most" into "least".
    descending: bool,
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
enum Op {
    #[serde(rename = "=")]
    Equal,
    #[serde(rename = "!=")]
    NotEqual,
    #[serde(rename = "<")]
    Less,
    #[serde(rename = "<=")]
    AtMost,
    #[serde(rename = ">")]
    More,
    #[serde(rename = ">=")]
    AtLeast,
    #[serde(rename = "contains")]
    Contains,
    #[serde(rename = "is_unknown")]
    IsUnknown,
}

impl Op {
    const ALL: [&str; 8] = ["=", "!=", "<", "<=", ">", ">=", "contains", "is_unknown"];

    fn text(self) -> &'static str {
        Self::ALL[self as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Number,
    Text,
    Flag,
    /// A `Ref`. In these tables each one is a faction, shown by its name.
    Faction,
    List,
    Map,
}

/// What one record has in one field.
#[derive(Debug)]
enum Cell {
    Unknown,
    /// Known to be nothing.
    Nothing,
    Number(f64),
    Text(String),
    Flag(bool),
    List {
        items: Vec<String>,
        /// There may be more items, which the player cannot see.
        partial: bool,
    },
    Map {
        map: Value,
        /// Some of its keys are hidden.
        partial: bool,
    },
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Whole,
    /// One key of a map, or one faction for `HELD`.
    Key,
    Count,
}

struct Field {
    /// As answers show it.
    label: String,
    /// The property of the record, or the name in `DERIVED`.
    base: String,
    key: String,
    part: Part,
    kind: Kind,
}

/// What a condition compares with.
enum Wanted {
    Unknown(bool),
    Nothing,
    Numbers(Vec<f64>),
    Flag(bool),
    /// Folded.
    Texts(Vec<String>),
}

struct Filter {
    field: Field,
    op: Op,
    wanted: Wanted,
    /// For a list: compare whole items, because some record has exactly this one.
    whole_items: bool,
    echo: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Verdict {
    Yes,
    No,
    /// No, because there is no value to put in order.
    NothingToCompare,
    Unknown,
}

struct Records<'a> {
    snapshot: &'a Snapshot,
    table: Table,
    properties: Map<String, Value>,
    rows: Vec<Value>,
}

impl Table {
    fn name(self) -> &'static str {
        match self {
            Self::Nations => "nations",
            Self::Councilors => "councilors",
            Self::Habs => "habs",
            Self::Fleets => "fleets",
            Self::Factions => "factions",
            Self::Research => "research",
            Self::Sites => "sites",
        }
    }

    fn properties(self) -> Map<String, Value> {
        let schema: Value = serde_json::from_str(SCHEMA).expect("the contract is JSON");
        let definition = match self {
            Self::Nations => "Nation",
            Self::Councilors => "Councilor",
            Self::Habs => "Hab",
            Self::Fleets => "Fleet",
            Self::Factions => "Faction",
            Self::Sites => "HabSite",
            Self::Research => {
                return serde_json::from_str(research::table::FIELDS).expect("the fields are JSON");
            }
        };
        let mut properties = schema["definitions"][definition]["properties"]
            .as_object()
            .expect("the contract defines each record")
            .clone();
        // It explains the other fields and is not one: `is_unknown` asks it.
        properties.remove("unknown");
        // By its name: any other `Ref` in a field of its own is a faction.
        if let Some(federation) = properties.get_mut("federation") {
            *federation = json!({ "type": ["string", "null"] });
        }
        if self == Self::Sites {
            // As `site_row` has them.
            for field in ["site", "outpost"] {
                properties.remove(field);
            }
            properties.insert("body".into(), json!({ "type": "string" }));
            properties.insert("base".into(), json!({ "type": ["string", "null"] }));
            properties.insert("outpost_boost".into(), json!({ "type": "number" }));
        }
        if self == Self::Nations {
            properties.insert(PRIORITIES.into(), json!({ "type": "array" }));
        }
        properties
    }

    /// The names a call may use.
    fn field_names(self) -> Vec<String> {
        let mut names = Vec::new();
        for (name, property) in self.properties() {
            match kind(&property) {
                Kind::Map => names.push(format!("{name}.<key>")),
                Kind::List => names.extend([name.clone(), format!("{name}.count")]),
                _ => names.push(name),
            }
        }
        if self == Self::Nations {
            names.extend(DERIVED.map(|(name, _)| match name {
                HELD => format!("{name}.<faction>"),
                _ => name.to_string(),
            }));
        }
        names
    }
}

fn kind(property: &Value) -> Kind {
    let types = &property["type"];
    let is = |name: &str| {
        types == name
            || types
                .as_array()
                .is_some_and(|types| types.iter().any(|t| t == name))
    };
    if is("number") || is("integer") {
        Kind::Number
    } else if is("boolean") {
        Kind::Flag
    } else if is("array") {
        Kind::List
    } else if is("object") {
        Kind::Map
    } else if is("string") {
        Kind::Text
    } else {
        Kind::Faction
    }
}

/// The fields of a table for the schema, where `[]` stands for the count that each list has.
fn offered(table: Table) -> String {
    let names = table.field_names();
    let is_list = |name: &str| names.contains(&format!("{name}.count"));
    let elsewhere = |name: &str| {
        ["id", "name"].contains(&name)
            || name.ends_with(".count")
            || DERIVED.iter().any(|(d, _)| name.starts_with(d))
    };
    let shown = names.iter().filter(|name| !elsewhere(name));
    let shown = shown.map(|name| match is_list(name) {
        true => format!("{name}[]"),
        false => name.clone(),
    });
    format!(
        "{}: {}.",
        table.name(),
        shown.collect::<Vec<_>>().join(", ")
    )
}

/// The tool's `inputSchema`.
pub fn input_schema() -> JsonObject {
    let tables = [
        Table::Nations,
        Table::Councilors,
        Table::Habs,
        Table::Fleets,
        Table::Factions,
        Table::Research,
        Table::Sites,
    ];
    let names = tables.map(offered);
    let derived = DERIVED.map(|(name, meaning)| format!("{name} ({meaning})"));
    let fields = format!(
        "Fields to return besides name and id. Left out: those used elsewhere in the call. [] is a \
         list, also `name.count`; its items are texts, such as \"Executive: The Resistance, defended\".\n\
         {}\nKeys: `public_opinion.The Resistance`, `attributes.Persuasion`, `resources.Money`. \
         Worked out for nations: {}. `my_priorities`: what each of my points invests in, by weight. Projects are data names, such as \
         Project_PlatformCore. `attributes.Loyalty` is usually hidden, even for your own councilors: \
         `attributes.ApparentLoyalty` is what the game shows. In `research`, `type` is tech or \
         project, `status` completed, in_progress, available, waiting_to_unlock, locked or closed \
         (another faction did what only one can), `category` as SocialScience.",
        names.join("\n"),
        derived.join(", ")
    );
    let schema = json!({
        "type": "object",
        "properties": {
            "table": {
                "type": "string",
                "enum": tables,
                "description": "Records.",
            },
            "where": {
                "type": "array",
                "description": "Conditions that must all hold.",
                "items": {
                    "type": "object",
                    "properties": {
                        "field": { "type": "string" },
                        "op": {
                            "type": "string",
                            "enum": Op::ALL,
                            "description": "`contains`: an item in a list, or part of a text. `is_unknown` \
                                takes no value, and also finds what is only partly known.",
                        },
                        "value": {
                            "type": ["string", "number", "boolean", "null", "array"],
                            "items": { "type": ["string", "number"] },
                            "description": "Null means none, such as a fleet in transit (`location`). \
                                A list with =: any of these, with !=: none of these.",
                        },
                    },
                    "required": ["field", "op"],
                    "additionalProperties": false,
                },
            },
            "fields": {
                "type": "array",
                "items": { "type": "string" },
                "description": fields,
            },
            "sort": {
                "type": "object",
                "description": "Order.",
                "properties": {
                    "field": { "type": "string" },
                    "descending": {
                        "type": "boolean",
                        "description": "Highest first.",
                    },
                },
                "required": ["field", "descending"],
                "additionalProperties": false,
            },
            "limit": {
                "type": "integer",
                "minimum": 0,
                "description": "Default 10. 0: only the count and totals.",
            },
            "totals": {
                "type": "array",
                "items": { "type": "string" },
                "description": "Number fields to add up and average.",
            },
        },
        "required": ["table"],
        "additionalProperties": false,
    });
    schema.as_object().cloned().unwrap_or_default()
}

fn parse(given: &JsonObject) -> Result<Query, String> {
    let mut given = given.clone();
    given.retain(|_, value| !value.is_null());
    for (name, value) in &mut given {
        // Some clients send a nested argument as its JSON text.
        let nested = value.as_str().and_then(|text| {
            let nested: Value = serde_json::from_str(text).ok()?;
            (nested.is_array() || nested.is_object()).then_some(nested)
        });
        if let Some(nested) = nested {
            *value = nested;
        }
        let is_single = match name.as_str() {
            "where" => value.is_object(),
            "fields" | "totals" => value.is_string(),
            _ => false,
        };
        if is_single {
            *value = json!([value]);
        }
        if name == "limit"
            && let Some(limit) = as_number(value)
            && limit >= 0.0
            && limit.fract() == 0.0
        {
            *value = json!(limit as u64);
        }
    }
    serde_path_to_error::deserialize(Value::Object(given))
        .map_err(|error| explain(&error.path().to_string()))
}

/// What to send instead. The library's own messages speak of variants, maps and
/// sequences.
fn explain(path: &str) -> String {
    let argument = path.split(['.', '[']).next().unwrap_or_default();
    let form = match argument {
        // The path is "." if something is missing, and `table` is all that can be.
        "" | "table" => {
            return "query: `table` must be one of nations, councilors, habs, fleets, factions, \
                    research, sites."
                .to_string();
        }
        "where" => &format!(
            "`where` is a list of conditions. Each has `field`, `op` (one of {}) and `value`, which \
             only is_unknown can do without: [{{\"field\": \"unrest\", \"op\": \">\", \"value\": 2}}].",
            Op::ALL.join(", ")
        ),
        "fields" | "totals" => {
            &format!("`{argument}` is a list of field names: [\"gdp\", \"unrest\"].")
        }
        "sort" => {
            "`sort` needs both `field` and `descending`, which is true for the highest first: \
             {\"field\": \"unrest\", \"descending\": true}."
        }
        "limit" => "`limit` is a whole number, 0 or more: 5.",
        _ => {
            return format!(
                "query takes no `{argument}` argument. It takes table, where, fields, sort, limit \
                 and totals."
            );
        }
    };
    format!("query: cannot read `{path}`. {form}")
}

/// The records of one table that meet every condition.
pub fn query(templates: &Templates, s: &Snapshot, given: &JsonObject) -> Result<Value, String> {
    let query = parse(given)?;
    let (records, mut notes) = Records::new(templates, s, query.table)?;

    let filters = query
        .conditions
        .iter()
        .map(|condition| records.filter(condition, &mut notes))
        .collect::<Result<Vec<_>, _>>()?;
    let sort = match &query.sort {
        None => None,
        Some(sort) => {
            let field = records.field(&sort.field)?;
            if matches!(field.kind, Kind::List | Kind::Map) {
                return Err(format!(
                    "Cannot sort by `{}`: it holds several values. Use {}.",
                    field.label,
                    field.narrower()
                ));
            }
            Some((field, sort.descending))
        }
    };
    let totals = records.fields(&query.totals)?;
    if let Some(field) = totals
        .iter()
        .find(|f| f.kind != Kind::Number || f.base == "id")
    {
        return Err(format!(
            "Cannot add up `{}`: it is not an amount.",
            field.label
        ));
    }
    let shown = if query.fields.is_empty() {
        let used = query.conditions.iter().map(|c| &c.field);
        let used = used.chain(query.sort.iter().map(|s| &s.field));
        records.fields(used.chain(&query.totals))?
    } else {
        records.fields(&query.fields)?
    };

    let mut left_out = LeftOut::default();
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
            left_out.add(
                Why::NothingToCompare,
                &because(Verdict::NothingToCompare),
                row,
            );
        } else if verdicts.contains(&Verdict::Unknown) {
            left_out.add(Why::MayMatch, &because(Verdict::Unknown), row);
        } else {
            matches.push(row);
        }
    }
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
    let undecided = left_out.count(Why::MayMatch);
    if undecided > 0 {
        notes.push(format!(
            "`matched` and any totals are for sure matches only: {undecided} more may match."
        ));
    }

    let ranked = match &sort {
        None => matches.clone(),
        Some((field, descending)) => {
            let label = BTreeSet::from([field.label.as_str()]);
            let mut ranked = Vec::new();
            for row in &matches {
                match records.comparable(field, row) {
                    Cell::Unknown => left_out.add(Why::RankUnknown, &label, row),
                    Cell::Nothing => left_out.add(Why::NothingToRank, &label, row),
                    cell => ranked.push((cell, *row)),
                }
            }
            ranked.sort_by(|(a, row_a), (b, row_b)| {
                let order = a.order(b);
                let order = if *descending { order.reverse() } else { order };
                order.then_with(|| fold(name(row_a)).cmp(&fold(name(row_b))))
            });
            ranked.into_iter().map(|(_, row)| row).collect()
        }
    };

    let limit = query.limit.unwrap_or(DEFAULT_LIMIT);
    let room = query.limit.map_or(DEFAULT_ROOM, |_| ASKED_ROOM);
    let mut rows: Vec<Value> = Vec::new();
    let mut used = 0;
    for row in ranked.iter().take(limit) {
        let row = records.show(row, &shown);
        used += row.to_string().chars().count();
        if used > room && !rows.is_empty() {
            notes.push(
                "The list was cut for length. Ask for fewer fields or add a condition.".to_string(),
            );
            break;
        }
        rows.push(row);
    }
    if rows.len() < ranked.len() && limit > 0 {
        let more = ranked.len() - rows.len();
        let mut note = format!("{more} more matches are not listed; `limit` sets how many are.");
        match &sort {
            None => note.push_str(" They are in no useful order: use `sort` to choose."),
            Some((field, _)) => {
                let last = records.comparable(field, ranked[rows.len() - 1]);
                let ties = ranked[rows.len()..]
                    .iter()
                    .filter(|row| records.comparable(field, row).order(&last).is_eq())
                    .count();
                if ties > 0 {
                    note.push_str(&format!(" {ties} of them tie with the last row listed."));
                }
            }
        }
        notes.push(note);
    }
    if left_out.has_temporary_id || matches.iter().any(|row| is_temporary(row)) {
        notes.push(
            "A negative id is temporary: it stands for someone you cannot identify, and can be \
             someone else in another answer."
                .to_string(),
        );
    }
    if matches!(query.table, Table::Nations)
        && shown
            .iter()
            .chain(filters.iter().map(|f| &f.field))
            .any(|f| f.base == "can_leave_federation")
    {
        // A leader that can refuse makes a bare true wrong.
        let listed: BTreeSet<_> = rows.iter().filter_map(|row| row["id"].as_i64()).collect();
        let can = s.nations.iter().filter(|n| {
            listed.contains(&n.id)
                && n.can_leave_federation == Some(true)
                && leader_who_can_refuse(s, n).is_some()
        });
        let can: Vec<&str> = can.map(|n| n.name.as_str()).collect();
        if !can.is_empty() {
            notes.push(format!(
                "`can_leave_federation` only means that the player can try. The leader of the \
                 federation can still refuse for: {}.",
                can.join(", ")
            ));
        }
    }
    let exact = |f: &Filter| {
        matches!(f.op, Op::Equal | Op::NotEqual) && matches!(f.wanted, Wanted::Numbers(_))
    };
    if filters.iter().any(exact) {
        notes.push("Numbers are compared as shown, rounded to 6 digits.".to_string());
    }

    let mut echo = json!({
        "table": query.table,
        "where": filters.iter().map(|f| &f.echo).collect::<Vec<_>>(),
        "limit": limit,
    });
    if let Some((field, descending)) = &sort {
        let order = if *descending { "highest" } else { "lowest" };
        echo["sort"] = json!(format!("{}, {order} first", field.label));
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

/// A nation, with what the mod leaves out because something else in the file says it. A field
/// that is missing would count as not known.
fn nation_row(s: &Snapshot, nation: &Nation) -> Value {
    let mut row = json!(nation);
    let hidden = |field: &str| nation.unknown.iter().any(|u| u == field);
    if let Some(federation) = &nation.federation {
        row["federation"] = json!(federation.name);
    } else if s.federations.is_some() && !hidden("federation") {
        row["federation"] = Value::Null;
        row["boost_month_shared"] = json!(nation.boost_month);
        row["funding_month_shared"] = json!(nation.funding_month);
        for (own, shared) in [
            ("boost_month", "boost_month_shared"),
            ("funding_month", "funding_month_shared"),
        ] {
            if hidden(own) {
                row.as_object_mut().into_iter().for_each(|row| {
                    row.remove(shared);
                });
            }
        }
    }
    match nation.boost_per_completion {
        Some(high) if nation.boost_per_completion_low.is_none() => {
            row["boost_per_completion_low"] = json!(high);
        }
        None if nation.space_program == Some(false) => {
            row["boost_per_completion"] = Value::Null;
            row["boost_per_completion_low"] = Value::Null;
        }
        _ => {}
    }
    if !hidden("control_points") {
        row[PRIORITIES] = json!(my_priorities(s, nation));
    }
    row
}

/// A site for a base, with its body.
fn site_row(body: &SpaceBody, site: &HabSite) -> Value {
    let mut row = json!(site);
    row["name"] = json!(site.site);
    row["id"] = json!(format!("{}: {}", body.name, site.site));
    row["body"] = json!(body.name);
    row["base"] = json!(site.base.as_ref().map(|base| &base.name));
    let mut unknown = site.unknown.clone();
    unknown.extend(not_known(site).iter().map(|field| field.to_string()));
    if let Some(free) = is_free(site) {
        row["free"] = json!(free);
    }
    if site.monthly_output.is_none() {
        unknown.push("monthly_output".to_string());
    }
    let price = site.outpost.as_ref();
    match price.map(|price| price.cost.get("Boost").copied().unwrap_or(0.0)) {
        Some(boost) => row["outpost_boost"] = json!(boost),
        // Of a taken site there is none.
        None if is_free(site) == Some(false) => row["outpost_boost"] = Value::Null,
        None => unknown.push("outpost_boost".to_string()),
    }
    unknown.sort_unstable();
    unknown.dedup();
    row["unknown"] = json!(unknown);
    row
}

/// What each point of the player invests in, such as "Boost 3, Knowledge 1 (Executive)". Points
/// with the same weights share a line.
fn my_priorities(s: &Snapshot, nation: &Nation) -> Vec<String> {
    let mut lines: Vec<(String, Vec<String>)> = Vec::new();
    for point in nation.control_points.iter().filter(|p| is_mine(s, p)) {
        let weights = match &point.priorities {
            None => "not known".to_string(),
            Some(weights) => {
                let mut weights: Vec<_> = weights.iter().filter(|(_, x)| **x > 0.0).collect();
                weights.sort_by(|a, b| b.1.total_cmp(a.1));
                let weights: Vec<_> = weights.iter().map(|(p, x)| format!("{p} {x}")).collect();
                match weights.is_empty() {
                    true => "none set".to_string(),
                    false => weights.join(", "),
                }
            }
        };
        let kind = point.type_.to_string();
        match lines.iter_mut().find(|(same, _)| *same == weights) {
            Some((_, points)) => points.push(kind),
            None => lines.push((weights, vec![kind])),
        }
    }
    let line =
        |(weights, points): (String, Vec<String>)| format!("{weights} ({})", points.join(", "));
    lines.into_iter().map(line).collect()
}

impl<'a> Records<'a> {
    /// With what has to be said about the rows of this table.
    fn new(
        templates: &Templates,
        s: &'a Snapshot,
        table: Table,
    ) -> Result<(Self, Vec<String>), String> {
        let mut notes = Vec::new();
        let rows = match table {
            Table::Nations => s.nations.iter().map(|n| nation_row(s, n)).collect(),
            Table::Councilors => json!(s.councilors),
            Table::Habs => json!(s.habs),
            Table::Fleets => json!(s.fleets),
            Table::Factions => {
                let factions = s
                    .factions
                    .iter()
                    .map(|f| match f.id == s.player_faction.id {
                        true => own_faction(s, f),
                        false => json!(f),
                    });
                factions.collect()
            }
            Table::Research => {
                let (rows, about) = research::table::rows(templates, s)?;
                notes = about;
                rows.into()
            }
            Table::Sites => {
                let bodies = s.space_bodies.as_ref();
                let bodies = bodies.ok_or_else(|| mod_version::section_not_known(s))?;
                let sites = bodies.iter().flat_map(|body| {
                    let sites = body.sites.iter();
                    sites.map(|site| site_row(body, site))
                });
                sites.collect()
            }
        };
        let records = Self {
            snapshot: s,
            table,
            properties: table.properties(),
            rows: match rows {
                Value::Array(rows) => rows,
                _ => Vec::new(),
            },
        };
        Ok((records, notes))
    }

    fn fields<'b>(
        &self,
        names: impl IntoIterator<Item = &'b String>,
    ) -> Result<Vec<Field>, String> {
        let mut fields: Vec<Field> = Vec::new();
        for name in names {
            let field = self.field(name)?;
            if !fields.iter().any(|f| f.label == field.label) {
                fields.push(field);
            }
        }
        Ok(fields)
    }

    fn field(&self, asked: &str) -> Result<Field, String> {
        let (base, rest) = match asked.trim().split_once('.') {
            Some((base, rest)) => (base.trim(), Some(rest.trim())),
            None => (asked.trim(), None),
        };
        // The schema marks a list so.
        let as_list = base.strip_suffix("[]");
        let base = fold(as_list.unwrap_or(base));
        let property = self
            .properties
            .iter()
            .map(|(name, property)| (name.as_str(), kind(property)))
            .chain(
                DERIVED
                    .iter()
                    .filter(|_| self.table == Table::Nations)
                    .map(|(name, _)| (*name, Kind::Number)),
            )
            .find(|(name, _)| fold(name) == base);
        let property = property.filter(|(_, kind)| as_list.is_none() || *kind == Kind::List);
        let Some((base, kind)) = property else {
            return Err(self.no_field(asked));
        };
        let field = |label: String, key: &str, part, kind| Field {
            label,
            base: base.to_string(),
            key: key.to_string(),
            part,
            kind,
        };
        match (kind, rest) {
            (_, Some(faction)) if base == HELD => {
                let faction = &find_faction(self.snapshot, faction)?.name;
                Ok(field(format!("{base}.{faction}"), faction, Part::Key, kind))
            }
            (_, None) if base == HELD => {
                Err(format!("`{HELD}` needs a faction: `{HELD}.<faction>`."))
            }
            (Kind::Map, Some(key)) => {
                let key = self.key(base, key)?;
                Ok(field(
                    format!("{base}.{key}"),
                    &key,
                    Part::Key,
                    Kind::Number,
                ))
            }
            (Kind::List, Some(rest)) if fold(rest) == "count" => Ok(field(
                format!("{base}.count"),
                "",
                Part::Count,
                Kind::Number,
            )),
            // Other tools return a faction as {id, name}.
            (Kind::Faction, Some(rest)) if fold(rest) == "name" => {
                Ok(field(base.to_string(), "", Part::Whole, kind))
            }
            (_, None) => Ok(field(base.to_string(), "", Part::Whole, kind)),
            _ => Err(self.no_field(asked)),
        }
    }

    fn no_field(&self, asked: &str) -> String {
        let names = self.table.field_names();
        let close = close_names(names.iter().map(String::as_str), &fold(asked));
        let close = match close[..] {
            [] => String::new(),
            _ => format!(" Closest: {}.", close.join(", ")),
        };
        format!(
            "{} have no field `{asked}`.{close} Fields: {}.",
            self.table.name(),
            names.join(", ")
        )
    }

    /// The key of the map `base` that `asked` names.
    fn key(&self, base: &str, asked: &str) -> Result<String, String> {
        let prefix = format!("{base}.");
        let mut keys = BTreeSet::new();
        for row in &self.rows {
            let map = row[base].as_object();
            keys.extend(map.into_iter().flat_map(Map::keys).map(String::as_str));
            // A hidden key can be asked for too: the answer is that it is unknown.
            keys.extend(unknown(row).filter_map(|field| field.strip_prefix(&prefix)));
        }
        let keys: Vec<String> = keys.into_iter().map(str::to_string).collect();
        if keys.is_empty() {
            // Nothing to check it against, and no row that could have it.
            return Ok(asked.to_string());
        }
        // Keys have no ids, so no number may match one.
        match find(&keys, asked, |_| i64::MIN, |key| key) {
            Match::One(key) => Ok(key.clone()),
            _ => Err(format!(
                "`{base}` has no single key `{asked}`. Keys: {}.",
                keys.join(", ")
            )),
        }
    }

    fn cell(&self, field: &Field, row: &Value) -> Cell {
        let is_unknown = |name: &str| unknown(row).any(|field| field == name);
        let base = field.base.as_str();
        if DERIVED.iter().any(|(name, _)| *name == base) {
            return self.derived(field, row);
        }
        // An optional field of the contract: a file of an older mod lacks it, and
        // does not name it in `unknown` either. Except `arrival`: `older_files` lists
        // it for every fleet that must have one, so elsewhere there is no transfer.
        if row.get(base).is_none() {
            if base == "arrival" && !is_unknown(base) {
                return Cell::Nothing;
            }
            return Cell::Unknown;
        }
        let value = &row[base];
        match field.part {
            Part::Key => match &value[&field.key] {
                _ if is_unknown(&field.label) => Cell::Unknown,
                Value::Null if is_unknown(base) => Cell::Unknown,
                Value::Null => Cell::Nothing,
                value => number(value),
            },
            _ if value.is_null() && is_unknown(base) => Cell::Unknown,
            _ if value.is_null() => Cell::Nothing,
            Part::Count if is_unknown(base) => Cell::Unknown,
            Part::Count => Cell::Number(value.as_array().map_or(0, Vec::len) as f64),
            Part::Whole => match field.kind {
                Kind::List => Cell::List {
                    items: value.as_array().into_iter().flatten().map(item).collect(),
                    partial: is_unknown(base),
                },
                Kind::Map => Cell::Map {
                    map: value.clone(),
                    partial: unknown(row).any(|name| {
                        let key = name.strip_prefix(base);
                        key.is_some_and(|key| key.starts_with('.'))
                    }),
                },
                // The name of an unidentified councilor is "Unknown", and hidden.
                _ if is_unknown(base) => Cell::Unknown,
                Kind::Number => number(value),
                Kind::Flag => Cell::Flag(value == &json!(true)),
                Kind::Text | Kind::Faction => Cell::Text(item(value)),
            },
        }
    }

    /// The value to compare or rank by: a number as the answer shows it. The
    /// game stores 3.3 as 3.299999952, which must count as 3.3.
    fn comparable(&self, field: &Field, row: &Value) -> Cell {
        match self.cell(field, row) {
            Cell::Number(n) => Cell::Number(field.as_shown(n)),
            cell => cell,
        }
    }

    fn derived(&self, field: &Field, row: &Value) -> Cell {
        let is_unknown = |name: &str| unknown(row).any(|field| field == name);
        if is_unknown("control_points") {
            return Cell::Unknown;
        }
        let points = row["control_points"].as_array();
        let count = |held: &dyn Fn(&Value) -> bool| {
            let points = points.into_iter().flatten();
            points.filter(|point| held(&point["faction"])).count() as f64
        };
        let all = count(&|_| true);
        Cell::Number(match field.base.as_str() {
            "control_point_count" => all,
            "free_control_points" => count(&Value::is_null),
            "my_control_points" => count(&|f| f["id"] == self.snapshot.player_faction.id),
            HELD => count(&|f| f["name"] == *field.key),
            _ if is_unknown("gdp") => return Cell::Unknown,
            _ if all == 0.0 => return Cell::Nothing,
            _ => row["gdp"].as_f64().unwrap_or_default() / all,
        })
    }

    /// Checks a condition before any row is judged, so that a mistake in it is
    /// an error, and a value that no row has is a note. Either would otherwise
    /// look like "there are none".
    fn filter(&self, condition: &Condition, notes: &mut Vec<String>) -> Result<Filter, String> {
        let field = self.field(&condition.field)?;
        let op = condition.op;
        let label = field.label.clone();
        let refuse = |why: &str| Err(format!("Condition on `{label}`: {why}"));

        if op == Op::IsUnknown {
            let asked = match condition.value {
                None | Some(Value::Null | Value::Bool(true)) => true,
                Some(Value::Bool(false)) => false,
                _ => return refuse("`is_unknown` takes no value, or false for known ones."),
            };
            let state = match (field.kind, asked) {
                (Kind::List | Kind::Map, true) => "unknown, at least in part",
                (_, true) => "unknown",
                (_, false) => "known",
            };
            return Ok(Filter {
                echo: format!("{label} is {state}"),
                field,
                op,
                wanted: Wanted::Unknown(asked),
                whole_items: false,
            });
        }
        let Some(value) = &condition.value else {
            return refuse("it needs a `value`. Use null to ask for none.");
        };
        if field.kind == Kind::Map {
            return refuse(&format!(
                "it holds several values. Use {}.",
                field.narrower()
            ));
        }
        let is_equality = matches!(op, Op::Equal | Op::NotEqual);
        let mut echoed = value.to_string();
        let mut whole_items = false;
        let is_nation = matches!(self.table, Table::Nations) && field.base == "name";
        let wanted = if value.is_null() {
            if !is_equality {
                return refuse("null, which asks for none, works only with = and !=.");
            }
            echoed = "none".to_string();
            Wanted::Nothing
        } else {
            let allowed: &[Op] = match field.kind {
                Kind::Number => &[
                    Op::Equal,
                    Op::NotEqual,
                    Op::Less,
                    Op::AtMost,
                    Op::More,
                    Op::AtLeast,
                ],
                Kind::Flag => &[Op::Equal, Op::NotEqual],
                Kind::Text | Kind::Faction => &[Op::Equal, Op::NotEqual, Op::Contains],
                Kind::List | Kind::Map => &[Op::Contains],
            };
            if !allowed.contains(&op) {
                let allowed: Vec<_> = allowed.iter().map(|op| op.text()).collect();
                let counted = match field.kind {
                    Kind::List => {
                        format!(", = or != with null, and all comparisons with `{label}.count`")
                    }
                    _ => String::new(),
                };
                return refuse(&format!(
                    "`{}` does not work here. Allowed: {}{counted}.",
                    op.text(),
                    allowed.join(", ")
                ));
            }
            let values = match value {
                Value::Array(values) if is_equality && !values.is_empty() => &values[..],
                Value::Array(_) => {
                    return refuse("a list of values works only with = and !=, and not empty.");
                }
                value => std::slice::from_ref(value),
            };
            match field.kind {
                Kind::Number => {
                    let numbers: Option<Vec<f64>> = values.iter().map(as_number).collect();
                    let Some(numbers) = numbers else {
                        return refuse("the value must be a number.");
                    };
                    if field.base == "public_opinion" && numbers.iter().any(|n| *n > 1.0) {
                        return refuse("public opinion runs from 0 to 1, so 30% is 0.3.");
                    }
                    Wanted::Numbers(numbers.into_iter().map(|n| field.as_shown(n)).collect())
                }
                Kind::Flag => match value {
                    Value::Bool(flag) => Wanted::Flag(*flag),
                    Value::String(text) if text == "true" => Wanted::Flag(true),
                    Value::String(text) if text == "false" => Wanted::Flag(false),
                    _ => return refuse("the value must be true or false."),
                },
                _ => {
                    let mut texts = Vec::new();
                    let mut is_short = false;
                    for value in values {
                        let text = match value {
                            Value::String(text) if !text.trim().is_empty() => text.trim(),
                            Value::Number(id) => &id.to_string(),
                            _ => return refuse("the value must be a text."),
                        };
                        texts.push(match field.kind {
                            Kind::Faction if is_equality => {
                                let found = find_faction(self.snapshot, text);
                                found
                                    .map_err(|e| format!("{e} Use null for nobody."))?
                                    .name
                                    .clone()
                            }
                            _ if is_nation => {
                                let why = |e| {
                                    format!("`{label}`: {e} For all: `federation` = its full name.")
                                };
                                let nation = target::nation(self.snapshot, text);
                                if nation.is_none() {
                                    target::not_a_federation(self.snapshot, text).map_err(why)?;
                                }
                                nation.map_or(text, |n| &n.name).to_string()
                            }
                            _ => match self.full_name(&field, text) {
                                Some(full) => {
                                    is_short = true;
                                    full
                                }
                                None => text.to_string(),
                            },
                        });
                    }
                    if is_nation || is_short || (field.kind == Kind::Faction && is_equality) {
                        echoed = match &texts[..] {
                            [one] => json!(one).to_string(),
                            all => json!(all).to_string(),
                        };
                    }
                    whole_items = self.check_texts(&field, op, &texts, notes);
                    Wanted::Texts(texts.iter().map(|text| fold(text)).collect())
                }
            }
        };
        Ok(Filter {
            echo: format!("{label} {} {echoed}", op.text()),
            field,
            op,
            wanted,
            whole_items,
        })
    }

    /// The name of a nation or federation for a short one such as "USA", in a field that has them.
    fn full_name(&self, field: &Field, text: &str) -> Option<String> {
        let name = match field.base.as_str() {
            "federation" => &target::federation(self.snapshot, text)?.name,
            "allies" | "rivals" | "wars" | "location" | "mission_target" => {
                &target::nation(self.snapshot, text)?.name
            }
            _ => return None,
        };
        (fold(name) != fold(text)).then(|| name.clone())
    }

    /// Notes a value that no row has, and how `contains` read a part of an item.
    /// Returns whether a list is to be searched for the whole item: otherwise
    /// "Niger" would also find the allies of Nigeria.
    fn check_texts(
        &self,
        field: &Field,
        op: Op,
        texts: &[String],
        notes: &mut Vec<String>,
    ) -> bool {
        let mut values = BTreeSet::new();
        for row in &self.rows {
            match self.cell(field, row) {
                Cell::Text(text) => {
                    values.insert(text);
                }
                Cell::List { items, .. } => values.extend(items),
                _ => {}
            }
        }
        // A control point's text is made here and has several parts, so a search
        // for one part must not stop at the points that have nothing else.
        let is_list = field.kind == Kind::List && field.base != "control_points";
        let is_whole = |wanted: &str| values.iter().any(|value| fold(value) == wanted);
        let mut whole_items = false;
        for text in texts {
            let wanted = fold(text);
            let containing: Vec<&str> = values
                .iter()
                .filter(|value| fold(value).contains(&wanted))
                .map(String::as_str)
                .collect();
            let found = match op {
                Op::Contains => !containing.is_empty(),
                // A faction that exists but holds nothing is a plain answer.
                _ => field.kind == Kind::Faction || is_whole(&wanted),
            };
            if !found {
                let close = match containing[..] {
                    [] => close_names(values.iter().map(String::as_str), &wanted),
                    _ => containing.iter().take(5).map(|s| s.to_string()).collect(),
                };
                let close = match close[..] {
                    [] => String::new(),
                    _ => format!(" Close values: {}.", close.join(", ")),
                };
                let nation =
                    field.base == "location" && target::nation(self.snapshot, text).is_some();
                let why = match nation {
                    true => "a place on Earth is given without its nation. Ask by city or region.",
                    false => "check the spelling.",
                };
                notes.push(format!(
                    "No row is known to have \"{text}\" in `{}`: {why}{close}",
                    field.label
                ));
            } else if is_list && is_whole(&wanted) {
                whole_items = true;
                let others: Vec<&str> = containing
                    .into_iter()
                    .filter(|value| fold(value) != wanted)
                    .collect();
                if !others.is_empty() {
                    notes.push(format!(
                        "\"{text}\" matched only items of exactly that name, so not: {}.",
                        some_of(&others)
                    ));
                }
            } else if is_list {
                notes.push(format!(
                    "\"{text}\" matched as part of: {}.",
                    some_of(&containing)
                ));
            }
        }
        whole_items
    }

    fn judge(&self, filter: &Filter, row: &Value) -> Verdict {
        let yes = |holds: bool| if holds { Verdict::Yes } else { Verdict::No };
        let cell = self.comparable(&filter.field, row);
        let negated = filter.op == Op::NotEqual;
        match (&filter.wanted, &cell) {
            (
                Wanted::Unknown(asked),
                Cell::Unknown | Cell::List { partial: true, .. } | Cell::Map { partial: true, .. },
            ) => yes(*asked),
            (Wanted::Unknown(asked), _) => yes(!asked),
            (_, Cell::Unknown) => Verdict::Unknown,
            // An empty list that may be incomplete does not mean none.
            (Wanted::Nothing, Cell::List { items, partial }) => match items.is_empty() {
                true if *partial => Verdict::Unknown,
                is_empty => yes(is_empty != negated),
            },
            (Wanted::Nothing, cell) => yes(matches!(cell, Cell::Nothing) != negated),
            (_, Cell::Nothing) => match filter.op {
                Op::Less | Op::AtMost | Op::More | Op::AtLeast => Verdict::NothingToCompare,
                _ => yes(negated),
            },
            (Wanted::Numbers(wanted), Cell::Number(n)) => yes(match filter.op {
                Op::Less => *n < wanted[0],
                Op::AtMost => *n <= wanted[0],
                Op::More => *n > wanted[0],
                Op::AtLeast => *n >= wanted[0],
                _ => wanted.contains(n) != negated,
            }),
            (Wanted::Flag(wanted), Cell::Flag(flag)) => yes((wanted == flag) != negated),
            (Wanted::Texts(wanted), Cell::Text(text)) => {
                let text = fold(text);
                yes(match filter.op {
                    Op::Contains => text.contains(&wanted[0]),
                    _ => wanted.contains(&text) != negated,
                })
            }
            (Wanted::Texts(wanted), Cell::List { items, partial }) => {
                let holds = items.iter().any(|item| match filter.whole_items {
                    true => fold(item) == wanted[0],
                    false => fold(item).contains(&wanted[0]),
                });
                match holds {
                    false if *partial => Verdict::Unknown,
                    holds => yes(holds),
                }
            }
            // `filter` accepts only values of the field's kind.
            _ => Verdict::Unknown,
        }
    }

    /// The row as an answer shows it, with the `unknown` that explains its nulls.
    fn show(&self, row: &Value, fields: &[Field]) -> Value {
        let mut shown = Map::new();
        shown.insert("name".to_string(), row["name"].clone());
        shown.insert("id".to_string(), row["id"].clone());
        let mut hidden = BTreeSet::new();
        for field in fields {
            let value = match self.cell(field, row) {
                Cell::Unknown => {
                    hidden.insert(field.label.clone());
                    Value::Null
                }
                Cell::Nothing => Value::Null,
                Cell::Number(n) => rounded(n),
                Cell::Text(text) => json!(text),
                Cell::Flag(flag) => json!(flag),
                Cell::List { items, partial } => {
                    if partial {
                        hidden.insert(field.label.clone());
                    }
                    json!(items)
                }
                Cell::Map { mut map, .. } => {
                    let prefix = format!("{}.", field.label);
                    let keys = unknown(row).filter(|name| name.starts_with(&prefix));
                    hidden.extend(keys.map(str::to_string));
                    for value in map.as_object_mut().into_iter().flat_map(Map::values_mut) {
                        *value = value.as_f64().map_or(Value::Null, rounded);
                    }
                    map
                }
            };
            // Name and id are already there, and are never null.
            shown.entry(field.label.clone()).or_insert(value);
        }
        if !hidden.is_empty() {
            shown.insert("unknown".to_string(), json!(hidden));
        }
        Value::Object(shown)
    }

    fn total(&self, field: &Field, matches: &[&Value]) -> Value {
        let (mut sum, mut over, mut unknown, mut none) = (0.0, 0, Vec::new(), 0);
        for row in matches {
            match self.cell(field, row) {
                Cell::Number(n) => {
                    sum += n;
                    over += 1;
                }
                Cell::Unknown => unknown.push(called(row)),
                _ => none += 1,
            }
        }
        let average = if over > 0 {
            rounded(sum / f64::from(over))
        } else {
            Value::Null
        };
        let mut total = json!({ "sum": rounded(sum), "average": average, "over": over });
        if none > 0 {
            total["none"] = json!(none);
        }
        if !unknown.is_empty() {
            // A 0 made of unknown parts only would read as a real 0.
            if over == 0 {
                total["sum"] = Value::Null;
            }
            total["unknown"] = json!(unknown.len());
            if unknown.len() <= FEW {
                total["unknown_names"] = json!(unknown);
            }
            total["note"] = json!("Known values only. The real sum and average are not known.");
        }
        total
    }
}

impl Field {
    fn as_shown(&self, n: f64) -> f64 {
        // An id is exact, however long.
        if self.base == "id" { n } else { six_digits(n) }
    }

    /// The fields to use in place of one that holds several values.
    fn narrower(&self) -> String {
        match self.kind {
            Kind::Map => format!("`{}.<key>`", self.base),
            _ => format!("`{}.count`", self.base),
        }
    }
}

impl Cell {
    /// Both are known values of one field, so they are of one kind.
    fn order(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Number(a), Self::Number(b)) => a.total_cmp(b),
            (Self::Text(a), Self::Text(b)) => fold(a).cmp(&fold(b)),
            (Self::Flag(a), Self::Flag(b)) => a.cmp(b),
            _ => Ordering::Equal,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Why {
    MayMatch,
    NothingToCompare,
    RankUnknown,
    NothingToRank,
}

/// The rows an answer leaves out for a reason other than a plain mismatch.
#[derive(Default)]
struct LeftOut {
    groups: BTreeMap<(Why, String), Vec<String>>,
    has_temporary_id: bool,
}

impl LeftOut {
    fn add(&mut self, why: Why, fields: &BTreeSet<&str>, row: &Value) {
        let fields: Vec<String> = fields.iter().map(|field| format!("`{field}`")).collect();
        let rows = self.groups.entry((why, fields.join(" and "))).or_default();
        rows.push(called(row));
        self.has_temporary_id |= is_temporary(row);
    }

    fn count(&self, why: Why) -> usize {
        let of_kind = self.groups.iter().filter(|((reason, _), _)| *reason == why);
        of_kind.map(|(_, rows)| rows.len()).sum()
    }

    fn show(&self) -> Value {
        let groups = self.groups.iter().map(|((why, fields), rows)| {
            let why = match why {
                Why::MayMatch => format!("May match: {fields} unknown."),
                Why::NothingToCompare => {
                    format!("No match: {fields} is none, so there is nothing to compare.")
                }
                Why::RankUnknown => format!("Matched, but not ranked or listed: {fields} unknown."),
                Why::NothingToRank => {
                    format!("Matched, but not ranked or listed: {fields} is none.")
                }
            };
            let mut group = json!({ "why": why, "count": rows.len() });
            if rows.len() <= FEW {
                group["names"] = json!(rows);
            }
            group
        });
        groups.collect()
    }
}

fn unknown(row: &Value) -> impl Iterator<Item = &str> {
    let fields = row["unknown"].as_array().into_iter().flatten();
    fields.filter_map(Value::as_str)
}

fn is_temporary(row: &Value) -> bool {
    // The ids of `research` and `sites` are texts.
    row["id"].as_i64().is_some_and(|id| id < 0)
}

fn name(row: &Value) -> &str {
    row["name"].as_str().unwrap_or_default()
}

/// The name, with the id where the name alone may not tell which one it is.
fn called(row: &Value) -> String {
    match row["id"].as_i64() {
        Some(id) if id < 0 || name(row) == "Unknown" => format!("{} (id {id})", name(row)),
        _ => name(row).to_string(),
    }
}

/// One item of a list, or a `Ref`, as text.
fn item(value: &Value) -> String {
    if value["affordable"].is_boolean() {
        return augmentation(value);
    }
    if let Some(module) = value["module"].as_str() {
        return match value["completion"].as_str() {
            Some(date) => format!("{module} until {date}"),
            None => module.to_string(),
        };
    }
    if let Some(priority) = value["priority"].as_str() {
        return investment(priority, value);
    }
    let Some(kind) = value["type"].as_str() else {
        let name = value["name"].as_str().or(value.as_str());
        return name.unwrap_or_default().to_string();
    };
    // A control point.
    let holder = value["faction"]["name"].as_str().unwrap_or("free");
    let mut text = format!("{kind}: {holder}");
    if value["executive"] == true && kind != "Executive" {
        text.push_str(", executive");
    }
    for (flag, words, end) in [
        ("defended", ", defended", "defended_until"),
        ("benefits_disabled", ", benefits disabled", "disabled_until"),
    ] {
        if value[flag] == true {
            text.push_str(words);
            if let Some(date) = value[end].as_str() {
                text.push_str(&format!(" until {date}"));
            }
        }
    }
    text
}

/// Such as "Economy: 64.4 Money + 11.2 Influence per point, can buy 83".
fn investment(priority: &str, value: &Value) -> String {
    let costs = value["cost"].as_object().into_iter().flatten();
    let costs: Vec<_> = costs.map(|(name, n)| format!("{n} {name}")).collect();
    let cost = match costs.is_empty() {
        true => "free".to_string(),
        false => format!("{} per point", costs.join(" + ")),
    };
    format!("{priority}: {cost}, can buy {}", value["can_buy"])
}

/// Such as "+1 Command", "Senator instead of Government" or "without Government".
fn augmentation(value: &Value) -> String {
    let text = |field: &str| value[field].as_str();
    match (text("attribute"), text("gains"), text("loses")) {
        (Some(attribute), _, _) => format!("+1 {attribute}"),
        (_, Some(gains), Some(loses)) => format!("{gains} instead of {loses}"),
        (_, Some(gains), None) => gains.to_string(),
        (_, None, loses) => format!("without {}", loses.unwrap_or_default()),
    }
}

/// The first few, saying how many more there are.
fn some_of(values: &[&str]) -> String {
    let few = values.iter().take(FEW).copied().collect::<Vec<_>>();
    match values.len() - few.len() {
        0 => few.join(", "),
        more => format!("{}, and {more} more", few.join(", ")),
    }
}

fn number(value: &Value) -> Cell {
    value.as_f64().map_or(Cell::Nothing, Cell::Number)
}

/// A number, also one that a client sent as text.
fn as_number(value: &Value) -> Option<f64> {
    match value {
        Value::String(text) => text.trim().parse().ok().filter(|n: &f64| n.is_finite()),
        value => value.as_f64(),
    }
}

/// Six significant digits: more than any screen shows, and short.
fn six_digits(n: f64) -> f64 {
    format!("{n:.5e}").parse().unwrap_or(n)
}

pub(crate) fn rounded(n: f64) -> Value {
    let rounded = six_digits(n);
    if rounded.fract() == 0.0 && rounded.abs() < 1e15 {
        json!(rounded as i64)
    } else {
        json!(rounded)
    }
}

#[cfg(test)]
mod tests;

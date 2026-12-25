//! The rows of a table, its fields, and what a row has in a field.

use std::cmp::Ordering;
use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use super::FEW;
use super::request::{Sort, Table};
use super::rows::{nation_row, site_row};
use super::values::{called, item, number, rounded, six_digits, unknown};
use crate::campaign::{find_faction, own_faction};
use crate::contract::Snapshot;
use crate::mod_version;
use crate::names::{Match, close_names, find, fold};
use crate::research;
use crate::templates::Templates;

const SCHEMA: &str = include_str!("../../../contract/snapshot.schema.json");

const HELD: &str = "control_points_held";

/// Worked out here, a list like those of the contract.
pub(super) const PRIORITIES: &str = "my_priorities";

pub(super) const DERIVED: [(&str, &str); 5] = [
    ("control_point_count", "all"),
    ("free_control_points", "nobody's"),
    ("my_control_points", "yours"),
    (
        HELD,
        "by faction, such as `control_points_held.Humanity First`",
    ),
    ("gdp_per_control_point", "by all, held or not"),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    Number,
    Text,
    Flag,
    /// A `Ref`. In these tables each is a faction, shown by its name.
    Faction,
    List,
    Map,
}

/// What one record has in one field.
#[derive(Debug)]
pub(super) enum Cell {
    Unknown,
    /// Known to be nothing.
    Nothing,
    Number(f64),
    Text(String),
    Flag(bool),
    List {
        items: Vec<String>,
        /// There can be more items, which the player cannot see.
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

pub(super) struct Field {
    /// As answers show it.
    pub label: String,
    /// The property of the record, or the name in `DERIVED`.
    pub base: String,
    key: String,
    part: Part,
    pub kind: Kind,
}

/// What the rows of an answer are sorted by.
pub(super) struct Order {
    pub field: Field,
    pub descending: bool,
}

pub(super) struct Records<'a> {
    pub snapshot: &'a Snapshot,
    pub table: Table,
    properties: Map<String, Value>,
    pub rows: Vec<Value>,
}

impl Table {
    pub fn properties(self) -> Map<String, Value> {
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
    pub fn field_names(self) -> Vec<String> {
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

pub(super) fn kind(property: &Value) -> Kind {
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

impl<'a> Records<'a> {
    /// With what has to be said about the rows of this table.
    pub fn new(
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

    pub fn fields<'b>(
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

    pub fn field(&self, asked: &str) -> Result<Field, String> {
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

    pub fn sort_order(&self, sort: &Sort) -> Result<Order, String> {
        let field = self.field(&sort.field)?;
        if matches!(field.kind, Kind::List | Kind::Map) {
            return Err(format!(
                "Cannot sort by `{}`: it holds several values. Use {}.",
                field.label,
                field.narrower()
            ));
        }
        Ok(Order {
            field,
            descending: sort.descending,
        })
    }

    /// Fields to add up.
    pub fn amounts(&self, names: &[String]) -> Result<Vec<Field>, String> {
        let fields = self.fields(names)?;
        match fields
            .iter()
            .find(|f| f.kind != Kind::Number || f.base == "id")
        {
            Some(field) => Err(format!(
                "Cannot add up `{}`: it is not an amount.",
                field.label
            )),
            None => Ok(fields),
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

    pub fn cell(&self, field: &Field, row: &Value) -> Cell {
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
    pub fn comparable(&self, field: &Field, row: &Value) -> Cell {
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

    /// The row as an answer shows it, with the `unknown` that explains its nulls.
    pub fn show(&self, row: &Value, fields: &[Field]) -> Value {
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

    pub fn total(&self, field: &Field, matches: &[&Value]) -> Value {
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
    pub fn as_shown(&self, n: f64) -> f64 {
        // An id is exact, however long.
        if self.base == "id" { n } else { six_digits(n) }
    }

    /// The fields to use in place of one that holds several values.
    pub fn narrower(&self) -> String {
        match self.kind {
            Kind::Map => format!("`{}.<key>`", self.base),
            _ => format!("`{}.count`", self.base),
        }
    }
}

impl Cell {
    /// Both are known values of one field, so they are of one kind.
    pub fn compare(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Number(a), Self::Number(b)) => a.total_cmp(b),
            (Self::Text(a), Self::Text(b)) => fold(a).cmp(&fold(b)),
            (Self::Flag(a), Self::Flag(b)) => a.cmp(b),
            _ => Ordering::Equal,
        }
    }
}

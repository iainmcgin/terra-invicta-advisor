//! The arguments of `query`: their schema, and how they are read.

use rmcp::model::JsonObject;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};

use super::records::DERIVED;
use super::values::as_number;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Query {
    pub table: Table,
    #[serde(default, rename = "where")]
    pub conditions: Vec<Condition>,
    #[serde(default)]
    pub fields: Vec<String>,
    pub sort: Option<Sort>,
    pub limit: Option<usize>,
    #[serde(default)]
    pub totals: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Table {
    Nations,
    Councilors,
    Habs,
    Fleets,
    Factions,
    Research,
    Sites,
}

impl Table {
    pub fn name(self) -> &'static str {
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
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Condition {
    pub field: String,
    pub op: Op,
    /// The outer `None` is a missing value, which differs from null.
    #[serde(default, deserialize_with = "present")]
    pub value: Option<Value>,
}

fn present<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(value).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Sort {
    pub field: String,
    /// Required: a forgotten direction would turn "most" into "least".
    pub descending: bool,
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
pub(super) enum Op {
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
    /// In the order of the variants.
    pub const ALL: [&str; 8] = ["=", "!=", "<", "<=", ">", ">=", "contains", "is_unknown"];

    pub fn text(self) -> &'static str {
        Self::ALL[self as usize]
    }

    pub fn is_equality(self) -> bool {
        matches!(self, Self::Equal | Self::NotEqual)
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

pub(super) fn parse(given: &JsonObject) -> Result<Query, String> {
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

//! The arguments of `plan_missions`: their schema, and how they are read.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{Map, Value, json};

/// More would not fit in an answer that can still be read.
const MOST_WANTED: usize = 20;

/// Weights beyond these would make rounding matter.
const WEIGHTS: std::ops::RangeInclusive<f64> = 0.001..=1000.0;

/// Completes an error about the form of the arguments.
pub(super) const EXAMPLE: &str = "For example: {\"wanted\": [{\"mission\": \"Purge\", \"target\": \"Kenya (Executive)\", \
    \"weight\": 2}, {\"mission\": \"Crackdown\"}], \"keep\": {\"Influence\": 50}, \"min_chance\": 0.3}";

/// The arguments, described in `schema`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    pub wanted: Vec<Wanted>,
    pub keep: Option<BTreeMap<String, f64>>,
    pub price: Option<BTreeMap<String, f64>>,
    pub min_chance: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Wanted {
    pub mission: String,
    pub target: Option<NameOrId>,
    pub councilor: Option<NameOrId>,
    pub weight: Option<f64>,
}

#[derive(Clone, Deserialize)]
#[serde(untagged, expecting = "expected a name or an id")]
pub(crate) enum NameOrId {
    Name(String),
    Id(i64),
}

impl NameOrId {
    pub fn text(&self) -> String {
        match self {
            Self::Name(name) => name.clone(),
            Self::Id(id) => id.to_string(),
        }
    }
}

/// The JSON Schema of the arguments.
pub fn schema() -> Map<String, Value> {
    let name_or_id = |description: &str| json!({"type": "string", "description": description});
    let schema = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["wanted"],
        "properties": {
            "wanted": {
                "type": "array",
                "minItems": 1,
                "maxItems": MOST_WANTED,
                "description": "The missions worth doing. Each entry is used at most once: repeat it for \
                    several targets.",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["mission"],
                    "properties": {
                        "mission": {
                            "type": "string",
                            "description": "Its name or dataName, not an id."
                        },
                        "target": name_or_id("Default: any."),
                        "councilor": name_or_id("The only one who may do it."),
                        "weight": {
                            "type": "number",
                            "minimum": WEIGHTS.start(),
                            "maximum": WEIGHTS.end(),
                            "default": 1,
                            "description": "Of a success, compared with the others."
                        }
                    }
                }
            },
            "keep": {
                "type": "object",
                "additionalProperties": {"type": "number", "minimum": 0},
                "description": "Amounts not to spend, such as {\"Influence\": 50}."
            },
            "price": {
                "type": "object",
                "additionalProperties": {"type": "number", "minimum": 0},
                "description": "Chance that one unit must buy. Default: Influence and Operations 0.001, \
                    Money 0.0001. 0: free to spend."
            },
            "min_chance": {
                "type": "number",
                "minimum": 0,
                "maximum": 1,
                "description": "Leaves out lower chances: 0.5 is 50%."
            }
        }
    });
    schema.as_object().cloned().unwrap_or_default()
}

/// The arguments with two slips put right: one entry without its list, and
/// numbers written as text.
fn lenient(mut arguments: Map<String, Value>) -> Value {
    fn number(value: &mut Value) {
        let parsed = value.as_str().and_then(|text| text.trim().parse().ok());
        if let Some(number) = parsed.and_then(serde_json::Number::from_f64) {
            *value = Value::Number(number);
        }
    }
    if let Some(wanted) = arguments.get_mut("wanted") {
        if wanted.is_object() {
            *wanted = json!([wanted.take()]);
        }
        for entry in wanted.as_array_mut().into_iter().flatten() {
            if let Some(weight) = entry.get_mut("weight") {
                number(weight);
            }
        }
    }
    if let Some(min_chance) = arguments.get_mut("min_chance") {
        number(min_chance);
    }
    for name in ["keep", "price"] {
        let amounts = arguments.get_mut(name).and_then(Value::as_object_mut);
        amounts.into_iter().flatten().for_each(|(_, v)| number(v));
    }
    Value::Object(arguments)
}

pub(super) fn parse(arguments: &Map<String, Value>) -> Result<Request, String> {
    let request: Request =
        serde_path_to_error::deserialize(lenient(arguments.clone())).map_err(|error| {
            let place = error.path().to_string();
            let place = if place == "." {
                "the arguments"
            } else {
                &place
            };
            format!(
                "plan_missions cannot read {place}: {}. {EXAMPLE}",
                error.inner()
            )
        })?;
    if request.wanted.is_empty() || request.wanted.len() > MOST_WANTED {
        return Err(format!(
            "`wanted` must have 1 to {MOST_WANTED} entries. It has {}. {EXAMPLE}",
            request.wanted.len()
        ));
    }
    for (i, wanted) in request.wanted.iter().enumerate() {
        if wanted.weight.is_some_and(|w| !WEIGHTS.contains(&w)) {
            return Err(format!(
                "`wanted[{i}].weight` must be from {} to {}. Leave out what you do not want done.",
                WEIGHTS.start(),
                WEIGHTS.end()
            ));
        }
    }
    if request
        .min_chance
        .is_some_and(|c| !(0.0..=1.0).contains(&c))
    {
        return Err("`min_chance` must be from 0 to 1: 0.5 is 50%.".to_string());
    }
    Ok(request)
}

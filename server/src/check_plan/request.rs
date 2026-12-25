//! The arguments of `check_plan`: their schema, and how they are read.

use rmcp::model::JsonObject;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::missions::NameOrId;

const MOST: usize = 12;

const EXAMPLE: &str = "For example: {\"missions\": [{\"councilor\": \"Rand\", \"mission\": \"Purge\", \
    \"target\": \"Kenya (Executive)\", \"spend\": 8}], \"launches\": [{\"kind\": \"outpost\", \"body\": \
    \"Luna\", \"site\": \"Peary Crater\"}], \"investments\": [{\"nation\": \"France\", \"priority\": \
    \"Boost\", \"amount\": 2}], \"orgs\": [{\"org\": \"CERN\", \"councilor\": \"Rand\"}]}";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    #[serde(default)]
    pub missions: Vec<PlannedMission>,
    #[serde(default)]
    pub launches: Vec<PlannedLaunch>,
    #[serde(default)]
    pub investments: Vec<PlannedInvestment>,
    #[serde(default)]
    pub orgs: Vec<PlannedOrg>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PlannedMission {
    pub councilor: NameOrId,
    pub mission: String,
    pub target: Option<NameOrId>,
    pub spend: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PlannedLaunch {
    pub kind: String,
    pub body: NameOrId,
    pub site: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PlannedInvestment {
    pub nation: NameOrId,
    pub priority: String,
    pub amount: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PlannedOrg {
    pub org: NameOrId,
    pub councilor: NameOrId,
}

pub(crate) fn schema() -> JsonObject {
    let name_or_id = || json!({"type": "string"});
    let list = |description: &str, required: Value, properties: Value| {
        json!({
            "type": "array",
            "maxItems": MOST,
            "description": description,
            "items": {
                "type": "object",
                "additionalProperties": false,
                "required": required,
                "properties": properties,
            },
        })
    };
    let schema = json!({
        "type": "object",
        "additionalProperties": false,
        "required": [],
        "properties": {
            "missions": list(
                "New ones only: those already assigned that stay are counted. Names as in `evaluate_mission`.",
                json!(["councilor", "mission"]),
                json!({
                    "councilor": name_or_id(),
                    "mission": {"type": "string"},
                    "target": name_or_id(),
                    "spend": {
                        "type": "number",
                        "minimum": 0,
                        "description": "Where it can be chosen. Default 0.",
                    },
                }),
            ),
            "launches": list(
                "From Earth. `site` is for an outpost.",
                json!(["kind", "body"]),
                json!({
                    "kind": {
                        "type": "string",
                        "enum": ["probe", "outpost", "platform"],
                        "description": "outpost: a first base, platform: a first station.",
                    },
                    "body": name_or_id(),
                    "site": {"type": "string"},
                }),
            ),
            "investments": list(
                "Direct investments.",
                json!(["nation", "priority", "amount"]),
                json!({
                    "nation": name_or_id(),
                    "priority": {
                        "type": "string",
                        "description": "As in `direct_investment` of `get_nation`.",
                    },
                    "amount": {
                        "type": "integer",
                        "minimum": 1,

                    },
                }),
            ),
            "orgs": list(
                "From market or pool.",
                json!(["org", "councilor"]),
                json!({
                    "org": name_or_id(),
                    "councilor": name_or_id(),
                }),
            ),
        },
    });
    schema.as_object().cloned().unwrap_or_default()
}

/// The arguments with small slips put right: one item without its list, null, and numbers
/// written as text.
pub(super) fn parse(given: &JsonObject) -> Result<Request, String> {
    let mut given = given.clone();
    given.retain(|_, value| !value.is_null());
    for list in given.values_mut() {
        if list.is_object() {
            *list = json!([list.take()]);
        }
        for item in list.as_array_mut().into_iter().flatten() {
            for field in ["spend", "amount"] {
                let Some(value) = item.get_mut(field) else {
                    continue;
                };
                if let Some(number) = value.as_str().and_then(|t| t.trim().parse::<f64>().ok()) {
                    // It would become null, and so "none given".
                    if !number.is_finite() {
                        return Err(format!("`{field}` must be a number, not {number}."));
                    }
                    *value = json!(number);
                }
            }
        }
    }
    let request: Request =
        serde_path_to_error::deserialize(Value::Object(given)).map_err(|error| {
            let place = error.path().to_string();
            let place = if place == "." { "the plan" } else { &place };
            format!(
                "check_plan cannot read {place}: {}. {EXAMPLE}",
                error.inner()
            )
        })?;
    let lengths = [
        request.missions.len(),
        request.launches.len(),
        request.investments.len(),
        request.orgs.len(),
    ];
    if lengths == [0; 4] {
        return Err(format!("The plan is empty. {EXAMPLE}"));
    }
    if lengths.iter().any(|length| *length > MOST) {
        return Err(format!("Each list can have at most {MOST} items."));
    }
    let below = |m: &PlannedMission| m.spend.is_some_and(|spend| spend < 0.0);
    if request.missions.iter().any(below) {
        return Err("`spend` cannot be below 0.".to_string());
    }
    Ok(request)
}

//! The techs and projects that the game shows, as rows for `query`.

use serde_json::{Value, json};

use super::{Node, Path, Research, Status};
use crate::contract::Snapshot;
use crate::effects;
use crate::rounding::round2;
use crate::templates::TemplateType::{Project, Tech};
use crate::templates::{Templates, View, text};

/// The fields of a row, in the form of the contract's schema. `id` is the dataName, which
/// the other tools take.
pub(crate) const FIELDS: &str = r#"{
    "id": { "type": "string" },
    "name": { "type": "string" },
    "type": { "type": "string" },
    "status": { "type": "string" },
    "paused": { "type": "boolean" },
    "category": { "type": "string" },
    "cost": { "type": ["number", "null"] },
    "cost_at_least": { "type": ["number", "null"] },
    "points_left": { "type": ["number", "null"] },
    "effects": { "type": "array" }
}"#;

/// The rows, and what has to be said about them.
pub(crate) fn rows(
    templates: &Templates,
    s: &Snapshot,
) -> Result<(Vec<Value>, Vec<String>), String> {
    let records = templates.read_all()?;
    let view = View::new(&records, Some(s));
    let research = Research::new(&records, &view, s);
    let files = effects::Files::read(&templates.dir);
    let faction = s.player_faction.name.as_str();

    let shown = records
        .iter()
        .filter(|(t, record)| matches!(t, Tech | Project) && view.shows(*t, record))
        .map(|(t, record)| Node { t: *t, record });
    let row = |node: Node| {
        let status = research.status(node);
        let points = research.points(node);
        let is_done = matches!(status, Status::Completed | Status::Closed);
        let left = if is_done { None } else { points.left() };
        let mut unknown = Vec::new();
        if points.cost.is_none() {
            unknown.push("cost");
        }
        if left.is_none() && !is_done {
            unknown.push("points_left");
        }
        let mut row = json!({
            "id": node.id(),
            "name": node.name(),
            "type": if node.t == Tech { "tech" } else { "project" },
            "status": status.name(),
            "paused": research.is_paused(node),
            "category": text(node.record, "techCategory"),
            "cost": points.cost.map(round2),
            "cost_at_least": points.cost_at_least.map(round2),
            "points_left": left.map(round2),
            "effects": [],
        });
        match &files {
            Ok(files) => {
                let effects = node.record.get("effects").and_then(Value::as_array);
                let ids = effects.into_iter().flatten().filter_map(Value::as_str);
                row["effects"] = ids.filter_map(|id| files.line(id, Some(faction))).collect();
            }
            Err(_) => unknown.push("effects"),
        }
        row["unknown"] = json!(unknown);
        row
    };
    let rows: Vec<Value> = shown.map(row).collect();

    let mut notes = vec![research.cost_note()];
    if rows.iter().any(|row| !row["cost_at_least"].is_null()) {
        notes.push(
            "What can be repeated costs more each time, so its cost is not known once it was \
             finished: see `cost_at_least`. `lookup_template` has the cost of the first time."
                .to_string(),
        );
    }
    // Projects are shown only in a scenario that has them, but every tech counts as shown.
    let tags = |tech: &&Node| tech.record.get("scenarioTags").is_some();
    let steps = research.techs.iter().filter(tags).copied().collect();
    notes.extend(research.conditions(&Path {
        steps,
        needs_hidden: false,
    }));
    if let Err(error) = &files {
        notes.push(format!("The effects are not known. {error}"));
    }
    Ok((rows, notes))
}

//! What the game tells of a mission before it is chosen.
//!
//! The mission list and the codex show `TIMissionTemplate.get_description` and, in the
//! list, when the mission resolves (`get_descriptionWithTiming`). The texts of success
//! and failure come only in the report afterwards, and some tell of the plot, so they
//! are left out.

use std::path::Path;

use serde_json::{Value, json};

use crate::contract::Snapshot;
use crate::effects::texts;
use crate::rules::plain;
use crate::templates::{Record, text};

const FILE: &str = "TIMissionTemplate";

/// Returns whether the player can read the mission's description.
///
/// `in_codex` is whether the codex lists it: `CodexController.HandleMissionTemplate`. A mission
/// that is only known from another faction's councilor has a description on no screen.
pub(crate) fn shows(mission: &Record, in_codex: bool, s: Option<&Snapshot>) -> bool {
    let name = text(mission, "display_name").to_lowercase();
    let mine = s.into_iter().flat_map(|s| &s.councilors);
    let mut mine = mine
        .filter(|councilor| councilor.is_mine)
        .flat_map(|councilor| councilor.missions.iter().flatten());
    in_codex || mine.any(|mission| mission.to_lowercase() == name)
}

/// Adds the description and the time of `mission` to `answer`.
pub(crate) fn add(templates: &Path, mission: &Record, answer: &mut Value) {
    let texts = match texts(templates, FILE) {
        Ok(texts) => texts,
        Err(error) => {
            answer["description_note"] = json!(format!("There is no description. {error}"));
            return;
        }
    };
    let id = text(mission, "dataName");
    match texts.get(&format!("{FILE}.description.{id}")) {
        Some(description) => answer["description"] = json!(plain(description)),
        None => {
            answer["description_note"] = json!("The game's files have no description of it.");
        }
    }
    let order = mission.get("resolutionOrder").and_then(Value::as_i64);
    let timing = order.and_then(|order| texts.get(&format!("TIMission.Timing.{order}")));
    if let Some(timing) = timing {
        answer["timing"] = json!(plain(timing));
    }
}

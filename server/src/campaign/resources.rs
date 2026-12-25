//! What the player holds and earns, and what is known of the rivals' stocks.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::{own_faction, player, remove, remove_what_the_budget_has, shorten_numbers};
use crate::contract::{Faction, PlayerObjective, Snapshot};
use crate::control_points;
use crate::query::rounded;

/// What `get_resources` gives in full only by `include`.
pub(crate) const RESOURCE_PARTS: [&str; 2] = ["objectives", "rivals"];

/// Returns what the player holds and earns, and a line for each rival.
pub(crate) fn get_resources(s: &Snapshot, include: &[&str]) -> Value {
    let mine = player(s).map(|faction| {
        let mut mine = own_faction(s, faction);
        remove(&mut mine, &["is_player", "is_alien", "completed_projects"]);
        if s.player_objectives.is_some() {
            remove(&mut mine, &["objectives"]);
        }
        remove_what_the_budget_has(&mut mine);
        mine
    });
    let mut left_out = Vec::new();
    let factions = s.factions.iter();
    let others = factions.filter(|f| f.id != s.player_faction.id);
    let rivals: Vec<Value> = if include.contains(&"rivals") {
        others.map(other_faction).collect()
    } else {
        left_out.push(
            "`rivals` in `include`: rivals in full, with the names of known completed projects"
                .to_string(),
        );
        others.map(|f| json!(rival_line(f))).collect()
    };
    left_out.push("`completed_projects` in `include` of `get_research`: yours".to_string());
    let objectives = match &s.player_objectives {
        Some(all) if include.contains(&"objectives") => json!(all),
        Some(all) => json!(objectives_in_short(all, &mut left_out)),
        None => json!("not known"),
    };
    let mut answer = json!({
        "control_point_budget": control_points::budget(s),
        "mine": mine,
        "objectives": objectives,
        "objectives_note": "`needs`: techs and projects that the game names. Empty: do what `text` says.",
        "rivals": rivals,
        "left_out": left_out.join("; "),
    });
    let mut note = Vec::new();
    let text = answer["rivals"].to_string();
    if text.contains("Research (") {
        note.push("Their Research is without the bonus for its categories.".to_string());
    }
    if text.contains(NOT_READY) {
        note.push(format!(
            "{NOT_READY}: the game works this income out by the next day. It is not hidden."
        ));
    }
    if !note.is_empty() {
        answer["rivals_note"] = json!(note.join(" "));
    }
    shorten_numbers(&mut answer);
    answer
}

/// Returns the objectives without the lessons in how to use the screens and without the standing
/// aims that every campaign has. `left_out` gets a line about those.
fn objectives_in_short<'a>(
    all: &'a [PlayerObjective],
    left_out: &mut Vec<String>,
) -> Vec<&'a PlayerObjective> {
    let (mut shown, mut lessons, mut standing) = (Vec::new(), 0, Vec::new());
    for objective in all {
        match objective.type_.as_str() {
            "Tutorial" => lessons += 1,
            "General" if objective.needs.is_empty() && objective.count.is_none() => {
                standing.push(format!("\"{}\"", objective.name));
            }
            _ => shown.push(objective),
        }
    }
    if lessons > 0 || !standing.is_empty() {
        let mut counted = vec![format!("{lessons} tutorial objective(s)")];
        counted.extend(standing);
        left_out.push(format!("`objectives` in `include`: {}", counted.join(", ")));
    }
    shown
}

/// The mark in a line of a rival for an income that the game has yet to work out.
pub(super) const NOT_READY: &str = "(?)";

/// The resources in the order in which the game's bar has them.
const IN_ORDER: [&str; 12] = [
    "Money",
    "Influence",
    "Operations",
    "Boost",
    "Water",
    "Volatiles",
    "Metals",
    "NobleMetals",
    "Fissiles",
    "Antimatter",
    "Exotics",
    "Research",
];

/// Returns a rival in a line, such as "The Initiative: Money 400 (-20.5), Boost 9.5 (?); mission
/// control 2 of 4; not shown: Antimatter". A resource that is not named has no stock and no income.
fn rival_line(f: &Faction) -> String {
    let empty = BTreeMap::new();
    let stocks = f.resources.as_ref().unwrap_or(&empty);
    let income = f.monthly_income.as_ref().unwrap_or(&empty);
    let control = (f.mission_control_used, f.mission_control_capacity);
    let projects = known_projects(f);
    if stocks.is_empty() && income.is_empty() && control == (None, None) {
        return match projects.is_empty() {
            true => format!(
                "{}: no stock, income, mission control or projects shown",
                f.name
            ),
            false => format!(
                "{}: no stock, income or mission control shown; {}",
                f.name,
                projects.join("; ")
            ),
        };
    }
    let (mut parts, mut hidden, mut waiting) = (Vec::new(), Vec::new(), Vec::new());
    // An older mod writes no income of others at all.
    let no_income = match f.monthly_income {
        Some(_) => NOT_READY,
        None => "(income not known)",
    };
    for name in IN_ORDER {
        match (stocks.get(name).copied(), income.get(name).copied()) {
            (Some(0.0), Some(0.0)) => {}
            (stock, Some(income)) => {
                let stock = stock.map_or(String::new(), |x| format!("{} ", rounded(x)));
                let sign = if income >= 0.0 { "+" } else { "" };
                parts.push(format!("{name} {stock}({sign}{})", rounded(income)));
            }
            (Some(0.0), None) => waiting.push(name),
            (Some(stock), None) => {
                parts.push(format!("{name} {} {no_income}", rounded(stock)));
            }
            (None, None) => hidden.push(name),
        }
    }
    let known = |x: Option<f64>| x.map_or("not known".to_string(), |x| rounded(x).to_string());
    let mut line = format!(
        "{}: {}; mission control {} of {}",
        f.name,
        parts.join(", "),
        known(control.0),
        known(control.1)
    );
    for part in &projects {
        line.push_str(&format!("; {part}"));
    }
    if projects.is_empty() {
        hidden.push("projects");
    }
    if !waiting.is_empty() {
        line.push_str(&format!("; no stock {no_income}: {}", waiting.join(", ")));
    }
    if !hidden.is_empty() {
        line.push_str(&format!("; not shown: {}", hidden.join(", ")));
    }
    line
}

/// Returns what a rival researches, and how many projects it is known to have. Empty if both are
/// hidden.
fn known_projects(f: &Faction) -> Vec<String> {
    let mut known = Vec::new();
    if let Some(current) = &f.current_projects {
        known.push(match current.is_empty() {
            true => "researching no project".to_string(),
            false => format!("researching: {}", current.join(", ")),
        });
    }
    if let Some(completed) = &f.completed_projects {
        let s = if completed.len() == 1 { "" } else { "s" };
        known.push(format!("{} completed project{s} known", completed.len()));
    }
    known
}

/// Returns the record of another faction, with a word on why a key has no value: `unknown` does not
/// say it. If the stock is shown, so is the income, which only waits for the game.
fn other_faction(f: &Faction) -> Value {
    let mut record = json!(f);
    let waiting: Vec<&str> = f
        .unknown
        .iter()
        .filter_map(|field| field.strip_prefix("monthly_income."))
        .filter(|name| {
            let shown = |stocks: &BTreeMap<String, f64>| stocks.contains_key(*name);
            *name == "Research" || f.resources.as_ref().is_some_and(shown)
        })
        .collect();
    if !waiting.is_empty() {
        record["monthly_income_not_ready"] = json!(waiting);
    }
    record
}

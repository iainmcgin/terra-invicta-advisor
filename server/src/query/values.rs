//! Values of the contract as a row shows them.

use serde_json::{Value, json};

use super::records::Cell;

pub(super) fn unknown(row: &Value) -> impl Iterator<Item = &str> {
    let fields = row["unknown"].as_array().into_iter().flatten();
    fields.filter_map(Value::as_str)
}

pub(super) fn is_temporary(row: &Value) -> bool {
    // The ids of `research` and `sites` are texts.
    row["id"].as_i64().is_some_and(|id| id < 0)
}

pub(super) fn name(row: &Value) -> &str {
    row["name"].as_str().unwrap_or_default()
}

/// The name, with the id if several records can have that name.
pub(super) fn called(row: &Value) -> String {
    match row["id"].as_i64() {
        Some(id) if id < 0 || name(row) == "Unknown" => format!("{} (id {id})", name(row)),
        _ => name(row).to_string(),
    }
}

/// One item of a list, or a `Ref`, as text.
pub(super) fn item(value: &Value) -> String {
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

pub(super) fn number(value: &Value) -> Cell {
    value.as_f64().map_or(Cell::Nothing, Cell::Number)
}

/// A number, also one that a client sent as text.
pub(super) fn as_number(value: &Value) -> Option<f64> {
    match value {
        Value::String(text) => text.trim().parse().ok().filter(|n: &f64| n.is_finite()),
        value => value.as_f64(),
    }
}

/// Six significant digits: more than any screen shows, and short.
pub(super) fn six_digits(n: f64) -> f64 {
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

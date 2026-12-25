//! Rows with fields that the snapshot has in another form.

use serde_json::{Value, json};

use super::records::PRIORITIES;
use crate::contract::{HabSite, Nation, Snapshot, SpaceBody};
use crate::control_points::is_mine;
use crate::space_bodies::{is_free, not_known};

/// A nation, with what the mod leaves out because something else in the file says it. A field
/// that is missing would count as not known.
pub(super) fn nation_row(s: &Snapshot, nation: &Nation) -> Value {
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
pub(super) fn site_row(body: &SpaceBody, site: &HabSite) -> Value {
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

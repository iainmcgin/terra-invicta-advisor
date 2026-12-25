//! Adds to `unknown`, when a file is loaded, the fields that an older mod did not write.
//!
//! The mod leaves out a field that has no value, and an older mod leaves out
//! every field it did not know. Only the first means "none", so what an older
//! file cannot say goes into `unknown`, where every tool already looks.

use crate::contract::Snapshot;

/// Lists as unknown what the rest of its record says must have a value.
pub fn list_what_is_missing(s: &mut Snapshot) {
    for fleet in &mut s.fleets {
        let travels =
            fleet.destination.is_some() || fleet.unknown.iter().any(|f| f == "destination");
        if travels && fleet.arrival.is_none() {
            list(&mut fleet.unknown, "arrival");
        }
    }
    for hab in &mut s.habs {
        if hab.under_construction.is_none() {
            list(&mut hab.unknown, "under_construction");
        }
    }
    for site in s
        .space_bodies
        .iter_mut()
        .flatten()
        .flat_map(|b| &mut b.sites)
    {
        // One with a known base is taken, whatever the file says.
        if site.free.is_none() && site.base.is_none() {
            list(&mut site.unknown, "free");
        }
    }
    for councilor in &mut s.councilors {
        if councilor.xp.is_none() {
            list(&mut councilor.unknown, "xp");
        }
        if councilor.augmentations.is_none() {
            list(&mut councilor.unknown, "augmentations");
        }
    }
    for nation in &mut s.nations {
        for (field, missing) in [
            ("unrest_rest_value", nation.unrest_rest_value.is_none()),
            ("unrest_change_month", nation.unrest_change_month.is_none()),
            (
                "direct_investment_limit",
                nation.direct_investment_limit.is_none(),
            ),
            (
                "direct_investment_left",
                nation.direct_investment_left.is_none(),
            ),
            ("direct_investment", nation.direct_investment.is_none()),
        ] {
            if missing {
                list(&mut nation.unknown, field);
            }
        }
        let points = &nation.control_points;
        if points
            .iter()
            .any(|p| p.benefits_disabled && p.disabled_until.is_none())
        {
            list(&mut nation.unknown, "control_points.disabled_until");
        }
        if points
            .iter()
            .any(|p| p.defended && p.defended_until.is_none())
        {
            list(&mut nation.unknown, "control_points.defended_until");
        }
    }
}

fn list(unknown: &mut Vec<String>, field: &str) {
    if !unknown.iter().any(|f| f == field) {
        unknown.push(field.to_string());
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const SAMPLE: &str = include_str!("../../contract/samples/snapshot.json");

    fn loaded(change: impl FnOnce(&mut Value)) -> Snapshot {
        let mut v = serde_json::from_str(SAMPLE).expect("the sample is JSON");
        change(&mut v);
        let mut snapshot = serde_json::from_value(v).expect("a snapshot");
        list_what_is_missing(&mut snapshot);
        snapshot
    }

    fn remove(record: &mut Value, field: &str) {
        let fields = record.as_object_mut().expect("a record");
        assert!(fields.remove(field).is_some(), "no {field}");
    }

    #[test]
    fn a_new_file_is_left_as_it_is() {
        let sample: Snapshot = serde_json::from_str(SAMPLE).expect("a snapshot");
        assert_eq!(json!(loaded(|_| {})), json!(sample));
    }

    #[test]
    fn construction_that_the_file_does_not_have_is_unknown() {
        let snapshot = loaded(|v| remove(&mut v["habs"][0], "under_construction"));
        assert_eq!(snapshot.habs[0].unknown, ["under_construction"]);
        assert!(snapshot.habs[1].unknown.is_empty());
    }

    #[test]
    fn unrest_drift_and_prices_that_the_file_does_not_have_are_unknown() {
        let fields = [
            "unrest_rest_value",
            "unrest_change_month",
            "direct_investment_limit",
            "direct_investment_left",
            "direct_investment",
        ];
        let snapshot = loaded(|v| {
            fields
                .map(|f| remove(&mut v["nations"][1], f))
                .into_iter()
                .collect()
        });
        assert_eq!(snapshot.nations[1].unknown, fields);
    }

    #[test]
    fn xp_that_the_file_does_not_have_is_unknown() {
        let snapshot = loaded(|v| {
            remove(&mut v["councilors"][0], "xp");
            remove(&mut v["councilors"][0], "augmentations");
        });
        let unknown = &snapshot.councilors[0].unknown;
        assert_eq!(unknown[unknown.len() - 2..], ["xp", "augmentations"]);
        let others = &snapshot.councilors[1].unknown;
        assert_eq!(others.iter().filter(|f| *f == "xp").count(), 1);
    }

    #[test]
    fn a_transfer_without_an_arrival_has_an_unknown_one() {
        let snapshot = loaded(|v| remove(&mut v["fleets"][0], "arrival"));
        assert_eq!(snapshot.fleets[0].unknown, ["arrival"]);
    }

    #[test]
    fn a_hidden_transfer_has_an_unknown_arrival() {
        let snapshot = loaded(|v| v["fleets"][1]["unknown"] = json!(["destination"]));
        assert_eq!(snapshot.fleets[1].unknown, ["destination", "arrival"]);
    }

    #[test]
    fn a_fleet_that_is_not_travelling_has_no_arrival_to_know() {
        let snapshot = loaded(|v| v["fleets"][1]["unknown"] = json!([]));
        assert_eq!(snapshot.fleets[1].unknown, [""; 0]);
    }

    #[test]
    fn a_state_of_a_control_point_without_an_end_has_an_unknown_one() {
        let snapshot = loaded(|v| {
            remove(&mut v["nations"][1]["control_points"][1], "defended_until");
            v["nations"][1]["control_points"][0]["benefits_disabled"] = json!(true);
        });
        assert_eq!(
            snapshot.nations[1].unknown,
            [
                "control_points.disabled_until",
                "control_points.defended_until"
            ]
        );
    }
}

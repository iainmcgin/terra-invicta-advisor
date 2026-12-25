//! Says in an answer, as `not_known`, which fields the file lacks because an older mod wrote it.
//!
//! Without a word about it, a missing field looks like "there is none".

use serde_json::{Value, json};

use crate::contract::{Nation, Research, Snapshot};
use crate::mod_version;

/// Returns the fields that some of `nations` lack and do not explain in `unknown`.
pub(crate) fn missing_from_nations(nations: &[&Nation]) -> Vec<&'static str> {
    let points = "investment_points_month";
    let mut missing = Vec::new();
    if nations
        .iter()
        .any(|n| n.investment_points_month.is_none() && !n.unknown.iter().any(|u| u == points))
    {
        missing.push(points);
    }
    if nations
        .iter()
        .flat_map(|n| &n.control_points)
        .any(|point| point.priorities.is_none())
    {
        missing.push("control_points.priorities");
    }
    missing
}

/// Returns the same for the global techs and the player's projects.
pub(crate) fn missing_from_research(research: &Research) -> Vec<&'static str> {
    let (techs, projects) = (&research.techs, &research.my_projects);
    // A paused project has no weight.
    let mut in_slots = projects.iter().filter(|p| p.paused != Some(true));
    let no_slots = research.project_slots.is_none();
    let lacks = [
        ("project_slots", no_slots),
        ("my_projects.paused", no_slots),
        (
            "techs.contributions",
            techs.iter().any(|t| t.contributions.is_none()),
        ),
        (
            "techs.my_weight",
            techs.iter().any(|t| t.my_weight.is_none()),
        ),
        ("techs.my_share", techs.iter().any(|t| t.my_share.is_none())),
        (
            "my_projects.my_weight",
            in_slots.clone().any(|p| p.my_weight.is_none()),
        ),
        (
            "my_projects.my_share",
            in_slots.any(|p| p.my_share.is_none()),
        ),
    ];
    lacks
        .iter()
        .filter(|(_, lacks)| *lacks)
        .map(|(field, _)| *field)
        .collect()
}

/// Adds to `answer` which fields are missing. Leaves it unchanged if none is.
pub(crate) fn note(s: &Snapshot, mut answer: Value, missing: &[&str]) -> Value {
    if !missing.is_empty() {
        answer["not_known"] = json!({ "fields": missing });
        if let Some(why) = mod_version::why_missing(s) {
            answer["not_known"]["why"] = json!(why);
        }
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::campaign::{campaign_summary, get_nation};

    fn sample() -> Value {
        let text = include_str!("../../contract/samples/snapshot.json");
        serde_json::from_str(text).expect("the sample is JSON")
    }

    fn snapshot(value: Value) -> Snapshot {
        serde_json::from_value(value).expect("a snapshot")
    }

    #[test]
    fn a_nation_shows_its_investment_points_and_the_priorities_of_every_control_point() {
        let answer = get_nation(&snapshot(sample()), "South Korea").expect("one nation");
        let nation = &answer["nation"];
        assert_eq!(nation["investment_points_month"], 66.12);
        let points = nation["control_points"].as_array().expect("a list");
        assert_eq!(points[0]["priorities"]["Mission Control"], 3.0);
        assert_eq!(points[2]["priorities"], json!({"Spoils": 3.0}));
        assert_eq!(answer.get("not_known"), None);
    }

    #[test]
    fn all_weights_zero_is_not_the_same_as_not_known() {
        let answer = get_nation(&snapshot(sample()), "5001").expect("one nation");
        let point = &answer["nation"]["control_points"][0];
        assert_eq!(point["priorities"], json!({}));
        assert_eq!(answer.get("not_known"), None);
    }

    #[test]
    fn a_failed_read_is_in_unknown_and_not_blamed_on_the_mod() {
        let answer = get_nation(&snapshot(sample()), "North Korea").expect("one nation");
        assert_eq!(
            answer["nation"]["unknown"],
            json!(["investment_points_month", "direct_investment"])
        );
        assert_eq!(
            answer["not_known"]["fields"],
            json!(["control_points.priorities"])
        );
    }

    #[test]
    fn a_file_of_an_older_mod_says_that_the_fields_are_not_known() {
        let mut old = sample();
        for nation in old["nations"].as_array_mut().expect("a list") {
            let nation = nation.as_object_mut().expect("a nation");
            nation.remove("investment_points_month");
            nation["unknown"] = json!([]);
            for point in nation["control_points"].as_array_mut().expect("a list") {
                point.as_object_mut().expect("a point").remove("priorities");
            }
        }
        let old = snapshot(old);
        let both = json!(["investment_points_month", "control_points.priorities"]);
        let nation = get_nation(&old, "South Korea").expect("one nation");
        assert_eq!(nation["not_known"]["fields"], both);
        let why = |version: &str| {
            let mut old = old.clone();
            old.mod_version = version.to_string();
            let nation = get_nation(&old, "South Korea").expect("one nation");
            assert_eq!(nation["not_known"]["fields"], both);
            nation["not_known"].get("why").cloned()
        };
        assert_eq!(why(mod_version::OLD), None, "`mod_warning` says it");
        assert!(why(mod_version::CURRENT).is_some());
        // The summary leaves these fields out.
        assert_eq!(campaign_summary(&old, None).get("not_known"), None);
    }
}

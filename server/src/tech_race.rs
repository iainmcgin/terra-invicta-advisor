//! Who is ahead in each global tech, and whether the player can still take the
//! lead. The leader when a tech is finished picks the next one in its slot
//! (`TIGlobalResearchState.OnTechFinished`).

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::campaign::player;
use crate::campaign::remove;
use crate::contract::{Snapshot, Tech};
use crate::older_mod;

/// Returns the research record, with a `race` for each global tech.
pub(crate) fn add_to(mut research: Value, s: &Snapshot) -> Value {
    let races: Vec<Value> = s
        .research
        .techs
        .iter()
        .filter_map(|tech| race(s, tech))
        .collect();
    let mut missing = older_mod::missing_from_research(&s.research);
    if races.len() < s.research.techs.len() {
        missing.push("race");
    }
    research["race"] = json!(races);
    // The points of each faction are in the races.
    for tech in research["techs"].as_array_mut().into_iter().flatten() {
        remove(tech, &["contributions"]);
    }
    older_mod::note(s, research, &missing)
}

/// Returns whether a tech is finished and waits. It keeps its slot, with no points, until its
/// leader has picked the next one. Being finished is not enough: an end-game tech can be researched
/// again.
fn waits_for_the_next_pick(s: &Snapshot, tech: &Tech) -> bool {
    tech.progress == 0.0 && s.research.finished_techs.contains(&tech.data_name)
}

/// Returns who is ahead in a tech, or `None` without contributions.
fn race(s: &Snapshot, tech: &Tech) -> Option<Value> {
    if waits_for_the_next_pick(s, tech) {
        return Some(json!({
            "tech": tech.name,
            "state": "finished, waiting for the next pick",
        }));
    }
    let contributions = tech.contributions.as_ref()?;
    let me = &s.player_faction.name;
    let mine = contributions.get(me).copied().unwrap_or(0.0);
    let rivals = contributions.iter().filter(|(name, _)| *name != me);
    let theirs = rivals.map(|(_, points)| *points).fold(0.0, f64::max);
    let some: BTreeMap<&String, f64> = contributions
        .iter()
        .filter(|(_, points)| **points > 0.0)
        .map(|(name, points)| (name, *points))
        .collect();
    let left = (tech.cost - tech.progress).max(0.0);
    let mut race = json!({
        "tech": tech.name,
        "contributions": some,
        "points_left": left.ceil(),
        "can_lead_at_the_end": mine + left > theirs,
    });
    if mine + left > theirs {
        // The worst case is that the best rival contributes all the rest. A tie is not a lead.
        let tie = (left + theirs - mine) / 2.0;
        race["about_points_that_secure_the_lead"] =
            json!(if tie < 0.0 { 0.0 } else { tie.floor() + 1.0 });
    }
    if let Some(points) = my_points_month(s, tech) {
        race["my_points_month_about"] = json!(points.round());
    }
    Some(race)
}

/// Returns the points that the player gives a tech in a month. The bonuses for its category are
/// left out, so the number is rather too low.
fn my_points_month(s: &Snapshot, tech: &Tech) -> Option<f64> {
    let me = player(s)?;
    let research = me.monthly_income.as_ref()?.get("Research")?;
    Some(research * tech.my_share?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: &str = "The Resistance";
    const RIVAL: &str = "Humanity First";

    /// The first tech of the sample, with this progress of 1,000 points.
    fn answer(progress: f64, contributions: Value) -> Value {
        let text = include_str!("../../contract/samples/snapshot.json");
        let mut v: Value = serde_json::from_str(text).expect("the sample is JSON");
        let tech = &mut v["research"]["techs"][0];
        tech["progress"] = json!(progress);
        tech["cost"] = json!(1000);
        tech["contributions"] = contributions;
        tech["my_share"] = json!(0.25);
        v["factions"][0]["monthly_income"]["Research"] = json!(200);
        let s: Snapshot = serde_json::from_value(v).expect("a snapshot");
        add_to(json!(s.research), &s)["race"][0].clone()
    }

    #[test]
    fn a_leader_with_more_points_than_are_left_cannot_be_overtaken() {
        let race = answer(700.0, json!({ME: 0, RIVAL: 650, "The Servants": 50}));
        // Who has none is not listed.
        assert_eq!(
            race["contributions"],
            json!({RIVAL: 650.0, "The Servants": 50.0})
        );
        assert_eq!(race["points_left"], 300.0);
        assert_eq!(race["can_lead_at_the_end"], false);
        assert_eq!(race.get("about_points_that_secure_the_lead"), None);
    }

    #[test]
    fn an_exact_tie_at_the_end_is_not_a_lead() {
        let race = answer(700.0, json!({ME: 0, RIVAL: 300}));
        assert_eq!(race["can_lead_at_the_end"], false);
    }

    /// 251 more for me makes 351, and the 149 left take the rival to 349 at most.
    #[test]
    fn what_secures_the_lead_counts_on_the_rival_taking_the_rest() {
        let race = answer(600.0, json!({ME: 100, RIVAL: 200}));
        assert_eq!(race["can_lead_at_the_end"], true);
        assert_eq!(race["about_points_that_secure_the_lead"], 251.0);
        assert_eq!(race["my_points_month_about"], 50.0);
    }

    #[test]
    fn a_lead_that_cannot_be_lost_needs_nothing_more() {
        let race = answer(900.0, json!({ME: 800, RIVAL: 100}));
        assert_eq!(race["about_points_that_secure_the_lead"], 0.0);
    }

    #[test]
    fn nobody_has_contributed_yet() {
        let race = answer(0.0, json!({ME: 0, RIVAL: 0}));
        assert_eq!(race["contributions"], json!({}));
        assert_eq!(race["about_points_that_secure_the_lead"], 501.0);
    }

    #[test]
    fn the_points_of_a_tech_are_in_its_race_only() {
        let s: Snapshot = serde_json::from_value(sample()).expect("a snapshot");
        let answer = add_to(json!(s.research), &s);
        assert_eq!(answer["techs"][0].get("contributions"), None);
        assert_eq!(
            answer["techs"][0]["leader"],
            sample()["research"]["techs"][0]["leader"]
        );
        assert!(answer["race"][0]["contributions"].is_object());
    }

    #[test]
    fn a_file_of_an_older_mod_says_that_the_race_is_not_known() {
        let text = include_str!("../../contract/samples/snapshot.json");
        let mut v: Value = serde_json::from_str(text).expect("the sample is JSON");
        for tech in v["research"]["techs"].as_array_mut().expect("techs") {
            tech.as_object_mut()
                .expect("a tech")
                .remove("contributions");
        }
        let s: Snapshot = serde_json::from_value(v).expect("a snapshot");
        let answer = add_to(json!(s.research), &s);
        assert_eq!(answer["race"], json!([]));
        assert_eq!(
            answer["not_known"]["fields"],
            json!(["techs.contributions", "race"])
        );
    }

    fn sample() -> Value {
        let text = include_str!("../../contract/samples/snapshot.json");
        serde_json::from_str(text).expect("the sample is JSON")
    }

    fn races(v: Value) -> Value {
        let s: Snapshot = serde_json::from_value(v).expect("a snapshot");
        add_to(json!(s.research), &s)["race"].clone()
    }

    #[test]
    fn a_finished_tech_that_waits_for_the_next_pick_has_no_race() {
        let mut v = sample();
        v["research"]["finished_techs"] = json!(["ArrivalSociology"]);
        assert_eq!(
            races(v)[2],
            json!({"tech": "Arrival Sociology", "state": "finished, waiting for the next pick"})
        );
        // Not finished: just picked.
        assert_eq!(races(sample())[2]["contributions"].get(ME), None);
    }

    #[test]
    fn a_tech_that_is_researched_again_has_a_race() {
        let mut v = sample();
        v["research"]["finished_techs"] = json!(["MissionToTheMoon"]);
        assert_eq!(races(v)[0]["contributions"][ME], 300.0);
    }

    #[test]
    fn weights_that_an_older_mod_did_not_write_are_named() {
        let mut v = sample();
        for list in ["techs", "my_projects"] {
            for item in v["research"][list].as_array_mut().expect("a list") {
                let item = item.as_object_mut().expect("a record");
                item.retain(|field, _| !field.starts_with("my_"));
            }
        }
        let s: Snapshot = serde_json::from_value(v).expect("a snapshot");
        let named = json!([
            "techs.my_weight",
            "techs.my_share",
            "my_projects.my_weight",
            "my_projects.my_share"
        ]);
        assert_eq!(add_to(json!(s.research), &s)["not_known"]["fields"], named);
    }
}

//! Why a councilor has no odds for a mission. The odds file leaves out one that could not be paid
//! or that had no target, and does not say which it was. The stock and the mission's own price
//! tell.

use serde_json::Value;

use crate::contract::{Councilor, Odds, Snapshot};
use crate::missions::known_stock;
use crate::names::fold;
use crate::odds::{NOT_EVALUATED, WHY_NO_ODDS};

/// Finds a mission in the game's rules, by its name or dataName.
pub(crate) type Lookup<'a> = &'a dyn Fn(&str) -> Result<Value, String>;

/// Returns the reason for one of the player's councilors, for whom `o` has no entry of the mission.
pub(crate) fn why(
    s: &Snapshot,
    o: &Odds,
    who: &Councilor,
    (mission, mission_name): (&str, &str),
    lookup: Lookup,
) -> String {
    let id = who.id;
    let skipped = |m: &str| m == mission;
    if o.skipped_missions
        .iter()
        .any(|m| m.councilor.id == id && skipped(&m.mission))
    {
        return NOT_EVALUATED.to_string();
    }
    if o.not_computed
        .iter()
        .any(|n| n.councilor.id == id && n.mission == mission)
    {
        return format!("The odds are missing, {WHY_NO_ODDS}");
    }
    match &who.missions {
        None => return "It is not known which missions this councilor has.".to_string(),
        Some(missions) if !missions.iter().any(|m| fold(m) == fold(mission_name)) => {
            return "Does not have this mission.".to_string();
        }
        Some(_) => {}
    }
    if has_none(o, id) {
        return "No odds for any mission: may be detained or unable to act.".to_string();
    }
    let price = lookup(mission).ok();
    let price = price.as_ref().map(|record| &record["cost"]);
    // A cost without a value is one that the player chooses, from 0.
    let fixed = price.map(|cost| {
        cost["value"]
            .as_f64()
            .zip(cost["resourceType"].as_str())
            .map(|(amount, resource)| (amount, resource.to_string()))
    });
    if let Some(Some((amount, resource))) = &fixed
        && let Some(stock) = known_stock(s).get(resource)
        && stock < amount
    {
        return format!(
            "Cannot pay: it costs {amount} {resource}, and the stock is {:.1}.",
            stock
        );
    }
    if !o.errors.is_empty() {
        return "Some reads failed while the odds were computed, so it can be missing for that."
            .to_string();
    }
    match fixed {
        Some(_) if o.game_date == s.game_date => {
            format!("No valid target that you know of, as of {}.", o.game_date)
        }
        _ => format!(
            "No valid target, or could not pay, when the odds were computed on {}.",
            o.game_date
        ),
    }
}

/// Returns whether the odds file leaves out a councilor completely. The mod asks
/// `GetPossibleMissionList`, which is empty for a detained one.
pub(crate) fn has_none(o: &Odds, id: i64) -> bool {
    o.entries.iter().all(|e| e.councilor.id != id)
        && o.not_computed.iter().all(|n| n.councilor.id != id)
        && o.skipped_missions.iter().all(|m| m.councilor.id != id)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn sample() -> (Snapshot, Odds) {
        let s = include_str!("../../contract/samples/snapshot.json");
        let o = include_str!("../../contract/samples/odds.json");
        let mut o: Odds = serde_json::from_str(o).expect("odds");
        o.not_computed.clear();
        (serde_json::from_str(s).expect("a snapshot"), o)
    }

    fn reason(s: &Snapshot, o: &Odds, mission: (&str, &str), cost: Value) -> String {
        let lookup = |_: &str| Ok(json!({ "cost": cost }));
        why(s, o, &s.councilors[0], mission, &lookup)
    }

    const CAMPAIGN: (&str, &str) = ("Propaganda", "Public Campaign");

    #[test]
    fn each_reason_is_named() {
        let (s, o) = sample();
        let fixed = |value: f64| json!({"resourceType": "Money", "value": value});
        let slider = json!({"resourceType": "Money"});
        for (mission, cost, expected) in [
            (("Purge", "Purge"), slider.clone(), "Does not have"),
            (
                CAMPAIGN,
                fixed(1e9),
                "Cannot pay: it costs 1000000000 Money, and the stock is",
            ),
            (CAMPAIGN, fixed(1.0), "No valid target"),
            (CAMPAIGN, slider, "No valid target"),
            (CAMPAIGN, Value::Null, "No valid target"),
            (
                ("ResistWin", "Close the Gate"),
                Value::Null,
                "does not evaluate",
            ),
        ] {
            let text = reason(&s, &o, mission, cost);
            assert!(text.contains(expected), "{expected}: {text}");
        }
    }

    #[test]
    fn what_is_not_proven_is_not_said() {
        let (s, mut o) = sample();
        o.game_date = "2027-03-01".parse().expect("a date");
        let text = reason(&s, &o, CAMPAIGN, Value::Null);
        assert!(text.contains("or could not pay"), "{text}");
        let unread = |_: &str| Err("no file".to_string());
        let (s, mut o) = sample();
        let text = why(&s, &o, &s.councilors[0], CAMPAIGN, &unread);
        assert!(text.contains("or could not pay"), "{text}");
        o.errors.push("a read failed".to_string());
        let text = reason(&s, &o, CAMPAIGN, Value::Null);
        assert!(text.contains("reads failed"), "{text}");
        o.entries.clear();
        o.skipped_missions.clear();
        let text = reason(&s, &o, CAMPAIGN, Value::Null);
        assert!(text.contains("detained"), "{text}");
    }
}

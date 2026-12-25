//! What an own councilor can buy with XP, without repeating what the rows share.

use serde_json::{Value, json};

use crate::contract::Councilor;
use crate::orgs::compact;

/// Returns the councilor's record with what XP can buy. An attribute point costs the same XP for
/// each attribute.
pub fn with_offers(councilor: &Councilor) -> Value {
    let mut record = json!(councilor);
    let Some(offers) = &councilor.augmentations else {
        return record;
    };
    let (points, traits): (Vec<_>, Vec<_>) = offers.iter().partition(|o| o.attribute.is_some());
    let mut answer = json!({});
    if let Some(first) = points.first() {
        let attributes: Vec<_> = points.iter().filter_map(|o| o.attribute.as_ref()).collect();
        answer["one_point_in"] = json!({
            "attributes": attributes,
            "xp": first.xp,
            "affordable": first.affordable,
        });
    }
    let traits: Vec<Value> = traits
        .iter()
        .map(|offer| {
            let mut row = compact(json!(offer));
            row["xp"] = json!(offer.xp);
            row["affordable"] = json!(offer.affordable);
            row
        })
        .collect();
    if !traits.is_empty() {
        answer["traits"] = json!(traits);
    }
    record["augmentations"] = answer;
    record
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::Snapshot;

    const SAMPLE: &str = include_str!("../../contract/samples/snapshot.json");

    fn offers(councilor: usize) -> Value {
        let s: Snapshot = serde_json::from_str(SAMPLE).expect("the sample loads");
        with_offers(&s.councilors[councilor])["augmentations"].take()
    }

    #[test]
    fn attribute_points_share_one_price() {
        assert_eq!(
            offers(0)["one_point_in"],
            json!({ "attributes": ["Persuasion", "Command"], "xp": 20, "affordable": false })
        );
    }

    #[test]
    fn a_trait_has_its_own_price_and_what_it_replaces() {
        assert_eq!(
            offers(0)["traits"],
            json!([
                { "gains": "Criminal", "xp": 10, "cost": { "Money": 50.0 }, "affordable": true },
                { "gains": "Senator", "loses": "Government", "xp": 30, "affordable": false },
                { "loses": "Government", "xp": 0, "cost": { "Influence": 25.0 }, "affordable": true },
            ])
        );
    }

    #[test]
    fn a_councilor_of_another_faction_has_no_offers() {
        assert_eq!(offers(1), Value::Null);
    }
}

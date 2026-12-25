//! The player's orgs and those for sale to the player.

use serde_json::{Value, json};

use crate::contract::{Org, OrgPlace, Snapshot};
use crate::mod_version;

/// The attributes that add to the control point capacity. It is 125 plus these three of each
/// councilor, so an org adds its own. It adds less if the councilor then has more than 25 of one.
pub(crate) const FOR_CAPACITY: [&str; 3] = ["Persuasion", "Command", "Administration"];
/// The most of one attribute that a councilor can have.
pub(crate) const MOST_OF_ONE: f64 = 25.0;

pub(crate) fn capacity(org: &Org) -> f64 {
    let attributes = org.attributes.iter().flatten();
    let counted = attributes.filter(|(name, _)| FOR_CAPACITY.contains(&name.as_str()));
    counted.map(|(_, x)| *x).sum()
}

/// Returns the orgs by place, each with only the fields that have a use.
pub fn by_place(s: &Snapshot) -> Value {
    let Some(orgs) = &s.orgs else {
        return json!(mod_version::section_not_known(s));
    };
    let at = |place: OrgPlace| -> Vec<Value> {
        let orgs = orgs.iter().filter(|org| org.place == place);
        let mut orgs: Vec<Value> = orgs
            .map(|org| {
                let mut record = compact(json!(org));
                if capacity(org) != 0.0 {
                    record["control_point_capacity"] = json!(capacity(org));
                }
                record
            })
            .collect();
        for org in orgs.iter_mut().filter_map(Value::as_object_mut) {
            org.remove("place");
        }
        orgs
    };
    json!({
        "with_councilors": at(OrgPlace::Councilor),
        "pool": at(OrgPlace::Pool),
        "market": at(OrgPlace::Market),
        "fields_left_out": "They are none or 0, unless `unknown` lists them.",
    })
}

/// Returns `record` without the fields that are null, 0 or empty. `can_take` stays: a reader must
/// know if nobody can take an org.
pub(crate) fn compact(mut record: Value) -> Value {
    if let Some(fields) = record.as_object_mut() {
        fields.retain(|name, value| match value {
            Value::Null => false,
            Value::Number(n) => n.as_f64() != Some(0.0),
            Value::Array(items) => name == "can_take" || !items.is_empty(),
            Value::Object(items) => !items.is_empty(),
            _ => true,
        });
    }
    record
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = include_str!("../../contract/samples/snapshot.json");

    fn sample() -> Snapshot {
        serde_json::from_str(SAMPLE).expect("the sample loads")
    }

    #[test]
    fn an_org_is_listed_where_it_is_with_what_it_does() {
        let orgs = by_place(&sample());
        assert_eq!(
            orgs["market"],
            json!([{
                "id": 11001,
                "name": "Lakeside Mercantile Group",
                "tier": 2,
                "cost": { "Influence": 35.0, "Money": 240.0 },
                "monthly_income": { "Influence": -1.0, "Money": 18.0 },
                "attributes": { "Administration": 1.0, "Persuasion": 2.0 },
                "control_point_capacity": 3.0,
                "priority_bonuses": { "Economy": 0.05 },
                "prohibits_traits": ["Criminal"],
                "requires_nation": "South Korea",
                "can_take": [{ "id": 6001, "name": "Amara Okafor" }],
            }])
        );
        assert_eq!(orgs["with_councilors"][0]["active"], true);
        assert_eq!(orgs["with_councilors"][0].get("can_take"), None);
    }

    #[test]
    fn an_org_nobody_can_take_and_a_failed_read_are_said() {
        let orgs = by_place(&sample());
        assert_eq!(orgs["pool"][0]["can_take"], json!([]));
        assert_eq!(orgs["pool"][0]["unknown"], json!(["project"]));
    }

    #[test]
    fn a_file_without_orgs_does_not_say_that_there_are_none() {
        let mut s = sample();
        s.orgs = None;
        s.mod_version = mod_version::OLD.to_string();
        assert_eq!(by_place(&s), "Not known.", "`mod_warning` says why");
        s.mod_version = mod_version::CURRENT.to_string();
        let orgs = by_place(&s);
        assert!(orgs.as_str().is_some_and(|text| text.contains("`errors`")));
    }
}

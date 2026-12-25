//! `get_councilors`: the player's councilors with what they can buy, and the others known.

use serde_json::{Value, json};

use crate::augmentations::with_offers;
use crate::campaign::{INCOMPLETE, drop_nulls, find_faction, of_faction, remove, shorten_numbers};
use crate::contract::{Augmentation, Councilor, Odds, Org, OrgPlace, Snapshot};
use crate::mod_version;
use crate::orgs::{self, compact};
use crate::query::rounded;
use crate::unidentified::{Other, of_councilor};

/// The parts that are left out unless `include` names them.
pub(crate) const PARTS: [&str; 3] = ["augmentations", "missions", "orgs"];

/// Returns the player's councilors and known others, or those of one faction. `odds` serve only for
/// the numbers that unidentified councilors have there.
pub(crate) fn get_councilors(
    s: &Snapshot,
    faction: Option<&str>,
    include: &[&str],
    odds: Option<&Odds>,
) -> Result<Value, String> {
    let mut answer = json!({});
    let (theirs, unknown) = match faction {
        None => (s.councilors.iter().collect(), Vec::new()),
        Some(query) => {
            let faction = find_faction(s, query)?;
            answer["faction"] = json!({ "id": faction.id, "name": faction.name });
            of_faction(&s.councilors, faction, |c| (&c.faction, &c.unknown))
        }
    };
    let (mine, others): (Vec<&Councilor>, Vec<_>) = theirs.into_iter().partition(|c| c.is_mine);
    let (unidentified, identified): (Vec<_>, Vec<_>) =
        others.into_iter().chain(unknown).partition(|c| c.id < 0);
    let of_player = faction.is_none() || answer["faction"]["id"] == s.player_faction.id;
    if of_player {
        answer["mine"] = mine.iter().map(|c| own(c, include)).collect();
        answer["my_orgs"] = match include.contains(&"orgs") {
            true => orgs::by_place(s),
            false => orgs_in_short(s),
        };
        if let Some(left_out) = left_out(include) {
            answer["left_out"] = json!(left_out);
        }
    }
    // The filter keeps those who may belong to it.
    let hidden = |c: &&&Councilor| c.faction.is_none() && c.unknown.iter().any(|f| f == "faction");
    let mut whose: Vec<&str> = identified
        .iter()
        .filter(hidden)
        .map(|c| c.name.as_str())
        .collect();
    if !unidentified.is_empty() {
        whose.push("all in `unidentified`");
    }
    if faction.is_some() && !whose.is_empty() {
        answer["faction_not_known"] = json!(format!(
            "They may not belong to {}: {}.",
            answer["faction"]["name"].as_str().unwrap_or_default(),
            whose.join(", ")
        ));
    }
    answer["others"] = identified.iter().map(|c| other(c)).collect();
    if !unidentified.is_empty() {
        let lines = unidentified.iter().map(|c| line(s, odds, c));
        answer["unidentified"] = lines.collect();
        answer["unidentified_note"] =
            json!("What is not in a line is not known. The numbers are new in each snapshot.");
    }
    answer["incomplete"] = json!(INCOMPLETE);
    shorten_numbers(&mut answer);
    Ok(answer)
}

fn left_out(include: &[&str]) -> Option<String> {
    let parts = PARTS.into_iter().filter(|part| !include.contains(part));
    let parts: Vec<String> = parts
        .map(|part| match part {
            "orgs" => "`orgs` (also their requirements, and those that none of yours can take)"
                .to_string(),
            part => format!("`{part}` of your councilors"),
        })
        .collect();
    (!parts.is_empty()).then(|| format!("In full by `include`: {}.", parts.join(", ")))
}

fn own(councilor: &Councilor, include: &[&str]) -> Value {
    let mut record = with_offers(councilor);
    remove(&mut record, &["is_mine", "faction"]);
    for field in ["mission_target", "turned"] {
        // `unknown` has it, or `current_mission` says that there is none.
        if record[field].is_null() {
            remove(&mut record, &[field]);
        }
    }
    if !include.contains(&"missions") {
        remove(&mut record, &["missions"]);
    }
    if !include.contains(&"augmentations") {
        remove(&mut record, &["augmentations"]);
        if let Some(upgrades) = upgrades(councilor) {
            record["upgrades"] = upgrades;
        }
    }
    record
}

/// Returns how many offers there are, those that the present stock can pay, and what the next price
/// in XP buys. It can be better to wait for that than to spend at once.
fn upgrades(councilor: &Councilor) -> Option<Value> {
    let offers = councilor.augmentations.as_ref()?;
    let mut upgrades = json!({ "offered": offers.len() });
    let (points, traits): (Vec<_>, Vec<_>) = offers
        .iter()
        .filter(|offer| offer.affordable)
        .partition(|offer| offer.attribute.is_some());
    let mut now: Vec<String> = Vec::new();
    if let Some(point) = points.first() {
        now.push(format!(
            "a point in {}: {} XP",
            attributes(&points),
            point.xp
        ));
    }
    now.extend(traits.iter().map(|offer| {
        let xp = std::iter::once(format!("{} XP", offer.xp));
        let price: Vec<String> = xp.chain(resources(offer)).collect();
        format!("{}: {}", trait_change(offer), price.join(" + "))
    }));
    upgrades["affordable"] = json!(now);
    let Some(xp) = councilor.xp else {
        return Some(upgrades);
    };
    let lacking = offers.iter().filter(|o| !o.affordable && o.xp <= xp);
    let lacking: Vec<String> = lacking
        .map(|offer| {
            let cost: Vec<String> = resources(offer).collect();
            let what = match offer.attribute {
                Some(_) => format!("a point in {}", attributes(&[offer])),
                None => trait_change(offer),
            };
            format!("{what}: {}", cost.join(" + "))
        })
        .collect();
    if !lacking.is_empty() {
        upgrades["enough_xp_but_you_cannot_pay"] = json!(lacking);
    }
    let above = offers.iter().filter(|offer| offer.xp > xp);
    if let Some(next) = above.clone().map(|offer| offer.xp).min() {
        let (points, traits): (Vec<_>, Vec<_>) = above
            .filter(|offer| offer.xp == next)
            .partition(|offer| offer.attribute.is_some());
        let mut buys: Vec<String> = Vec::new();
        if !points.is_empty() {
            buys.push(format!("a point in {}", attributes(&points)));
        }
        buys.extend(traits.into_iter().map(|offer| {
            let cost = resources(offer).map(|cost| format!(" + {cost}"));
            trait_change(offer) + &cost.collect::<String>()
        }));
        upgrades["next"] = json!(format!("{next} XP: {}", buys.join("; ")));
    }
    Some(upgrades)
}

/// Joins attributes with one price, such as "Persuasion or Command".
fn attributes(points: &[&Augmentation]) -> String {
    let names: Vec<&str> = points
        .iter()
        .filter_map(|o| o.attribute.as_deref())
        .collect();
    match names.len() {
        0..=3 => names.join(" or "),
        many => format!("one of {many} attributes"),
    }
}

fn trait_change(offer: &Augmentation) -> String {
    let gains = offer.gains.iter().map(|name| format!("gain {name}"));
    let loses = offer.loses.iter().map(|name| format!("lose {name}"));
    gains.chain(loses).collect::<Vec<_>>().join(", ")
}

/// Returns the price of an offer besides the XP.
fn resources(offer: &Augmentation) -> impl Iterator<Item = String> {
    let cost = offer.cost.iter().filter(|(_, x)| **x != 0.0);
    cost.map(|(resource, x)| format!("{} {resource}", rounded(*x)))
}

/// Returns a councilor of another faction. A field that is not there is in `unknown`, or there is
/// none.
fn other(councilor: &Councilor) -> Value {
    let mut record = json!(councilor);
    remove(&mut record, &["is_mine"]);
    drop_nulls(&mut record);
    record
}

/// Returns a line for a councilor that the player cannot identify, such as "-3: in Athens; target
/// -1002 in `evaluate_mission`".
fn line(s: &Snapshot, odds: Option<&Odds>, councilor: &Councilor) -> String {
    let mut parts = Vec::new();
    if let Some(place) = &councilor.location {
        parts.push(format!("in {place}"));
        match odds.map(|odds| of_councilor(s, odds, place)) {
            Some(Other::Same(id)) => parts.push(format!("target {id} in `evaluate_mission`")),
            Some(Other::CannotTell) => {
                parts.push("target in `evaluate_mission` cannot be told apart".to_string());
            }
            Some(Other::None) | None => {}
        }
    }
    let mut rest = compact(other(councilor));
    remove(&mut rest, &["id", "name", "location", "unknown"]);
    for (field, value) in rest.as_object().into_iter().flatten() {
        let name = value["name"].as_str().or(value.as_str());
        let text = name.map_or_else(|| value.to_string(), str::to_string);
        parts.push(format!("{field}: {text}"));
    }
    if parts.is_empty() {
        parts.push("place not known".to_string());
    }
    format!("{}: {}", councilor.id, parts.join("; "))
}

/// Returns the orgs without a councilor. Those of the councilors are in their records, by name.
fn orgs_in_short(s: &Snapshot) -> Value {
    let Some(orgs) = &s.orgs else {
        return json!(mod_version::section_not_known(s));
    };
    let at = |place: OrgPlace| -> Vec<&Org> {
        let there = orgs.iter().filter(|org| org.place == place);
        there.collect()
    };
    let in_short = |orgs: Vec<&Org>| {
        let takeable = |org: &&&Org| org.can_take.as_ref().is_none_or(|c| !c.is_empty());
        let lines: Vec<String> = orgs
            .iter()
            .filter(takeable)
            .map(|org| org_line(s, org))
            .collect();
        json!({ "orgs": orgs.len(), "a_councilor_can_take": lines })
    };
    let idle = at(OrgPlace::Councilor)
        .into_iter()
        .filter(|org| org.active == Some(false));
    let idle: Vec<&str> = idle.map(|org| org.name.as_str()).collect();
    let mut answer =
        json!({ "pool": in_short(at(OrgPlace::Pool)), "market": in_short(at(OrgPlace::Market)) });
    if !idle.is_empty() {
        answer["not_active"] = json!(idle);
    }
    answer
}

/// Writes a number with its sign, such as "+2".
fn signed(x: f64) -> String {
    let sign = if x > 0.0 { "+" } else { "" };
    format!("{sign}{}", rounded(x))
}

/// Returns an org in a line, such as "Lakeside Mercantile Group, tier 2: 35 Influence + 240 Money;
/// brings a month -1 Influence, 18 Money; Persuasion +2; missions: Purge; for anyone of yours".
fn org_line(s: &Snapshot, org: &Org) -> String {
    let cost = org.cost.iter().flatten().filter(|(_, x)| **x != 0.0);
    let cost: Vec<String> = cost.map(|(r, x)| format!("{} {r}", rounded(*x))).collect();
    let mut text = format!("{}, tier {}", org.name, org.tier);
    if !cost.is_empty() {
        text.push_str(&format!(": {}", cost.join(" + ")));
    }
    let income = org
        .monthly_income
        .iter()
        .flatten()
        .filter(|(_, x)| **x != 0.0);
    let income: Vec<String> = income
        .map(|(r, x)| format!("{} {r}", rounded(*x)))
        .collect();
    if !income.is_empty() {
        text.push_str(&format!("; brings a month {}", income.join(", ")));
    }
    let attributes = org.attributes.iter().flatten().filter(|(_, x)| **x != 0.0);
    let attributes: Vec<String> = attributes
        .map(|(name, x)| format!("{name} {}", signed(*x)))
        .collect();
    if !attributes.is_empty() {
        text.push_str(&format!("; {}", attributes.join(", ")));
    }
    let capacity = orgs::capacity(org);
    if capacity != 0.0 {
        text.push_str(&format!(" ({} control point capacity)", signed(capacity)));
    }
    if let Some(missions) = org.missions.as_ref().filter(|m| !m.is_empty()) {
        text.push_str(&format!("; missions: {}", missions.join(", ")));
    }
    let percent = |x: f64| format!("{:+}%", (x * 1000.0).round() / 10.0);
    let priorities = org.priority_bonuses.iter().flatten();
    let priorities = priorities.map(|(name, x)| (format!("{name} priority"), *x));
    let research = org.research_bonuses.iter().flatten();
    let research = research.map(|(name, x)| (format!("{name} research"), *x));
    let mining = org.mining_bonus.map(|x| ("space mining".to_string(), x));
    let bonuses: Vec<String> = priorities
        .chain(research)
        .chain(mining)
        .filter(|(_, x)| *x != 0.0)
        .map(|(what, x)| format!("{what} {}", percent(x)))
        .collect();
    if !bonuses.is_empty() {
        text.push_str(&format!("; {}", bonuses.join(", ")));
    }
    if let Some(project) = &org.project {
        text.push_str(&format!("; project {}", project));
    }
    if !org.unknown.is_empty() {
        text.push_str(&format!("; not known: {}", org.unknown.join(", ")));
    }
    let mine = s.councilors.iter().filter(|c| c.is_mine);
    match &org.can_take {
        None => text.push_str("; who can take it is not known"),
        Some(who) if mine.clone().all(|c| who.iter().any(|w| w.id == c.id)) => {
            text.push_str("; for anyone of yours");
        }
        Some(who) => {
            let who: Vec<&str> = who.iter().map(|c| c.name.as_str()).collect();
            text.push_str(&format!("; for {}", who.join(", ")));
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = include_str!("../../contract/samples/snapshot.json");

    fn sample() -> Value {
        serde_json::from_str(SAMPLE).expect("the sample is JSON")
    }

    fn ask(v: Value, faction: Option<&str>, include: &[&str]) -> Value {
        let s = serde_json::from_value(v).expect("a snapshot");
        get_councilors(&s, faction, include, None).expect("an answer")
    }

    #[test]
    fn upgrades_and_orgs_are_counted_with_what_can_be_had_now() {
        let answer = ask(sample(), None, &[]);
        let mine = &answer["mine"][0];
        assert_eq!(mine["id"], 6001);
        assert_eq!(
            mine["upgrades"],
            json!({
                "offered": 5,
                "affordable": ["gain Criminal: 10 XP + 50 Money", "lose Government: 0 XP + 25 Influence"],
                "next": "20 XP: a point in Persuasion or Command",
            })
        );
        assert_eq!(mine.get("augmentations"), None);
        assert_eq!(mine.get("missions"), None);
        let market = &answer["my_orgs"]["market"];
        assert_eq!(
            market["a_councilor_can_take"],
            json!([
                "Lakeside Mercantile Group, tier 2: 35 Influence + 240 Money; brings a month -1 Influence, 18 Money; Administration +1, Persuasion +2 (+3 control point capacity); Economy priority +5%; for anyone of yours"
            ])
        );
        assert_eq!(
            answer["my_orgs"]["pool"],
            json!({"orgs": 1, "a_councilor_can_take": []})
        );
        let left = answer["left_out"].as_str().expect("a text");
        for part in PARTS {
            assert!(left.contains(part), "{left}");
        }
    }

    #[test]
    fn include_brings_each_part_in_full() {
        let answer = ask(sample(), None, &PARTS);
        let mine = &answer["mine"][0];
        assert_eq!(mine["missions"], sample()["councilors"][0]["missions"]);
        assert_eq!(mine["augmentations"]["one_point_in"]["xp"], 20);
        assert_eq!(answer["my_orgs"]["market"][0]["id"], 11001);
        assert_eq!(answer.get("left_out"), None);
        let one = ask(sample(), None, &["missions"]);
        assert!(!one["left_out"].to_string().contains("missions"), "{one}");
    }

    #[test]
    fn what_no_upgrade_can_be_paid_with_is_said() {
        let mut v = sample();
        for offer in v["councilors"][0]["augmentations"].as_array_mut().unwrap() {
            offer["affordable"] = json!(false);
        }
        let upgrades = &ask(v, None, &[])["mine"][0]["upgrades"];
        assert_eq!(upgrades["affordable"], json!([]));
        assert_eq!(
            upgrades["enough_xp_but_you_cannot_pay"],
            json!(["gain Criminal: 50 Money", "lose Government: 25 Influence"])
        );
        assert_eq!(upgrades["next"], "20 XP: a point in Persuasion or Command");
    }

    #[test]
    fn an_unidentified_councilor_is_one_line_with_all_that_is_known() {
        let mut v = sample();
        let place = v["councilors"][2]["location"].as_str().unwrap().to_string();
        let answer = ask(v.clone(), None, &[]);
        assert_eq!(answer["others"].as_array().map(Vec::len), Some(1));
        assert_eq!(answer["unidentified"], json!([format!("-1: in {place}")]));
        v["councilors"][2]["job"] = json!("Judge");
        v["councilors"][2]["location"] = Value::Null;
        assert_eq!(ask(v, None, &[])["unidentified"], json!(["-1: job: Judge"]));
    }

    #[test]
    fn an_unidentified_councilor_has_the_number_of_the_odds_if_it_is_certain() {
        let odds = include_str!("../../contract/samples/odds.json");
        let mut odds: Value = serde_json::from_str(odds).expect("JSON");
        let place = sample()["councilors"][2]["location"]
            .as_str()
            .unwrap()
            .to_string();
        odds["entries"][0]["target"] =
            json!({"id": -1001, "name": format!("Unknown ({place}, Somewhere)")});
        let odds: Odds = serde_json::from_value(odds).expect("odds");
        let line = |v: Value| {
            let s = serde_json::from_value(v).expect("a snapshot");
            let answer = get_councilors(&s, None, &[], Some(&odds)).expect("an answer");
            answer["unidentified"][0]
                .as_str()
                .expect("a line")
                .to_string()
        };
        assert!(
            line(sample()).contains("target -1001"),
            "{}",
            line(sample())
        );
        let mut two = sample();
        let mut second = two["councilors"][2].clone();
        second["id"] = json!(-2);
        two["councilors"].as_array_mut().unwrap().push(second);
        let line = line(two);
        assert!(
            line.contains("cannot be told apart") && !line.contains("-1001"),
            "{line}"
        );
    }

    #[test]
    fn a_faction_filter_keeps_those_whose_faction_is_hidden() {
        let answer = ask(sample(), Some("humanity"), &[]);
        assert_eq!(answer["faction"]["id"], 4002);
        assert_eq!(answer["others"][0]["id"], 6002);
        assert!(
            answer["unidentified"][0]
                .as_str()
                .unwrap()
                .starts_with("-1:")
        );
        for field in ["mine", "my_orgs", "left_out"] {
            assert_eq!(answer.get(field), None, "{field}");
        }
        assert!(ask(sample(), Some("4001"), &[]).get("my_orgs").is_some());
    }

    #[test]
    fn a_file_without_orgs_does_not_say_that_there_are_none() {
        let mut v = sample();
        v["orgs"] = Value::Null;
        v["mod_version"] = json!(mod_version::OLD);
        assert_eq!(ask(v, None, &[])["my_orgs"], "Not known.");
    }

    #[test]
    fn a_faction_filter_says_whose_faction_is_not_known() {
        let mut v = sample();
        v["councilors"][1]["faction"] = Value::Null;
        v["councilors"][1]["unknown"] = json!(["faction"]);
        let name = v["councilors"][1]["name"].as_str().unwrap().to_string();
        let answer = ask(v, Some("humanity"), &[]);
        let note = answer["faction_not_known"].as_str().expect("a note");
        assert!(
            note.contains(&name) && note.contains("`unidentified`"),
            "{note}"
        );
        assert_eq!(ask(sample(), None, &[]).get("faction_not_known"), None);
    }

    #[test]
    fn the_line_of_an_org_has_no_long_numbers() {
        let mut v = sample();
        let org = &mut v["orgs"][0];
        org["cost"] = json!({"Influence": 35.000_000_4, "Money": 240.123_456_7});
        org["monthly_income"] = json!({"Money": 18.299_999_237});
        org["attributes"] = json!({"Persuasion": 2.000_000_1});
        let s: Snapshot = serde_json::from_value(v).expect("a snapshot");
        let line = org_line(&s, &s.orgs.as_ref().expect("orgs")[0]);
        for part in [
            "35 Influence",
            "240.123 Money",
            "month 18.3 Money",
            "Persuasion +2",
        ] {
            assert!(line.contains(part), "{part}: {line}");
        }
    }
}

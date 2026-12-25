use std::path::PathBuf;

use super::*;

const SNAPSHOT: &str = include_str!("../../../contract/samples/snapshot.json");

/// A record of a nation with one letter per control point: `m` is the player's, `d` the
/// player's and disabled, `r` a rival's and `-` free. The last is the executive.
pub(crate) fn nation(id: i64, name: &str, points: &str) -> Value {
    let sample: Value = serde_json::from_str(SNAPSHOT).expect("JSON");
    let mut nation = sample["nations"][1].clone();
    let record = nation.as_object_mut().expect("a record");
    for field in [
        "federation",
        "boost_month_shared",
        "funding_month_shared",
        "boost_per_completion_low",
        "regions",
        "can_leave_federation",
        "leave_federation_blocked_by",
    ] {
        record.remove(field);
    }
    let point = sample["nations"][1]["control_points"][0].clone();
    let last = points.len() - 1;
    let of = |(i, holder): (usize, char)| {
        let mut p = point.clone();
        p["type"] = json!(if i == last { "Executive" } else { "MassMedia" });
        p["executive"] = json!(i == last);
        p["benefits_disabled"] = json!(holder == 'd');
        p["faction"] = match holder {
            'm' | 'd' => json!({"id": 4001, "name": "The Resistance"}),
            'r' => json!({"id": 4002, "name": "Humanity First"}),
            _ => Value::Null,
        };
        p
    };
    nation["control_points"] = points.chars().enumerate().map(of).collect();
    nation["id"] = json!(id);
    nation["name"] = json!(name);
    nation["control_point_cost"] = json!(10.0);
    nation["boost_month"] = json!(0.0);
    nation["funding_month"] = json!(0.0);
    nation["priority_progress"] = json!({});
    nation["mission_control"] = json!(0);
    nation["unknown"] = json!([]);
    nation
}

/// Only these nations, those of `union` in a federation with pooled Boost and Money.
pub(crate) fn world(mut nations: Vec<Value>, union: &[i64]) -> Snapshot {
    let mut v: Value = serde_json::from_str(SNAPSHOT).expect("JSON");
    let points = |n: &Value| n["control_points"].as_array().map_or(0, Vec::len) as f64;
    let members: Vec<Value> = nations
        .iter()
        .filter(|n| union.contains(&n["id"].as_i64().unwrap_or(0)))
        .cloned()
        .collect();
    let all: f64 = members.iter().map(|n| points(n).powi(3)).sum();
    let pool = |field: &str| -> f64 { members.iter().filter_map(|n| n[field].as_f64()).sum() };
    let (boost, money) = (pool("boost_month"), pool("funding_month"));
    let name_of = |n: &Value| json!({"id": n["id"], "name": n["name"]});
    let names: Vec<Value> = members.iter().map(name_of).collect();
    v["federations"] = json!([]);
    if let Some(leader) = names.first() {
        v["federations"] = json!([{
            "id": 7001, "name": "The Union", "leader": leader, "members": names,
            "leader_can_veto": false,
        }]);
    }
    for n in &mut nations {
        if union.contains(&n["id"].as_i64().unwrap_or(0)) {
            let part = points(n).powi(3) / all;
            n["federation"] = json!({"id": 7001, "name": "The Union"});
            n["boost_month_shared"] = json!(boost * part);
            n["funding_month_shared"] = json!(money * part);
        }
    }
    v["nations"] = json!(nations);
    serde_json::from_value(v).expect("a snapshot")
}

pub(crate) fn rules() -> Result<Priorities, String> {
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/Templates");
    Priorities::read(&fixtures)
}

fn value(s: &Snapshot, nation: &str) -> Value {
    let given = json!({"nation": nation});
    let given = given.as_object().expect("an object");
    let answer = nation_value(s, given, &rules()).expect("an answer");
    answer["nation"].clone()
}

#[test]
fn a_federation_shares_by_the_cube_of_the_control_points() {
    let mut small = nation(1, "Small", "mm");
    small["boost_month"] = json!(3.6);
    let s = world(vec![small, nation(2, "Large", "rrrr")], &[1, 2]);
    let small = value(&s, "Small");
    // 8 of 8 + 64.
    assert_eq!(small["you_receive_month"]["Boost"], 0.4, "{small:#}");
    assert_eq!(small["one_more_brings_you"]["Boost"], 0.11);
    // The player also gets of what the other member makes.
    let large = value(&s, "Large");
    assert_eq!(large["one_more_brings_you"]["Boost"], 0.11, "{large:#}");
    assert_eq!(large["you_receive_month"]["Boost"], 0.0);
    assert_eq!(
        large["shared_with"]["boost_reaches_you_through"],
        json!({"Small": 0.11})
    );
}

#[test]
fn without_a_federation_the_players_points_divide_it() {
    let mut alone = nation(1, "Alone", "rdm");
    alone["boost_month"] = json!(3.0);
    alone["funding_month"] = json!(30.0);
    alone["research_month"] = json!(90.0);
    let row = value(&world(vec![alone], &[]), "Alone");
    let receive = &row["you_receive_month"];
    assert_eq!(receive["Boost"], 1.0, "{row:#}");
    assert_eq!(receive["Money"], 10.0);
    assert_eq!(receive["Research"], 30.0);
    assert_eq!(row["one_more_brings_you"]["Boost"], 0.33);
    assert_eq!(row["capacity_use"], 10.0);
    assert!(row.get("shared_with").is_none());
}

#[test]
fn the_sector_points_add_to_all_points_of_their_holder() {
    let mut rich = nation(1, "Rich", "mm");
    rich["control_points"][0]["type"] = json!("FinancialSector");
    rich["funding_month"] = json!(100.0);
    rich["boost_month"] = json!(1.0);
    let row = value(&world(vec![rich.clone()], &[]), "Rich");
    assert_eq!(row["you_receive_month"]["Money"], 105.0, "{row:#}");
    assert_eq!(row["you_receive_month"]["Boost"], 1.0);

    rich["control_points"][0]["faction"] = json!({"id": 4002, "name": "Humanity First"});
    let row = value(&world(vec![rich], &[]), "Rich");
    assert_eq!(row["you_receive_month"]["Money"], 50.0);
}

#[test]
fn the_rest_of_mission_control_goes_to_the_last_points() {
    let mut n = nation(1, "Norse", "rrm");
    for (control, now, next) in [(0, 0, 1), (1, 1, 0), (2, 1, 0), (3, 1, 1), (5, 2, 0)] {
        n["mission_control"] = json!(control);
        let row = value(&world(vec![n.clone()], &[]), "Norse");
        assert_eq!(
            row["you_receive_month"]["mission_control"], now,
            "{control}"
        );
        assert_eq!(
            row["one_more_brings_you"]["mission_control"], next,
            "{control}"
        );
    }
}

#[test]
fn a_file_of_an_older_mod_gives_no_amount_as_received() {
    let mut n = nation(1, "Old", "mm");
    n["boost_month"] = json!(2.0);
    let mut s = world(vec![n], &[]);
    s.federations = None;
    let answer = nation_value(&s, &JsonObject::new(), &rules()).expect("an answer");
    let row = &answer["nations"][0];
    assert_eq!(row["you_receive_month"]["Boost"], "not known", "{answer:#}");
    assert_eq!(row["before_sharing_month"]["Boost"], 2.0);
    assert_eq!(row["one_more_brings_you"]["Boost"], "not known");
    assert_eq!(answer["all_together"]["Boost"], "not known");
    assert!(row["one_completion"].get("Boost").is_none());
    let note = answer["not_known"][0].as_str().expect("a note");
    assert!(
        note.contains("do not give it to the player as income"),
        "{note}"
    );
}

#[test]
fn a_completed_priority_shows_what_reaches_the_player() {
    let mut n = nation(1, "Half", "mr");
    n["space_program"] = json!(true);
    n["boost_per_completion"] = json!(0.03);
    n["boost_per_completion_low"] = json!(0.02);
    n["funding_month"] = json!(5.0);
    n["funding_limit_month"] = json!(5.5);
    let row = value(&world(vec![n.clone()], &[]), "Half");
    let one = &row["one_completion"];
    assert_eq!(one["Boost"]["investment_points"], 2.0, "{row:#}");
    assert_eq!(one["Boost"]["you_get_boost_month"], 0.015);
    assert_eq!(one["Boost"]["or_in_its_worst_region"], 0.01);
    // 12 a year would be 1 a month, but only 0.5 is left.
    assert_eq!(one["Funding"]["you_get_money_month"], 0.25);

    n["funding_limit_month"] = json!(1000.0);
    let row = value(&world(vec![n.clone()], &[]), "Half");
    assert_eq!(row["one_completion"]["Funding"]["you_get_money_month"], 0.5);
    assert_eq!(
        row["one_completion"]["Mission Control"]["investment_points"],
        25.0
    );

    n["funding_limit_month"] = json!(5.0);
    n["space_program"] = json!(false);
    let row = value(&world(vec![n], &[]), "Half");
    assert_eq!(
        row["one_completion"]["Funding"],
        "The nation is at its limit."
    );
    assert!(row["one_completion"].get("Boost").is_none());
    assert!(row["one_completion"].get("Mission Control").is_none());
}

/// The other parts would come out too large.
#[test]
fn a_federation_with_a_member_that_is_not_in_the_file_gives_no_amount() {
    let nations = vec![nation(1, "Small", "mm"), nation(2, "Large", "rrrr")];
    let mut s = world(nations, &[1, 2]);
    s.nations.pop();
    let row = value(&s, "Small");
    assert_eq!(row["you_receive_month"]["Boost"], "not known", "{row:#}");
}

#[test]
fn a_disabled_point_gives_no_mission_control() {
    let mut n = nation(1, "Norse", "dm");
    n["mission_control"] = json!(3);
    let row = value(&world(vec![n], &[]), "Norse");
    assert_eq!(row["you_receive_month"]["mission_control"], 2, "{row:#}");
    assert_eq!(row["one_more_brings_you"]["mission_control"], 0);
}

#[test]
fn giving_up_a_nation_saves_what_it_adds_to_the_excess() {
    let mut s = world(vec![nation(1, "Mine", "mm")], &[]);
    let me = s.player_faction.id;
    let me = s
        .factions
        .iter_mut()
        .find(|f| f.id == me)
        .expect("the player");
    me.control_point_use = Some(130.0);
    me.control_point_capacity = Some(100.0);
    // 30 squared less 10 squared, a year.
    let row = value(&s, "Mine");
    assert_eq!(row["influence_saved_month_without_it"], 66.67, "{row:#}");
}

#[test]
fn a_field_that_could_not_be_read_is_not_taken_as_zero() {
    let mut n = nation(1, "Unread", "mm");
    n["unknown"] = json!(["boost_month"]);
    let row = value(&world(vec![n], &[]), "Unread");
    assert_eq!(row["you_receive_month"]["Boost"], "not known", "{row:#}");
    assert!(row.get("before_sharing_month").is_none());
}

#[test]
fn amounts_that_do_not_follow_the_rule_are_marked() {
    let mut s = world(
        vec![nation(1, "Small", "mm"), nation(2, "Large", "rrrr")],
        &[1, 2],
    );
    assert!(value(&s, "Small").get("sharing_note").is_none());
    s.nations[1].boost_month = 9.0;
    s.nations[0].boost_month_shared = Some(1.01);
    assert!(value(&s, "Small").get("sharing_note").is_none());
    s.nations[0].boost_month_shared = Some(1.05);
    assert!(value(&s, "Small")["sharing_note"].is_string());
}

#[test]
fn many_nations_are_cut_to_the_largest_uses() {
    let nations = (1..=15).map(|i| {
        let mut n = nation(i, &format!("N{i:02}"), "m");
        n["control_point_cost"] = json!(i);
        n
    });
    let s = world(nations.collect(), &[]);
    let answer = nation_value(&s, &JsonObject::new(), &rules()).expect("an answer");
    assert_eq!(answer["nations"].as_array().map(Vec::len), Some(MOST));
    assert_eq!(answer["nations"][0]["name"], "N15");
    assert_eq!(answer["left_out"], "Pass `nation` for: N03, N02, N01.");
}

/// The way of the region names to `boostLatitude`, against what the game shows.
#[test]
fn boost_worked_out_from_the_regions_agrees_with_the_exported_number() {
    let sample: Snapshot = serde_json::from_str(SNAPSHOT).expect("a snapshot");
    let rules = rules().expect("the fixtures");
    let exported = &sample.nations[1];
    let gain = rules.boost_from_regions(exported).expect("a gain");
    let (high, low) = (
        exported.boost_per_completion.expect("a number"),
        exported.boost_per_completion_low.expect("a number"),
    );
    assert!((gain.high - high).abs() < 1e-4, "{gain:?}");
    assert!((gain.low - low).abs() < 1e-4, "{gain:?}");
    assert!(gain.worked_out);

    let mut n = nation(1, "Half known", "mm");
    n["regions"] = json!(["Seoul", "NoMap"]);
    let s = world(vec![n], &[]);
    assert_eq!(rules.boost_from_regions(&s.nations[0]), None);
}

#[test]
fn a_small_gain_of_boost_from_one_point_is_not_zero() {
    let mut n = nation(1, "Small", "mr");
    n["boost_month"] = json!(0.004);
    let s = world(vec![n], &[]);
    let row = value(&s, "Small");
    assert_eq!(
        row["one_more_point"]["adds_month"]["Boost"], 0.002,
        "{row:#}"
    );
}

#[test]
fn latitudes_that_cannot_be_read_are_the_reason_that_is_given() {
    let folder = tempfile::tempdir().expect("a folder");
    let config = "TIGlobalConfig.json";
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/Templates");
    std::fs::copy(fixtures.join(config), folder.path().join(config)).expect("a copy");
    let priorities = Priorities::read(folder.path());
    let mut n = nation(1, "Congo", "mm");
    n["space_program"] = json!(true);
    n["regions"] = json!(["SaoTome"]);
    n["boost_per_completion"] = Value::Null;
    let named = |n: Value| {
        let s = world(vec![n], &[]);
        let answer = nation_value(&s, &JsonObject::new(), &priorities).expect("an answer");
        answer["not_known"]
            .to_string()
            .contains("TIMapRegionTemplate.json")
    };
    assert!(named(n.clone()));
    // The mod gave the number, so nothing is missing.
    n["boost_per_completion"] = json!(0.03);
    assert!(!named(n));
}

/// 0.33 for Norway looked best, where Boost is not open.
#[test]
fn a_nation_without_a_space_program_needs_one_first() {
    let mut n = nation(1, "Norse", "rrm");
    n["space_program"] = json!(false);
    let row = value(&world(vec![n.clone()], &[]), "Norse");
    let first = row["one_more_brings_you"]["needs_first"]
        .as_str()
        .expect("a text");
    assert!(
        first.contains("Found Space Program") && first.contains("50"),
        "{row:#}"
    );
    let boost = row["one_more_brings_you"]["Boost"]
        .as_str()
        .expect("a text");
    assert!(boost.contains("0.33") && boost.contains("after"), "{boost}");
    let found = &row["one_completion"]["Found Space Program"];
    assert_eq!(found["investment_points"], 50.0, "{row:#}");
    // A third of 0.1 a year.
    assert_eq!(found["you_get_boost_month"], 0.0028);

    n.as_object_mut().expect("a record").remove("space_program");
    let row = value(&world(vec![n.clone()], &[]), "Norse");
    let first = row["one_more_brings_you"]["needs_first"]
        .as_str()
        .expect("a text");
    assert!(first.contains("Not known: whether"), "{row:#}");
    assert!(!row["one_more_brings_you"]["Boost"].is_number());

    n["space_program"] = json!(true);
    let row = value(&world(vec![n], &[]), "Norse");
    assert_eq!(row["one_more_brings_you"]["Boost"], 0.33);
    assert!(row["one_more_brings_you"].get("needs_first").is_none());
}

#[test]
fn the_saved_influence_is_said_not_to_add_up() {
    let answer = nation_value(
        &world(vec![nation(1, "A", "m")], &[]),
        &JsonObject::new(),
        &rules(),
    );
    let about = answer.expect("an answer")["about"].to_string();
    assert!(about.contains("do not add them up"), "{about}");
}

/// The player uses `used` of 100 and has 50 Influence a month.
fn with_use(nations: Vec<Value>, union: &[i64], used: f64) -> Snapshot {
    let mut s = world(nations, union);
    let me = s.player_faction.id;
    let me = s
        .factions
        .iter_mut()
        .find(|f| f.id == me)
        .expect("the player");
    me.control_point_use = Some(used);
    me.control_point_capacity = Some(100.0);
    let income = me.monthly_income.get_or_insert_default();
    income.insert("Influence".to_string(), 50.0);
    s
}

/// `nation_value` had only zeros for the United States, where one point gives 1.34 Boost.
#[test]
fn one_more_point_has_its_gain_beside_the_influence_it_costs() {
    let mut large = nation(1, "Large", "------");
    large["boost_month"] = json!(8.05);
    large["funding_month"] = json!(60.0);
    large["research_month"] = json!(120.0);
    large["mission_control"] = json!(8);
    large["control_point_cost"] = json!(35.0);
    let s = with_use(vec![large], &[], 120.0);
    let row = value(&s, "Large");
    assert_eq!(
        row["one_more_point"],
        json!({
            "adds_month": {"Boost": 1.3417, "Money": 10.0, "Research": 20.0},
            "adds_mission_control": "1 to 2: what cannot be divided evenly goes to the executive first, then to the points listed just before it",
            "capacity_use": 35.0,
            // (55 squared - 20 squared) / 12.
            "extra_influence_lost_a_month": 218.75,
            "influence_income_month_now": 50.0,
            "influence_income_month_after": -168.75,
        }),
        "{row:#}"
    );
    assert_eq!(row["you_receive_month"]["Boost"], 0.0);
}

#[test]
fn one_more_point_in_a_federation_is_a_part_of_what_that_member_gets() {
    let mut a = nation(1, "A", "mr");
    a["boost_month"] = json!(9.0);
    let s = with_use(vec![a, nation(2, "B", "----")], &[1, 2], 0.0);
    let boost = |name: &str| value(&s, name)["one_more_point"]["adds_month"]["Boost"].clone();
    // A gets 8 of 72 parts of 9, B 64 of them, and a point half or a quarter of that.
    assert_eq!(boost("A"), 0.5);
    assert_eq!(boost("B"), 2.0);
}

#[test]
fn one_more_point_keeps_the_bonus_of_a_sector_that_is_held() {
    let mut n = nation(1, "Bank", "m-");
    n["funding_month"] = json!(10.0);
    n["control_points"][0]["type"] = json!("FinancialSector");
    let row = value(&with_use(vec![n], &[], 0.0), "Bank");
    assert_eq!(
        row["one_more_point"]["adds_month"]["Money"], 5.25,
        "{row:#}"
    );
    assert_eq!(row["one_more_point"]["extra_influence_lost_a_month"], 0.0);
}

#[test]
fn a_nation_held_whole_has_no_more_points_and_what_is_not_known_is_said() {
    let s = with_use(vec![nation(1, "Mine", "md")], &[], 0.0);
    assert!(value(&s, "Mine").get("one_more_point").is_none());

    let mut s = with_use(vec![nation(1, "Free", "-")], &[], 0.0);
    s.federations = None;
    let me = s.player_faction.id;
    let me = s
        .factions
        .iter_mut()
        .find(|f| f.id == me)
        .expect("the player");
    me.control_point_use = None;
    let row = value(&s, "Free");
    let point = &row["one_more_point"];
    assert_eq!(point["adds_month"]["Boost"], "not known", "{row:#}");
    assert_eq!(point["extra_influence_lost_a_month"], "not known");
    assert_eq!(point["influence_income_month_after"], "not known");
}

/// The game gives what is left over to the last points.
#[test]
fn one_more_point_brings_mission_control_only_if_it_is_a_late_one() {
    for (points, expected) in [
        (
            "m--",
            json!(
                "0 to 1: what cannot be divided evenly goes to the executive first, then to the points listed just before it"
            ),
        ),
        ("--m", json!(0)),
    ] {
        let mut n = nation(1, "A", points);
        n["mission_control"] = json!(1);
        let row = value(&with_use(vec![n], &[], 0.0), "A");
        assert_eq!(
            row["one_more_point"]["adds_mission_control"], expected,
            "{points}"
        );
    }
}

#[test]
fn one_more_point_has_its_price_after_disabled_points_recover_too() {
    // 95 of 100 used, and 10 more once the disabled point recovers.
    let nations = vec![nation(1, "Free", "-"), nation(2, "Held", "md")];
    let row = value(&with_use(nations.clone(), &[], 95.0), "Free");
    let point = &row["one_more_point"];
    // 5 squared, of 12.
    assert_eq!(point["extra_influence_lost_a_month"], 2.08, "{row:#}");
    let later = &point["once_your_disabled_points_recover"];
    // 105 to 115: (225 - 25) / 12, and in all 225 / 12 less than now.
    assert_eq!(later["extra_influence_lost_a_month"], 16.67, "{row:#}");
    assert_eq!(later["influence_income_month_after"], 31.25);

    let mut s = with_use(nations, &[], 95.0);
    s.nations[1].control_point_cost = None;
    let row = value(&s, "Free");
    let later = &row["one_more_point"]["once_your_disabled_points_recover"];
    assert_eq!(
        later["extra_influence_lost_a_month"], "not known",
        "{row:#}"
    );

    let row = value(&with_use(vec![nation(1, "Free", "-")], &[], 95.0), "Free");
    assert!(
        row["one_more_point"]
            .get("once_your_disabled_points_recover")
            .is_none()
    );
}

#[test]
fn what_a_federation_shares_is_said_once() {
    let (mut one, mut two) = (nation(1, "One", "mm"), nation(2, "Two", "mr"));
    one["boost_month"] = json!(3.6);
    two["boost_month"] = json!(3.6);
    let s = world(vec![one, two], &[1, 2]);
    let answer = nation_value(&s, json!({}).as_object().unwrap(), &rules()).expect("an answer");
    let shared = answer["federations"].as_object().expect("a record");
    let (name, shared) = shared.iter().next().expect("one");
    assert_eq!(shared["members"], 2);
    assert!(shared["boost_reaches_you_through"]["One"].is_number());
    for row in answer["nations"].as_array().unwrap() {
        assert_eq!(row["shared_with"], json!(name));
    }
}

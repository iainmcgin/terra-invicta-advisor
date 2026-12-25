use serde_json::{Value, json};

use super::*;
use crate::history::History;
use crate::history::tests::World;

fn ask(history: &History, world: &World, given: Value) -> Result<Value, String> {
    let s = world.typed();
    let given = given.as_object().unwrap().clone();
    history.read(&s, |past, problem| rivals(&s, &given, past, problem))
}

fn answer(history: &History, world: &World, given: Value) -> Value {
    ask(history, world, given).expect("an answer")
}

/// The record of one rival from an answer for that one.
fn about(history: &History, world: &World, name: &str, extra: Value) -> Value {
    let mut given = json!({"faction": name});
    for (key, value) in extra.as_object().unwrap() {
        given[key] = value.clone();
    }
    answer(history, world, given)["rivals"][0].clone()
}

fn set(world: &mut World, boost: f64, used: i64, capacity: i64) {
    let rival = &mut world.snapshot["factions"][2];
    assert_eq!(rival["name"], "The Initiative");
    rival["resources"]["Boost"] = json!(boost);
    rival["mission_control_used"] = json!(used);
    rival["mission_control_capacity"] = json!(capacity);
}

fn signs(rival: &Value) -> Vec<&str> {
    let signs = rival["signs"].as_array().unwrap();
    signs
        .iter()
        .map(|sign| sign["means"].as_str().unwrap())
        .collect()
}

/// A base appears while Boost falls by 8.8 in a week that brings 0.7.
fn moon_race() -> (World, History) {
    let mut world = World::new();
    let history = world.history();
    let habs = world.snapshot["habs"].clone();
    world.snapshot["habs"].as_array_mut().unwrap().remove(1);
    for (date, boost) in [
        ("2027-01-01", 10.0),
        ("2027-01-08", 10.7),
        ("2027-01-15", 11.4),
    ] {
        set(&mut world, boost, 4, 8);
        world.on(&history, date);
    }
    world.snapshot["habs"] = habs;
    set(&mut world, 2.6, 6, 8);
    world.on(&history, "2027-01-22");
    (world, history)
}

#[test]
fn a_new_base_gives_its_price_and_the_next_date() {
    let (world, history) = moon_race();
    let rival = about(&history, &world, "The Initiative", json!({}));
    assert_eq!(rival["boost_per_month"]["value"], 3.04);
    let next = &rival["next_base"];
    // 8.8, and 0.7 that came in during that week.
    assert_eq!(next["price"], "9.5 Boost, about what it paid by 2027-01-22");
    assert_eq!(next["boost"], "in about 2.3 months");
    assert_eq!(next["mission_control"], "has it");
    let sign = &rival["signs"][0];
    assert_eq!(sign["means"], "It founded an outpost.");
    assert_eq!(sign["strength"], "strong");
    assert!(
        sign["fact"]
            .as_str()
            .unwrap()
            .starts_with("Shackleton Base appeared by 2027-01-22")
    );
    assert!(sign["or"].is_string());
    assert_eq!(rival["short_of"], json!(["Boost for a base"]));
}

#[test]
fn a_price_of_the_reader_comes_first_and_another_rivals_price_later() {
    let (mut world, history) = moon_race();
    world.snapshot["factions"][1] = world.snapshot["factions"][2].clone();
    world.snapshot["factions"][1]["id"] = json!(4002);
    world.snapshot["factions"][1]["name"] = json!("Humanity First");
    world.on(&history, "2027-01-23");
    let given = about(&history, &world, "The Initiative", json!({"price": 2.0}));
    assert_eq!(given["next_base"]["price"], "2 Boost, as you asked");
    assert_eq!(given["next_base"]["boost"], "has it");
    let other = about(&history, &world, "Humanity First", json!({}));
    let price = other["next_base"]["price"].as_str().unwrap();
    assert!(price.contains("another rival paid"), "{price}");
}

/// Everything that needs only the snapshot.
#[test]
fn without_a_history_the_present_is_still_told() {
    let mut world = World::new();
    let history = History::new(None, &[]);
    set(&mut world, 88.0, 24, 25);
    world.on(&history, "2027-03-01");
    let all = answer(&history, &world, json!({}));
    assert!(
        all["notes"][0].as_str().unwrap().contains("--state-dir"),
        "{all}"
    );
    let rival = about(&history, &world, "The Initiative", json!({}));
    assert_eq!(rival["next_base"]["boost"], "has it");
    assert_eq!(rival["next_base"]["mission_control"], "needs 2, has 1");
    let price = rival["next_base"]["price"].as_str().unwrap();
    assert!(price.contains("your own price at Luna"), "{price}");
    assert!(signs(&rival).contains(&"It cannot found a crewed hab now."));
    assert_eq!(rival["earth"].get("gained"), None, "not 0");
}

#[test]
fn a_hidden_stock_is_not_zero() {
    let mut world = World::new();
    let history = world.history();
    world.snapshot["factions"][1]["resources"] =
        json!({"Money": 5.0, "Influence": 1.0, "Boost": 0.0});
    world.snapshot["factions"][1]["unknown"] = json!([]);
    world.on(&history, "2027-03-01");
    world.snapshot["factions"][1]["resources"] = Value::Null;
    world.snapshot["factions"][1]["unknown"] = json!(["resources"]);
    world.on(&history, "2027-03-20");
    let rival = about(&history, &world, "Humanity First", json!({}));
    assert_eq!(rival["stocks"], "not visible now");
    assert_eq!(rival["stocks_last_seen"]["date"], "2027-03-01");
    assert_eq!(
        rival["next_base"]["boost"],
        "not known: its Boost is hidden"
    );
    assert_eq!(rival["mission_control"], "not visible now");
    assert_eq!(rival["short_of"], json!([]));
}

/// 5 for 3 points are 1, 2 and 2, the executive last.
#[test]
fn mission_control_of_disabled_points_comes_back() {
    let point = |disabled: bool, executive: bool| json!({"owner": "A", "type": "X", "benefits_disabled": disabled, "executive": executive});
    let returning = |points: Vec<Value>| {
        let nation = json!({"name": "N", "mission_control": 5, "points": points});
        let state = json!({"nations": {"1": nation}});
        Earth::of("A", "B", state.as_object().unwrap()).returning
    };
    let (yes, no) = (true, false);
    assert_eq!(
        returning(vec![point(yes, no), point(no, no), point(no, yes)]),
        Some(1)
    );
    assert_eq!(
        returning(vec![point(no, no), point(yes, no), point(yes, yes)]),
        Some(4)
    );
    assert_eq!(
        returning(vec![point(yes, yes), point(no, no), point(no, no)]),
        None
    );
}

#[test]
fn openings_are_undefended_points_beside_the_players() {
    let mut world = World::new();
    let history = world.history();
    let nations = world.snapshot["nations"].as_array_mut().unwrap();
    let korea = nations
        .iter_mut()
        .find(|n| n["name"] == "South Korea")
        .unwrap();
    let point = |id: i64, name: &str, kind: &str, defended: bool, executive: bool| {
        json!({"faction": {"id": id, "name": name}, "type": kind, "executive": executive,
            "defended": defended, "benefits_disabled": false, "priorities": {}})
    };
    korea["control_points"] = json!([
        point(4003, "The Initiative", "Legislature", false, false),
        point(4003, "The Initiative", "Mass Media", true, false),
        point(4001, "The Resistance", "Executive", false, true),
    ]);
    world.on(&history, "2027-03-01");
    let rival = about(&history, &world, "The Initiative", json!({}));
    let openings = rival["openings"].to_string();
    assert!(
        openings
            .contains("South Korea, Legislature: not defended, and you hold the executive there"),
        "{openings}"
    );
    assert!(!openings.contains("Mass Media"), "{openings}");
}

#[test]
fn the_aliens_and_the_player_are_no_rivals() {
    let mut world = World::new();
    let history = world.history();
    world.snapshot["space_bodies"][0]["sites"][1]["base"] = json!({"id": 7999, "name": "Hive"});
    world.snapshot["space_bodies"][0]["sites"][1]["base_owner"] =
        json!({"id": 4007, "name": "The Aliens"});
    world.snapshot["space_bodies"][0]["sites"][1]["free"] = json!(false);
    world.on(&history, "2027-03-01");
    let all = answer(&history, &world, json!({}));
    let names: Vec<_> = all["rivals"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["faction"].clone())
        .collect();
    assert_eq!(names, ["Humanity First", "The Initiative"]);
    assert!(
        !all.to_string().contains("Alien") && !all.to_string().contains("Peary"),
        "{all}"
    );
    assert_eq!(
        all["space_race"]["known_human_bases"]["Luna"],
        "1 of 2 sites, 0 free"
    );
    for name in ["The Aliens", "The Resistance"] {
        assert!(ask(&history, &world, json!({"faction": name})).is_err());
    }
}

/// Its capacity depends on hidden attributes, and nobody has checked what the game shows.
#[test]
fn control_point_use_of_a_rival_is_never_given() {
    let (world, history) = moon_race();
    let text = answer(&history, &world, json!({})).to_string();
    for word in ["control_point_use", "control_point_capacity", "likely_next"] {
        assert!(!text.contains(word), "{word}");
    }
}

#[test]
fn every_sign_has_another_meaning_and_a_strength() {
    let (mut world, history) = moon_race();
    let nations = world.snapshot["nations"].as_array_mut().unwrap();
    for nation in nations {
        for point in nation["control_points"].as_array_mut().unwrap() {
            point["faction"] = json!({"id": 4003, "name": "The Initiative"});
            point["benefits_disabled"] = json!(true);
            point["defended"] = json!(false);
        }
    }
    world.snapshot["mission_phase_active"] = json!(true);
    world.snapshot["factions"][2]["resources"]["Influence"] = json!(0.4);
    world.snapshot["factions"][2]["resources"]["Money"] = json!(100.0);
    world.snapshot["research"]["techs"][0]["leader"] =
        json!({"id": 4003, "name": "The Initiative"});
    world.on(&history, "2027-01-29");
    let rival = about(&history, &world, "The Initiative", json!({}));
    let told = signs(&rival);
    for expected in [
        "It founded an outpost.",
        "It cannot protect what it holds.",
        "A large purchase.",
        "Somebody prepares a Purge there, usually in the next phase or two.",
        "It picks the next tech in that slot if it stays ahead.",
    ] {
        assert!(told.contains(&expected), "{expected}: {told:?}");
    }
    for sign in rival["signs"].as_array().unwrap() {
        assert!(!sign["or"].as_str().unwrap().is_empty(), "{sign}");
    }
}

#[test]
fn about_leaves_out_the_rest() {
    let (world, history) = moon_race();
    let space = about(
        &history,
        &world,
        "The Initiative",
        json!({"about": "space"}),
    );
    assert_eq!((space.get("earth"), space.get("openings")), (None, None));
    let earth = about(
        &history,
        &world,
        "The Initiative",
        json!({"about": "earth"}),
    );
    assert_eq!((earth.get("habs"), earth.get("next_base")), (None, None));
    assert!(!signs(&earth).contains(&"It founded an outpost."));
}

#[test]
fn six_rivals_with_much_to_tell_fit() {
    let (mut world, history) = moon_race();
    let rival = world.snapshot["factions"][2].clone();
    let hab = world.snapshot["habs"][1].clone();
    for i in 0..4 {
        let me = json!({"id": 4010 + i, "name": format!("The Faction Number {i}")});
        let mut rival = rival.clone();
        rival["id"] = me["id"].clone();
        rival["name"] = me["name"].clone();
        world.snapshot["factions"]
            .as_array_mut()
            .unwrap()
            .push(rival);
        for n in 0..12 {
            let mut hab = hab.clone();
            hab["id"] = json!(7100 + i * 20 + n);
            hab["name"] = json!(format!("Outpost with a long name {n}"));
            hab["faction"] = me.clone();
            world.snapshot["habs"].as_array_mut().unwrap().push(hab);
        }
    }
    world.on(&history, "2027-01-29");
    let all = answer(&history, &world, json!({}));
    let length = all.to_string().chars().count();
    assert!(length < 5900, "{length} characters");
    assert_eq!(all["rivals"].as_array().unwrap().len(), 6);
    assert!(all.to_string().contains("more_habs"), "{all}");
    for rival in &all["rivals"].as_array().unwrap()[1..] {
        let has_more = rival.get("more_signs").is_some();
        assert!(
            !has_more || rival["signs"] != json!([]),
            "each gets a turn: {all}"
        );
    }
}

#[test]
fn wrong_arguments_say_what_is_right() {
    let (world, history) = moon_race();
    for (given, expected) in [
        (json!({"about": "sea"}), "earth"),
        (json!({"price": -1}), "more than 0"),
        (json!({"faction": "Nobody"}), "Humanity First"),
        (json!({"name": "A"}), "`about`"),
    ] {
        let error = ask(&history, &world, given).expect_err("refused");
        assert!(error.contains(expected), "{error}");
    }
}

/// The income was 3 a month in December, and 0.6 since then. The average of the two would be wrong
/// for the present.
#[test]
fn boost_a_month_is_that_of_the_last_weeks() {
    let mut world = World::new();
    let history = world.history();
    for (date, boost) in [
        ("2026-12-01", 0.0),
        ("2026-12-31", 3.0),
        ("2027-01-10", 3.2),
        ("2027-01-30", 3.6),
    ] {
        set(&mut world, boost, 4, 8);
        world.on(&history, date);
    }
    let rival = about(&history, &world, "The Initiative", json!({}));
    let boost = &rival["boost_per_month"];
    assert_eq!(boost["value"], 0.61, "{boost}");
    assert_eq!(
        boost["basis"],
        "measured 2026-12-31 to 2027-01-30, without the days on which it fell"
    );
    let all = answer(&history, &world, json!({}));
    assert_eq!(all["rivals"][1]["boost_per_month"]["basis"], boost["basis"]);
}

#[test]
fn without_enough_days_boost_a_month_is_not_known() {
    let mut world = World::new();
    let history = world.history();
    for (date, boost) in [
        ("2026-12-01", 0.0),
        ("2027-01-25", 3.0),
        ("2027-01-30", 3.6),
    ] {
        set(&mut world, boost, 4, 8);
        world.on(&history, date);
    }
    let rival = about(&history, &world, "The Initiative", json!({}));
    assert_eq!(rival["boost_per_month"], "not known");
}

#[test]
fn an_income_that_is_visible_comes_before_a_measured_one() {
    let (mut world, history) = moon_race();
    world.snapshot["factions"][2]["monthly_income"] = json!({"Boost": 1.5});
    let unknown = world.snapshot["factions"][2]["unknown"]
        .as_array_mut()
        .unwrap();
    unknown.retain(|field| field != "monthly_income");
    world.on(&history, "2027-01-23");
    let rival = about(&history, &world, "The Initiative", json!({}));
    assert_eq!(
        rival["boost_per_month"],
        json!({"value": 1.5, "basis": "its income now"})
    );
}

/// The nation has mission control, and this point has no share in it.
#[test]
fn only_a_point_with_mission_control_explains_a_lost_one() {
    let mut world = World::new();
    let history = world.history();
    let nations = world.snapshot["nations"].as_array_mut().unwrap();
    let korea = nations
        .iter_mut()
        .find(|n| n["name"] == "South Korea")
        .unwrap();
    korea["mission_control"] = json!(1);
    let point = |executive: bool| {
        json!({"faction": {"id": 4003, "name": "The Initiative"}, "type": "X", "executive": executive,
            "defended": false, "benefits_disabled": false, "priorities": {}})
    };
    korea["control_points"] = json!([point(false), point(true)]);
    set(&mut world, 1.0, 4, 8);
    world.on(&history, "2027-01-20");
    let before = world.snapshot.clone();
    for (disabled, strength) in [(0, "medium"), (1, "strong")] {
        world.snapshot = before.clone();
        let nations = world.snapshot["nations"].as_array_mut().unwrap();
        let korea = nations
            .iter_mut()
            .find(|n| n["name"] == "South Korea")
            .unwrap();
        korea["control_points"][disabled]["benefits_disabled"] = json!(true);
        set(&mut world, 1.0, 4, 7);
        let history = world.history();
        world.on(&history, "2027-01-21");
        let rival = about(&history, &world, "The Initiative", json!({}));
        let signs = rival["signs"].as_array().unwrap();
        let sign = signs
            .iter()
            .find(|s| s["fact"].as_str().unwrap().contains("capacity fell"));
        assert_eq!(sign.unwrap()["strength"], strength, "point {disabled}");
        fs_reset(&world);
    }
}

/// Only the first record stays.
fn fs_reset(world: &World) {
    let file = world.root().join("campaign-1/history.jsonl");
    let text = std::fs::read_to_string(&file).unwrap();
    let first: String = text
        .lines()
        .take(3)
        .map(|line| format!("{line}\n"))
        .collect();
    std::fs::write(file, first).unwrap();
}

#[test]
fn modules_under_construction_are_shown() {
    let (mut world, history) = moon_race();
    let mut hab = world.snapshot["habs"][1].clone();
    hab["id"] = json!(7090);
    hab["name"] = json!("Building Site");
    hab["modules"] = json!(["Outpost Core", "Farm", "Farm"]);
    hab["under_construction"] = json!([
        {"module": "Outpost Core", "completion": "2027-02-02"},
        {"module": "Farm", "completion": null},
    ]);
    world.snapshot["habs"].as_array_mut().unwrap().push(hab);
    world.on(&history, "2027-01-23");
    let one = about(&history, &world, "The Initiative", json!({}))["habs"].to_string();
    assert!(
        one.contains("(3 modules, building Outpost Core (done 2027-02-02), Farm)"),
        "{one}"
    );
    let all = answer(&history, &world, json!({}))["rivals"][1]["habs"].to_string();
    assert!(all.contains("(3 modules, 2 being built)"), "{all}");
}

#[test]
fn the_incomes_of_one_rival_are_shown_as_far_as_they_are_visible() {
    let (mut world, history) = moon_race();
    world.snapshot["factions"][2]["monthly_income"] =
        json!({"Boost": 1.5, "Money": -20.0, "Water": 0.0});
    world.snapshot["factions"][2]["unknown"] = json!(["monthly_income.Influence"]);
    world.on(&history, "2027-01-23");
    let one = about(&history, &world, "The Initiative", json!({}));
    assert_eq!(
        one["income_per_month"],
        json!({"Boost": 1.5, "Money": -20.0})
    );
    assert_eq!(
        answer(&history, &world, json!({}))["rivals"][1].get("income_per_month"),
        None
    );
}

#[test]
fn projects_are_called_hidden_only_where_they_are() {
    let mut world = World::new();
    let history = world.history();
    set(&mut world, 500.0, 2, 8);
    let rival = |world: &mut World, known: Value| {
        let rival = &mut world.snapshot["factions"][2];
        rival["unknown"] = match known {
            Value::Null => json!(["current_projects", "completed_projects"]),
            _ => json!([]),
        };
        rival["current_projects"] = known.clone();
        rival["completed_projects"] = known;
    };
    for (known, says, never) in [
        (
            Value::Null,
            "project or the survey. Both are hidden",
            "It has the project",
        ),
        (
            json!(["Project_OutpostCore"]),
            "It has the project for an outpost",
            "Both are hidden",
        ),
        (
            json!(["Project_Kite"]),
            "It lacks the project for an outpost",
            "Both are hidden",
        ),
    ] {
        rival(&mut world, known.clone());
        world.on(&history, "2027-01-01");
        let answer = answer(&history, &world, json!({"faction": "The Initiative"}));
        let text = answer["rivals"][0]["signs"].to_string();
        assert!(text.contains(says) && !text.contains(never), "{text}");
        let notes = answer["notes"].to_string();
        let shown = notes.contains("Known projects: The Initiative");
        assert_eq!(shown, !known.is_null(), "{notes}");
    }
}

#[test]
fn the_treaties_with_the_player_are_there_if_they_are_known() {
    let mut world = World::new();
    let history = world.history();
    let mut shown = |treaties: Value, unknown: Value| {
        let rival = &mut world.snapshot["factions"][2];
        (rival["treaties"], rival["unknown"]) = (treaties, unknown);
        if rival["treaties"].is_null() {
            rival.as_object_mut().unwrap().remove("treaties");
        }
        world.on(&history, "2027-01-01");
        let rival = about(&history, &world, "The Initiative", json!({}));
        rival.get("treaties_with_you").cloned()
    };
    assert_eq!(shown(json!(["Truce"]), json!([])), Some(json!(["Truce"])));
    assert_eq!(shown(json!([]), json!([])), Some(json!([])));
    let unknown = shown(json!([]), json!(["treaties"]));
    assert_eq!(unknown, Some(json!("not known")));
    assert_eq!(shown(Value::Null, json!([])), None, "an older mod");
}

/// The number of free sites tells that a base is there which the player does not know.
#[test]
fn the_space_race_counts_the_free_sites_if_the_file_has_them() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-03-01");
    let luna = |world: &World| {
        let all = answer(&history, world, json!({}));
        let race = &all["space_race"];
        let note = race["note"].as_str().unwrap().to_string();
        (race["known_human_bases"]["Luna"].clone(), note)
    };
    let (sites, note) = luna(&world);
    assert_eq!(sites, "1 of 2 sites, 1 free");
    assert!(note.contains("neither free nor known"), "{note}");
    // An older mod.
    for site in world.snapshot["space_bodies"][0]["sites"]
        .as_array_mut()
        .unwrap()
    {
        site.as_object_mut().unwrap().remove("free");
    }
    world.on(&history, "2027-03-02");
    let (sites, _) = luna(&world);
    assert_eq!(sites, "1 of 2 sites");
}

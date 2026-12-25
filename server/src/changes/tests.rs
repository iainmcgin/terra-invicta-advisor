use chrono::{Days, NaiveDate};
use serde_json::{Value, json};

use super::lines::LENGTH;
use super::*;
use crate::history::History;
use crate::history::tests::World;

fn ask(history: &History, world: &World, given: Value) -> Result<Value, String> {
    ask_with_goals(history, world, given, &[])
}

fn ask_with_goals(
    history: &History,
    world: &World,
    given: Value,
    goals: &[String],
) -> Result<Value, String> {
    let s = world.typed();
    let given = given.as_object().unwrap().clone();
    let chronicle = history.chronicle(&world.store(), &s);
    history.read(&s, |past, problem| {
        changes(&s, &given, past, problem, goals, &chronicle)
    })
}

fn answer(history: &History, world: &World, given: Value) -> Value {
    ask(history, world, given).expect("an answer")
}

fn faction(id: i64, name: &str) -> Value {
    json!({"id": id, "name": name})
}

fn nation<'a>(world: &'a mut World, name: &str) -> &'a mut Value {
    let nations = world.snapshot["nations"].as_array_mut().unwrap();
    nations.iter_mut().find(|n| n["name"] == name).unwrap()
}

/// A nation with these control points, each with its type and owner.
fn set_points(world: &mut World, points: &[(&str, Value)]) {
    let points: Vec<Value> = points
        .iter()
        .enumerate()
        .map(|(i, (kind, owner))| {
            json!({"faction": owner, "type": kind, "executive": i + 1 == points.len(),
                "defended": false, "benefits_disabled": false, "priorities": {}})
        })
        .collect();
    nation(world, "South Korea")["control_points"] = json!(points);
}

fn two_records(change: impl FnOnce(&mut World)) -> (World, History) {
    let mut world = World::new();
    let history = world.history();
    set_points(
        &mut world,
        &[
            ("Aristocracy", faction(4001, "The Resistance")),
            ("Legislature", faction(4003, "The Initiative")),
            ("Mass Media", Value::Null),
            ("Executive", faction(4003, "The Initiative")),
        ],
    );
    world.on(&history, "2027-03-01");
    change(&mut world);
    world.on(&history, "2027-03-08");
    (world, history)
}

#[test]
fn control_points_are_told_by_who_lost_them() {
    let (world, history) = two_records(|world| {
        let points = &mut nation(world, "South Korea")["control_points"];
        points[0]["faction"] = faction(4002, "Humanity First");
        points[1]["faction"] = faction(4001, "The Resistance");
        points[2]["faction"] = faction(4002, "Humanity First");
        points[3]["faction"] = faction(4002, "Humanity First");
    });
    let answer = answer(&history, &world, json!({"since": "2027-03-01"}));
    assert_eq!(answer["from"], "2027-03-01");
    assert_eq!(answer["to"], "2027-03-08");
    assert_eq!(
        answer["you_lost"],
        json!(["South Korea, Aristocracy: to Humanity First"])
    );
    assert_eq!(
        answer["you_gained"],
        json!(["South Korea, Legislature: from The Initiative"])
    );
    assert_eq!(
        answer["points"],
        json!(["South Korea, Mass Media: nobody to Humanity First"])
    );
    assert_eq!(
        answer["executives"],
        json!(["South Korea, Executive: The Initiative to Humanity First"])
    );
}

#[test]
fn disabled_points_are_counted_by_owner() {
    let (world, history) = two_records(|world| {
        let points = &mut nation(world, "South Korea")["control_points"];
        points[1]["benefits_disabled"] = json!(true);
        points[3]["benefits_disabled"] = json!(true);
    });
    let answer = answer(&history, &world, json!({"since": "2027-03-01"}));
    assert_eq!(
        answer["newly_disabled"],
        json!(["The Initiative: South Korea (2, executive)"])
    );
}

/// A name is the only thing that the fleets of the snapshot are known by.
#[test]
fn what_comes_into_view_is_not_called_new_and_what_leaves_it_not_gone() {
    let (world, history) = two_records(|world| {
        let mut fleet = world.snapshot["fleets"][1].clone();
        fleet["id"] = json!(8050);
        fleet["name"] = json!("Night Watch");
        world.snapshot["fleets"][1] = fleet;
    });
    let answer = answer(&history, &world, json!({"since": "2027-03-01"}));
    let space = answer["space"].as_array().unwrap();
    assert_eq!(
        space,
        &[
            json!(
                "first seen 2027-03-08: Night Watch, fleet of The Initiative, at Low Earth Orbit 2"
            ),
            json!(
                "last seen 2027-03-01, not visible now: Initiative Guard, fleet of The Initiative, at Low Earth Orbit 2"
            ),
        ]
    );
    let text = answer.to_string();
    assert!(
        !text.contains("8050") && !text.contains("8002"),
        "an internal number: {text}"
    );
}

#[test]
fn nothing_is_worked_out_across_a_time_out_of_sight() {
    let mut world = World::new();
    let history = world.history();
    let habs = world.snapshot["habs"].clone();
    world.on(&history, "2027-03-01");
    world.snapshot["habs"].as_array_mut().unwrap().remove(1);
    world.snapshot["factions"][2]["unknown"] = json!(["resources"]);
    let stocks = world.snapshot["factions"][2]["resources"].take();
    world.on(&history, "2027-03-08");
    world.snapshot["habs"] = habs;
    world.snapshot["habs"][1]["modules"] = json!(["Outpost Core"]);
    world.snapshot["factions"][2]["resources"] = stocks;
    world.snapshot["factions"][2]["resources"]["Boost"] = json!(10.0);
    world.snapshot["factions"][2]["unknown"] = json!([]);
    world.on(&history, "2027-03-15");
    let answer = answer(&history, &world, json!({"since": "2027-03-01"}));
    assert_eq!(
        answer["space"],
        json!([
            "visible again: Shackleton Base, base of The Initiative, at Shackleton Crater, 1 module being built"
        ])
    );
    let stocks = answer["stocks"].to_string();
    assert!(stocks.contains("Boost visible again, 10"), "{stocks}");
    assert!(!stocks.contains("88"), "{stocks}");
}

#[test]
fn a_hidden_stock_is_now_visible_and_not_a_gain() {
    let (world, history) = two_records(|world| {
        world.snapshot["factions"][1]["resources"] = json!({"Money": 50.0, "Boost": 0.0});
        world.snapshot["factions"][1]["unknown"] = json!([]);
        world.snapshot["factions"][0]["resources"]["Money"] = json!(1000.0);
    });
    let answer = answer(&history, &world, json!({"kinds": ["stocks"]}));
    assert_eq!(
        answer["stocks"],
        json!([
            "The Resistance: Money 1250 to 1000",
            "Humanity First: Money now visible, 50, Boost now visible, 0",
        ])
    );
    assert_eq!(answer.get("space"), None);
}

/// Neither a count nor a place of somebody unidentified, before or after.
#[test]
fn a_councilor_who_is_identified_was_first_seen() {
    let (world, history) = two_records(|world| {
        let mut known = world.snapshot["councilors"][1].clone();
        known["id"] = json!(6050);
        known["name"] = json!("Coral Mosquera");
        known["location"] = json!("Lisbon");
        let councilors = world.snapshot["councilors"].as_array_mut().unwrap();
        councilors.retain(|c| c["id"].as_i64().unwrap() > 0);
        councilors.push(known);
    });
    let answer = answer(&history, &world, json!({"kinds": ["councilors"]}));
    assert_eq!(
        answer["councilors"],
        json!(["first seen 2027-03-08: Coral Mosquera (Humanity First), at Lisbon"])
    );
    assert!(!answer.to_string().contains("Unknown"), "{answer}");
}

#[test]
fn a_finished_tech_is_told_with_who_led_it() {
    let (world, history) = two_records(|world| {
        world.snapshot["research"]["techs"]
            .as_array_mut()
            .unwrap()
            .remove(0);
        world.snapshot["research"]["techs"][0]["progress"] = json!(100.0);
        world.snapshot["research"]["finished_techs"] =
            json!(["MissionToSpace", "MissionToTheMoon"]);
    });
    let answer = answer(&history, &world, json!({"kinds": ["research"]}));
    assert_eq!(
        answer["research"],
        json!([
            "Deep Space Sensors: 76 to 100 of 2500, The Initiative leads",
            "Mission to the Moon: finished. Before, The Resistance leads",
        ])
    );
}

#[test]
fn the_default_is_the_start_of_the_last_phase_that_is_over() {
    let mut world = World::new();
    let history = world.history();
    for (date, phase) in [
        ("2027-03-01", false),
        ("2027-03-02", true),
        ("2027-03-04", false),
        ("2027-03-10", false),
        ("2027-03-16", true),
    ] {
        world.snapshot["mission_phase_active"] = json!(phase);
        world.on(&history, date);
    }
    assert_eq!(answer(&history, &world, json!({}))["from"], "2027-03-02");
    world.snapshot["mission_phase_active"] = json!(false);
    world.on(&history, "2027-03-18");
    let since_last = answer(&history, &world, json!({"since": "last_phase"}));
    assert_eq!(since_last["from"], "2027-03-16");
}

#[test]
fn gaps_and_a_late_start_are_said() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-03-01");
    world.on(&history, "2027-03-12");
    let answer = answer(&history, &world, json!({"since": "2027-02-01"}));
    assert_eq!(
        answer["gaps"],
        json!(["no record between 2027-03-01 and 2027-03-12"])
    );
    assert!(
        answer["notes"].to_string().contains("2027-02-01"),
        "{answer}"
    );
}

#[test]
fn what_an_abandoned_future_held_is_never_told() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-03-01");
    let before = world.snapshot.clone();
    world.snapshot["habs"][1]["name"] = json!("Base of the Future");
    world.snapshot["events"][0]["text"] = json!("20 March 2027: A coup in the future.");
    world.on(&history, "2027-03-20");
    world.snapshot = before;
    world.load_a_save("second");
    world.on(&history, "2027-03-10");
    let answer = answer(
        &history,
        &world,
        json!({"since": "2027-01-01", "detail": true}),
    );
    assert!(!answer.to_string().contains("uture"), "{answer}");
}

#[test]
fn small_things_only_with_detail_and_a_faction_filters() {
    let change = |world: &mut World| {
        nation(world, "South Korea")["control_points"][1]["defended"] = json!(true);
        nation(world, "South Korea")["armies"] = json!(9);
        nation(world, "South Korea")["control_points"][3]["benefits_disabled"] = json!(true);
    };
    let (world, history) = two_records(change);
    let short = answer(&history, &world, json!({}));
    assert_eq!((short.get("defended"), short.get("details")), (None, None));
    let long = answer(&history, &world, json!({"detail": true}));
    assert_eq!(
        long["defended"],
        json!(["South Korea, Legislature of The Initiative: defended now"])
    );
    assert!(
        long["details"][0].as_str().unwrap().contains("armies"),
        "{long}"
    );
    let other = answer(
        &history,
        &world,
        json!({"faction": "Humanity First", "kinds": ["points"]}),
    );
    assert_eq!(other["changes"], "None that were asked for.");
}

#[test]
fn a_long_answer_is_cut_with_counts() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-03-01");
    let fleet = world.snapshot["fleets"][1].clone();
    let fleets = world.snapshot["fleets"].as_array_mut().unwrap();
    for i in 0..400 {
        let mut fleet = fleet.clone();
        fleet["id"] = json!(9000 + i);
        fleet["name"] = json!(format!("Fleet number {i} with a name"));
        fleets.push(fleet);
    }
    world.on(&history, "2027-03-12");
    let answer = answer(&history, &world, json!({}));
    let length = answer.to_string().chars().count();
    assert!(length < 5900, "{length} characters");
    let shown = answer["space"].as_array().unwrap().len();
    assert_eq!(answer["not_shown"]["space"], 400 - shown);
}

#[test]
fn wrong_arguments_say_what_is_right() {
    let (world, history) = two_records(|_| {});
    for (given, expected) in [
        (json!({"since": "yesterday"}), "last_phase"),
        (json!({"since": "2030-01-01"}), "2027-03-08"),
        (json!({"kinds": ["fleets"]}), "space"),
        (json!({"faction": "Nobody"}), "Humanity First"),
        (json!({"nation": "Korea"}), "North Korea"),
        (json!({"until": "2027-03-08"}), "`since`"),
    ] {
        let error = ask(&history, &world, given).expect_err("refused");
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn without_a_history_it_says_why_and_where_else_to_look() {
    let mut world = World::new();
    let history = History::new(None, &[]);
    world.on(&history, "2027-03-01");
    let answer = answer(&history, &world, json!({}));
    assert_eq!(answer["changes"], "not known");
    assert!(answer["why"].as_str().unwrap().contains("--state-dir"));
    assert!(answer["instead"].as_str().unwrap().contains("`search_log`"));
}

#[test]
fn a_destination_that_was_hidden_for_a_while_is_not_compared() {
    let mut world = World::new();
    let history = world.history();
    let set = |world: &mut World, destination: Value, unknown: Value| {
        world.snapshot["fleets"][1]["destination"] = destination;
        world.snapshot["fleets"][1]["unknown"] = unknown;
    };
    set(&mut world, json!("Low Mars Orbit"), json!([]));
    world.on(&history, "2027-03-01");
    set(&mut world, Value::Null, json!(["destination"]));
    world.on(&history, "2027-03-08");
    set(&mut world, json!("Low Lunar Orbit"), json!([]));
    world.on(&history, "2027-03-15");
    let since = |date: &str| answer(&history, &world, json!({"since": date, "detail": true}));
    assert!(
        !since("2027-03-01").to_string().contains("before"),
        "{}",
        since("2027-03-01")
    );
}

#[test]
fn what_came_and_went_between_is_told_with_its_last_date() {
    let mut world = World::new();
    let history = world.history();
    let fleets = world.snapshot["fleets"].clone();
    let mut passing = fleets[1].clone();
    passing["id"] = json!(8050);
    passing["name"] = json!("Night Watch");
    world.on(&history, "2027-03-01");
    world.snapshot["fleets"]
        .as_array_mut()
        .unwrap()
        .push(passing);
    world.on(&history, "2027-03-08");
    world.snapshot["fleets"] = fleets;
    world.on(&history, "2027-03-15");
    let since = |date: &str| answer(&history, &world, json!({"since": date}));
    let told = "last seen 2027-03-08, not visible now: Night Watch";
    assert!(
        since("2027-03-01")["space"][0]
            .as_str()
            .unwrap()
            .starts_with(told)
    );
    assert_eq!(since("2027-03-15").get("space"), None);
}

/// A rival base and a councilor that only an abandoned future has.
fn future_things(world: &mut World) {
    let mut base = world.snapshot["habs"][1].clone();
    base["id"] = json!(7050);
    base["name"] = json!("Base of the Future");
    world.snapshot["habs"].as_array_mut().unwrap().push(base);
    let mut councilor = world.snapshot["councilors"][1].clone();
    councilor["id"] = json!(6050);
    councilor["name"] = json!("Coral Future");
    let councilors = world.snapshot["councilors"].as_array_mut().unwrap();
    councilors.push(councilor);
}

/// Records to 1 February, then a load that no server saw, and play past that date.
fn unseen_load(before_the_load: impl FnOnce(&mut World), after: impl FnOnce(&mut World)) -> Value {
    let mut world = World::new();
    let history = world.history();
    // Those of the sample are from later.
    world.snapshot["mission_log"] = json!([]);
    world.snapshot["events"] = json!([]);
    world.on(&history, "2027-01-20");
    let save = world.snapshot.clone();
    future_things(&mut world);
    before_the_load(&mut world);
    world.on(&history, "2027-02-01");
    drop(history);
    world.snapshot = save;
    world.load_a_save("second");
    after(&mut world);
    let history = world.history();
    world.on(&history, "2027-02-05");
    answer(&history, &world, json!({"since": "2027-01-01"}))
}

#[test]
fn an_abandoned_future_is_told_by_a_tech_that_has_less_progress() {
    let answer = unseen_load(
        |world| world.snapshot["research"]["techs"][0]["progress"] = json!(700.0),
        |world| world.snapshot["research"]["techs"][0]["progress"] = json!(600.0),
    );
    assert!(!answer.to_string().contains("Future"), "{answer}");
}

#[test]
fn an_abandoned_future_is_told_by_a_line_that_the_mission_log_lacks() {
    let line = |day: i64, text: &str| json!({"date": format!("2027-01-{day}"), "text": text});
    let answer = unseen_load(
        |world| world.snapshot["mission_log"] = json!([line(28, "Lost"), line(15, "Kept")]),
        |world| world.snapshot["mission_log"] = json!([line(29, "Other"), line(15, "Kept")]),
    );
    assert!(!answer.to_string().contains("Future"), "{answer}");
}

/// The log has room for so many lines only.
#[test]
fn a_line_that_is_older_than_the_log_is_no_contradiction() {
    let line = |day: i64, text: &str| json!({"date": format!("2027-01-{day}"), "text": text});
    let answer = unseen_load(
        |world| world.snapshot["mission_log"] = json!([line(21, "Pushed out")]),
        |world| world.snapshot["mission_log"] = json!([line(29, "Other"), line(25, "Kept")]),
    );
    assert!(answer.to_string().contains("Future"), "{answer}");
}

#[test]
fn a_comparison_across_a_load_says_so() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-01-20");
    world.on(&history, "2027-02-01");
    let said = |history: &History, world: &World, since: &str| {
        let answer = answer(history, world, json!({"since": since}));
        answer["notes"].to_string().matches("older save").count()
    };
    assert_eq!(said(&history, &world, "2027-01-20"), 0);
    world.load_a_save("second");
    world.on(&history, "2027-02-05");
    assert_eq!(said(&history, &world, "2027-01-20"), 1);
    world.on(&history, "2027-02-20");
    assert_eq!(
        said(&history, &world, "2027-02-05"),
        0,
        "within one session"
    );
}

#[test]
fn a_list_that_could_not_be_read_is_no_change() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-01-20");
    let habs = world.snapshot["habs"].take();
    world.snapshot["habs"] = json!([]);
    world.snapshot["errors"] = json!(["the list of known habs could not be read"]);
    world.on(&history, "2027-02-01");
    let failed = answer(&history, &world, json!({}));
    assert_eq!(failed["changes"], "not known", "{failed}");
    assert!(
        failed["why"].as_str().unwrap().contains("known habs"),
        "{failed}"
    );
    world.snapshot["habs"] = habs;
    world.snapshot["errors"] = json!(["hab 7001: tier could not be read (Exception)"]);
    world.on(&history, "2027-02-02");
    let later = answer(&history, &world, json!({"since": "2027-01-20"}));
    assert_eq!(
        (later.get("space"), later["records_between"].clone()),
        (None, json!(1))
    );
}

#[test]
fn sites_of_the_aliens_are_theirs() {
    let (world, history) = two_records(|world| {
        world.snapshot["alien"]["known_sites"] = json!([{"region": "Lima", "kind": "Crash Site"}]);
    });
    let aliens = answer(&history, &world, json!({"faction": "The Aliens"}));
    assert!(aliens["aliens"].to_string().contains("Lima"), "{aliens}");
}

/// The player can switch the log off for a kind of message and leave the news on.
#[test]
fn an_event_that_only_the_news_told_is_no_contradiction_when_it_is_gone() {
    let line = |day: i64, text: &str| json!({"date": format!("2027-01-{day}"), "text": text});
    let mut told = line(28, "Crackdown in Japan");
    told["kind"] = json!("crackdown");
    let answer = unseen_load(
        |world| {
            world.snapshot["events"] = json!([told]);
            world.snapshot["mission_log"] = json!([line(15, "Kept")]);
        },
        |world| world.snapshot["mission_log"] = json!([line(29, "Other"), line(15, "Kept")]),
    );
    assert!(answer.to_string().contains("Future"), "{answer}");
}

#[test]
fn one_that_was_left_out_can_be_unread() {
    let (mut world, history) = two_records(|_| {});
    let mut said = |error: &str| {
        world.snapshot["errors"] = json!([error]);
        world.on(&history, "2027-04-01");
        let notes = answer(&history, &world, json!({}))["notes"].to_string();
        notes.contains("may only be unread").then_some(notes)
    };
    for (error, what) in [
        (
            "hab 7001 (Alpha, Luna) left out: tier could not be read (Exception)",
            "hab",
        ),
        ("fleet 9 left out: name missing", "fleet"),
        (
            "councilor 6001 (Somebody) left out: type missing",
            "councilor",
        ),
    ] {
        let note = said(error).expect(error);
        assert!(note.contains(what) && !note.contains("7001"), "{note}");
    }
    for error in [
        "hab 7001 (Alpha): tier could not be read (Exception)",
        "councilor 6001 (Somebody), org 5 (Bank) left out: tier missing",
        "an unidentified councilor left out: type missing",
        "space bodies left out: Exception",
    ] {
        assert_eq!(said(error), None, "{error}");
    }
}

/// Nothing contradicts the records, so only the date of the load tells.
#[test]
fn the_date_of_the_load_sets_the_later_records_aside() {
    for (start, is_told) in [(None, true), (Some("2027-01-25"), false)] {
        let answer = unseen_load(
            |_| {},
            |world| {
                if let Some(start) = start {
                    world.snapshot["session_start_date"] = json!(start);
                }
            },
        );
        assert_eq!(answer.to_string().contains("Future"), is_told, "{answer}");
        let notes = answer["notes"].to_string();
        assert_eq!(notes.contains("not every such record"), is_told, "{notes}");
    }
}

#[test]
fn what_a_hab_builds_is_told() {
    let line = |before: Value, after: Value, modules: Value| {
        let mut world = World::new();
        let history = world.history();
        world.snapshot["habs"][1]["modules"] = json!(["Outpost Core", "Farm"]);
        world.snapshot["habs"][1]["under_construction"] = before;
        world.on(&history, "2027-01-20");
        world.snapshot["habs"][1]["under_construction"] = after;
        world.snapshot["habs"][1]["modules"] = modules;
        world.on(&history, "2027-02-01");
        let answer = answer(&history, &world, json!({"since": "2027-01-20"}));
        let lines = answer.get("space").cloned().unwrap_or_default();
        let lines = lines.as_array().cloned().unwrap_or_default();
        let texts = lines.iter().filter_map(Value::as_str);
        texts
            .filter(|t| t.contains("build") || t.contains("finished"))
            .collect::<Vec<_>>()
            .join("|")
    };
    let farm = |date: Value| json!([{"module": "Farm", "completion": date}]);
    let both = json!(["Outpost Core", "Farm"]);
    let name = "Shackleton Base (The Initiative)";
    assert_eq!(
        line(json!([]), farm(json!("2027-04-02")), both.clone()),
        format!("{name}: building Farm (done 2027-04-02)")
    );
    assert_eq!(
        line(json!([]), farm(Value::Null), both.clone()),
        format!("{name}: building Farm")
    );
    assert_eq!(
        line(farm(json!("2027-01-25")), json!([]), both.clone()),
        format!("{name}: finished Farm")
    );
    // Its end is not told, since it can have been destroyed.
    assert_eq!(
        line(
            farm(json!("2027-04-25")),
            json!([]),
            json!(["Outpost Core"])
        ),
        format!("{name}: no longer building Farm")
    );
    let late = line(farm(json!("2027-04-25")), farm(json!("2027-05-25")), both);
    assert_eq!(late, "", "only another date");
}

/// Opinion moves in every nation of the sample, the most in North Korea.
fn opinions_move(world: &mut World) {
    for (name, theirs) in [
        ("South Korea", 0.3),
        ("North Korea", 0.6),
        ("São Tomé and Príncipe", 0.2),
    ] {
        let opinion = &mut nation(world, name)["public_opinion"];
        opinion["Humanity First"] = json!(theirs);
    }
}

fn set_opinions(world: &mut World) {
    for nation in world.snapshot["nations"].as_array_mut().unwrap() {
        nation["public_opinion"] =
            json!({"The Resistance": 0.4, "Humanity First": 0.1, "Undecided": 0.5});
    }
}

#[test]
fn opinion_of_rivals_is_told_where_the_player_has_a_point_and_elsewhere_counted() {
    let mut world = World::new();
    let history = world.history();
    set_opinions(&mut world);
    world.on(&history, "2027-03-01");
    opinions_move(&mut world);
    world.on(&history, "2027-03-08");
    let short = answer(&history, &world, json!({"since": "2027-03-01"}));
    assert_eq!(
        short["opinion"],
        json!(["South Korea: Humanity First 10% to 30%"])
    );
    assert_eq!(short["not_shown"]["opinion"], 2);
    let all = answer(
        &history,
        &world,
        json!({"since": "2027-03-01", "detail": true}),
    );
    assert_eq!(
        all["opinion"],
        json!([
            "South Korea: Humanity First 10% to 30%",
            "North Korea: Humanity First 10% to 60%",
            "São Tomé and Príncipe: Humanity First 10% to 20%",
        ])
    );
    let one = answer(
        &history,
        &world,
        json!({"since": "2027-03-01", "nation": "tome"}),
    );
    assert_eq!(
        one["opinion"],
        json!(["São Tomé and Príncipe: Humanity First 10% to 20%"])
    );
    assert!(!one.to_string().contains("Korea"), "{one}");
}

#[test]
fn nations_of_open_goals_and_of_missions_come_with_those_of_the_player() {
    let mut world = World::new();
    let history = world.history();
    set_opinions(&mut world);
    world.on(&history, "2027-03-01");
    opinions_move(&mut world);
    world.snapshot["councilors"][0]["mission_target"] = json!("North Korea (Executive)");
    world.snapshot["councilors"][0]["current_mission"] = json!("Purge");
    world.on(&history, "2027-03-08");
    let goals = ["Get two points in São Tomé and Príncipe.".to_string()];
    let given = json!({"since": "2027-03-01"});
    let answer = ask_with_goals(&history, &world, given, &goals).unwrap();
    let names: Vec<&str> = answer["opinion"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|line| line.as_str()?.split_once(':'))
        .map(|(name, _)| name)
        .collect();
    assert_eq!(
        names,
        ["South Korea", "São Tomé and Príncipe", "North Korea"],
        "those with a point first"
    );
}

#[test]
fn a_nation_is_mentioned_only_as_a_whole_word_or_by_its_initials() {
    for (text, name, mentioned) in [
        ("Hold Nigeria", "Niger", false),
        ("Hold niger, then more", "Niger", true),
        ("a point in the USA", "United States of America", true),
        ("jusant", "United States of America", false),
        ("Chad", "Chad", true),
    ] {
        assert_eq!(mentions(text, name), mentioned, "{text}: {name}");
    }
}

/// A history that an older server wrote has only the player's opinion.
#[test]
fn an_older_history_loads_and_says_from_when_opinion_is_known() {
    let mut world = World::new();
    let history = world.history();
    set_opinions(&mut world);
    world.on(&history, "2027-03-01");
    history.stop();
    world.forget_section("opinions");
    let history = world.history();
    world.on(&history, "2027-03-08");
    opinions_move(&mut world);
    world.on(&history, "2027-03-15");
    let answer = answer(&history, &world, json!({"since": "2027-03-01"}));
    assert_eq!(answer["from"], "2027-03-01");
    assert_eq!(
        answer["opinion"],
        json!(["South Korea, from 2027-03-08: Humanity First 10% to 30%"])
    );
}

#[test]
fn without_any_opinion_in_the_history_it_says_so() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-03-01");
    history.stop();
    world.forget_section("opinions");
    let history = world.history();
    world.on(&history, "2027-03-02");
    let answer = answer(&history, &world, json!({"since": "2027-03-01"}));
    assert!(answer["notes"].to_string().contains("opinion"), "{answer}");
}

#[test]
fn opinion_is_not_compared_across_a_time_in_which_it_was_hidden() {
    let mut world = World::new();
    let history = world.history();
    set_opinions(&mut world);
    world.on(&history, "2027-03-01");
    let hidden = json!(["public_opinion"]);
    let before = nation(&mut world, "South Korea")["unknown"].clone();
    nation(&mut world, "South Korea")["unknown"] = hidden;
    world.on(&history, "2027-03-08");
    nation(&mut world, "South Korea")["unknown"] = before;
    opinions_move(&mut world);
    world.on(&history, "2027-03-15");
    let answer = answer(&history, &world, json!({"since": "2027-03-01"}));
    assert_eq!(answer.get("opinion"), None, "{answer}");
}

#[test]
fn a_line_of_the_log_comes_once_and_the_answer_says_where_its_report_is() {
    let line = |text: &str| json!({"date": "2027-03-10", "kind": "purge", "text": text});
    let (world, history) = two_records(|world| {
        let both = line("10 March 2027: Bo failed.");
        let mut log = json!([both, line("10 March 2027: Assign Councilors to missions.")]);
        for line in log.as_array_mut().expect("a list") {
            line.as_object_mut().expect("a line").remove("kind");
        }
        world.snapshot["mission_log"] = log;
        world.snapshot["events"] = json!([both]);
    });
    let answer = answer(&history, &world, json!({}));
    assert_eq!(answer["game_log"], json!(["10 March 2027: Bo failed."]));
    let more = answer["game_log_more"].as_str().expect("a text");
    assert!(more.contains("`search_log`"), "{more}");
}

#[test]
fn a_log_without_room_still_says_where_it_is() {
    let (world, history) = two_records(|world| {
        let text = format!("10 March 2027: {}", "x".repeat(LENGTH));
        world.snapshot["events"] = json!([{"date": "2027-03-10", "kind": "purge", "text": text}]);
    });
    let answer = answer(&history, &world, json!({}));
    assert_eq!(answer["not_shown"]["game_log"], 1, "{answer}");
    assert_eq!(answer["game_log_more"], crate::events::REPORTS);
}

/// Opinion of Humanity First in South Korea on each date. `None`: a record by an older server,
/// which takes the whole section away from the journal.
fn opinion_after(records: &[Option<f64>], now: f64, since: &str) -> Value {
    let mut world = World::new();
    let history = world.history();
    set_opinions(&mut world);
    let mut day = NaiveDate::from_ymd_opt(2027, 3, 1).unwrap();
    let nobody = json!(["public_opinion"]);
    for record in records {
        let was = world.snapshot["nations"].clone();
        for nation in world.snapshot["nations"].as_array_mut().unwrap() {
            match record {
                Some(theirs) => nation["public_opinion"]["Humanity First"] = json!(theirs),
                None => nation["unknown"] = nobody.clone(),
            }
        }
        world.on(&history, &day.to_string());
        if record.is_none() {
            world.snapshot["nations"] = was;
        }
        day = day + Days::new(7);
    }
    nation(&mut world, "South Korea")["public_opinion"]["Humanity First"] = json!(now);
    world.snapshot["game_date"] = json!(day);
    world.write();
    answer(
        &history,
        &world,
        json!({ "since": since, "nation": "South Korea" }),
    )
}

#[test]
fn a_record_by_an_older_server_does_not_hide_how_opinion_moved() {
    let (a, b) = (Some(0.33), Some(0.35));
    for (records, since, says) in [
        (
            vec![a, None, b],
            "2027-03-01",
            "South Korea: Humanity First 33% to 38%",
        ),
        (
            vec![a, a, b, None],
            "2027-03-01",
            "South Korea: Humanity First 33% to 38%",
        ),
        (
            vec![a, a, b, None, b],
            "2027-03-01",
            "South Korea: Humanity First 33% to 38%",
        ),
        // The comparison starts at the older server's record.
        (
            vec![a, None, b],
            "2027-03-08",
            "South Korea, from 2027-03-01: Humanity First 33% to 38%",
        ),
    ] {
        let answer = opinion_after(&records, 0.38, since);
        assert_eq!(answer["opinion"], json!([says]), "{records:?}: {answer:#}");
        assert!(
            !answer["notes"].to_string().contains("opinion"),
            "{answer:#}"
        );
    }
}

#[test]
fn a_nation_is_not_found_in_the_name_of_another() {
    for (text, name, found) in [
        ("The war in Nigeria ends.", "Niger", false),
        ("The war in Niger ends.", "Niger", true),
        ("A coup in Equatorial Guinea.", "Guinea", false),
        ("A coup in Guinea and Equatorial Guinea.", "Guinea", true),
    ] {
        let all = ["Niger", "Nigeria", "Guinea", "Equatorial Guinea"];
        assert_eq!(About::new(name, &all).is_in(text), found, "{text}: {name}");
    }
}

/// France fell from 49% to 33% and was only counted, behind the losses of others.
#[test]
fn a_fall_of_opinion_where_the_player_has_points_is_always_shown_the_largest_first() {
    let mut world = World::new();
    let history = world.history();
    set_opinions(&mut world);
    let korea = nation(&mut world, "South Korea").clone();
    let nations = world.snapshot["nations"].as_array_mut().unwrap();
    let start = nations.len();
    for i in 0..200 {
        let mut n = korea.clone();
        n["id"] = json!(8000 + i);
        n["name"] = json!(format!("Nation{i}"));
        if i > 3 {
            n["control_points"][0]["faction"] = json!({"id": 4002, "name": "Humanity First"});
        }
        nations.push(n);
    }
    world.on(&history, "2027-03-01");
    for (i, n) in world.snapshot["nations"].as_array_mut().unwrap()[start..]
        .iter_mut()
        .enumerate()
    {
        match i {
            0 => n["public_opinion"]["The Resistance"] = json!(0.39),
            1 => n["public_opinion"]["Humanity First"] = json!(0.5),
            2 => n["public_opinion"]["The Resistance"] = json!(0.24),
            3 => {}
            // Losses of another, more than an answer can hold.
            _ => n["control_points"][0]["faction"] = json!({"id": 4003, "name": "The Initiative"}),
        }
    }
    world.on(&history, "2027-03-08");
    let answer = answer(&history, &world, json!({"since": "2027-03-01"}));
    assert_eq!(
        answer["opinion"],
        json!([
            "Nation2: The Resistance 40% to 24%",
            "Nation0: The Resistance 40% to 39%",
            "Nation1: Humanity First 10% to 50%",
        ])
    );
}

#[test]
fn small_changes_of_a_nation_have_cohesion_and_research() {
    let mut world = World::new();
    let history = world.history();
    let set = |world: &mut World, cohesion: f64, research: f64| {
        let korea = nation(world, "South Korea");
        (korea["cohesion"], korea["research_month"]) = (json!(cohesion), json!(research));
    };
    set(&mut world, 5.0, 100.0);
    world.on(&history, "2027-03-01");
    set(&mut world, 3.9, 87.4);
    world.on(&history, "2027-03-08");
    let given = |nation: &str| json!({"since": "2027-03-01", "nation": nation});
    let korea = answer(&history, &world, given("South Korea"));
    let details = korea["details"].to_string();
    assert!(
        details.contains("South Korea: cohesion 5.0 to 4.0"),
        "{korea}"
    );
    assert!(
        details.contains("South Korea: Research a month 100.0 to 87.0"),
        "{korea}"
    );
    let other = answer(&history, &world, given("North Korea")).to_string();
    assert!(!other.contains("cohesion"), "{other}");
}

/// 4.5 months of a real game: opinion took the room of all stocks and of some points.
#[test]
fn after_a_long_time_opinion_leaves_room_for_stocks_and_points() {
    let mut world = World::new();
    let history = world.history();
    set_opinions(&mut world);
    let korea = nation(&mut world, "South Korea").clone();
    let nations = world.snapshot["nations"].as_array_mut().unwrap();
    let start = nations.len();
    for i in 0..95 {
        let mut n = korea.clone();
        n["id"] = json!(8000 + i);
        n["name"] = json!(format!("Nation{i}"));
        if i >= 40 {
            for point in n["control_points"].as_array_mut().unwrap() {
                point["faction"] = json!({"id": 4002, "name": "Humanity First"});
            }
        }
        nations.push(n);
    }
    world.on(&history, "2027-03-01");
    let nations = world.snapshot["nations"].as_array_mut().unwrap();
    for (i, n) in nations[start..].iter_mut().enumerate() {
        n["public_opinion"] = json!({"The Resistance": 0.39 - (i % 40) as f64 / 200.0,
            "Humanity First": 0.3, "The Initiative": 0.1, "Undecided": 0.1});
        if i >= 40 {
            n["control_points"][0]["faction"] = json!({"id": 4003, "name": "The Initiative"});
        }
    }
    for faction in world.snapshot["factions"].as_array_mut().unwrap() {
        if faction["resources"]["Money"].is_number() {
            faction["resources"]["Money"] = json!(7777.0);
        }
    }
    world.on(&history, "2027-07-08");
    let answer = answer(&history, &world, json!({"since": "2027-03-01"}));
    let missing = &answer["not_shown"];
    for group in ["stocks", "points", "executives"] {
        assert_eq!(missing.get(group), None, "{answer:#}");
    }
    assert!(answer["stocks"].to_string().contains("7777"));
    let opinion = answer["opinion"].as_array().unwrap();
    assert!(
        opinion[0].as_str().unwrap().starts_with("Nation38: "),
        "{opinion:#?}"
    );
    assert!(missing["opinion"].as_u64() > Some(20));
}

#[test]
fn a_record_without_cohesion_and_research_is_said_wherever_they_would_be_told() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-03-01");
    drop(history);
    world.forget_section("society");
    let history = world.history();
    world.on(&history, "2027-03-02");
    for (more, said) in [
        (json!({}), false),
        (json!({"detail": true}), true),
        (json!({"nation": "South Korea"}), true),
    ] {
        let mut given = more.clone();
        given["since"] = json!("2027-03-01");
        let notes = answer(&history, &world, given)["notes"].to_string();
        assert_eq!(
            notes.contains("cohesion and research"),
            said,
            "{more}: {notes}"
        );
    }
}

/// The game's line on it is not told twice.
#[test]
fn the_player_s_missions_have_their_end_and_their_chance() {
    let (mut world, history) = crate::endings::tests::after_a_phase(8.0);
    let since = json!({"since": "2027-03-16"});
    let missions = [
        "2027-03-16, Amara Okafor: Control Nation, North Korea, 32% for 8 Influence: Critical Success on 2027-03-17",
        "2027-03-16, Bo Lind: Advise, South Korea: no result yet",
    ];
    let told = answer(&history, &world, since.clone());
    assert_eq!(told["your_missions"], json!(missions), "{told:#}");
    assert_eq!(told.get("game_log"), None);
    // Those of a phase that is open are not decided yet.
    world.snapshot["mission_phase_active"] = json!(true);
    world.on(&history, "2027-04-01");
    let told = answer(&history, &world, since);
    let shown = told["your_missions"].as_array().unwrap();
    assert_eq!(shown.len(), 2, "{told:#}");
}

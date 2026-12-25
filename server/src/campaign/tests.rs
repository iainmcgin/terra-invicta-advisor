use super::resources::NOT_READY;
use super::summary::{LONG_COUNCILOR_FIELDS, count_only, length, shorten_councilor};
use super::*;
use serde_json::{Map, json};

const SAMPLE: &str = include_str!("../../../contract/samples/snapshot.json");

fn summary(s: &Snapshot) -> Value {
    campaign_summary(s, None)
}

fn sample() -> Value {
    serde_json::from_str(SAMPLE).expect("the sample is JSON")
}

fn snapshot(value: Value) -> Snapshot {
    serde_json::from_value(value).expect("a snapshot")
}

/// The sample with a hab and a fleet of the aliens, and a hab and a fleet
/// whose owner is hidden.
fn extended() -> Value {
    let mut v = sample();
    let aliens = json!({"id": 4007, "name": "The Aliens"});
    let add = |v: &mut Value, section: &str, id: i64, faction: Value, unknown: Value| {
        let mut record = v[section][0].clone();
        record["id"] = json!(id);
        record["faction"] = faction;
        record["unknown"] = unknown;
        v[section].as_array_mut().expect("a section").push(record);
    };
    add(&mut v, "habs", 7003, aliens.clone(), json!([]));
    add(&mut v, "fleets", 8003, aliens, json!([]));
    add(&mut v, "habs", 7004, Value::Null, json!(["faction"]));
    add(&mut v, "fleets", 8004, Value::Null, json!(["faction"]));
    // No owner at all, which is not the same as a hidden one.
    add(&mut v, "habs", 7005, Value::Null, json!([]));
    v
}

#[test]
fn the_control_point_budget_is_in_the_answers_that_plans_start_from() {
    let s = snapshot(sample());
    for answer in [summary(&s), get_resources(&s, &[])] {
        assert_eq!(answer["control_point_budget"]["capacity"], 148.0);
        assert_eq!(answer["control_point_budget"]["free"], 111.54);
        let first = answer.as_object().and_then(|fields| fields.keys().next());
        assert_eq!(first.map(String::as_str), Some("control_point_budget"));
    }
    let nation = get_nation(&s, "South Korea").expect("one nation");
    assert_eq!(nation["control_point_cost"], 18.23);
}

fn ids(list: &Value) -> Vec<i64> {
    list.as_array()
        .unwrap_or_else(|| panic!("expected a list, got {list}"))
        .iter()
        .map(|r| r["id"].as_i64().expect("an id"))
        .collect()
}

#[test]
fn sao_tome_matches_without_accents() {
    let answer = get_nation(&snapshot(sample()), "sao tome").expect("one nation");
    assert_eq!(answer["nation"], sample()["nations"][0]);
    assert_eq!(answer["your_faction"], sample()["player_faction"]);
}

#[test]
fn korea_lists_both_candidates() {
    let error = get_nation(&snapshot(sample()), "korea").expect_err("ambiguous");
    for part in ["korea", "South Korea (id 5002)", "North Korea (id 5003)"] {
        assert!(error.contains(part), "{part} is missing from: {error}");
    }
}

#[test]
fn south_korea_exact() {
    let answer = get_nation(&snapshot(sample()), "South Korea").expect("one nation");
    assert_eq!(answer["nation"]["id"], 5002);
}

#[test]
fn unknown_nation_suggests_names() {
    let error = get_nation(&snapshot(sample()), "Sout Koreo").expect_err("no match");
    for part in ["No nation matches \"Sout Koreo\"", "South Korea"] {
        assert!(error.contains(part), "{part} is missing from: {error}");
    }
    let error = get_nation(&snapshot(sample()), "qqqq").expect_err("no match");
    assert_eq!(error, "No nation matches \"qqqq\".");
}

#[test]
fn summary_has_only_player_nations() {
    let answer = summary(&snapshot(sample()));
    assert_eq!(ids(&answer["nations"]), [5002]);
}

#[test]
fn summary_has_the_player_faction_own_councilors_and_current_research() {
    let answer = summary(&snapshot(sample()));
    let faction = &sample()["factions"][0];
    for field in ["id", "resources", "monthly_income", "objectives", "unknown"] {
        assert_eq!(
            answer["faction"][field],
            short(faction[field].clone()),
            "{field}"
        );
    }
    assert_eq!(answer["faction"]["completed_projects_count"], 1);
    assert_eq!(ids(&answer["councilors"]), [6001]);
    let mut techs = sample()["research"]["techs"].clone();
    for tech in techs.as_array_mut().unwrap() {
        // `get_research` has the points of each faction.
        remove(tech, &["contributions"]);
    }
    // What is not in `get_research` in the same words: only the names.
    for tech in techs.as_array_mut().unwrap() {
        tech["leader"] = tech["leader"]["name"].clone();
        remove(tech, &["data_name"]);
    }
    assert_eq!(answer["research"]["techs"], short(techs));
    assert_eq!(
        answer["research"]["my_projects"][0]["data_name"],
        sample()["research"]["my_projects"][0]["data_name"]
    );
}

#[test]
fn summary_passes_on_notes_and_leaves_failed_reads_to_the_wrapper() {
    let mut v = sample();
    v["errors"] = json!(["nations: read failed"]);
    let answer = summary(&snapshot(v));
    assert_eq!(answer["notes"], sample()["notes"]);
    assert_eq!(
        answer.get("errors"),
        None,
        "the server's wrapper reports failed reads, for every tool"
    );
}

#[test]
fn summary_threats_lists_threat_lights_and_known_alien_objects() {
    let threats = summary(&snapshot(extended()))["threats"].clone();
    assert_eq!(threats["threat_lights"], 1);
    assert_eq!(threats["known_sites"], sample()["alien"]["known_sites"]);
    assert_eq!(ids(&threats["alien_habs"]), [7003]);
    assert_eq!(ids(&threats["alien_fleets"]), [8003]);
}

#[test]
fn the_summary_names_the_weights_that_an_older_mod_did_not_write() {
    let fields = |v| summary(&snapshot(v))["not_known"]["fields"].clone();
    assert_eq!(fields(sample()), Value::Null);

    let mut v = sample();
    let tech = v["research"]["techs"][0].as_object_mut().expect("a tech");
    tech.retain(|field, _| field != "my_weight" && field != "my_share");
    assert_eq!(fields(v), json!(["techs.my_weight", "techs.my_share"]));
}

#[test]
fn no_threat_lights_stays_the_number_zero() {
    let mut v = sample();
    v["alien"]["threat_lights"] = json!(0);
    let threats = summary(&snapshot(v))["threats"].clone();
    assert_eq!(threats["threat_lights"], json!(0));
}

#[test]
fn summary_threats_lists_the_known_alien_councilors() {
    let answer = summary(&snapshot(sample()));
    assert_eq!(answer["threats"]["alien_councilors"], json!([]));

    let mut v = sample();
    v["councilors"][1]["faction"] = json!({"id": 4007, "name": "The Aliens"});
    let answer = summary(&snapshot(v.clone()));
    let mut councilor = v["councilors"][1].clone();
    remove(&mut councilor, &["faction", "is_mine"]);
    drop_nulls(&mut councilor);
    count_only(&mut councilor, "missions");
    shorten_councilor(&mut councilor);
    assert_eq!(
        answer["threats"]["alien_councilors"],
        short(json!([councilor]))
    );
}

#[test]
fn a_hidden_threat_level_reads_as_not_known() {
    let mut v = sample();
    v["alien"]["threat_lights"] = Value::Null;
    v["alien"]["unknown"] = json!(["threat_lights"]);
    let threats = summary(&snapshot(v))["threats"].clone();
    assert_eq!(threats["threat_lights"], "not known");
    assert_eq!(threats["unknown"], json!(["threat_lights"]));
}

#[test]
fn faction_filter_applies_to_habs_and_fleets() {
    let s = snapshot(extended());
    let answer = get_habs(&s, Some("initiative")).expect("one faction");
    assert_eq!(line_ids(&answer["habs"]), [7002]);
    assert_eq!(ids(&answer["fleets"]), [8002]);
    assert_eq!(line_ids(&answer["faction_unknown"]["habs"]), [7004]);
    assert_eq!(ids(&answer["faction_unknown"]["fleets"]), [8004]);

    let all = get_habs(&s, None).expect("no filter");
    assert_eq!(line_ids(&all["habs"]), [7001, 7002, 7003, 7004, 7005]);
    assert_eq!(ids(&all["fleets"]), [8001, 8002, 8003, 8004]);
}

fn all_councilors(s: &Snapshot) -> Result<Value, String> {
    crate::councilors::get_councilors(s, None, &[], None)
}

fn councilors(s: &Snapshot, faction: &str) -> Result<Value, String> {
    crate::councilors::get_councilors(s, Some(faction), &[], None)
}

/// The numbers at the start of the lines.
fn line_ids(list: &Value) -> Vec<i64> {
    let lines = list.as_array().expect("a list").iter();
    lines
        .map(|line| {
            line.as_str()
                .and_then(|line| line.split(' ').next()?.parse().ok())
        })
        .map(|id| id.expect("an id"))
        .collect()
}

#[test]
fn a_hab_is_a_line_with_its_modules_counted_and_what_is_being_built() {
    let mut v = extended();
    for (i, name) in ["One", "Two", "Three"].into_iter().enumerate() {
        v["habs"][i]["name"] = json!(name);
        v["habs"][i]["location"] = json!("Luna, Earth");
        v["habs"][i]["type"] = json!("Base");
        v["habs"][i]["tier"] = json!(1);
        v["habs"][i]["faction"] = json!({"id": 4003, "name": "The Initiative"});
        v["habs"][i]["under_construction"] = json!([]);
    }
    let hab = &mut v["habs"][0];
    hab["modules"] = json!(["Core", "Solar Collector", "Lab", "Solar Collector"]);
    hab["under_construction"] = json!([
        {"module": "Solar Collector", "completion": null},
        {"module": "Solar Collector", "completion": null},
        {"module": "Lab", "completion": "2027-05-01"},
    ]);
    v["habs"][1]["modules"] = json!(["Core"]);
    v["habs"][1]["faction"] = Value::Null;
    v["habs"][2]["modules"] = Value::Null;
    v["habs"][2]["faction"] = Value::Null;
    v["habs"][2]["unknown"] = json!(["modules", "faction"]);
    let answer = get_habs(&snapshot(v), None).expect("an answer");
    assert_eq!(
        answer["habs"][0],
        "7001 One; The Initiative; tier 1 Base; Luna, Earth; Core, 2 Solar Collector, Lab; \
         being built: Lab until 2027-05-01, 2 Solar Collector (date not shown)"
    );
    assert_eq!(
        answer["habs"][1],
        "7002 Two; no owner; tier 1 Base; Luna, Earth; Core"
    );
    assert_eq!(
        answer["habs"][2],
        "7003 Three; tier 1 Base; Luna, Earth; not known: modules, faction"
    );
}

#[test]
fn a_fleet_has_its_ships_counted_by_class() {
    let mut v = extended();
    v["fleets"][0]["ship_count"] = json!(3);
    v["fleets"][0]["ship_classes"] = json!(["Kite", "Kite", "Heron"]);
    v["fleets"][1]["ship_count"] = json!(3);
    v["fleets"][1]["ship_classes"] = json!(["Kite"]);
    let answer = get_habs(&snapshot(v), None).expect("an answer");
    let fleets = &answer["fleets"];
    assert_eq!(fleets[0]["ship_classes"], "2 Kite, Heron");
    assert_eq!(fleets[0].get("ship_count"), None);
    assert_eq!(fleets[1]["ship_count"], 3, "not the same number");
}

#[test]
fn a_faction_filter_that_matches_no_single_faction_is_an_error() {
    let s = snapshot(sample());
    for answer in [get_habs(&s, Some("the")), councilors(&s, "the")] {
        let error = answer.expect_err("ambiguous");
        assert!(error.contains("The Initiative (id 4003)"), "{error}");
    }
    let error = get_habs(&s, Some("Humanity Frist")).expect_err("no match");
    assert!(error.contains("Humanity First"), "{error}");
}

#[test]
fn a_faction_query_that_matches_nothing_lists_every_faction() {
    let s = snapshot(sample());
    for answer in [get_habs(&s, Some("qqqq")), councilors(&s, "qqqq")] {
        assert_eq!(
            answer.expect_err("no match"),
            "No faction matches \"qqqq\". Factions: The Resistance, Humanity First, \
             The Initiative, The Aliens."
        );
    }
}

#[test]
fn resources_have_a_line_for_each_rival_and_records_only_if_asked_for() {
    let s = snapshot(sample());
    let answer = get_resources(&s, &[]);
    assert_eq!(
        answer["mine"]["resources"]["Money"],
        short(sample())["factions"][0]["resources"]["Money"]
    );
    assert_eq!(answer["mine"].get("completed_projects"), None);
    let lines = answer["rivals"].as_array().expect("lines");
    assert_eq!(lines.len(), 3);
    let left_out = answer["left_out"].as_str().expect("a text");
    assert!(left_out.contains("`rivals` in `include`: rivals in full, with the names"));
    assert!(left_out.contains("`completed_projects` in `include` of `get_research`: yours"));
    let full = get_resources(&s, &["rivals"]);
    assert_eq!(ids(&full["rivals"]), [4002, 4003, 4007]);
}

#[test]
fn a_line_of_a_rival_tells_hidden_from_not_ready_and_from_nothing() {
    let mut v = sample();
    let rival = &mut v["factions"][2];
    rival["resources"] = json!({"Money": 400.0, "Influence": 5.0, "Boost": 9.5, "Water": 0.0,
        "Fissiles": 3.0, "Metals": 0.0});
    rival["monthly_income"] =
        json!({"Money": -20.5, "Influence": 12.0, "Water": 0.0, "Research": 88.0});
    rival["unknown"] = json!([
        "resources.Operations",
        "resources.Antimatter",
        "monthly_income.Operations",
        "monthly_income.Antimatter",
        "monthly_income.Boost",
        "monthly_income.Fissiles",
        "mission_control_used"
    ]);
    rival["mission_control_used"] = Value::Null;
    rival["mission_control_capacity"] = json!(4.0);
    rival["current_projects"] = json!(["Project_Kite", "Project_Lantern"]);
    rival["completed_projects"] = json!(["Project_OutpostCore"]);
    let answer = get_resources(&snapshot(v), &[]);
    assert_eq!(
        answer["rivals"][1],
        "The Initiative: Money 400 (-20.5), Influence 5 (+12), Boost 9.5 (?), \
         Fissiles 3 (?), Research (+88); mission control not known of 4; \
         researching: Project_Kite, Project_Lantern; 1 completed project known; no stock (?): Metals; not shown: Operations, Volatiles, NobleMetals, Antimatter, Exotics"
    );
    let note = answer["rivals_note"].as_str().expect("a note");
    assert!(
        note.contains("without the bonus for its categories"),
        "{note}"
    );
    let mut old = sample();
    old["factions"][1]["monthly_income"] = Value::Null;
    old["factions"][1]["resources"] = json!({"Money": 5.0});
    let line = get_resources(&snapshot(old), &[])["rivals"][0].to_string();
    assert!(
        line.contains("income not known") && !line.contains(NOT_READY),
        "{line}"
    );
    assert_eq!(
        answer["rivals"][2],
        "The Aliens: no stock, income, mission control or projects shown"
    );
}

#[test]
fn a_rivals_income_that_waits_for_the_game_is_not_taken_for_hidden() {
    let answer = get_resources(&snapshot(sample()), &["rivals"]);
    let others = &answer["rivals"];
    assert_eq!(others[1]["monthly_income"]["Boost"], 6.25);
    // Not Antimatter: its stock is hidden too.
    assert_eq!(others[1]["monthly_income_not_ready"], json!(["Fissiles"]));
    assert_eq!(others[0].get("monthly_income_not_ready"), None);
}

#[test]
fn a_tutorial_objective_is_only_counted_and_a_standing_aim_only_named() {
    let mut s = snapshot(sample());
    let mut lesson = s.player_objectives.as_ref().expect("a list")[0].clone();
    let before = s.player_objectives.as_ref().map(Vec::len).expect("a list");
    lesson.type_ = "Tutorial".to_string();
    lesson.name = "Click here".to_string();
    let mut aim = lesson.clone();
    aim.type_ = "General".to_string();
    aim.name = "Industrialize Space".to_string();
    let needy = aim.clone();
    aim.needs.clear();
    aim.count = None;
    let all = s.player_objectives.as_mut().expect("a list");
    all.extend([lesson, aim, needy]);
    let answer = get_resources(&s, &[]);
    // One General objective has a need.
    assert_eq!(
        answer["objectives"].as_array().map(Vec::len),
        Some(before + 1)
    );
    assert!(!answer.to_string().contains("Click here"));
    let left = answer["left_out"].as_str().expect("a text");
    assert!(
        left.contains("1 tutorial objective(s), \"Industrialize Space\""),
        "{left}"
    );
    let all = get_resources(&s, &["objectives"]);
    assert_eq!(all["objectives"].as_array().map(Vec::len), Some(before + 3));
}

/// As the summary shows numbers: 3.0 is 3.
fn short(mut value: Value) -> Value {
    shorten_numbers(&mut value);
    value
}

/// 8,000 less what the server wraps around an answer, with some to spare.
const UNWRAPPED: usize = 7700;

/// A late campaign: 40 nations held, with 60 allies each, 6 councilors, and 80 alien
/// fleets, habs and councilors each. The smallest nations are in trouble.
fn late() -> Snapshot {
    let mut v = sample();
    let mut nation = v["nations"][1].clone();
    nation["allies"] = (0..60)
        .map(|i| json!({"id": 9000 + i, "name": format!("Ally number {i}")}))
        .collect();
    v["nations"] = (0..40)
        .map(|i| {
            let mut nation = nation.clone();
            nation["id"] = json!(5100 + i);
            nation["name"] = json!(format!("Nation number {i}"));
            nation["gdp"] = json!(1e9 * f64::from(i));
            nation["wars"] = json!([]);
            for point in nation["control_points"].as_array_mut().unwrap() {
                point["defended"] = json!(i != 3);
                point["benefits_disabled"] = json!(i == 2);
            }
            match i {
                0 => nation["wars"] = json!([{"id": 1, "name": "A foe"}]),
                1 => nation["unrest"] = json!(6.0),
                _ => {}
            }
            nation
        })
        .collect();
    let mut fleet = v["fleets"][0].clone();
    fleet["faction"] = json!({"id": 4007, "name": "The Aliens"});
    fleet["location"] = json!("Mars");
    fleet["destination"] = Value::Null;
    let mut fleets = vec![fleet.clone(); 80];
    fleets[79]["id"] = json!(8999);
    fleets[79]["destination"] = json!("Low Earth Orbit 1");
    v["fleets"] = fleets.into();
    let mut hab = v["habs"][0].clone();
    hab["faction"] = json!({"id": 4007, "name": "The Aliens"});
    v["habs"] = vec![hab; 80].into();
    let mut alien = v["councilors"][1].clone();
    alien["faction"] = json!({"id": 4007, "name": "The Aliens"});
    let mut councilors = vec![v["councilors"][0].clone(); 6];
    councilors.extend(vec![alien; 80]);
    v["councilors"] = councilors.into();
    let projects = &mut v["research"]["my_projects"];
    let paused = vec![projects[1].clone(); 12];
    projects.as_array_mut().unwrap().extend(paused);
    snapshot(v)
}

#[test]
fn a_nation_that_can_leave_says_that_the_leader_can_still_refuse() {
    let note = |can: Option<bool>, veto: bool| {
        let mut s = snapshot(sample());
        let nation = s.nations.iter_mut().find(|n| n.name == "South Korea");
        nation.expect("a nation").can_leave_federation = can;
        s.federations.as_mut().expect("a list")[0].leader_can_veto = veto;
        let answer = get_nation(&s, "South Korea").expect("a nation");
        answer["leave_federation_note"].as_str().map(str::to_string)
    };
    let text = note(Some(true), true).expect("a note");
    assert!(text.contains("can still refuse"), "{text}");
    assert_eq!(note(Some(true), false), None);
    assert_eq!(note(Some(false), true), None);
    assert_eq!(note(None, true), None);
}

#[test]
fn a_nation_shows_who_is_in_its_federation() {
    let answer = get_nation(&snapshot(sample()), "South Korea").expect("a nation");
    assert_eq!(answer["federation"]["name"], "Pacific Union", "{answer:#}");
    let members = answer["federation"]["members"].as_array().expect("names");
    assert!(members.contains(&json!("South Korea")), "{members:?}");
    assert!(answer.get("not_known").is_none());

    let mut old = snapshot(sample());
    old.federations = None;
    let answer = get_nation(&old, "South Korea").expect("a nation");
    assert_eq!(answer["not_known"]["fields"], json!(["federation"]));
}

#[test]
fn objectives_show_what_is_still_needed_or_are_not_known() {
    let mut s = snapshot(sample());
    let shown = get_resources(&s, &[]);
    assert_eq!(shown["objectives"][0]["needs"][0]["name"], "Example Tech");
    assert!(shown["objectives_note"].to_string().contains("Empty"));
    s.player_objectives = None;
    assert_eq!(get_resources(&s, &[])["objectives"], "not known");
}

#[test]
fn a_late_summary_stays_short_and_says_what_it_leaves_out() {
    let answer = campaign_summary(&late(), Some(&|room| json!("n".repeat(room.max(1800)))));
    assert!(
        length(&answer) < UNWRAPPED,
        "{} characters",
        length(&answer)
    );

    let shown = answer["nations"].as_array().expect("a list");
    let names: Vec<_> = shown.iter().map(|n| n["name"].as_str().unwrap()).collect();
    assert_eq!(
        names[..3],
        [0, 1, 2].map(|i| format!("Nation number {i}")),
        "at war, in unrest, disabled"
    );
    assert_eq!(shown[0]["allies_count"], 60);
    let others = &answer["other_nations"];
    assert_eq!(others["count"], 40 - shown.len(), "a nation is missing");
    let next = format!("Nation number {}", 39 - (shown.len() - 3));
    assert_eq!(others["names"][0], "Nation number 3", "not defended");
    assert_eq!(others["names"][1], next, "then the largest");

    let threats = &answer["threats"];
    for list in ["alien_councilors", "alien_habs", "alien_fleets"] {
        let shown = threats[list].as_array().map_or(0, Vec::len);
        assert!(shown > 0, "{list} has no part of the room");
        assert_eq!(threats[format!("{list}_count")], 80);
        assert_eq!(threats["not_shown"][list], 80 - shown);
    }
    assert_eq!(threats["alien_fleets"][0]["id"], 8999, "one on its way");
    let left_out = answer["left_out"].as_str().expect("a text");
    for tool in [
        "`get_nation`",
        "`query`",
        "`get_councilors`",
        "`get_habs`",
        "`get_research`",
        "armies, military tech",
    ] {
        assert!(left_out.contains(tool), "{tool}: {left_out}");
    }
}

#[test]
fn many_alien_sites_are_cut_and_get_habs_has_them_all() {
    let mut v = json!(late());
    v["alien"]["known_sites"] = (0..300)
        .map(|i| json!({"region": format!("Region {i}"), "kind": "Alien Activity"}))
        .collect();
    let s = snapshot(v.clone());
    let answer = summary(&s);
    assert!(
        length(&answer) < UNWRAPPED,
        "{} characters",
        length(&answer)
    );
    let threats = &answer["threats"];
    let shown = threats["known_sites"].as_array().unwrap().len();
    assert!(shown > 5, "{shown}");
    assert_eq!(threats["known_sites_count"], 300);
    assert_eq!(threats["not_shown"]["known_sites"], 300 - shown);
    let all = get_habs(&s, Some("The Aliens")).expect("an answer");
    assert_eq!(all["known_sites"], v["alien"]["known_sites"]);
}

#[test]
fn nations_without_room_are_not_an_empty_list() {
    let mut v = json!(late());
    for nation in v["nations"].as_array_mut().unwrap() {
        nation["name"] = json!("A long name ".repeat(400));
    }
    let answer = summary(&snapshot(v));
    assert_eq!(answer.get("nations"), None);
    assert_eq!(answer["other_nations"]["count"], 40);

    let mut v = sample();
    v["nations"] = json!([]);
    assert_eq!(summary(&snapshot(v))["nations"], json!([]));
}

#[test]
fn a_councilor_in_the_summary_has_no_orgs_or_xp() {
    let mut v = sample();
    v["councilors"][0]["unknown"] = json!(["turned", "xp", "augmentations"]);
    let answer = summary(&snapshot(v));
    let councilor = &answer["councilors"][0];
    for field in LONG_COUNCILOR_FIELDS {
        assert_eq!(councilor.get(field), None, "{field}");
    }
    assert_eq!(councilor["unknown"], json!(["turned"]));
    let left_out = answer["left_out"].as_str().unwrap();
    assert!(
        left_out.contains("`get_councilors`: missions, orgs, XP"),
        "{left_out}"
    );
}

#[test]
fn nations_that_do_not_fit_are_counted_by_what_is_wrong_there() {
    let mut v = json!(late());
    for (i, nation) in v["nations"].as_array_mut().unwrap().iter_mut().enumerate() {
        nation["wars"] = json!([{"id": 1, "name": "A foe"}]);
        nation["unrest"] = json!(if i < 30 { 2.0 } else { 2.5 });
    }
    let answer = summary(&snapshot(v));
    let others = &answer["other_nations"];
    let shown = answer["nations"].as_array().unwrap().len();
    let warnings = others["warnings"].as_str().expect("a text");
    let expected = format!(
        "{} at war, {} with unrest above 2,",
        40 - shown,
        10_usize.saturating_sub(shown)
    );
    assert!(warnings.starts_with(&expected), "{expected}: {warnings}");
    assert!(others["note"].as_str().unwrap().contains("`query`"));
}

#[test]
fn a_record_that_does_not_fit_hides_neither_itself_nor_the_next() {
    let mut v = extended();
    v["habs"][2]["modules"] = (0..200)
        .map(|i| json!(format!("Alien module {i}")))
        .collect();
    let threats = summary(&snapshot(v.clone()))["threats"].clone();
    assert_eq!(threats.get("alien_habs"), None, "reads as none");
    assert_eq!(threats["alien_habs_count"], 1);
    assert_eq!(threats["not_shown"], json!({"alien_habs": 1}));

    let mut small = v["habs"][2].clone();
    small["id"] = json!(7009);
    small["modules"] = json!([]);
    v["habs"].as_array_mut().unwrap().push(small);
    let threats = summary(&snapshot(v))["threats"].clone();
    assert_eq!(ids(&threats["alien_habs"]), [7009]);
    assert_eq!(threats["not_shown"], json!({"alien_habs": 1}));
}

#[test]
fn a_finished_project_is_not_current_in_get_resources() {
    let mut v = sample();
    v["research"]["my_projects"][0]["progress"] = json!(250.0);
    v["research"]["my_projects"][0]
        .as_object_mut()
        .expect("a project")
        .remove("completed");
    v["research"]["my_projects"]
        .as_array_mut()
        .expect("projects")
        .truncate(1);
    v["research"]["completed_projects"] =
        json!(["Project_OutpostCoreModule", "Project_OutpostMiningComplex"]);
    v["research"]["available_projects"] = json!([]);
    let mine = get_resources(&snapshot(v), &[])["mine"].clone();
    assert_eq!(
        mine["current_projects"],
        json!([]),
        "neither one in its slot nor one in a slot that closed"
    );
}

#[test]
fn a_nation_in_the_summary_says_who_holds_it_and_what_is_at_risk() {
    let mut v = sample();
    v["nations"][1]["control_points"][0]["benefits_disabled"] = json!(true);
    let nation = summary(&snapshot(v))["nations"][0].clone();
    assert_eq!(
        nation["control_points"],
        json!({
            "total": 3,
            "yours": 2,
            "others": {"nobody": 1},
            "yours_not_defended": ["MassMedia"],
            "yours_with_benefits_disabled": ["MassMedia"],
        })
    );
    assert_eq!(nation["executive_faction"], "The Resistance");
    assert_eq!(nation["wars"], json!(["North Korea"]));
    assert_eq!(nation["public_opinion_of_you"], 0.31);
    assert_eq!(nation.get("allies"), None);
}

#[test]
fn the_name_lists_of_research_are_counted_until_asked_for() {
    let s = snapshot(sample());
    let research = &sample()["research"];
    let answer = get_research(&s, &[]);
    for name in NAME_LISTS {
        assert_eq!(answer.get(name), None, "{name}");
        let count = research[name].as_array().map(Vec::len);
        assert_eq!(answer["left_out"][name], json!(count), "{name}");
    }
    let answer = get_research(&s, &["finished_techs", "visible_projects"]);
    for name in ["finished_techs", "visible_projects"] {
        assert_eq!(answer[name], research[name], "{name}");
    }
    assert_eq!(answer["left_out"].as_object().map(Map::len), Some(1));
    let all = get_research(&s, &NAME_LISTS);
    assert_eq!(
        (all.get("left_out"), all.get("left_out_note")),
        (None, None)
    );
}

/// `my_projects` after the player's only project has this state, in both tools.
fn my_project(progress: f64, cost: f64, completed: bool, available: bool) -> Value {
    const ID: &str = "Project_OutpostCoreModule";
    let mut v = sample();
    v["research"]["my_projects"][0]["progress"] = json!(progress);
    v["research"]["my_projects"][0]["cost"] = json!(cost);
    // As an older mod writes it.
    v["research"]["my_projects"][0]
        .as_object_mut()
        .expect("a project")
        .remove("completed");
    for (list, listed) in [
        ("completed_projects", completed),
        ("available_projects", available),
    ] {
        v["research"][list] = if listed { json!([ID]) } else { json!([]) };
    }
    let s = snapshot(v);
    let project = get_research(&s, &[])["my_projects"][0].clone();
    let mut in_short = project.clone();
    remove(&mut in_short, &["paused", "slot_number"]);
    assert_eq!(
        summary(&s)["research"]["my_projects"][0],
        short(in_short),
        "the two tools disagree"
    );
    project
}

/// The player's first project as the current mod writes it.
fn my_first_project(change: impl FnOnce(&mut Value)) -> Value {
    let mut v = sample();
    change(&mut v["research"]);
    let answer = get_research(&snapshot(v), &[]);
    answer["my_projects"][0].clone()
}

/// Else swaps would be advised although a slot is free.
#[test]
fn free_and_closed_slots_are_in_both_tools() {
    let s = snapshot(sample());
    let slots = &sample()["research"]["project_slots"];
    let research = get_research(&s, &[]);
    assert_eq!(research["project_slots"], *slots);
    assert_eq!(
        summary(&s)["research"]["project_slots"],
        "1 in use; 2 needs a pick; 3 closed, needs hab"
    );
}

#[test]
fn the_summary_has_paused_projects_in_one_line() {
    let research = summary(&snapshot(sample()))["research"].clone();
    assert_eq!(
        research["paused_projects"],
        "Outpost Mining Complex (90 of 400)"
    );
    assert_eq!(research["my_projects"].as_array().map(Vec::len), Some(1));
    let many = summary(&late())["research"].clone();
    let many = many["paused_projects"].as_str().expect("a line");
    assert!(many.ends_with("; 8 more"), "{many}");
    let mut none = sample();
    none["research"]["my_projects"]
        .as_array_mut()
        .expect("a list")
        .truncate(1);
    let research = summary(&snapshot(none))["research"].clone();
    assert_eq!(research.get("paused_projects"), None);
}

#[test]
fn a_paused_project_keeps_its_progress_and_gets_no_research() {
    let research = get_research(&snapshot(sample()), &[]);
    let paused = &research["my_projects"][1];
    assert_eq!(paused["progress"], 90.0);
    assert_eq!(paused["paused"], true);
    assert_eq!(paused["gets_research"], false);
    assert_eq!(research.get("not_known"), None);
}

#[test]
fn a_project_gets_research_if_its_slot_has_a_weight() {
    assert_eq!(my_first_project(|_| ())["gets_research"], true);
    let idle = my_first_project(|r| r["my_projects"][0]["my_weight"] = json!(0.0));
    assert_eq!(idle["gets_research"], false);
    let unread = my_first_project(|r| {
        r["my_projects"][0]
            .as_object_mut()
            .unwrap()
            .remove("my_weight");
    });
    assert_eq!(unread.get("gets_research"), None);
}

/// A mod that leaves out `paused` can have written the weight of a closed slot.
#[test]
fn a_weight_alone_does_not_say_that_a_project_gets_research() {
    let project = my_first_project(|r| {
        r["my_projects"][0]
            .as_object_mut()
            .unwrap()
            .remove("paused");
    });
    assert_eq!(project["my_weight"], 1.0);
    assert_eq!(project.get("gets_research"), None);
}

/// The mod leaves it out of `my_projects`. Its points are those of the finished run.
#[test]
fn a_finished_repeatable_project_in_a_closed_slot_is_not_current() {
    let mut v = sample();
    let id = v["research"]["my_projects"][1]["data_name"].clone();
    v["research"]["my_projects"].as_array_mut().unwrap().pop();
    v["research"]["completed_projects"] = json!([id]);
    let current =
        |v: &Value| get_resources(&snapshot(v.clone()), &[])["mine"]["current_projects"].clone();
    assert_eq!(current(&v), json!(["Project_OutpostCoreModule"]));
    // An older mod did not say which are paused, so this one may be.
    v["research"]
        .as_object_mut()
        .unwrap()
        .remove("project_slots");
    assert_eq!(current(&v), json!(["Project_OutpostCoreModule", id]));
}

/// The game's own mark decides where the points cannot.
#[test]
fn the_mark_of_the_game_says_whether_a_repeatable_project_is_finished() {
    for finished in [true, false] {
        let project = my_first_project(|research| {
            let id = research["my_projects"][0]["data_name"].clone();
            research["completed_projects"] = json!([id]);
            research["my_projects"][0]["progress"] = json!(200.0);
            research["my_projects"][0]["completed"] = json!(finished);
        });
        assert_eq!(project["finished"], finished);
        assert_eq!(project.get("unknown"), None);
        assert_eq!(project.get("slot").is_some(), finished);
    }
}

#[test]
fn an_older_mod_does_not_know_the_slots() {
    let mut v = sample();
    let research = v["research"].as_object_mut().unwrap();
    research.remove("project_slots");
    let answer = get_research(&snapshot(v), &[]);
    assert_eq!(
        answer["not_known"]["fields"],
        json!(["project_slots", "my_projects.paused"])
    );
}

/// Such as 506 of 500 points.
#[test]
fn a_finished_project_says_that_its_slot_waits() {
    let project = my_project(506.16, 500.0, true, false);
    assert_eq!(project["finished"], true);
    let slot = project["slot"].as_str().expect("a text");
    assert!(slot.contains("waits for you to pick"), "{slot}");
    assert!(slot.contains("if it is still open"), "{slot}");
    assert_eq!(project.get("unknown"), None);
}

#[test]
fn a_project_in_progress_is_not_finished() {
    let project = my_project(60.0, 250.0, false, true);
    assert_eq!(project["finished"], false);
    assert_eq!(project.get("slot"), None);
}

/// The cost goes up as soon as the project is finished. So 506 of 1,000 can be a finished first run
/// or an unfinished second one.
#[test]
fn a_repeatable_project_that_may_be_finished_is_not_known() {
    let project = my_project(506.0, 1000.0, true, true);
    assert_eq!(project["finished"], Value::Null);
    assert_eq!(project["unknown"], json!(["finished"]));
    let slot = project["slot"].as_str().expect("a text");
    assert!(slot.contains("repeat"), "{slot}");
}

/// The run before cost at least half as much.
#[test]
fn a_repeatable_project_below_half_its_cost_is_not_finished() {
    assert_eq!(my_project(499.0, 1000.0, true, true)["finished"], false);
}

/// Finished some other way, such as by an event: the slot keeps it.
#[test]
fn a_project_completed_without_its_points_does_not_promise_a_free_slot() {
    let project = my_project(100.0, 500.0, true, false);
    assert_eq!(project["finished"], true);
    let slot = project["slot"].as_str().expect("a text");
    assert!(slot.contains("not known"), "{slot}");
}

#[test]
fn enough_points_without_a_completion_is_not_known() {
    let project = my_project(500.0, 500.0, false, true);
    assert_eq!(project["finished"], Value::Null);
    assert_eq!(project["unknown"], json!(["finished"]));
}

#[test]
fn research_is_the_whole_research_record_and_the_race_for_each_tech() {
    let mut answer = get_research(&snapshot(sample()), &NAME_LISTS);
    let race = answer.as_object_mut().and_then(|a| a.remove("race"));
    assert_eq!(race.expect("a race").as_array().map(Vec::len), Some(3));
    let mut expected = sample()["research"].clone();
    for tech in expected["techs"].as_array_mut().expect("techs") {
        remove(tech, &["contributions"]);
    }
    for (i, gets_research) in [true, false].into_iter().enumerate() {
        remove(&mut expected["my_projects"][i], &["completed"]);
        expected["my_projects"][i]["finished"] = json!(false);
        expected["my_projects"][i]["gets_research"] = json!(gets_research);
    }
    assert_eq!(answer, expected);
}

/// Research has no hidden fields in the contract, so `get_research` has no
/// `unknown` to carry.
#[test]
fn hidden_fields_survive() {
    let s = snapshot(sample());
    let v = sample();
    let summary = summary(&s);
    let nation = get_nation(&s, "South Korea").expect("one nation");
    let councilors = all_councilors(&s).expect("no filter");
    let habs = get_habs(&s, None).expect("no filter");
    let resources = get_resources(&s, &["rivals"]);
    for (answer, pointer, source) in [
        (&summary, "/faction/unknown", "/factions/0/unknown"),
        (&summary, "/councilors/0/unknown", "/councilors/0/unknown"),
        (&summary, "/threats/unknown", "/alien/unknown"),
        (&nation, "/nation/unknown", "/nations/1/unknown"),
        (&councilors, "/others/0/unknown", "/councilors/1/unknown"),
        (&habs, "/fleets/1/unknown", "/fleets/1/unknown"),
        (&resources, "/rivals/0/unknown", "/factions/1/unknown"),
    ] {
        let expected = v.pointer(source).expect("in the sample");
        assert_eq!(answer.pointer(pointer), Some(expected), "{pointer}");
    }
}

#[test]
fn habs_and_councilors_carry_incomplete_note() {
    let s = snapshot(sample());
    let text = "Only what your faction can see. There may be others.";
    // The notes of the mod say the same.
    assert_eq!(summary(&s).get("incomplete"), None);
    let mut v = sample();
    v["notes"] = json!([]);
    let without_notes = summary(&snapshot(v));
    for (tool, answer) in [
        ("summary without notes", Ok(without_notes)),
        ("councilors", all_councilors(&s)),
        ("councilors of one faction", councilors(&s, "4002")),
        ("habs", get_habs(&s, None)),
        ("habs of one faction", get_habs(&s, Some("4002"))),
    ] {
        assert_eq!(answer.expect(tool)["incomplete"], text, "{tool}");
    }
}

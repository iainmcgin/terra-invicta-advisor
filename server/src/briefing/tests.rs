use super::options::CERTAIN;
use super::*;
use crate::changes::changes;
use crate::continuity::Plan;
use crate::history::book::Chronicle;
use crate::history::tests::World;

const SNAPSHOT: &str = include_str!("../../../contract/samples/snapshot.json");
const ODDS: &str = include_str!("../../../contract/samples/odds.json");

const AMARA: (i64, &str) = (6001, "Amara Okafor");
const BO: (i64, &str) = (6101, "Bo Lind");
const SAO_TOME: (i64, &str) = (5001, "São Tomé and Príncipe");
const SOUTH_KOREA: (i64, &str) = (5002, "South Korea");

/// The sample with two councilors, whole odds without entries, and no history or notes.
struct Game {
    snapshot: Value,
    odds: Value,
    changes: Result<Value, String>,
    continuity: Value,
    targets: Vec<String>,
    plans: Vec<Plan>,
}

impl Game {
    fn new() -> Self {
        let mut snapshot: Value = serde_json::from_str(SNAPSHOT).expect("JSON");
        let mut odds: Value = serde_json::from_str(ODDS).expect("JSON");
        let own = snapshot["councilors"][0].clone();
        snapshot["councilors"] = json!([AMARA, BO].map(|(id, name)| {
            let mut c = own.clone();
            c["id"] = json!(id);
            c["name"] = json!(name);
            c
        }));
        odds["complete"] = json!(true);
        for list in ["entries", "not_computed", "skipped_missions"] {
            odds[list] = json!([]);
        }
        Self {
            snapshot,
            odds,
            changes: Err("There is no history of this campaign yet.".to_string()),
            continuity: json!({"strategy": "None is recorded."}),
            targets: Vec::new(),
            plans: Vec::new(),
        }
    }

    /// A mission paid with Influence.
    fn entry(
        mut self,
        councilor: (i64, &str),
        mission: &str,
        target: (i64, &str),
        chances: &[(f64, f64)],
    ) -> Self {
        let certain = CERTAIN.contains(&mission);
        let chances: Vec<Value> = chances
            .iter()
            .map(|(spend, chance)| json!({"spend": spend, "chance": chance}))
            .collect();
        let entries = self.odds["entries"].as_array_mut().expect("a list");
        entries.push(json!({
            "councilor": {"id": councilor.0, "name": councilor.1},
            "mission": mission,
            "mission_name": mission,
            "target": {"id": target.0, "name": target.1},
            "certain": certain,
            "resource": "Influence",
            "chances": chances,
        }));
        self
    }

    fn answer(&self) -> Value {
        let s: Snapshot = serde_json::from_value(self.snapshot.clone()).expect("a snapshot");
        let odds: Odds = serde_json::from_value(self.odds.clone()).expect("odds");
        let sources = Sources {
            odds: Ok(&odds),
            changes: self.changes.clone(),
            continuity: self.continuity.clone(),
            targets: self.targets.clone(),
            plans: &self.plans,
        };
        briefing(&s, &sources)
    }

    fn targets(mut self, names: &[&str]) -> Value {
        self.targets = names.iter().map(|name| (*name).to_string()).collect();
        self.answer()["targets"].clone()
    }

    fn targets_answer(mut self, names: &[&str]) -> Value {
        self.targets = names.iter().map(|name| (*name).to_string()).collect();
        self.answer()
    }

    fn options(&self, councilor: usize) -> Vec<String> {
        lines(&self.answer()["councilors"][councilor]["options"])
    }
}

fn lines(list: &Value) -> Vec<String> {
    let list = list.as_array().cloned().unwrap_or_default();
    let texts = list.iter().map(|x| x.as_str().expect("a text").to_string());
    texts.collect()
}

#[track_caller]
fn has(list: &Value, part: &str) {
    let found = lines(list).iter().any(|line| line.contains(part));
    assert!(found, "no {part:?} in {list:#}");
}

#[test]
fn a_target_where_the_player_holds_a_point_goes_before_a_better_chance() {
    let game = Game::new()
        .entry(AMARA, "GainInfluence", SAO_TOME, &[(0.0, 0.9)])
        .entry(AMARA, "GainInfluence", SOUTH_KOREA, &[(0.0, 0.4)]);
    assert_eq!(
        game.options(0),
        ["GainInfluence: South Korea, 40% for free, uses 18.2 capacity"]
    );
}

#[test]
fn the_spend_is_the_lowest_for_a_good_chance_that_can_be_paid() {
    let steps = [(0.0, 0.2), (8.0, 0.5), (16.0, 0.65), (32.0, 0.8)];
    let mut game = Game::new().entry(AMARA, "GainInfluence", SOUTH_KOREA, &steps);
    for (stock, expected) in [
        (100.0, "65% for 16 Influence"),
        (10.0, "50% for 8 Influence"),
    ] {
        game.snapshot["factions"][0]["resources"]["Influence"] = json!(stock);
        let options = game.options(0);
        assert!(options[0].contains(expected), "{options:?}");
    }
    game.snapshot["factions"][0]["resources"]["Influence"] = json!(1.0);
    assert_eq!(game.options(0), Vec::<String>::new());
}

#[test]
fn the_better_councilor_chooses_first_and_the_other_gets_another_target() {
    let mut game = Game::new();
    let mut one_target = Game::new();
    for (who, chance) in [(AMARA, 0.7), (BO, 0.9)] {
        one_target = one_target.entry(who, "GainInfluence", SOUTH_KOREA, &[(0.0, chance)]);
        game = game
            .entry(who, "GainInfluence", SOUTH_KOREA, &[(0.0, chance)])
            .entry(who, "GainInfluence", SAO_TOME, &[(0.0, 0.6)]);
    }
    assert!(game.options(1)[0].contains("South Korea, 90%"));
    assert!(game.options(0)[0].contains("São Tomé"));
    for who in [0, 1] {
        assert!(one_target.options(who)[0].contains("South Korea"));
    }
}

#[test]
fn contested_and_certain_missions_are_both_there() {
    let mut game = Game::new();
    for mission in ["GainInfluence", "Purge", "Crackdown", "Propaganda"] {
        let target = match mission {
            "Purge" | "Crackdown" => (9001, "South Korea (Corporations)"),
            _ => SOUTH_KOREA,
        };
        game = game.entry(AMARA, mission, target, &[(0.0, 0.7)]);
    }
    assert_eq!(game.options(0).len(), 4);
    let game = game
        .entry(AMARA, "Advise", SOUTH_KOREA, &[(10.0, 1.0)])
        .entry(AMARA, "DefendInterests", SOUTH_KOREA, &[(20.0, 1.0)]);
    let options = game.options(0);
    assert_eq!(options.len(), 4, "{options:#?}");
    assert_eq!(
        options[2],
        "DefendInterests: South Korea, always succeeds, 20 Influence"
    );
    assert!(options[3].starts_with("Advise"));
    let answer = game.answer();
    assert!(answer["how_options_are_chosen"].is_string());
}

#[test]
fn a_nation_with_every_point_defended_needs_no_defend_interests() {
    let mut game = Game::new().entry(AMARA, "DefendInterests", SOUTH_KOREA, &[(20.0, 1.0)]);
    let points = &mut game.snapshot["nations"][1]["control_points"];
    for point in points.as_array_mut().expect("points") {
        point["defended"] = json!(true);
        point["defended_until"] = json!("2028-01-01");
    }
    assert_eq!(game.options(0), Vec::<String>::new());
    // It runs out before the next phase.
    game.snapshot["nations"][1]["control_points"][0]["defended_until"] = json!("2027-03-20");
    assert_eq!(game.options(0).len(), 1);
}

#[test]
fn without_odds_the_rest_is_there_and_the_answer_says_so() {
    let game = Game::new();
    let s: Snapshot = serde_json::from_value(game.snapshot.clone()).expect("a snapshot");
    let sources = Sources {
        odds: Err("odds.dat does not exist.".to_string()),
        changes: game.changes.clone(),
        continuity: json!({"notes_not_known": "The folder cannot be read."}),
        targets: Vec::new(),
        plans: &[],
    };
    let answer = briefing(&s, &sources);
    has(&answer["not_known"], "odds.dat does not exist");
    assert!(answer["continuity"]["notes_not_known"].is_string());
    let amara = &answer["councilors"][0];
    assert_eq!(amara["mission_now"], "none");
    assert!(amara.get("options").is_none(), "{answer:#}");
    assert_eq!(answer["limits"]["mission_control"]["free"], 6.0);
}

#[test]
fn odds_of_another_day_or_another_load_are_named() {
    let mut game = Game::new().entry(AMARA, "GainInfluence", SOUTH_KOREA, &[(0.0, 0.7)]);
    game.odds["game_date"] = json!("2027-03-01");
    has(&game.answer()["not_known"], "dated 2027-03-01");
    assert_eq!(game.options(0).len(), 1);

    game.odds["session"] = json!("another");
    has(&game.answer()["not_known"], "another load");
    assert_eq!(game.options(0), Vec::<String>::new());
}

/// The answer does not repeat it.
#[test]
fn the_guide_says_what_each_mission_of_the_briefing_does() {
    let guide = include_str!("../decisions.md");
    for mission in [
        "Control Nation (",
        "Purge (",
        "Crackdown (",
        "Public Campaign (",
        "**Stabilize**",
        "**Loyalty: Inspire**",
        "**Investigate Councilor**",
        "Defend Interests (",
        "Investigate Alien Activity (",
        "Advise (",
        "**Surveil Location**",
    ] {
        assert!(guide.contains(mission), "{mission}");
    }
}

#[test]
fn without_a_history_the_last_14_days_of_the_log_stand_for_it() {
    let mut game = Game::new();
    game.snapshot["events"] = json!([
        {"date": "2027-03-10", "kind": "purge", "text": "10 March 2027: Newer."},
        {"date": "2027-02-01", "kind": "purge", "text": "01 February 2027: Too old."},
    ]);
    game.snapshot["mission_log"] = json!([]);
    let answer = game.answer();
    has(&answer["not_known"], "no history of this campaign");
    assert_eq!(
        answer["since_the_last_phase"]["game_log_more"],
        crate::events::REPORTS
    );
    assert_eq!(
        answer["since_the_last_phase"]["game_log"],
        json!(["10 March 2027: Newer."])
    );
}

#[test]
fn the_history_tells_what_was_lost_since_the_last_phase() {
    let mut world = World::new();
    let history = world.history();
    world.snapshot["mission_phase_active"] = json!(true);
    world.on(&history, "2027-02-01");
    world.snapshot["mission_phase_active"] = json!(false);
    world.on(&history, "2027-02-05");
    let rival = world.snapshot["nations"][2]["control_points"][0]["faction"].clone();
    world.snapshot["nations"][1]["control_points"][0]["faction"] = rival;
    world.snapshot["mission_phase_active"] = json!(true);
    world.on(&history, "2027-02-16");
    let s = world.typed();
    let mut game = Game::new();
    game.snapshot = world.snapshot.clone();
    game.changes = history.read(&s, |past, problem| {
        changes(
            &s,
            &JsonObject::new(),
            past,
            problem,
            &[],
            &Chronicle::default(),
        )
    });
    let answer = game.answer();
    let since = &answer["since_the_last_phase"];
    assert_eq!(since["from"], "2027-02-01", "{answer:#}");
    has(&since["you_lost"], "South Korea");
}

#[test]
fn what_ends_within_35_days_is_listed_by_date() {
    let mut game = Game::new();
    let points = &mut game.snapshot["nations"][1]["control_points"];
    points[0]["benefits_disabled"] = json!(true);
    points[0]["disabled_until"] = json!("2027-04-01");
    points[1]["defended_until"] = json!("2027-03-20");
    game.snapshot["space_bodies"][1]["survey_due"] = json!("2027-12-20");
    let soon = lines(&game.answer()["ends_soon"]);
    let at = |part: &str| soon.iter().position(|line| line.contains(part));
    let defence = at("2027-03-20: your defence of South Korea (Executive) ends");
    let disabled = at("2027-04-01: your point South Korea (Mass Media) works again");
    assert!(defence.is_some() && defence < disabled, "{soon:#?}");
    assert!(at("Mars").is_none(), "{soon:#?}");
}

#[test]
fn what_waits_for_a_decision_is_listed() {
    let mut game = Game::new();
    game.snapshot["research"]["project_slots"] = json!([
        {"slot_number": 1, "opened_by": "always", "open": true, "needs_pick": true},
    ]);
    game.snapshot["orgs"][1]["can_take"] = json!([{"id": BO.0, "name": BO.1}]);
    let answer = game.answer();
    has(&answer["not_used"], "project slot 1 needs a project");
    has(&answer["not_used"], "no mission yet: Amara Okafor, Bo Lind");
    has(&answer["not_used"], "Bo Lind: 14 XP");
    has(
        &answer["not_used"],
        "org Orbital Survey Trust is with nobody",
    );
    has(
        &answer["your_points_without_defence"],
        "South Korea: Mass Media",
    );
}

#[test]
fn no_target_for_alien_activity_is_said_only_if_the_odds_prove_it() {
    let mut game = Game::new();
    game.snapshot["councilors"][0]["missions"] = json!(["Investigate Alien Activity"]);
    has(
        &game.answer()["not_known"],
        "Investigate Alien Activity has no target",
    );
    game.odds["complete"] = json!(false);
    let not_known = game.answer()["not_known"].to_string();
    assert!(!not_known.contains("Alien Activity"), "{not_known}");
}

#[test]
fn a_full_campaign_stays_under_the_limit_and_says_what_is_left_out() {
    let mut game = Game::new();
    let own = game.snapshot["councilors"][0].clone();
    let council: Vec<(i64, String)> = (0..8)
        .map(|i| (7000 + i, format!("Councilor With A Long Name {i}")))
        .collect();
    let council_records = council.iter().map(|(id, name)| {
        let mut c = own.clone();
        c["id"] = json!(id);
        c["name"] = json!(name);
        c
    });
    game.snapshot["councilors"] = council_records.collect();
    let events = (0..60).map(|i| {
        let text = format!("14 March 2027: Event {i} {}", "with many words ".repeat(8));
        json!({"date": "2027-03-14", "kind": "purge", "text": text})
    });
    game.snapshot["events"] = events.collect();
    let nation = game.snapshot["nations"][1].clone();
    for i in 0..40 {
        let mut more = nation.clone();
        more["id"] = json!(8000 + i);
        more["name"] = json!(format!("Federation of Distant Islands {i}"));
        more["control_points"][0]["defended_until"] = json!("2027-03-20");
        let list = game.snapshot["nations"].as_array_mut().expect("nations");
        list.push(more);
    }
    let long = "A goal ".repeat(40);
    // As long as it can be.
    game.continuity = json!({"strategy": long.repeat(9).chars().take(2580).collect::<String>()});
    for (id, name) in &council {
        for mission in ["GainInfluence", "Propaganda", "Advise", "DefendInterests"] {
            let target = (8000, "Federation of Distant Islands 0");
            game = game.entry((*id, name), mission, target, &[(16.0, 0.8)]);
        }
    }
    let answer = game.answer();
    let length = answer.to_string().chars().count();
    assert!(length <= LENGTH, "{length}");
    has(&answer["left_out"], "changes:");
    has(&answer["left_out"], "your_points_without_defence:");
    assert_eq!(answer["councilors"].as_array().map(Vec::len), Some(8));
}

/// Its own rule says that the others get another target.
#[test]
fn a_certain_mission_is_offered_to_one_councilor_for_each_target() {
    let mut game = Game::new();
    for who in [AMARA, BO] {
        game = game.entry(who, "Advise", SOUTH_KOREA, &[(10.0, 1.0)]);
    }
    let advise = |game: &Game, who: usize| {
        let options = game.options(who);
        options.iter().filter(|o| o.starts_with("Advise")).count()
    };
    assert_eq!((advise(&game, 0), advise(&game, 1)), (1, 0));

    // Assigned to the second, so the first is not offered it, and the second still sees it.
    game.snapshot["mission_phase_active"] = json!(true);
    game.snapshot["councilors"][1]["current_mission"] = json!("Advise");
    game.snapshot["councilors"][1]["mission_target"] = json!("South Korea");
    assert_eq!((advise(&game, 0), advise(&game, 1)), (0, 1));
    // Under way, it ends before the next phase.
    game.snapshot["mission_phase_active"] = json!(false);
    assert_eq!((advise(&game, 0), advise(&game, 1)), (1, 0));
}

#[test]
fn a_contested_target_that_another_has_goes_last() {
    let mut game = Game::new()
        .entry(AMARA, "GainInfluence", SOUTH_KOREA, &[(0.0, 0.9)])
        .entry(AMARA, "GainInfluence", SAO_TOME, &[(0.0, 0.6)]);
    game.snapshot["mission_phase_active"] = json!(true);
    game.snapshot["councilors"][1]["current_mission"] = json!("GainInfluence");
    game.snapshot["councilors"][1]["mission_target"] = json!("South Korea");
    assert!(
        game.options(0)[0].contains("São Tomé"),
        "{:?}",
        game.options(0)
    );
}

#[test]
fn above_capacity_the_numbers_are_there_with_each_option_that_adds_to_it() {
    let mut game = Game::new().entry(AMARA, "GainInfluence", SOUTH_KOREA, &[(0.0, 0.9)]);
    game.snapshot["factions"][0]["control_point_capacity"] = json!(30.0);
    let answer = game.answer();
    let points = &answer["limits"]["control_points"];
    assert!(points["total_influence_lost_a_month_already_in_income"].is_number());
    let options = answer["councilors"].to_string();
    assert!(
        options.contains(" capacity and ") && options.contains(" extra Influence a month"),
        "{options}"
    );
}

#[test]
fn each_councilor_can_watch_a_region_that_the_player_chooses() {
    let mut game = Game::new();
    for who in [AMARA, BO] {
        game = game.entry(
            who,
            "DetectCouncilActivity",
            (7001, "Seoul, South Korea"),
            &[(0.0, 1.0)],
        );
    }
    for who in [0, 1] {
        assert!(game.options(who)[0].contains("a region that you choose"));
    }
}

#[test]
fn a_named_target_has_the_best_councilors_for_each_mission_against_it() {
    let point = (5901, "South Korea (Corporations)");
    let region = (5902, "Seoul, South Korea");
    let rows = Game::new()
        .entry(AMARA, "Coup", SOUTH_KOREA, &[(0.0, 0.1)])
        .entry(BO, "GainInfluence", SOUTH_KOREA, &[(0.0, 0.2), (4.0, 0.7)])
        .entry(AMARA, "GainInfluence", SOUTH_KOREA, &[(0.0, 0.4)])
        .entry(AMARA, "Purge", point, &[(0.0, 0.5)])
        .entry(AMARA, "Unrest", region, &[(0.0, 0.6)])
        .entry(AMARA, "GainInfluence", SAO_TOME, &[(0.0, 0.9)])
        .entry(AMARA, "Protect", region, &[(0.0, 1.0)])
        .targets(&["south korea", "Tome"]);
    assert_eq!(
        rows[0],
        json!({
            "target": "South Korea",
            "missions": [
                "GainInfluence: Bo Lind 70% for 4 Influence, Amara Okafor 40% for free",
                "Purge (Corporations): Amara Okafor 50% for free",
                "Unrest (Seoul): Amara Okafor 60% for free",
            ],
            "below_30_percent": "Coup 10%",
            "capacity_for_one_point": 18.23,
            "extra_influence_lost_a_month": 0.0,
        })
    );
    assert_eq!(rows[1]["target"], "São Tomé and Príncipe");
}

#[test]
fn a_target_that_is_not_found_or_has_no_odds_says_so() {
    let nobody = (-1001, "Unknown (Seoul, South Korea)");
    let game = |names: &[&str]| {
        let game = Game::new().entry(AMARA, "InvestigateCouncilor", nobody, &[(0.0, 0.9)]);
        game.targets(names)
    };
    let rows = game(&["Atlantis", "Tome", "Unknown (Seoul", "Korea"]);
    assert!(
        rows[0]["missions"]
            .as_str()
            .is_some_and(|x| x.contains("No target"))
    );
    assert!(
        rows[1]["missions"]
            .as_str()
            .is_some_and(|x| x.contains("No odds"))
    );
    has(
        &rows[2]["missions"],
        "InvestigateCouncilor: Amara Okafor 90%",
    );
    let several = rows[3]["missions"].as_str().expect("a problem");
    assert!(several.contains("North Korea"), "{several}");
}

#[test]
fn a_full_campaign_with_targets_stays_under_the_limit() {
    let mut game = Game::new();
    for mission in [
        "GainInfluence",
        "Coup",
        "Propaganda",
        "Stabilize",
        "Unrest",
        "A",
        "B",
        "C",
    ] {
        for who in [AMARA, BO] {
            for target in [SAO_TOME, SOUTH_KOREA] {
                game = game.entry(who, mission, target, &[(0.0, 0.5)]);
            }
        }
    }
    let long = "Investigate Alien Activity: ".repeat(6);
    let events = game.snapshot["events"].as_array_mut().expect("events");
    let one = events[0].clone();
    for i in 0..60 {
        let mut event = one.clone();
        event["date"] = json!("2027-03-14");
        event["text"] = json!(format!("{i} {long}"));
        events.push(event);
    }
    game.targets = vec!["Tome".into(), "South Korea".into()];
    let answer = game.answer();
    assert!(answer.to_string().chars().count() <= LENGTH);
    assert_eq!(answer["targets"].as_array().map(Vec::len), Some(2));
}

/// Above capacity already: the loss of today is in the income, and is no price of the option.
#[test]
fn an_option_has_the_influence_that_it_costs_on_top_of_today() {
    let mut game = Game::new().entry(BO, "GainInfluence", SOUTH_KOREA, &[(0.0, 0.7)]);
    game.snapshot["factions"][0]["control_point_capacity"] = json!(20.0);
    let used = game.snapshot["factions"][0]["control_point_use"]
        .as_f64()
        .unwrap();
    let cost = |used: f64| (used - 20.0).powi(2) / 12.0;
    let extra = cost(used + 18.23) - cost(used);
    let options = game.answer()["councilors"].to_string();
    assert!(
        options.contains(&format!("{extra:.1} extra Influence a month")),
        "{options}"
    );
    let rows = game.targets(&["South Korea"]);
    let shown = rows[0]["extra_influence_lost_a_month"].as_f64().unwrap();
    assert!((shown - extra).abs() < 0.02, "{rows:?}");
}

#[test]
fn a_mission_that_nobody_can_pay_is_named_at_the_target() {
    let game = Game::new()
        .entry(BO, "GainInfluence", SOUTH_KOREA, &[(0.0, 0.7)])
        .entry(BO, "Coup", SOUTH_KOREA, &[(5000.0, 0.7), (9000.0, 0.8)]);
    let answer = game.targets_answer(&["South Korea"]);
    let row = &answer["targets"][0];
    assert_eq!(row["cannot_pay"], "Coup (from 5000 Influence)", "{row:#}");
    let note = answer["targets_note"].as_str().expect("a note");
    for name in ["Surveil Location", "Go To Ground", "not possible"] {
        assert!(note.contains(name), "{note}");
    }
}

#[test]
fn a_step_above_the_stock_is_no_option() {
    let mut game = Game::new().entry(AMARA, "Purge", SOUTH_KOREA, &[(8.0, 0.4), (16.0, 0.9)]);
    game.odds["entries"][0]["chances"][1]["above_stock"] = json!(true);
    let options = game.options(0);
    assert!(options[0].contains("40% for 8"), "{options:?}");
    let targets = game.targets(&["South Korea"]).to_string();
    assert!(
        targets.contains("40%") && !targets.contains("90%"),
        "{targets}"
    );
}

#[test]
fn the_player_s_own_habs_are_there_with_what_is_being_built() {
    let mut game = Game::new();
    let me = game.snapshot["player_faction"].clone();
    let mut hab = game.snapshot["habs"][0].clone();
    hab["faction"] = me;
    hab["type"] = json!("Base");
    hab["modules"] = json!(["Outpost Core"]);
    hab["under_construction"] = json!([]);
    let mut other = hab.clone();
    (hab["name"], hab["location"]) = (json!("Bradley"), json!("Mare Tranquillitatis, Luna"));
    (other["name"], other["location"]) = (json!("Geronimo"), json!("Mars"));
    other["under_construction"] = json!([{"module": "Outpost Core", "completion": "2027-12-31"}]);
    game.snapshot["habs"] = json!([hab, other]);
    assert_eq!(
        game.answer()["your_habs"],
        json!([
            "Bradley (base): Mare Tranquillitatis, Luna",
            "Geronimo (base): Mars; being built: Outpost Core, 2027-12-31",
        ])
    );
    game.snapshot["habs"] = json!([]);
    assert_eq!(game.answer()["your_habs"], json!("None."));
}

#[test]
fn the_end_of_the_defence_of_the_largest_nations_is_told_months_before() {
    let mut game = Game::new();
    let points = &mut game.snapshot["nations"][1]["control_points"];
    for (i, date) in [(0, "2028-11-02"), (1, "2028-06-01")] {
        points[i]["defended"] = json!(true);
        points[i]["defended_until"] = json!(date);
    }
    points[1]["faction"] = points[0]["faction"].clone();
    has(
        &game.answer()["ends_soon"],
        "your largest nations: defence ends in South Korea 2028-06-01",
    );
}

#[test]
fn what_a_plan_names_for_a_councilor_is_among_the_options() {
    let rival = (6002, "A Rival");
    let mut game = Game::new()
        .entry(BO, "GainInfluence", SOUTH_KOREA, &[(0.0, 0.9)])
        .entry(BO, "Purge", SOUTH_KOREA, &[(0.0, 0.9)])
        .entry(BO, "Crackdown", SOUTH_KOREA, &[(0.0, 0.9)])
        .entry(BO, "Advise", SOUTH_KOREA, &[(10.0, 1.0)])
        .entry(BO, "DefendInterests", SOUTH_KOREA, &[(10.0, 1.0)])
        .entry(BO, "InvestigateCouncilor", rival, &[(0.0, 0.2)])
        .entry(AMARA, "Purge", SOUTH_KOREA, &[(0.0, 0.5)]);
    for entry in game.odds["entries"].as_array_mut().unwrap() {
        if entry["mission"] == "InvestigateCouncilor" {
            entry["mission_name"] = json!("Investigate Councilor");
        }
        if entry["mission"] == "DefendInterests" {
            entry["mission_name"] = json!("Defend Interests");
        }
    }
    let plan = |text: &str| Plan {
        number: 1001,
        text: text.to_string(),
    };
    let named = |game: &Game, who: usize| {
        let options = game.options(who);
        assert!(options.len() <= 4, "{options:?}");
        options.into_iter().find(|o| o.contains("1001"))
    };
    assert_eq!(named(&game, 1), None);
    game.plans = vec![plan(
        "NOW: Okafor rests; Lind investigates councilors of rivals.",
    )];
    assert_eq!(
        named(&game, 1).unwrap(),
        "Investigate Councilor: A Rival, 20% for free (named in note 1001)"
    );
    assert_eq!(named(&game, 0), None);
    for other in [
        "No Purge by Lind.",
        "Someone investigates councilors.",
        "Never send Okafor to Kenya, Lind to Purge it.",
        "Don't let Lind Purge anything.",
        "Lind doesn’t Purge anything.",
        "Lind cannot Purge now.",
        "Avoid a Purge by Lind.",
        "Lind avoids Purge.",
        "Lind should stop the Purge.",
        "Neither Lind nor Okafor may Purge.",
        "Neither Okafor nor Lind may Purge.",
        "None of them, Lind least of all, may Purge.",
        "Lind dont Purge anything.",
        "Lind must refrain from a Purge.",
        "Lind refuses to Purge.",
        "Lind should keep away from any Purge.",
        "Lind skips the Purge.",
        "Lind Advises rather than Purges.",
        "A Purge by Lind is forbidden.",
        "A Purge by Lind is ruled out.",
        "A Purge by Lind is to be avoided.",
        "The Purge by Lind stops now.",
        "Lind avoids Purge, Crackdown.",
        "Stop Lind from a Purge.",
        "Avoid: Purge by Lind.",
        "Avoid the following: Lind to Purge Kenya.",
        "Avoid sending Okafor to Kenya, Lind to Purge it.",
    ] {
        game.plans = vec![plan(other)];
        assert_eq!(named(&game, 1), None, "{other}");
    }
    for (text, mission) in [
        ("Stop the Servants: Lind Purges South Korea.", "Purge"),
        ("To avoid a loss, Lind Purges South Korea.", "Purge"),
        (
            "Lind Crackdown on South Korea to stop their Purge.",
            "Crackdown",
        ),
        (
            "Lind Defend Interests to avoid losing South Korea.",
            "Defend Interests",
        ),
    ] {
        game.plans = vec![plan(text)];
        let shown = named(&game, 1).unwrap_or_else(|| panic!("{text}"));
        assert!(
            shown.starts_with(&format!("{mission}: South Korea")),
            "{shown}"
        );
    }
}

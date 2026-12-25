use super::launches::OUTPOST_NOTE;
use super::*;

const SNAPSHOT: &str = include_str!("../../../contract/samples/snapshot.json");
const ODDS: &str = include_str!("../../../contract/samples/odds.json");
const SCREEN: &str = include_str!("../../../contract/samples/screen.json");

const AMARA: (i64, &str) = (6001, "Amara Okafor");
const BO: (i64, &str) = (6101, "Bo Lind");
const CY: (i64, &str) = (6102, "Cy Marsh");
const SOUTH_KOREA: (i64, &str) = (5002, "South Korea");
const NORTH_KOREA: (i64, &str) = (5003, "North Korea");

/// The samples with three councilors, whole odds and these stocks: 100 Influence,
/// 20 Operations, 300 Money, 10 Boost.
struct Game {
    snapshot: Value,
    odds: Option<Value>,
    screen: Option<Value>,
}

impl Game {
    fn new() -> Self {
        let mut snapshot: Value = serde_json::from_str(SNAPSHOT).expect("JSON");
        let mut odds: Value = serde_json::from_str(ODDS).expect("JSON");
        let own = snapshot["councilors"][0].clone();
        let council = [AMARA, BO, CY].map(|(id, name)| {
            let mut c = own.clone();
            c["id"] = json!(id);
            c["name"] = json!(name);
            c["missions"] = json!(["Control Nation", "Advise", "Purge"]);
            c["unknown"] = json!([]);
            c
        });
        snapshot["councilors"] = json!(council);
        snapshot["factions"][0]["resources"] =
            json!({"Influence": 100.0, "Operations": 20.0, "Money": 300.0, "Boost": 10.0});
        odds["complete"] = json!(true);
        odds["entries"] = json!([]);
        odds["not_computed"] = json!([]);
        odds["skipped_missions"] = json!([]);
        let mut game = Self {
            snapshot,
            odds: Some(odds),
            screen: None,
        };
        for councilor in [AMARA, BO, CY] {
            game.odds(councilor, "Advise", SOUTH_KOREA, &[(10.0, 1.0)]);
            game.odds(
                councilor,
                "GainInfluence",
                NORTH_KOREA,
                &[(0.0, 0.2), (8.0, 0.4), (64.0, 0.8)],
            );
            game.odds(
                councilor,
                "GainInfluence",
                SOUTH_KOREA,
                &[(0.0, 0.3), (8.0, 0.5)],
            );
        }
        game
    }

    fn odds(
        &mut self,
        councilor: (i64, &str),
        mission: &str,
        target: (i64, &str),
        chances: &[(f64, f64)],
    ) {
        let chances: Vec<Value> = chances
            .iter()
            .map(|(spend, chance)| json!({"spend": spend, "chance": chance}))
            .collect();
        let entry = json!({
            "councilor": {"id": councilor.0, "name": councilor.1},
            "mission": mission,
            "mission_name": if mission == "GainInfluence" { "Control Nation" } else { mission },
            "target": {"id": target.0, "name": target.1},
            "certain": mission == "Advise",
            "resource": "Influence",
            "chances": chances,
        });
        let odds = self.odds.as_mut().expect("odds");
        odds["entries"].as_array_mut().expect("a list").push(entry);
    }

    fn assigned(mut self, councilor: usize, mission: &str, target: &str) -> Self {
        self.snapshot["councilors"][councilor]["current_mission"] = json!(mission);
        self.snapshot["councilors"][councilor]["mission_target"] = json!(target);
        self
    }

    /// On the target that the snapshot has.
    fn on_screen(self, councilor: (i64, &str), mission: (&str, &str), spend: f64) -> Self {
        let council = self.snapshot["councilors"].as_array().expect("a list");
        let record = council.iter().find(|c| c["id"] == councilor.0);
        let target = record.expect("a councilor")["mission_target"].clone();
        self.on_screen_at(councilor, mission, target, spend)
    }

    fn on_screen_at(
        mut self,
        councilor: (i64, &str),
        mission: (&str, &str),
        target: Value,
        spend: f64,
    ) -> Self {
        let target = target.as_str().map(|name| {
            json!({"kind": "nation", "id": 1, "name": name, "data_name": null, "nation": null})
        });
        let mut screen: Value = serde_json::from_str(SCREEN).expect("JSON");
        screen["assigned_missions"] = json!([{
            "councilor": {"id": councilor.0, "name": councilor.1},
            "mission": mission.0,
            "mission_name": mission.1,
            "target": target,
            "resource": "Influence",
            "spend": spend,
        }]);
        self.screen = Some(screen);
        self
    }

    fn try_plan(&self, plan: Value) -> Result<Value, String> {
        let s: Snapshot = serde_json::from_value(self.snapshot.clone()).expect("a snapshot");
        let odds: Option<Odds> = self
            .odds
            .clone()
            .map(|odds| serde_json::from_value(odds).expect("odds"));
        let screen: Option<Screen> = self
            .screen
            .clone()
            .map(|screen| serde_json::from_value(screen).expect("a screen"));
        let mission = |name: &str| match name {
            "Advise" => Ok(json!({
                "dataName": "Advise", "friendlyName": "Advise",
                "cost": {"resourceType": "Influence", "value": 10.0},
            })),
            "Purge" => Ok(json!({
                "dataName": "Purge", "friendlyName": "Purge",
                "cost": {"resourceType": "Influence"},
            })),
            "Control Nation" | "GainInfluence" => Ok(json!({
                "dataName": "GainInfluence", "friendlyName": "Control Nation",
                "cost": {"resourceType": "Influence"},
            })),
            _ => Err("There is no such mission.".to_string()),
        };
        let module = |_: &str| Ok(json!({"missionControl": -2.0}));
        let rules = Rules {
            mission: &mission,
            module: &module,
        };
        check_plan(
            &s,
            odds.as_ref().ok_or("The file is not there.".to_string()),
            screen.as_ref(),
            plan.as_object().expect("an object"),
            &rules,
        )
    }

    fn plan(&self, plan: Value) -> Value {
        self.try_plan(plan).expect("an answer")
    }
}

fn mission(councilor: &str, mission: &str, target: &str, spend: f64) -> Value {
    json!({"councilor": councilor, "mission": mission, "target": target, "spend": spend})
}

fn texts(answer: &Value, field: &str) -> Vec<String> {
    let list = answer[field].as_array().cloned().unwrap_or_default();
    let texts = list.iter().map(|x| x.as_str().expect("a text").to_string());
    texts.collect()
}

#[track_caller]
fn one_problem(answer: &Value, part: &str) {
    let problems = texts(answer, "problems");
    assert_eq!(problems.len(), 1, "{problems:#?}");
    assert!(problems[0].contains(part), "{}", problems[0]);
}

#[track_caller]
fn not_checked(answer: &Value, part: &str) {
    let lines = answer
        .get("not_checked")
        .map(|_| texts(answer, "not_checked"));
    let lines = lines.unwrap_or_default();
    assert!(
        lines.iter().any(|x| x.contains(part)),
        "{part:?} is not in {lines:#?}"
    );
    let result = answer["result"].as_str().expect("a text");
    assert_ne!(result, "No problem found.");
}

#[test]
fn adds_up_every_part_of_the_plan() {
    let answer = Game::new().plan(json!({
        "missions": [
            mission("Amara", "Advise", "South Korea", 10.0),
            mission("Bo", "Control Nation", "South Korea", 8.0),
        ],
        "launches": [{"kind": "outpost", "body": "Luna", "site": "Peary Crater"}],
        "investments": [{"nation": "South Korea", "priority": "Economy", "amount": 2}],
    }));
    let resources = &answer["resources"];
    // 10 + 8, and twice 11.2.
    assert_eq!(resources["Influence"]["cost"], 40.4, "{answer:#}");
    assert_eq!(resources["Influence"]["left"], 59.6);
    assert_eq!(
        resources["Influence"]["cost_of"],
        json!({"missions": 18.0, "investments": 22.4})
    );
    // 21.4 and twice 64.4.
    assert_eq!(resources["Money"]["cost"], 150.2);
    assert_eq!(resources["Boost"]["left"], 4.8);
    assert_eq!(answer["problems"], json!([]));
    assert_eq!(answer["mission_control"]["free_after"], 4.0);
    assert_eq!(answer["councilors_without_mission"], json!(["Cy Marsh"]));
    assert_eq!(answer["result"], "No problem found.", "{answer:#}");
}

fn with_free(free: Value) -> Game {
    let mut game = Game::new();
    let site = &mut game.snapshot["space_bodies"][0]["sites"][1];
    site["free"] = free;
    site["unknown"] = json!([]);
    game
}

#[test]
fn a_taken_site_is_a_problem_and_nothing_is_said_of_the_base() {
    let mut game = with_free(json!(false));
    let site = &mut game.snapshot["space_bodies"][0]["sites"][1];
    site.as_object_mut().expect("a site").remove("outpost");
    let launch = json!({"kind": "outpost", "body": "Luna", "site": "Peary Crater"});
    let answer = game.plan(json!({"launches": launch}));
    one_problem(&answer, "Peary Crater is taken");
    one_problem(&answer, "you know nothing else about");
    assert_eq!(answer["resources"], json!({}));
}

#[test]
fn a_site_that_may_be_taken_is_not_checked() {
    let launch = json!({"kind": "outpost", "body": "Luna", "site": "Peary Crater"});
    let answer = with_free(Value::Null).plan(json!({"launches": launch}));
    not_checked(&answer, "Whether the site is free is not known");
}

#[test]
fn missions_that_each_can_be_paid_can_be_too_much_together() {
    let answer = Game::new().plan(json!({"missions": [
        mission("Amara", "Control Nation", "North Korea", 64.0),
        mission("Bo", "Control Nation", "North Korea", 64.0),
    ]}));
    let first = &texts(&answer, "problems")[0];
    assert!(
        first.starts_with("Cannot pay: 128 Influence is needed, and 100 is there."),
        "{first}"
    );
    assert!(
        first.contains("Enough at the present income: 2027-"),
        "{first}"
    );
    assert_eq!(answer["resources"]["Influence"]["left"], -28.0);
}

#[test]
fn a_councilor_has_one_mission() {
    let answer = Game::new().plan(json!({"missions": [
        mission("Amara", "Advise", "South Korea", 10.0),
        mission("6001", "Control Nation", "South Korea", 8.0),
    ]}));
    one_problem(&answer, "Amara Okafor already has a mission in this plan");
    assert_eq!(answer["resources"]["Influence"]["cost"], 10.0);
}

#[test]
fn a_wrong_name_is_a_problem_of_its_item_only() {
    let answer = Game::new().plan(json!({
        "missions": [
            mission("Nobody", "Advise", "South Korea", 10.0),
            mission("Bo", "Advise", "South Korea", 10.0),
        ],
        "launches": [{"kind": "probe", "body": "Vulcan"}],
        "investments": [{"nation": "Atlantis", "priority": "Economy", "amount": 1}],
        "orgs": [{"org": "No Such Org", "councilor": "Bo"}],
    }));
    let problems = texts(&answer, "problems");
    assert_eq!(problems.len(), 4, "{problems:#?}");
    for item in ["missions[0]", "launches[0]", "investments[0]", "orgs[0]"] {
        assert!(problems.iter().any(|p| p.contains(item)), "{problems:#?}");
    }
    assert_eq!(answer["resources"]["Influence"]["cost"], 10.0);
}

#[test]
fn a_mission_that_the_councilor_lacks_is_a_problem() {
    let mut game = Game::new();
    game.snapshot["councilors"][1]["missions"] = json!(["Advise"]);
    let answer = game.plan(json!({"missions": [mission("Bo", "Purge", "North Korea", 8.0)]}));
    one_problem(&answer, "do not have this mission");
}

#[test]
fn a_target_is_ruled_out_only_by_odds_that_are_whole() {
    let mut game = Game::new();
    let plan = json!({"missions": [mission("Bo", "Purge", "North Korea", 8.0)]});
    one_problem(&game.plan(plan.clone()), "Purge");

    let odds = game.odds.as_mut().expect("odds");
    odds["complete"] = json!(false);
    odds["not_computed"] = json!([{
        "councilor": {"id": BO.0, "name": BO.1}, "mission": "Purge", "mission_name": "Purge",
        "spend_level": "zero", "targets_missing": 3,
    }]);
    let answer = game.plan(plan);
    assert_eq!(answer["problems"], json!([]), "{answer:#}");
    assert!(texts(&answer, "not_checked")[0].contains("target and chance"));
    assert_eq!(answer["resources"]["Influence"]["cost"], 8.0);
}

#[test]
fn without_odds_costs_and_double_use_are_still_checked() {
    let mut game = Game::new();
    game.odds = None;
    let answer = game.plan(json!({"missions": [
        mission("Amara", "Advise", "South Korea", 0.0),
        mission("Amara", "Purge", "North Korea", 8.0),
        mission("Bo", "Purge", "North Korea", 8.0),
    ]}));
    one_problem(&answer, "already has a mission");
    let not_checked = texts(&answer, "not_checked");
    assert!(
        not_checked[0].contains("there are no odds. The file is not there."),
        "{not_checked:#?}"
    );
    // The fixed 10 of Advise from the rules, not the 0 of the plan.
    assert_eq!(answer["resources"]["Influence"]["cost"], 18.0);
}

#[test]
fn odds_of_another_load_are_not_used() {
    let mut game = Game::new();
    game.odds.as_mut().expect("odds")["session"] = json!("another");
    let answer = game.plan(json!({"missions": [mission("Bo", "Advise", "South Korea", 10.0)]}));
    assert!(texts(&answer, "not_checked")[0].contains("another load"));
}

#[test]
fn a_spend_must_be_a_step_of_the_odds() {
    let game = Game::new();
    let answer =
        game.plan(json!({"missions": [mission("Bo", "Control Nation", "South Korea", 9.0)]}));
    one_problem(&answer, "9 is not a step in the odds. They have 0, 8");
}

#[test]
fn a_kept_mission_counts_for_control_points_but_its_cost_does_not() {
    let game = Game::new().assigned(1, "Control Nation", "South Korea");
    let answer = game.plan(json!({"missions": [mission("Amara", "Advise", "South Korea", 10.0)]}));
    assert_eq!(answer["kept_missions"][0]["councilor"], "Bo Lind");
    assert_eq!(answer["resources"]["Influence"]["cost"], 10.0, "{answer:#}");
    // 36.46 now and 18.23 for the point.
    let use_after = answer["control_points"]["use_after_success"].as_f64();
    assert!(
        (use_after.expect("a number") - 54.69).abs() < 0.02,
        "{answer:#}"
    );
    assert!(
        answer["stock_note"]
            .as_str()
            .expect("a text")
            .contains("already")
    );
}

#[test]
fn replacing_a_mission_returns_what_the_screen_says_it_took() {
    let game = Game::new()
        .assigned(1, "Control Nation", "North Korea")
        .on_screen(BO, ("GainInfluence", "Control Nation"), 64.0);
    let answer = game.plan(json!({"missions": [mission("Bo", "Advise", "South Korea", 10.0)]}));
    let influence = &answer["resources"]["Influence"];
    assert_eq!(influence["returned_by_replacing"], 64.0, "{answer:#}");
    assert_eq!(influence["left"], 154.0);
    assert_eq!(
        answer["missions"][0]["replaces"],
        "Control Nation, North Korea"
    );
}

#[test]
fn a_return_that_is_not_known_is_named() {
    let game = Game::new().assigned(1, "Control Nation", "North Korea");
    let answer = game.plan(json!({"missions": [mission("Bo", "Advise", "South Korea", 10.0)]}));
    assert_eq!(answer["resources"]["Influence"]["left"], 90.0);
    let not_checked = texts(&answer, "not_checked");
    assert!(
        not_checked[0].contains("Bo Lind gets back"),
        "{not_checked:#?}"
    );
}

#[test]
fn the_mission_that_a_councilor_already_has_is_not_paid_twice() {
    let game = Game::new().assigned(1, "Advise", "South Korea");
    let answer = game.plan(json!({"missions": [mission("Bo", "Advise", "South Korea", 10.0)]}));
    assert_eq!(
        answer["missions"][0]["already_assigned"], true,
        "{answer:#}"
    );
    assert_eq!(answer["resources"], json!({}));
}

#[test]
fn a_screen_of_another_moment_is_named() {
    let game = Game::new().on_screen(BO, ("Advise", "Advise"), 10.0);
    let answer = game.plan(json!({"missions": [mission("Amara", "Advise", "South Korea", 10.0)]}));
    let not_checked = texts(&answer, "not_checked");
    assert!(not_checked[0].contains("Ask again"), "{not_checked:#?}");
}

#[test]
fn two_missions_on_one_target_are_a_problem_only_if_the_second_can_gain_nothing() {
    let mut game = Game::new();
    for councilor in [AMARA, BO] {
        game.odds(councilor, "Defend Interests", SOUTH_KOREA, &[(8.0, 1.0)]);
    }
    let both = |mission_name: &str, target: &str| {
        game.plan(json!({"missions": [
            mission("Amara", mission_name, target, 8.0),
            mission("Bo", mission_name, target, 8.0),
        ]}))
    };
    one_problem(
        &both("Defend Interests", "South Korea"),
        "the second may gain nothing",
    );
    // One point is free in South Korea.
    one_problem(
        &both("Control Nation", "South Korea"),
        "only 1 control point(s)",
    );
}

#[test]
fn use_above_capacity_is_a_problem_with_its_price() {
    let mut game = Game::new();
    game.snapshot["factions"][0]["control_point_capacity"] = json!(40.0);
    let answer =
        game.plan(json!({"missions": [mission("Bo", "Control Nation", "South Korea", 8.0)]}));
    assert_eq!(texts(&answer, "problems").len(), 1, "{answer:#}");
    let points = &answer["control_points"];
    assert_eq!(points["total_influence_lost_a_month_now"], 0.0);
    // (36.46 + 18.23 - 40)² / 12.
    let lost = points["total_influence_lost_a_month_after_success"].as_f64();
    assert!((lost.expect("a number") - 17.98).abs() < 0.02, "{points:#}");
}

#[test]
fn an_excess_that_the_plan_does_not_cause_is_not_its_problem() {
    let mut game = Game::new();
    game.snapshot["factions"][0]["control_point_capacity"] = json!(30.0);
    let answer = game.plan(json!({"missions": [mission("Bo", "Advise", "South Korea", 10.0)]}));
    assert_eq!(answer["problems"], json!([]), "{answer:#}");
    assert_eq!(
        answer["control_points"]["total_influence_lost_a_month_now"], 3.48,
        "{answer:#}"
    );
}

#[test]
fn launches_need_mission_control() {
    let mut game = Game::new();
    game.snapshot["factions"][0]["mission_control_used"] = json!(17.0);
    let answer = game.plan(json!({"launches": [
        {"kind": "outpost", "body": "the Moon", "site": "Peary Crater"},
        {"kind": "platform", "body": "Luna"},
    ]}));
    one_problem(&answer, "the launches need 4, and 3 of 20 is free");
    assert_eq!(answer["resources"]["Boost"]["cost"], 8.3);
}

#[test]
fn a_launch_that_is_not_possible_says_why() {
    let game = Game::new();
    for (launch, why) in [
        (
            json!({"kind": "outpost", "body": "Luna", "site": "Tycho Crater"}),
            "Tycho Station already stands on Tycho Crater",
        ),
        (
            json!({"kind": "outpost", "body": "Mars"}),
            "your own finished survey first",
        ),
        (json!({"kind": "probe", "body": "Luna"}), "already surveyed"),
        (json!({"kind": "probe", "body": "Titan"}), "is not known"),
        (
            json!({"kind": "outpost", "body": "Luna", "site": "Nowhere"}),
            "Peary Crater",
        ),
    ] {
        let answer = game.plan(json!({"launches": launch}));
        one_problem(&answer, why);
        assert_eq!(answer["resources"], json!({}));
    }
}

#[test]
fn a_site_is_taken_once() {
    let outpost = json!({"kind": "outpost", "body": "Luna", "site": "Peary Crater"});
    let answer = Game::new().plan(json!({"launches": [outpost, outpost]}));
    one_problem(&answer, "already has this launch");
    assert_eq!(answer["resources"]["Boost"]["cost"], 5.2);
}

#[test]
fn a_price_that_is_for_another_site_is_marked() {
    let mut game = Game::new();
    let site = &mut game.snapshot["space_bodies"][0]["sites"][1];
    site.as_object_mut().expect("a site").remove("outpost");
    let answer = game
        .plan(json!({"launches": [{"kind": "outpost", "body": "Luna", "site": "Peary Crater"}]}));
    not_checked(&answer, "That of Peary Crater is not known");
    not_checked(&answer, "Count with at least this much");
}

#[test]
fn an_investment_has_the_limit_of_its_nation() {
    let game = Game::new();
    let invest = |priority: &str, amount: f64| json!({"nation": "South Korea", "priority": priority, "amount": amount});
    let answer = game.plan(json!({"investments": [invest("Oppression", 1.0)]}));
    one_problem(&answer, "only 0 can be bought now");
    let answer = game.plan(json!({"investments": [invest("Spoils", 1.0)]}));
    one_problem(&answer, "It has Economy, Oppression");

    let mut game = Game::new();
    game.snapshot["nations"][1]["direct_investment"][0]["can_buy"] = json!(200);
    let answer =
        game.plan(json!({"investments": [invest("Economy", 60.0), invest("Economy", 60.0)]}));
    let problems = texts(&answer, "problems");
    assert!(
        problems
            .iter()
            .any(|p| p.contains("buys 120 in this nation, and 83 is left")),
        "{problems:#?}"
    );
}

#[test]
fn an_investment_without_a_known_price_is_not_checked() {
    let answer = Game::new().plan(
        json!({"investments": {"nation": "North Korea", "priority": "Economy", "amount": 1}}),
    );
    assert_eq!(answer["problems"], json!([]));
    assert!(texts(&answer, "not_checked")[0].contains("the price"));
}

#[test]
fn an_org_goes_to_one_who_can_take_it() {
    let game = Game::new();
    let org = |councilor: &str| json!({"orgs": [{"org": "Lakeside", "councilor": councilor}]});
    let answer = game.plan(org("Amara"));
    assert_eq!(answer["problems"], json!([]), "{answer:#}");
    assert_eq!(answer["resources"]["Money"]["left"], 60.0);
    assert_eq!(answer["control_points"]["capacity_from_orgs"], 3.0);
    one_problem(&game.plan(org("Bo")), "These can: Amara Okafor");
}

#[test]
fn an_org_of_the_plan_can_bring_the_mission() {
    let mut game = Game::new();
    game.snapshot["councilors"][1]["missions"] = json!(["Advise"]);
    game.snapshot["orgs"][0]["missions"] = json!(["Purge"]);
    game.snapshot["orgs"][0]["can_take"] = json!([{"id": BO.0, "name": BO.1}]);
    let answer = game.plan(json!({
        "missions": [mission("Bo", "Purge", "North Korea", 8.0)],
        "orgs": [{"org": "Lakeside", "councilor": "Bo"}],
    }));
    assert_eq!(answer["problems"], json!([]), "{answer:#}");
    let not_checked = texts(&answer, "not_checked");
    assert!(
        not_checked.iter().any(|x| x.contains("only Lakeside")),
        "{not_checked:#?}"
    );
}

#[test]
fn a_stock_that_is_not_known_is_not_taken_as_zero() {
    let mut game = Game::new();
    game.snapshot["factions"][0]["unknown"] = json!(["resources.Influence"]);
    let answer = game.plan(json!({"missions": [mission("Bo", "Advise", "South Korea", 10.0)]}));
    assert_eq!(answer["problems"], json!([]));
    assert!(texts(&answer, "not_checked")[0].contains("the stock is not known"));
}

#[test]
fn a_return_without_a_cost_asks_nothing_of_a_stock_that_is_not_known() {
    let mut game = Game::new()
        .assigned(1, "Control Nation", "North Korea")
        .on_screen(BO, ("GainInfluence", "Control Nation"), 64.0);
    game.snapshot["factions"][0]["unknown"] = json!(["resources.Influence"]);
    let answer =
        game.plan(json!({"missions": [mission("Bo", "Control Nation", "South Korea", 0.0)]}));
    assert!(
        !answer.to_string().contains("Whether you can pay 0"),
        "{answer:#}"
    );
}

#[test]
fn outside_the_phase_missions_cannot_be_assigned() {
    let mut game = Game::new();
    game.snapshot["mission_phase_active"] = json!(false);
    let answer = game.plan(json!({"missions": [mission("Bo", "Advise", "South Korea", 10.0)]}));
    assert!(answer["phase_warning"].as_str().is_some(), "{answer:#}");
}

#[test]
fn a_plan_that_cannot_be_read_says_where() {
    let game = Game::new();
    let error = game
        .try_plan(json!({"missions": [{"councilor": "Bo", "target": "x"}]}))
        .expect_err("an error");
    assert!(
        error.contains("missions[0]") && error.contains("For example"),
        "{error}"
    );
    let error = game
        .try_plan(json!({"missions": []}))
        .expect_err("an error");
    assert!(error.contains("empty"), "{error}");
}

#[test]
fn a_kept_contested_mission_is_paid_again_only_with_another_spend() {
    let game = Game::new()
        .assigned(1, "Control Nation", "South Korea")
        .on_screen(BO, ("GainInfluence", "Control Nation"), 8.0);
    let with = |spend: f64| {
        game.plan(json!({"missions": [mission("Bo", "Control Nation", "South Korea", spend)]}))
    };
    let same = with(8.0);
    assert_eq!(
        same["missions"][0]["already_paid"], "8 Influence",
        "{same:#}"
    );
    assert_eq!(same["resources"], json!({}));
    let less = with(0.0);
    assert_eq!(less["resources"]["Influence"]["returned_by_replacing"], 8.0);
    assert_eq!(less["resources"]["Influence"]["left"], 108.0);
}

#[test]
fn a_screen_with_another_mission_does_not_say_what_is_returned() {
    let game = Game::new()
        .assigned(1, "Control Nation", "North Korea")
        .on_screen(BO, ("Purge", "Purge"), 64.0);
    let answer = game.plan(json!({"missions": [mission("Bo", "Advise", "South Korea", 10.0)]}));
    assert_eq!(answer["resources"]["Influence"]["left"], 90.0, "{answer:#}");
}

#[test]
fn an_excess_by_a_mission_that_only_stays_is_not_a_problem_of_the_plan() {
    let mut game = Game::new()
        .assigned(1, "Control Nation", "South Korea")
        .on_screen(BO, ("GainInfluence", "Control Nation"), 8.0);
    game.snapshot["factions"][0]["control_point_capacity"] = json!(40.0);
    let plan = json!({"missions": [mission("Bo", "Control Nation", "South Korea", 8.0)]});
    let answer = game.plan(plan);
    assert_eq!(answer["problems"], json!([]), "{answer:#}");
    assert!(answer["control_points"]["control_point_warning"].is_string());
}

#[test]
fn two_can_take_two_free_points_of_one_nation() {
    let mut game = Game::new();
    game.snapshot["nations"][1]["control_points"][0]["faction"] = Value::Null;
    let answer = game.plan(json!({"missions": [
        mission("Amara", "Control Nation", "South Korea", 8.0),
        mission("Bo", "Control Nation", "South Korea", 8.0),
    ]}));
    assert_eq!(answer["problems"], json!([]), "{answer:#}");
}

/// The snapshot says "Berlin", the odds and the screen "Berlin, Germany".
#[test]
fn a_region_is_the_same_with_and_without_its_nation() {
    const SURVEIL: &str = "Surveil Location";
    const BERLIN: (i64, &str) = (1430, "Berlin, Germany");
    let game = |stays: bool| {
        let mut game = Game::new();
        for councilor in [AMARA, BO] {
            game.odds(councilor, SURVEIL, BERLIN, &[(0.0, 1.0)]);
        }
        let game = game.assigned(1, SURVEIL, "Berlin");
        let target = json!(BERLIN.1);
        if stays {
            game.on_screen_at(BO, (SURVEIL, SURVEIL), target, 0.0)
        } else {
            game
        }
    };
    let plan = |who: &str| json!({"missions": [mission(who, SURVEIL, "Berlin, Germany", 0.0)]});
    one_problem(
        &game(false).plan(plan("Amara")),
        "the second may gain nothing",
    );
    let kept = game(true).plan(plan("Bo"));
    assert_eq!(kept["missions"][0]["already_assigned"], true, "{kept:#}");
    // And the screen is then no newer than the snapshot.
    assert!(
        !kept["not_checked"].to_string().contains("Ask again"),
        "{kept:#}"
    );
}

/// The screen can already have another target than the snapshot, with another price.
#[test]
fn a_return_for_another_target_is_not_known() {
    let mut game = Game::new();
    game.odds(
        BO,
        "Public Campaign",
        SOUTH_KOREA,
        &[(0.0, 0.5), (160.0, 0.9)],
    );
    game.odds(
        BO,
        "Public Campaign",
        NORTH_KOREA,
        &[(0.0, 0.5), (160.0, 0.9)],
    );
    let game = game
        .assigned(1, "Public Campaign", "South Korea")
        .on_screen_at(
            BO,
            ("Public Campaign", "Public Campaign"),
            json!("North Korea"),
            160.0,
        );
    let answer = game.plan(json!({"missions": [mission("Bo", "Advise", "South Korea", 10.0)]}));
    not_checked(&answer, "Bo Lind gets back");
    not_checked(&answer, "Ask again");
    assert!(answer["resources"].get("Money").is_none(), "{answer:#}");
}

#[test]
fn a_launch_without_an_exact_price_is_not_checked() {
    let plan = |launch: Value| Game::new().plan(json!({"launches": launch}));
    for launch in [
        json!({"kind": "platform", "body": "Luna"}),
        json!({"kind": "outpost", "body": "Luna"}),
    ] {
        not_checked(&plan(launch), "Count with at least this much");
    }
    let exact = plan(json!({"kind": "outpost", "body": "Luna", "site": "Peary Crater"}));
    assert!(
        !exact["not_checked"]
            .to_string()
            .contains("at least this much"),
        "{exact:#}"
    );
    for launch in [
        json!({"kind": "outpost", "body": "Luna"}),
        json!({"kind": "outpost", "body": "Luna", "site": "Peary Crater"}),
    ] {
        let answer = with_free(Value::Null).plan(json!({"launches": launch}));
        not_checked(&answer, "Whether the site is free");
    }
}

#[test]
fn two_investments_in_one_priority_are_added_up() {
    let mut game = Game::new();
    game.snapshot["nations"][1]["direct_investment"][0]["can_buy"] = json!(3);
    let economy =
        |amount: f64| json!({"nation": "South Korea", "priority": "Economy", "amount": amount});
    let answer = game.plan(json!({"investments": [economy(2.0), economy(2.0)]}));
    one_problem(&answer, "buys 4 for Economy here, and only 3 can be bought");
    let answer = game.plan(json!({"investments": [economy(1.5)]}));
    one_problem(&answer, "whole");
    assert_eq!(answer["resources"], json!({}));
}

#[test]
fn an_org_that_nobody_is_known_to_take_is_not_checked() {
    let mut game = Game::new();
    game.snapshot["orgs"][0]["can_take"] = Value::Null;
    game.snapshot["orgs"][0]["attributes"] = json!({});
    let answer = game.plan(json!({"orgs": [{"org": "Lakeside", "councilor": "Bo"}]}));
    not_checked(&answer, "whether Bo Lind can take it");
}

#[test]
fn a_spend_that_is_no_number_is_refused() {
    for spend in ["inf", "NaN", "-inf"] {
        let mut item = mission("Bo", "Control Nation", "South Korea", 8.0);
        item["spend"] = json!(spend);
        let error = Game::new().try_plan(json!({"missions": [item]}));
        assert!(error.is_err_and(|e| e.contains("spend")), "{spend}");
    }
}

#[test]
fn a_name_that_fits_many_lists_only_some() {
    let mut game = Game::new();
    let nation = game.snapshot["nations"][1].clone();
    let nations = game.snapshot["nations"].as_array_mut().expect("a list");
    for i in 0..30 {
        let mut n = nation.clone();
        n["id"] = json!(8000 + i);
        n["name"] = json!(format!("Island {i}"));
        nations.push(n);
        game.odds.as_mut().expect("odds")["entries"].as_array_mut().expect("a list").push(json!({
            "councilor": {"id": BO.0, "name": BO.1}, "mission": "Purge", "mission_name": "Purge",
            "target": {"id": 8000 + i, "name": format!("Island {i}")}, "certain": false,
            "resource": "Influence", "chances": [{"spend": 0.0, "chance": 0.5}],
        }));
    }
    let answer = game.plan(json!({
        "missions": [mission("Bo", "Purge", "Island", 0.0)],
        "investments": [{"nation": "Island", "priority": "Economy", "amount": 1}],
    }));
    for problem in texts(&answer, "problems") {
        assert!(problem.contains("and 22 more"), "{problem}");
        assert!(problem.matches("Island ").count() <= 9, "{problem}");
    }
    assert_eq!(texts(&answer, "problems").len(), 2);
}

/// The screen shows 1,200 for anything from 1,150 to 1,250.
#[test]
fn a_rest_smaller_than_the_rounding_of_large_prices_is_not_checked() {
    let mut game = Game::new();
    game.snapshot["nations"][1]["direct_investment"][0]["cost"] = json!({"Money": 1200.0});
    let with = |game: &mut Game, money: f64| {
        game.snapshot["factions"][0]["resources"]["Money"] = json!(money);
        game.plan(json!({"investments": [
            {"nation": "South Korea", "priority": "Economy", "amount": 2}]}))
    };
    for money in [2410.0, 2390.0] {
        let answer = with(&mut game, money);
        assert_eq!(answer["problems"], json!([]), "{answer:#}");
        not_checked(&answer, "Whether the Money is enough");
    }
    assert_eq!(with(&mut game, 2900.0)["result"], "No problem found.");
    one_problem(&with(&mut game, 2000.0), "Cannot pay");
}

#[test]
fn odds_of_another_date_and_a_closed_phase_are_not_a_clean_result() {
    let plan = json!({"missions": [mission("Bo", "Advise", "South Korea", 10.0)]});
    assert_eq!(
        Game::new().plan(plan.clone())["result"],
        "No problem found."
    );
    let mut game = Game::new();
    game.odds.as_mut().expect("odds")["game_date"] = json!("2027-01-01");
    let answer = game.plan(plan.clone());
    not_checked(&answer, "These odds are dated");
    let result = answer["result"].as_str().expect("a text");
    assert!(
        result.starts_with("No problem found in what could be checked"),
        "{result}"
    );
    assert!(result.contains('1'), "{result}");
    let mut game = Game::new();
    game.snapshot["mission_phase_active"] = json!(false);
    not_checked(&game.plan(plan), "No mission phase is open");
}

#[test]
fn a_mission_without_odds_and_spend_says_that_nothing_is_spent() {
    let mut game = Game::new();
    game.odds = None;
    let mut item = mission("Bo", "Purge", "North Korea", 0.0);
    item.as_object_mut().expect("an item").remove("spend");
    let answer = game.plan(json!({"missions": [item]}));
    let note = answer["missions"][0]["spend_note"].as_str();
    assert!(
        note.is_some_and(|n| n.contains("nothing is spent")),
        "{answer:#}"
    );
}

#[test]
fn a_purge_on_the_players_own_point_gains_no_point() {
    let mut game = Game::new();
    // Above it already, so that only a gain would be a problem of the plan.
    game.snapshot["factions"][0]["control_point_capacity"] = json!(5.0);
    // The first point of South Korea is a rival's, the executive the player's.
    let points = &game.snapshot["nations"][1]["control_points"];
    let mine = points
        .as_array()
        .expect("a list")
        .iter()
        .position(|p| p["faction"]["id"] == 4001);
    let kind = points[mine.expect("a point")]["type"]
        .as_str()
        .expect("a type")
        .to_string();
    let target = (9001, format!("South Korea ({kind})"));
    game.odds(BO, "Purge", (target.0, &target.1), &[(8.0, 0.9)]);
    let answer = game.plan(json!({"missions": [mission("Bo", "Purge", &target.1, 8.0)]}));
    let points = &answer["control_points"];
    assert_eq!(points["use_now"], points["use_after_success"], "{answer:#}");
    assert!(
        !answer["problems"].to_string().contains("capacity"),
        "{answer:#}"
    );
}

/// The game counts a second adviser half, and each campaign moves opinion again.
#[test]
fn a_second_adviser_or_campaign_is_a_note_and_no_problem() {
    let mut game = Game::new();
    for councilor in [AMARA, BO] {
        game.odds(councilor, "Propaganda", SOUTH_KOREA, &[(0.0, 0.7)]);
    }
    for (name, spend, part) in [
        ("Advise", 10.0, "half"),
        ("Propaganda", 0.0, "moves opinion again"),
    ] {
        let answer = game.plan(json!({"missions": [
            mission("Amara", name, "South Korea", spend),
            mission("Bo", name, "South Korea", spend),
        ]}));
        assert_eq!(answer["problems"], json!([]), "{answer:#}");
        let notes = answer["notes"].to_string();
        assert!(
            notes.contains(part) && notes.contains("Amara Okafor and Bo Lind"),
            "{notes}"
        );
    }
}

/// The snapshot lacks the spend, so a new one on the same target stays unseen: the stock can be
/// from before it.
#[test]
fn a_chosen_spend_that_must_pay_for_the_plan_is_not_checked() {
    let plan = |stock: f64, assigned: &str, data_name: &str| {
        let mut game = Game::new().assigned(1, assigned, "North Korea").on_screen(
            BO,
            (data_name, assigned),
            64.0,
        );
        game.snapshot["factions"][0]["resources"]["Influence"] = json!(stock);
        // Without odds, only the rules tell that a cost is fixed.
        game.odds = None;
        game.plan(json!({"missions": [mission("Bo", "Purge", "South Korea", 50.0)]}))
    };
    let text = "Whether the Influence is enough: ";
    let answer = plan(20.0, "Control Nation", "GainInfluence");
    assert_eq!(answer["problems"], json!([]), "{answer:#}");
    not_checked(&answer, text);
    not_checked(&answer, "64");
    for enough in [
        plan(50.0, "Control Nation", "GainInfluence"),
        plan(20.0, "Advise", "Advise"),
    ] {
        assert!(
            !enough["not_checked"].to_string().contains(text),
            "{enough:#}"
        );
    }
}

#[test]
fn what_is_not_checked_starts_with_the_resources_and_ends_with_the_standing_lines() {
    let mut game = Game::new();
    game.snapshot["factions"][0]["resources"]
        .as_object_mut()
        .expect("stocks")
        .remove("Boost");
    game.snapshot["orgs"][0]["can_take"] = Value::Null;
    game.snapshot["space_bodies"][0]["sites"][1]["free"] = Value::Null;
    let answer = game.plan(json!({
        "launches": {"kind": "outpost", "body": "Luna", "site": "Peary Crater"},
        "orgs": [{"org": "Lakeside", "councilor": "Bo"}],
    }));
    let lines = texts(&answer, "not_checked");
    assert!(
        lines[0].contains("Boost: the stock is not known"),
        "{lines:#?}"
    );
    assert!(
        lines.last().is_some_and(|x| x.contains(OUTPOST_NOTE)),
        "{lines:#?}"
    );
    assert!(lines.len() > 2, "{lines:#?}");
}

#[test]
fn with_problems_the_result_counts_what_is_open_too() {
    let mut game = Game::new();
    game.snapshot["factions"][0]["resources"]["Boost"] = json!(0.0);
    game.snapshot["space_bodies"][0]["sites"][1]["free"] = Value::Null;
    let launch = json!({"kind": "outpost", "body": "Luna", "site": "Peary Crater"});
    let answer = game.plan(json!({"launches": launch}));
    let count = texts(&answer, "problems").len();
    let open = texts(&answer, "not_checked").len();
    let result = answer["result"].as_str().expect("a text");
    assert!(
        result.starts_with(&format!("{count} problem(s)")),
        "{result}"
    );
    assert!(
        result.contains(&format!("{open} thing(s) could not be checked")),
        "{result}"
    );
}

#[test]
fn a_chance_that_is_not_known_has_its_reason() {
    let ask = |stock: f64, spend: f64| {
        let mut game = Game::new();
        game.snapshot["factions"][0]["resources"]["Influence"] = json!(stock);
        game.plan(json!({"missions": [
            mission("Bo", "Control Nation", "South Korea", spend),
        ]}))
    };
    let answer = ask(15.72, 16.0);
    let chance = answer["missions"][0]["chance"].as_str().expect("a reason");
    assert!(
        chance.contains("the spend is above the stock of 15.72 Influence"),
        "{chance}"
    );
    one_problem(&answer, "Cannot pay: 16 Influence is needed");

    let answer = ask(100.0, 16.0);
    let chance = answer["missions"][0]["chance"].as_str().expect("a reason");
    assert!(chance.contains("the odds go up to 8"), "{chance}");
    assert_eq!(answer["problems"], json!([]));
    not_checked(&answer, "the chance at 16 Influence");
}

#[test]
fn the_warning_about_the_capacity_comes_once_with_a_monthly_figure() {
    let mut game = Game::new();
    game.snapshot["factions"][0]["control_point_capacity"] = json!(40.0);
    let plan = json!({"missions": [mission("Bo", "Control Nation", "South Korea", 8.0)]});
    let text = game.plan(plan).to_string();
    assert_eq!(
        text.matches("Above control point capacity").count(),
        1,
        "{text}"
    );
    assert!(text.contains("Influence a month in all"), "{text}");
    assert!(!text.contains("a year in all"), "{text}");
}

#[test]
fn the_plan_s_own_cost_in_influence_stands_beside_the_total() {
    let mut game = Game::new();
    game.snapshot["factions"][0]["control_point_capacity"] = json!(30.0);
    let answer =
        game.plan(json!({"missions": [mission("Bo", "Control Nation", "South Korea", 8.0)]}));
    let points = &answer["control_points"];
    let number = |name: &str| points[name].as_f64().expect("a number");
    let extra = number("extra_influence_lost_a_month");
    let total = number("total_influence_lost_a_month_after_success");
    let now = number("total_influence_lost_a_month_now");
    assert!(
        now > 1.0 && (total - now - extra).abs() < 0.02,
        "{points:#}"
    );
}

#[test]
fn a_spend_above_the_stock_has_its_chance_and_cannot_be_paid() {
    let mut game = Game::new();
    let last = game.odds.as_mut().expect("odds")["entries"]
        .as_array_mut()
        .and_then(|entries| entries.iter_mut().find(|e| e["mission"] == "GainInfluence"))
        .expect("an entry");
    last["chances"] = json!([{"spend": 64.0, "chance": 0.5},
        {"spend": 128.0, "chance": 0.7, "worked_out": true, "above_stock": true}]);
    let name = last["councilor"]["name"]
        .as_str()
        .expect("a name")
        .to_string();
    let target = last["target"]["name"].as_str().expect("a name").to_string();
    let answer = game.plan(json!({"missions": [mission(&name, "Control Nation", &target, 128.0)]}));
    let row = &answer["missions"][0];
    assert_eq!(row["chance"], 0.7, "{answer:#}");
    assert!(
        row["chance_note"]
            .as_str()
            .expect("a note")
            .contains("above the stock")
    );
    assert!(
        texts(&answer, "problems")[0].starts_with("Cannot pay"),
        "{answer:#}"
    );
}

#[test]
fn the_capacity_that_orgs_add_is_counted() {
    let mut game = Game::new();
    game.snapshot["orgs"][0]["can_take"] = json!([{"id": BO.0, "name": BO.1}]);
    let bo = &mut game.snapshot["councilors"][1]["attributes"];
    bo["Administration"] = json!(10.0);
    // Attributes stop at 25.
    bo["Persuasion"] = json!(24.0);
    game.snapshot["factions"][0]["control_point_capacity"] = json!(30.0);
    game.snapshot["factions"][0]["control_point_use"] = json!(31.0);
    let plan = json!({"orgs": [{"org": "Lakeside", "councilor": "Bo"}]});
    let points = game.plan(plan.clone())["control_points"].clone();
    assert_eq!(points["capacity"], 30.0, "{points:#}");
    assert_eq!(points["capacity_from_orgs"], 2.0);
    assert_eq!(points["capacity_with_orgs"], 32.0);
    assert_eq!(points["total_influence_lost_a_month_with_orgs"], 0.0);
    assert!(
        points["orgs_note"]
            .as_str()
            .unwrap()
            .contains("next assignment phase")
    );
    game.snapshot["councilors"][1]["attributes"] = Value::Null;
    not_checked(&game.plan(plan), "control point capacity");
}

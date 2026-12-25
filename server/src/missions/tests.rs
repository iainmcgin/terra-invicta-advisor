use serde_json::json;

use super::report::MOST_CHARACTERS;
use super::request::EXAMPLE;
use super::solve::tests::Random;
use super::*;
use crate::odds::evaluate_mission;

const SNAPSHOT: &str = include_str!("../../../contract/samples/snapshot.json");
const ODDS: &str = include_str!("../../../contract/samples/odds.json");

const AMARA: (i64, &str) = (6001, "Amara Okafor");
const BO: (i64, &str) = (6101, "Bo Lind");
const CY: (i64, &str) = (6102, "Cy Marsh");

const KENYA: (i64, &str) = (5101, "Kenya");
const PERU: (i64, &str) = (5102, "Peru");
const LAOS: (i64, &str) = (5103, "Laos");

/// The samples with invented councilors, odds and stocks.
struct Game {
    snapshot: Value,
    odds: Value,
}

impl Game {
    /// Three councilors, no odds, 100 Influence and 20 Operations.
    fn new() -> Self {
        let mut snapshot: Value = serde_json::from_str(SNAPSHOT).expect("JSON");
        let mut odds: Value = serde_json::from_str(ODDS).expect("JSON");
        let mut own = snapshot["councilors"][0].clone();
        own["missions"] = json!([]);
        own["current_mission"] = Value::Null;
        own["mission_target"] = Value::Null;
        own["unknown"] = json!([]);
        snapshot["councilors"] = [AMARA, BO, CY]
            .iter()
            .map(|(id, name)| {
                let mut c = own.clone();
                c["id"] = json!(id);
                c["name"] = json!(name);
                c
            })
            .collect();
        snapshot["factions"][0]["resources"] = json!({"Influence": 100.0, "Operations": 20.0});
        snapshot["factions"][0]["unknown"] = json!([]);
        odds["complete"] = json!(true);
        for list in ["entries", "not_computed", "skipped_missions"] {
            odds[list] = json!([]);
        }
        Self { snapshot, odds }
    }

    /// Odds for one councilor's mission on one target.
    fn odds(
        mut self,
        councilor: (i64, &str),
        mission: &str,
        target: (i64, &str),
        chances: &[(f64, f64)],
    ) -> Self {
        let resource = match mission {
            "Coup" => json!("Operations"),
            "Surveil" => Value::Null,
            _ => json!("Influence"),
        };
        let fixed = matches!(mission, "Advise" | "Surveil");
        let chances: Vec<Value> = chances
            .iter()
            .map(|(spend, chance)| json!({"spend": spend, "chance": chance}))
            .collect();
        self.list("entries").push(json!({
            "councilor": {"id": councilor.0, "name": councilor.1},
            "mission": mission,
            "mission_name": format!("{mission} Mission"),
            "target": {"id": target.0, "name": target.1},
            "certain": fixed,
            "resource": resource,
            "chances": chances,
        }));
        self
    }

    fn list(&mut self, name: &str) -> &mut Vec<Value> {
        self.odds[name].as_array_mut().expect("a list")
    }

    fn councilor(&mut self, councilor: (i64, &str)) -> &mut Value {
        let all = self.snapshot["councilors"].as_array_mut().expect("a list");
        all.iter_mut()
            .find(|c| c["id"] == councilor.0)
            .expect("one of the three")
    }

    fn assigned(mut self, councilor: (i64, &str), mission: &str, target: &str) -> Self {
        let c = self.councilor(councilor);
        c["current_mission"] = json!(format!("{mission} Mission"));
        c["mission_target"] = json!(target);
        self
    }

    fn influence(mut self, amount: f64) -> Self {
        self.snapshot["factions"][0]["resources"]["Influence"] = json!(amount);
        self
    }

    fn ask(&self, arguments: Value) -> Result<Value, String> {
        let snapshot = serde_json::from_value(self.snapshot.clone()).expect("a snapshot");
        let odds = serde_json::from_value(self.odds.clone()).expect("an odds file");
        // As `lookup_template` does, for one mission that the game shows.
        let lookup = |name: &str| match name.to_lowercase().as_str() {
            "orbit" => Ok(json!({"dataName": "Orbit", "display_name": "Orbit"})),
            _ => Err(format!("The game shows no mission named \"{name}\".")),
        };
        let Value::Object(arguments) = arguments else {
            panic!("arguments are an object");
        };
        plan_missions(&snapshot, &odds, &arguments, &lookup)
    }

    fn answer(&self, arguments: Value) -> Value {
        self.ask(arguments).expect("an answer")
    }

    fn error(&self, arguments: Value) -> String {
        self.ask(arguments).expect_err("a refusal")
    }
}

/// For questions in which spending is free, as `price`.
fn free() -> Value {
    json!({"Influence": 0, "Operations": 0})
}

/// "councilor, mission, target, spend" of each mission, in order.
fn missions(plan: &Value) -> Vec<String> {
    let rows = plan["missions"]
        .as_array()
        .unwrap_or_else(|| panic!("no missions in {plan}"));
    rows.iter()
        .map(|row| {
            let name = |v: &Value| {
                v["name"]
                    .as_str()
                    .or(v.as_str())
                    .expect("a name")
                    .to_string()
            };
            let mission = row["mission_name"].as_str().or(row["mission"].as_str());
            format!(
                "{}, {}, {}, {}",
                name(&row["councilor"])
                    .split(' ')
                    .next()
                    .expect("a first name"),
                mission.expect("a mission").replace(" Mission", ""),
                name(&row["target"]),
                row["spend"].as_f64().unwrap_or(0.0)
            )
        })
        .collect()
}

fn reason(answer: &Value, place: usize) -> &str {
    answer["not_in_plan"][place]["reason"]
        .as_str()
        .unwrap_or_else(|| panic!("no reason {place} in {answer}"))
}

fn assert_has(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "no {part:?} in: {text}");
    }
}

#[test]
fn councilors_are_placed_for_the_highest_total_not_one_by_one() {
    // Amara is the best at both. Bo can only do the Purge well.
    let game = Game::new()
        .odds(AMARA, "Purge", KENYA, &[(0.0, 0.9)])
        .odds(AMARA, "Coup", PERU, &[(0.0, 0.8)])
        .odds(BO, "Purge", KENYA, &[(0.0, 0.7)])
        .odds(BO, "Coup", PERU, &[(0.0, 0.1)]);
    let a = game.answer(json!({"wanted": [{"mission": "Purge"}, {"mission": "Coup"}]}));
    assert_eq!(
        missions(&a["plan"]),
        ["Amara, Coup, Peru, 0", "Bo, Purge, Kenya, 0"]
    );
    assert_eq!(a["plan"]["score"], 1.5);
    assert_eq!(a["proven_best"], true);
    assert_eq!(
        a["plan"]["councilors_not_used"],
        json!([{
            "councilor": "Cy Marsh",
            "note": "No odds for any mission: may be detained or unable to act.",
        }])
    );

    let weighted = json!({"wanted": [{"mission": "Purge", "weight": 10}, {"mission": "Coup"}]});
    let a = game.answer(weighted);
    assert_eq!(
        missions(&a["plan"]),
        ["Amara, Purge, Kenya, 0", "Bo, Coup, Peru, 0"]
    );
    assert_eq!(a["plan"]["score"], 9.1);
}

#[test]
fn the_stock_is_shared_and_what_is_kept_is_not_spent() {
    let chances = [(0.0, 0.2), (16.0, 0.5), (64.0, 0.8)];
    let game =
        Game::new()
            .odds(AMARA, "Purge", KENYA, &chances)
            .odds(BO, "Crackdown", PERU, &chances);
    let wanted = json!([{"mission": "Purge"}, {"mission": "Crackdown"}]);

    // 64 twice is more than 100.
    let a = game.answer(json!({"wanted": wanted, "price": free()}));
    assert_eq!(a["plan"]["score"], 1.3);
    let row = json!({"stock": 100.0, "spent": 80.0, "left": 20.0});
    assert_eq!(a["plan"]["resources"], json!({"Influence": row}));

    let a = game.answer(json!({"wanted": wanted, "price": free(), "keep": {"influence": 60}}));
    assert_eq!(a["plan"]["score"], 1.0);
    let row = json!({"stock": 100.0, "spent": 32.0, "left": 68.0, "keep": 60.0});
    assert_eq!(a["plan"]["resources"], json!({"Influence": row}));

    let a = game.answer(json!({"wanted": wanted, "price": free(), "keep": {"Influence": 1000}}));
    assert_eq!(
        a["plan"]["score"], 0.4,
        "spending nothing is always possible"
    );
}

#[test]
fn one_mission_on_one_target_is_done_once() {
    let game = Game::new()
        .odds(AMARA, "Purge", KENYA, &[(0.0, 0.9)])
        .odds(BO, "Purge", KENYA, &[(0.0, 0.8)])
        .odds(BO, "Purge", PERU, &[(0.0, 0.3)]);
    let a = game.answer(json!({"wanted": [{"mission": "Purge"}, {"mission": "Purge"}]}));
    assert_eq!(
        missions(&a["plan"]),
        ["Amara, Purge, Kenya, 0", "Bo, Purge, Peru, 0"]
    );

    // One entry is one mission, however many councilors are free.
    let a = game.answer(json!({"wanted": [{"mission": "Purge"}]}));
    assert_eq!(missions(&a["plan"]), ["Amara, Purge, Kenya, 0"]);

    let twice = json!({"mission": "Purge", "target": "Kenya"});
    let a = game.answer(json!({"wanted": [twice, twice]}));
    assert_eq!(missions(&a["plan"]).len(), 1);
    assert_has(
        reason(&a, 0),
        &["Another entry already puts this mission on this target"],
    );
}

#[test]
fn an_entry_without_a_target_reports_what_it_chose_from() {
    let mut game = Game::new();
    for i in 0..6 {
        let chance = 0.9 - 0.1 * f64::from(i / 2);
        let name = format!("Land {i}");
        game = game.odds(
            AMARA,
            "Purge",
            (i64::from(i) + 1, &name),
            &[(0.0, chance), (4.0, 0.95)],
        );
    }
    let a = game.answer(json!({"wanted": [{"mission": "Purge"}], "keep": {"Influence": 100}}));
    let row = &a["plan"]["missions"][0];
    assert_eq!(row["targets_considered"], 6);
    assert_eq!(row["other_targets_as_good"], 1);
    let others: Vec<_> = row["other_targets"]
        .as_array()
        .expect("a list")
        .iter()
        .collect();
    assert_eq!(others.len(), 3);
    assert_eq!(
        *others[0],
        json!({"target": {"id": 2, "name": "Land 1"}, "spend": 0.0, "chance": 0.9})
    );
    assert_eq!(others[1]["chance"], 0.8, "not the chance of a higher spend");
    assert_eq!(row["chances"], game.odds["entries"][0]["chances"]);

    let named = json!({"wanted": [{"mission": "Purge", "target": 3}]});
    let row = &game.answer(named)["plan"]["missions"][0];
    assert_eq!(row["target"]["name"], "Land 2");
    assert_eq!(row.get("other_targets"), None);
}

#[test]
fn alternatives_differ_in_a_mission_or_councilor_and_not_only_in_spend_or_target() {
    let game = Game::new()
        .odds(AMARA, "Purge", KENYA, &[(0.0, 0.8), (4.0, 0.9)])
        .odds(AMARA, "Purge", LAOS, &[(0.0, 0.8), (4.0, 0.9)])
        .odds(AMARA, "Coup", PERU, &[(0.0, 0.6)])
        .odds(BO, "Purge", KENYA, &[(0.0, 0.5)]);
    let a = game
        .answer(json!({"wanted": [{"mission": "Purge"}, {"mission": "Coup"}], "price": free()}));
    // Amara on Coup and Bo on Purge is 1.1. Amara on Purge leaves Bo nothing.
    assert_eq!(
        missions(&a["plan"]),
        ["Amara, Coup, Peru, 0", "Bo, Purge, Kenya, 0"]
    );
    let alternatives = a["alternatives"].as_array().expect("a list");
    assert_eq!(
        alternatives.len(),
        1,
        "parts of the best plan are not alternatives: {a}"
    );
    assert_eq!(missions(&alternatives[0]), ["Amara, Purge, Kenya, 4"]);
    assert_eq!(alternatives[0]["score"], 0.9);
}

#[test]
fn what_is_left_out_has_its_reason() {
    let mut game = Game::new()
        .odds(AMARA, "Purge", KENYA, &[(0.0, 0.9)])
        .odds(AMARA, "Crackdown", KENYA, &[(0.0, 0.4)])
        .odds(AMARA, "Coup", PERU, &[(0.0, 0.0), (4.0, 0.3)])
        .odds(BO, "Advise", PERU, &[(130.0, 1.0)])
        .odds(BO, "Contact", PERU, &[(0.0, 0.0)]);
    game.list("skipped_missions").push(json!({
        "councilor": {"id": BO.0, "name": BO.1}, "mission": "GateWin", "mission_name": "Shut It",
    }));
    game.list("not_computed").push(json!({
        "councilor": {"id": CY.0, "name": CY.1}, "mission": "Turn", "mission_name": "Turn Someone",
        "spend_level": "zero", "targets_missing": 3,
    }));
    game.councilor(CY)["missions"] = json!(["Public Campaign"]);
    let a = game.answer(json!({"min_chance": 0.35, "wanted": [
        {"mission": "Purge"},
        {"mission": "Crackdown"},
        {"mission": "Coup"},
        {"mission": "Advise"},
        {"mission": "Contact"},
        {"mission": "GateWin"},
        {"mission": "Turn"},
        {"mission": "Public Campaign"},
        {"mission": "Orbit"},
        {"mission": "Purge", "councilor": "Bo"},
        {"mission": "Purge", "target": "Kenia"},
    ]}));
    assert_eq!(missions(&a["plan"]), ["Amara, Purge, Kenya, 0"]);
    for (place, parts) in [
        &["Every councilor who could do it is better used elsewhere"][..],
        &[
            "best chance is 0.3",
            "Amara Okafor against Peru",
            "4 Operations",
            "`min_chance`",
        ],
        &["Too expensive", "at least 130 Influence", "you have 100"],
        &["chance is 0%"],
        &["does not evaluate this mission"],
        &[
            "No odds are available for this mission",
            "mission screen shows the chance",
        ],
        &["could not pay", "No valid target"],
        &["None of your councilors has this mission"],
        &["Bo Lind does not have this mission"],
        &["Not a valid target", "2027-03-15", "Close names: Kenya"],
    ]
    .iter()
    .enumerate()
    {
        assert_has(reason(&a, place), parts);
    }
    let crackdown = &a["not_in_plan"][0];
    assert_eq!(crackdown["score_with_it"], 0.4);
    assert_eq!(crackdown["best_with_it"]["councilor"], "Amara Okafor");
}

#[test]
fn an_expensive_mission_names_what_is_kept() {
    let game = Game::new().odds(BO, "Advise", PERU, &[(50.0, 1.0)]);
    let a = game.answer(json!({"wanted": [{"mission": "Advise"}], "keep": {"Influence": 60}}));
    assert_eq!(a["plan"], Value::Null);
    assert_has(
        reason(&a, 0),
        &["at least 50 Influence", "you have 100, of which 60 to keep"],
    );
}

#[test]
fn a_fixed_cost_comes_back_when_its_councilor_is_reassigned() {
    let game = Game::new()
        .influence(6.0)
        .odds(AMARA, "Advise", KENYA, &[(10.0, 1.0)])
        .odds(AMARA, "Purge", PERU, &[(0.0, 0.1), (16.0, 0.9)])
        .assigned(AMARA, "Advise", "Kenya");
    let ask = json!({"wanted": [{"mission": "Purge"}]});
    let a = game.answer(ask.clone());
    let plan = &a["plan"];
    assert_eq!(missions(plan), ["Amara, Purge, Peru, 16"]);
    assert_eq!(
        plan["missions"][0]["replaces"],
        json!({"mission": "Advise Mission", "target": "Kenya"})
    );
    let influence = &plan["resources"]["Influence"];
    assert_eq!(influence["returned_by_reassigning"], 10.0);
    assert_eq!(influence["left"], 0.0);
    assert_eq!(influence.get("order"), None, "it comes back in time: {a}");
    assert_eq!(a.get("may_be_missing"), None, "{a}");

    // Outside the mission phase that mission is under way, and returns nothing.
    let mut later = game;
    later.snapshot["mission_phase_active"] = json!(false);
    let a = later.answer(ask);
    assert_eq!(missions(&a["plan"]), ["Amara, Purge, Peru, 0"]);
    assert_eq!(a["plan"]["missions"][0].get("replaces"), None);
    assert_has(
        a["phase_warning"].as_str().expect("a warning"),
        &["No mission phase is open"],
    );
}

#[test]
fn an_unknown_refund_is_not_counted_and_is_reported_when_it_could_matter() {
    let chances = [(0.0, 0.1), (16.0, 0.9)];
    let poor = Game::new()
        .influence(6.0)
        .odds(AMARA, "Crackdown", KENYA, &chances)
        .odds(AMARA, "Purge", PERU, &chances)
        .assigned(AMARA, "Crackdown", "Kenya");
    let ask = json!({"wanted": [{"mission": "Purge"}]});
    let a = poor.answer(ask.clone());
    assert_eq!(missions(&a["plan"]), ["Amara, Purge, Peru, 0"]);
    let gap = a["may_be_missing"][0].as_str().expect("a gap");
    assert_has(gap, &["Amara Okafor", "counted as nothing"]);
    assert!(a["plan"]["left_is_at_least"].is_string(), "{a}");

    let a = poor.influence(16.0).answer(ask);
    assert_eq!(missions(&a["plan"]), ["Amara, Purge, Peru, 16"]);
    assert_eq!(a.get("may_be_missing"), None, "more could not help: {a}");
}

#[test]
fn a_mission_someone_keeps_is_not_given_to_another() {
    let game = Game::new()
        .odds(AMARA, "Advise", KENYA, &[(10.0, 1.0)])
        .odds(BO, "Advise", KENYA, &[(10.0, 1.0)])
        .odds(BO, "Advise", PERU, &[(10.0, 1.0)])
        .assigned(AMARA, "Advise", "Kenya");
    let a = game.answer(json!({"wanted": [{"mission": "Advise", "councilor": "Bo"}]}));
    assert_eq!(missions(&a["plan"]), ["Bo, Advise, Peru, 10"]);
    let keeps = json!({"mission": "Advise Mission", "target": "Kenya"});
    assert_eq!(
        a["plan"]["councilors_not_used"][0],
        json!({"councilor": "Amara Okafor", "keeps": keeps})
    );

    let same = json!({"wanted": [{"mission": "Advise", "target": "Kenya", "councilor": "Bo"}]});
    let a = game.answer(same);
    assert_eq!(a["plan"], Value::Null);
    assert_has(reason(&a, 0), &["Another councilor already has it"]);

    let own = json!({"wanted": [{"mission": "Advise", "target": "Kenya"}]});
    let a = game.answer(own);
    assert_eq!(a["plan"]["missions"][0]["already_assigned"], true);
    assert_eq!(a["plan"]["resources"]["Influence"]["left"], 100.0);
}

#[test]
fn a_stock_that_is_not_known_is_not_spent() {
    let mut game = Game::new()
        .odds(AMARA, "Coup", KENYA, &[(0.0, 0.2), (4.0, 0.9)])
        .odds(BO, "Purge", KENYA, &[(0.0, 0.2), (4.0, 0.9)]);
    let wanted = json!({"wanted": [{"mission": "Coup"}, {"mission": "Purge"}]});
    game.snapshot["factions"][0]["unknown"] = json!(["resources.Operations"]);
    let a = game.answer(wanted);
    assert_eq!(
        missions(&a["plan"]),
        ["Amara, Coup, Kenya, 0", "Bo, Purge, Kenya, 4"]
    );
    let gap = a["may_be_missing"][0].as_str().expect("a gap");
    assert_has(gap, &["stock of Operations is not known"]);

    let error = game.error(json!({"wanted": [{"mission": "Coup"}], "keep": {"Operations": 1}}));
    assert_has(&error, &["Operations", "stock is known", "Influence"]);
}

#[test]
fn missing_odds_are_reported_beside_the_plan() {
    let mut game = Game::new().odds(AMARA, "Purge", KENYA, &[(0.0, 0.5)]);
    game.councilor(BO)["missions"] = json!(["Purge Mission"]);
    game.list("not_computed").push(json!({
        "councilor": {"id": AMARA.0, "name": AMARA.1}, "mission": "Purge",
        "mission_name": "Purge Mission", "spend_level": "max", "targets_missing": 2,
    }));
    game.odds["complete"] = json!(false);
    game.odds["errors"] = json!(["Purge: read failed"]);
    let a = game.answer(json!({"wanted": [{"mission": "Purge"}]}));
    let gaps = a["may_be_missing"].to_string();
    assert_has(
        &gaps,
        &[
            "Some reads failed",
            "missing for Purge Mission by Amara",
            "no odds for any mission by Bo",
        ],
    );
    assert_eq!(a["odds_errors"], json!(["Purge: read failed"]));
    assert_eq!(a.get("errors"), None, "the wrapper has a list of this name");
}

#[test]
fn odds_of_another_campaign_or_date_are_treated_as_evaluate_mission_does() {
    let mut game = Game::new().odds(AMARA, "Purge", KENYA, &[(0.0, 0.5)]);
    game.odds["game_date"] = json!("2027-03-01");
    let a = game.answer(json!({"wanted": [{"mission": "Purge"}]}));
    let snapshot = serde_json::from_value(game.snapshot.clone()).expect("a snapshot");
    let odds = serde_json::from_value(game.odds.clone()).expect("an odds file");
    let one = evaluate_mission(
        &snapshot,
        &odds,
        Some("Amara"),
        Some("Purge"),
        None,
        &|_| Err(String::new()),
    )
    .expect("an answer");
    assert!(one["date_warning"].is_string());
    assert_eq!(a["date_warning"], one["date_warning"]);
    assert_eq!(a["odds_game_date"], "2027-03-01");

    game.odds["session"] = json!("another");
    assert_eq!(
        game.error(json!({"wanted": [{"mission": "Purge"}]})),
        DIFFERENT_SESSION
    );
}

#[test]
fn an_exact_name_that_nobody_has_does_not_find_a_longer_one() {
    let game = Game::new()
        .odds(AMARA, "Deorbit", KENYA, &[(0.0, 0.5)])
        .odds(AMARA, "Purge", KENYA, &[(0.0, 0.5)]);
    let a = game.answer(json!({"wanted": [{"mission": "orbit"}]}));
    assert_has(reason(&a, 0), &["None of your councilors has this mission"]);
    let a = game.answer(json!({"wanted": [{"mission": "deorb"}]}));
    assert_eq!(missions(&a["plan"]), ["Amara, Deorbit, Kenya, 0"]);
}

#[test]
fn wrong_arguments_are_refused_with_what_is_allowed() {
    let game = Game::new()
        .odds(AMARA, "Purge", KENYA, &[(0.0, 0.5)])
        .odds(AMARA, "Purge", (5104, "South Kenya Coast"), &[(0.0, 0.5)])
        .odds(AMARA, "Coup", KENYA, &[(0.0, 0.5)]);
    let purge = json!({"mission": "Purge"});
    for (arguments, parts) in [
        (json!({}), &["missing field `wanted`"][..]),
        (json!({"wanted": []}), &["1 to 20 entries"]),
        (
            json!({"wanted": vec![purge.clone(); 21]}),
            &["1 to 20 entries", "21"],
        ),
        (
            json!({"wanted": [{"mission": "Purge", "weigth": 2}]}),
            &["wanted[0]", "weigth", "`weight`"],
        ),
        (
            json!({"wanted": [purge], "most": 1}),
            &["`most`", "`keep`", "`min_chance`"],
        ),
        (
            json!({"wanted": [{"mission": "Purge", "target": 1.5}]}),
            &["wanted[0].target", "a name or an id"],
        ),
        (
            json!({"wanted": [{"mission": "Purge", "weight": 0}]}),
            &["wanted[0].weight", "0.001 to 1000"],
        ),
        (
            json!({"wanted": [{"mission": "Purge", "weight": -1}]}),
            &["0.001 to 1000"],
        ),
        (
            json!({"wanted": [purge], "min_chance": 50}),
            &["from 0 to 1"],
        ),
        (
            json!({"wanted": [purge], "keep": {"Gold": 5}}),
            &["Gold", "Influence, Operations"],
        ),
        (
            json!({"wanted": [purge], "keep": {"Influence": -5}}),
            &["zero or more"],
        ),
        (
            json!({"wanted": [{"mission": "Prge"}]}),
            &["No mission matches \"Prge\"", "Purge Mission"],
        ),
        (
            json!({"wanted": [{"mission": "mission"}]}),
            &["Several missions match", "(Coup)", "(Purge)"],
        ),
        (
            json!({"wanted": [{"mission": "Purge", "councilor": "Zed"}]}),
            &["Your councilors: Amara Okafor"],
        ),
        (
            json!({"wanted": [{"mission": "Purge", "target": "ken"}]}),
            &["Kenya (id 5101)", "South Kenya Coast (id 5104)"],
        ),
    ] {
        assert_has(&game.error(arguments), parts);
    }
}

#[test]
fn a_long_answer_is_shortened_and_says_so() {
    let mut game = Game::new();
    for (i, councilor) in [AMARA, BO, CY].into_iter().enumerate() {
        for mission in ["Purge", "Crackdown", "Coup", "Contact", "Turn"] {
            for t in 0..6 {
                let name = format!("A land with quite a long name, number {t}");
                let chance = 0.2 + 0.1 * i as f64 + 0.01 * f64::from(t);
                let chances = [(0.0, chance), (1.0, chance + 0.1), (2.0, chance + 0.2)];
                game = game.odds(councilor, mission, (i64::from(t) + 1, &name), &chances);
            }
        }
    }
    let missions = ["Purge", "Crackdown", "Coup", "Contact", "Turn"];
    let wanted: Vec<Value> = (0..20)
        .map(|i| json!({"mission": missions[i % 5], "weight": 1.0 + i as f64 / 10.0}))
        .collect();
    let a = game.answer(json!({"wanted": wanted}));
    let length = a.to_string().chars().count();
    assert!(length <= MOST_CHARACTERS, "{length} characters");
    assert_eq!(a["plan"]["missions"].as_array().map(Vec::len), Some(3));
    let hidden = 17 - a["not_in_plan"].as_array().expect("a list").len();
    let note = a["shortened"].as_str().expect("a note");
    assert_eq!(
        note.contains(&format!("{hidden} more entries")),
        hidden > 0,
        "{note}"
    );
}

#[test]
fn between_equal_scores_an_assigned_mission_stays_and_less_is_spent() {
    // Amara would have to stop advising, Bo to pay more than Cy.
    let game = Game::new()
        .odds(AMARA, "Advise", KENYA, &[(10.0, 1.0)])
        .odds(AMARA, "Purge", PERU, &[(0.0, 0.9)])
        .odds(BO, "Purge", PERU, &[(0.0, 0.2), (64.0, 0.9)])
        .odds(CY, "Purge", PERU, &[(0.0, 0.2), (16.0, 0.9)])
        .assigned(AMARA, "Advise", "Kenya");
    let a = game.answer(json!({"wanted": [{"mission": "Purge"}], "price": free()}));
    assert_eq!(missions(&a["plan"]), ["Cy, Purge, Peru, 16"]);
    assert_eq!(a["alternatives"][0]["score"], 0.9);
    assert_eq!(missions(&a["alternatives"][0]), ["Bo, Purge, Peru, 64"]);

    // The least that a better chance can be worth still decides.
    let better = game.odds(AMARA, "Purge", LAOS, &[(64.0, 0.91)]);
    let a =
        better.answer(json!({"wanted": [{"mission": "Purge", "weight": 0.001}], "price": free()}));
    assert_eq!(missions(&a["plan"]), ["Amara, Purge, Laos, 64"]);
}

#[test]
fn what_one_councilor_returns_can_pay_for_another_who_must_wait_for_it() {
    let game = Game::new()
        .influence(6.0)
        .odds(AMARA, "Advise", KENYA, &[(10.0, 1.0)])
        .odds(AMARA, "Coup", PERU, &[(0.0, 0.5)])
        .odds(BO, "Purge", PERU, &[(0.0, 0.1), (16.0, 0.9)])
        .assigned(AMARA, "Advise", "Kenya");
    let a = game.answer(json!({"wanted": [{"mission": "Coup"}, {"mission": "Purge"}]}));
    assert_eq!(
        missions(&a["plan"]),
        ["Amara, Coup, Peru, 0", "Bo, Purge, Peru, 16"]
    );
    let order = a["plan"]["resources"]["Influence"]["order"].as_str();
    assert_has(order.expect("an order"), &["First assign"]);
}

#[test]
fn a_spend_must_buy_enough_chance() {
    let chances = [(0.0, 0.94), (1.0, 0.96), (4.0, 0.98), (64.0, 0.99)];
    let game = Game::new().odds(AMARA, "Purge", KENYA, &chances);
    let ask = |weight: f64, price: Value| {
        let wanted = json!([{"mission": "Purge", "weight": weight}]);
        game.answer(json!({"wanted": wanted, "price": price}))
    };
    // Whatever the weight, as it scales the gain and the price alike.
    for weight in [0.001, 1.0, 1000.0] {
        let a = ask(weight, json!({}));
        assert_eq!(missions(&a["plan"]), ["Amara, Purge, Kenya, 4"], "{weight}");
    }
    let a = ask(1.0, Value::Null);
    let prices = json!({"Influence": 0.001, "Money": 0.0001, "Operations": 0.001});
    assert_eq!(a["prices"], prices);
    assert_eq!(a["plan"]["score"], 0.976);
    assert_eq!(a["plan"]["score_without_prices"], 0.98);
    assert_eq!(
        a["plan"]["missions"][0]["next_step"],
        "64 Influence gives 0.99"
    );

    let a = ask(1.0, json!({"influence": 0}));
    assert_eq!(missions(&a["plan"]), ["Amara, Purge, Kenya, 64"]);
    assert_eq!(a["prices"]["Influence"], 0.0);
    assert_eq!(a["plan"]["missions"][0].get("next_step"), None);
}

#[test]
fn a_step_that_the_mod_worked_out_can_be_the_best_and_the_next() {
    let chances = [
        (0.0, 0.5),
        (1.0, 0.61),
        (2.0, 0.69),
        (4.0, 0.76),
        (64.0, 0.8),
    ];
    let mut game = Game::new().odds(AMARA, "Purge", KENYA, &chances);
    for step in [2, 3] {
        game.list("entries")[0]["chances"][step]["worked_out"] = json!(true);
    }
    let ask = |keep: f64| {
        let wanted = json!([{"mission": "Purge"}]);
        game.answer(json!({"wanted": wanted, "keep": {"Influence": keep}}))
    };
    let a = ask(0.0);
    assert_eq!(missions(&a["plan"]), ["Amara, Purge, Kenya, 4"]);
    let a = ask(98.0);
    assert_eq!(missions(&a["plan"]), ["Amara, Purge, Kenya, 2"]);
    let next = &a["plan"]["missions"][0]["next_step"];
    assert_eq!(next, "4 Influence gives 0.76");
}

#[test]
fn no_price_makes_a_mission_worse_than_leaving_it_out() {
    // The only step above `min_chance` costs far more than it is worth, and a
    // fixed cost has no price.
    let game = Game::new()
        .odds(
            AMARA,
            "Purge",
            KENYA,
            &[(0.0, 0.1), (16.0, 0.6), (64.0, 0.7)],
        )
        .odds(
            AMARA,
            "Purge",
            PERU,
            &[(0.0, 0.1), (16.0, 0.8), (64.0, 0.9)],
        )
        .odds(BO, "Advise", KENYA, &[(20.0, 1.0)]);
    let a = game.answer(json!({
        "wanted": [{"mission": "Purge", "weight": 0.001}, {"mission": "Advise"}],
        "min_chance": 0.5,
        "price": {"Influence": 100},
    }));
    assert_eq!(
        missions(&a["plan"]),
        ["Amara, Purge, Peru, 16", "Bo, Advise, Kenya, 20"]
    );
    assert_eq!(a["plan"]["score_without_prices"], 1.0008);
}

#[test]
fn a_mission_already_paid_for_can_stay_below_what_is_to_be_kept() {
    let game = Game::new()
        .influence(163.0)
        .odds(AMARA, "Advise", KENYA, &[(10.0, 1.0)])
        .odds(BO, "Advise", PERU, &[(10.0, 1.0)])
        .assigned(AMARA, "Advise", "Kenya");
    let wanted = json!([{"mission": "Advise"}, {"mission": "Advise"}]);
    let a = game.answer(json!({"wanted": wanted, "keep": {"Influence": 200}}));
    assert_eq!(missions(&a["plan"]), ["Amara, Advise, Kenya, 10"]);
    assert_eq!(a["plan"]["resources"]["Influence"]["left"], 163.0);
}

#[test]
fn a_slider_mission_already_assigned_says_what_is_not_known() {
    let game = Game::new()
        .odds(AMARA, "Purge", KENYA, &[(0.0, 0.5), (16.0, 0.9)])
        .assigned(AMARA, "Purge", "Kenya");
    let a = game.answer(json!({"wanted": [{"mission": "Purge"}]}));
    let row = &a["plan"]["missions"][0];
    assert_eq!(row["already_assigned"], true);
    assert_has(
        row["assigned_note"].as_str().expect("a note"),
        &[
            "not known",
            "costs nothing more",
            "only if it is assigned again",
        ],
    );
    let left = a["plan"]["left_is_at_least"].as_str().expect("a note");
    assert_has(left, &["Amara Okafor", "or the same"]);
}

#[test]
fn a_councilor_without_any_odds_may_be_unable_to_act() {
    let mut game = Game::new().odds(AMARA, "Purge", KENYA, &[(0.0, 0.5)]);
    game.councilor(BO)["missions"] = json!(["Purge Mission", "Turn Mission"]);
    let note = "may be detained or unable to act";
    let a = game.answer(json!({"wanted": [{"mission": "Purge"}, {"mission": "Turn Mission"}]}));
    assert_has(reason(&a, 0), &["Bo Lind", note]);
    assert_has(&a["may_be_missing"].to_string(), &["Bo Lind", note]);
    assert_has(
        &a["plan"]["councilors_not_used"][0].to_string(),
        &["Bo Lind", note],
    );
}

#[test]
fn nothing_is_called_proven_when_there_was_nothing_to_search() {
    let game = Game::new().odds(AMARA, "Purge", KENYA, &[(0.0, 0.5)]);
    let a = game.answer(json!({"wanted": [{"mission": "Orbit"}]}));
    assert_eq!(a["plan"], Value::Null);
    assert_eq!(a.get("proven_best"), None, "{a}");
}

#[test]
fn slips_in_the_form_of_the_arguments_are_understood() {
    let game = Game::new()
        .odds(AMARA, "Purge", KENYA, &[(0.0, 0.5), (16.0, 0.9)])
        .odds(AMARA, "Purge", PERU, &[(0.0, 0.2)]);
    let right = json!({
        "wanted": [{"mission": "Purge", "weight": 2}],
        "keep": {"Influence": 90}, "price": {"Influence": 0.5}, "min_chance": 0.3,
    });
    let slips = json!({
        "wanted": {"mission": "Purge", "weight": "2"},
        "keep": {"Influence": "90"}, "price": {"Influence": " 0.5"}, "min_chance": "0.3",
    });
    assert_eq!(game.answer(slips), game.answer(right));
    for bad in [
        json!({}),
        json!({"wanted": "Purge"}),
        json!({"wanted": [{"mission": "Purge", "weight": "high"}]}),
    ] {
        assert_has(
            &game.error(bad),
            &["For example: {\"wanted\": [{\"mission\": \"Purge\""],
        );
    }
    serde_json::from_str::<Value>(EXAMPLE.trim_start_matches("For example: ")).expect("JSON");
}

/// The whole tool against every assignment there is, with the worth of each spend
/// worked out here from the rule as the tool states it.
#[test]
fn with_prices_it_finds_what_trying_every_plan_finds() {
    let (mut priced, mut plans) = (0, 0);
    for seed in 1..=400_u64 {
        let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut pick = |from: &[f64]| from[random.below(from.len())];
        let stock = pick(&[3.0, 20.0, 70.0]);
        let mut game = Game::new().influence(stock);
        // Of each row: councilor, mission, target, spend, chance, first of its steps.
        let mut rows: Vec<(usize, usize, usize, f64, f64, bool)> = Vec::new();
        let min_chance = pick(&[0.0, 0.0, 0.4]);
        for (c, councilor) in [AMARA, BO, CY].into_iter().enumerate() {
            for (m, mission) in ["Purge", "Coup", "Advise"].into_iter().enumerate() {
                for (t, target) in [KENYA, PERU].into_iter().enumerate() {
                    if pick(&[0.0, 1.0, 1.0]) == 0.0 {
                        continue;
                    }
                    let mut chance = pick(&[0.05, 0.3, 0.6]);
                    let mut chances = vec![(10.0, 1.0)];
                    if mission != "Advise" {
                        chances.clear();
                        for spend in [0.0, 1.0, 4.0, 16.0, 64.0] {
                            chances.push((spend, chance));
                            chance += pick(&[0.0, 0.01, 0.02, 0.08]);
                        }
                    }
                    let mut first = true;
                    for (spend, chance) in chances.iter().filter(|c| c.1 >= min_chance) {
                        rows.push((c, m, t, *spend, *chance, first));
                        first = false;
                    }
                    game = game.odds(councilor, mission, target, &chances);
                }
            }
        }
        let weights = [pick(&[0.5, 1.0, 3.0]), pick(&[0.5, 1.0]), pick(&[0.1, 1.0])];
        let keep = pick(&[0.0, 5.0, 100.0]);
        let prices = [pick(&[0.0, 0.001, 0.005, 0.2]), pick(&[0.0, 0.001, 0.02])];
        let worth = |row: &(usize, usize, usize, f64, f64, bool)| {
            let (_, mission, _, spend, chance, first) = *row;
            let price = [prices[0], prices[1], 0.0][mission];
            let worth = chance - price * spend;
            weights[mission]
                * if first {
                    worth.max(0.001 * (1.0 + chance))
                } else {
                    worth
                }
        };
        let of = |c: usize| {
            let own = rows.iter().filter(move |r| r.0 == c).map(Some);
            std::iter::once(None).chain(own).collect::<Vec<_>>()
        };
        let mut best = 0.0_f64;
        for a in of(0) {
            for b in of(1) {
                for c in of(2) {
                    let plan: Vec<_> = [a, b, c].into_iter().flatten().collect();
                    // Each mission is wanted once.
                    let once = (0..3).all(|m| plan.iter().filter(|r| r.1 == m).count() <= 1);
                    let spent = |coup: bool| -> f64 {
                        plan.iter()
                            .filter(|r| (r.1 == 1) == coup)
                            .map(|r| r.3)
                            .sum()
                    };
                    let fits = spent(false) <= (stock - keep).max(0.0) && spent(true) <= 20.0;
                    if once && fits {
                        best = best.max(plan.iter().map(|r| worth(r)).sum());
                    }
                }
            }
        }
        let a = game.answer(json!({
            "wanted": [
                {"mission": "Purge", "weight": weights[0]},
                {"mission": "Coup", "weight": weights[1]},
                {"mission": "Advise", "weight": weights[2]},
            ],
            "keep": {"Influence": keep},
            "price": {"Influence": prices[0], "Operations": prices[1]},
            "min_chance": min_chance,
        }));
        let found = a["plan"]["score"].as_f64().unwrap_or(0.0);
        assert!(
            (found - best).abs() < 1e-4,
            "seed {seed}: {found}, expected {best}: {a}"
        );
        plans += usize::from(found > 0.0);
        priced += usize::from(a["plan"]["score_without_prices"].as_f64() > Some(found + 1e-4));
    }
    assert!(
        plans > 300 && priced > 100,
        "{plans} plans, {priced} with a priced spend"
    );
}

/// Kenya and Peru with two open control points each of the given cost, and the
/// player using 80 of 100.
fn with_nations(mut game: Game, cost: f64) -> Game {
    let mut nation = game.snapshot["nations"][0].clone();
    let mut point = game.snapshot["nations"][1]["control_points"][0].clone();
    point["faction"] = Value::Null;
    point["benefits_disabled"] = json!(false);
    nation["control_points"] = json!([point, point]);
    nation["control_point_cost"] = json!(cost);
    let nations = [KENYA, PERU].map(|(id, name)| {
        nation["id"] = json!(id);
        nation["name"] = json!(name);
        nation.clone()
    });
    game.snapshot["nations"] = json!(nations);
    game.snapshot["factions"][0]["control_point_capacity"] = json!(100.0);
    game.snapshot["factions"][0]["control_point_use"] = json!(80.0);
    game
}

fn control_nation_twice() -> Value {
    json!({"wanted": [{"mission": "GainInfluence"}, {"mission": "GainInfluence"}]})
}

#[test]
fn missions_that_fit_the_capacity_alone_but_not_together_are_warned_about() {
    let game = Game::new()
        .odds(AMARA, "GainInfluence", KENYA, &[(0.0, 0.9)])
        .odds(BO, "GainInfluence", PERU, &[(0.0, 0.8)]);
    let game = with_nations(game, 15.0);
    for one in ["Kenya", "Peru"] {
        let alone = json!({"wanted": [{"mission": "GainInfluence", "target": one}]});
        let a = game.answer(alone);
        assert_eq!(
            a["plan"]["control_points"],
            json!({"capacity": 100.0, "use_now": 80.0, "use_after_success": 95.0}),
        );
    }
    let a = game.answer(control_nation_twice());
    let budget = &a["plan"]["control_points"];
    assert_eq!(budget["use_after_success"], 110.0);
    assert_eq!(budget["total_influence_lost_a_month_after_success"], 8.33);
    assert_eq!(
        budget.get("control_point_warning"),
        None,
        "only in check_plan"
    );
}

#[test]
fn an_assigned_mission_that_is_kept_counts_too() {
    let game = Game::new()
        .odds(AMARA, "GainInfluence", KENYA, &[(0.0, 0.9)])
        .odds(BO, "GainInfluence", PERU, &[(0.0, 0.8)])
        .assigned(BO, "GainInfluence", "Peru");
    let mut game = with_nations(game, 15.0);
    let ask = json!({"wanted": [{"mission": "GainInfluence", "target": "Kenya"}]});
    let use_after = |game: &Game, ask: &Value| {
        game.answer(ask.clone())["plan"]["control_points"]["use_after_success"].clone()
    };
    assert_eq!(use_after(&game, &ask), 110.0);
    // Given again, it still counts once.
    assert_eq!(use_after(&game, &control_nation_twice()), 110.0);
    // Under way, and so not replaced by what Bo does next.
    game = game.odds(BO, "Purge", (9001, "Peru (Aristocracy)"), &[(0.0, 0.8)]);
    let purge = json!({"wanted": [{"mission": "Purge"}]});
    assert_eq!(use_after(&game, &purge), 95.0);
    game.snapshot["mission_phase_active"] = json!(false);
    assert_eq!(use_after(&game, &purge), 110.0);
}

#[test]
fn an_alternative_within_the_capacity_is_pointed_out() {
    let game = Game::new()
        .odds(AMARA, "GainInfluence", KENYA, &[(0.0, 0.9)])
        .odds(AMARA, "Crackdown", PERU, &[(0.0, 0.8)]);
    let ask = json!({"wanted": [{"mission": "GainInfluence"}, {"mission": "Crackdown"}]});
    let game = with_nations(game, 25.0);
    let a = game.answer(ask.clone());
    assert_eq!(
        missions(&a["plan"]),
        ["Amara, GainInfluence, Kenya, 0"],
        "not forbidden"
    );
    assert_has(
        a["control_point_note"].as_str().expect("a note"),
        &["best plan goes above"],
    );
    assert_eq!(a["alternatives"][0]["within_capacity"], true);
    assert_eq!(
        a["alternatives"][0]["control_points"]["use_after_success"],
        80.0
    );

    let a = with_nations(game, 15.0).answer(ask);
    assert_eq!(a.get("control_point_note"), None, "{a}");
}

#[test]
fn what_is_not_known_about_the_capacity_is_said_once_for_each_plan() {
    let game = Game::new()
        .odds(AMARA, "GainInfluence", KENYA, &[(0.0, 0.9)])
        .odds(BO, "GainInfluence", PERU, &[(0.0, 0.8)])
        .odds(CY, "GainInfluence", PERU, &[(0.0, 0.7)]);
    let warning = |game: &Game| {
        let a = game.answer(control_nation_twice());
        let warning = a["plan"]["control_points"]["control_point_warning"].clone();
        warning.as_str().expect("a warning").to_string()
    };
    let mut old = with_nations(game, 15.0);
    old.snapshot["nations"][1]["control_point_cost"] = Value::Null;
    let text = warning(&old);
    assert_has(
        &text,
        &[
            "not known: ask the player for what a control point uses in Peru.",
            "not known whether this plan fits",
        ],
    );
    assert!(!text.contains("Kenya"), "{text}");

    // Kenya alone is too much, whatever Peru costs.
    old.snapshot["nations"][0]["control_point_cost"] = json!(21.0);
    let text = warning(&old);
    assert_has(
        &text,
        &["in Peru. Even without that: Above", "use 101.00 of 100.00"],
    );

    let me = old.snapshot["factions"][0]
        .as_object_mut()
        .expect("a faction");
    me.remove("control_point_capacity");
    me.remove("control_point_use");
    let a = old.answer(control_nation_twice());
    let other = &a["alternatives"][0];
    assert_eq!(other.get("control_points"), None, "as in the plan");
    {
        let text = a["plan"].to_string();
        let said = text.matches("not known: ask the player").count();
        assert_eq!(said, 1, "a plan says it once: {text}");
        assert_has(
            &text,
            &[
                "the control point capacity; the control point use; ",
                "what a control point uses in Peru.",
                "not known whether this plan fits",
            ],
        );
    }
}

#[test]
fn disabled_points_and_a_coup_are_counted_as_for_one_mission() {
    let game = Game::new().odds(AMARA, "Coup", KENYA, &[(0.0, 0.9)]);
    let mut game = with_nations(game, 12.0);
    let ask = json!({"wanted": [{"mission": "Coup"}]});
    let a = game.answer(ask.clone());
    let budget = &a["plan"]["control_points"];
    assert_eq!(budget["use_after_success"], 92.0);
    assert_eq!(budget["use_after_critical_success"], 104.0);
    assert_eq!(budget["use_at_most"], 104.0);
    assert_eq!(budget["total_influence_lost_a_month_at_most"], 1.33);
    assert_eq!(
        budget.get("total_influence_lost_a_month_after_success"),
        None
    );
    assert_has(&a["control_point_missions"].to_string(), &["most unrest"]);

    let own = &mut game.snapshot["nations"][1]["control_points"][0];
    own["faction"] = json!({"id": 4001, "name": "The Resistance"});
    own["benefits_disabled"] = json!(true);
    let a = game.answer(ask);
    let budget = &a["plan"]["control_points"];
    assert_eq!(budget["use_after_success"], 92.0);
    assert_eq!(budget["disabled_points"], 1);
    assert_eq!(budget["use_after_disabled_points_recover"], 104.0);
}

#[test]
fn missions_in_one_nation_gain_no_more_points_than_are_left_there() {
    let game = Game::new()
        .odds(AMARA, "Purge", (9001, "Kenya (Aristocracy)"), &[(0.0, 0.9)])
        .odds(BO, "Purge", (9002, "Kenya (Executive)"), &[(0.0, 0.9)])
        .odds(CY, "Coup", KENYA, &[(0.0, 0.9)]);
    let ask = json!({"wanted": [{"mission": "Purge"}, {"mission": "Purge"}, {"mission": "Coup"}]});
    let a = with_nations(game, 5.0).answer(ask);
    assert_eq!(missions(&a["plan"]).len(), 3);
    assert_eq!(a["plan"]["control_points"]["use_after_success"], 90.0);
}

#[test]
fn a_plan_with_unrest_says_that_it_can_give_control_points() {
    let game = Game::new().odds(AMARA, "Unrest", KENYA, &[(0.0, 0.9)]);
    let a = with_nations(game, 15.0).answer(json!({"wanted": [{"mission": "Unrest"}]}));
    assert_eq!(a["plan"]["control_points"]["use_after_success"], 80.0);
    assert_has(&a["control_point_missions"].to_string(), &["revolution"]);
}

#[test]
fn a_disabled_point_of_unknown_cost_is_named_also_above_the_capacity() {
    let game = Game::new().odds(AMARA, "GainInfluence", KENYA, &[(0.0, 0.9)]);
    let mut game = with_nations(game, 15.0);
    let peru = &mut game.snapshot["nations"][1];
    peru["control_point_cost"] = Value::Null;
    peru["control_points"][0]["faction"] = json!({"id": 4001, "name": "The Resistance"});
    peru["control_points"][0]["benefits_disabled"] = json!(true);
    let ask = json!({"wanted": [{"mission": "GainInfluence"}]});
    let named =
        "ask the player for what your disabled control points use when they recover in Peru.";
    for (capacity, verdict) in [
        (100.0, "It fits now, but it may not"),
        (
            90.0,
            "Even without that: Above control point capacity: use 95.00 of 90.00",
        ),
    ] {
        game.snapshot["factions"][0]["control_point_capacity"] = json!(capacity);
        let a = game.answer(ask.clone());
        let budget = &a["plan"]["control_points"];
        assert_eq!(budget["use_after_success"], 95.0);
        let warning = budget["control_point_warning"].as_str().expect("a warning");
        assert_has(warning, &[named, verdict]);
    }
}

#[test]
fn an_assigned_target_is_called_unmatched_only_if_the_odds_lack_it() {
    let game = |assigned: &str| {
        Game::new()
            .odds(AMARA, "Purge", KENYA, &[(0.0, 0.9)])
            .odds(BO, "Purge", PERU, &[(0.0, 0.8)])
            .assigned(BO, "Purge", assigned)
    };
    let ask = json!({"wanted": [{"mission": "Purge", "target": "Kenya"}]});
    let in_odds = game("Peru").answer(ask.clone()).to_string();
    assert!(!in_odds.contains("could not be matched"), "{in_odds}");
    let not_in_odds = game("Laos").answer(ask).to_string();
    assert_has(&not_in_odds, &["could not be matched"]);
}

#[test]
fn an_alternative_has_only_what_differs_from_the_plan() {
    let game = Game::new()
        .odds(AMARA, "Purge", KENYA, &[(0.0, 0.9)])
        .odds(BO, "Coup", PERU, &[(0.0, 0.8)])
        .odds(CY, "Coup", PERU, &[(0.0, 0.7)]);
    let a = game.answer(json!({"wanted": [{"mission": "Purge"}, {"mission": "Coup"}]}));
    let other = &a["alternatives"][0];
    assert_eq!(missions(other), ["Cy, Coup, Peru, 0"], "{a:#}");
    let name = |who: (i64, &str)| who.1.to_string();
    assert_eq!(other["as_in_plan"], json!([name(AMARA)]));
    assert_eq!(other["not_used"], json!([name(BO)]));
    assert_eq!(other.get("control_points"), None);
    assert_eq!(other.get("resources"), None);
    assert!(
        a["alternatives_note"]
            .as_str()
            .is_some_and(|note| note.contains("as in `plan`"))
    );
}

#[test]
fn a_step_above_the_stock_is_never_planned() {
    let mut game = Game::new().odds(AMARA, "Purge", (1, "Kenya"), &[(8.0, 0.3), (16.0, 0.9)]);
    // The stock has grown since.
    game.list("entries")[0]["chances"][1]["above_stock"] = json!(true);
    let answer = game.answer(json!({"wanted": [{"mission": "Purge"}], "price": free()}));
    let planned = &answer["plan"]["missions"][0];
    assert_eq!(planned["spend"], 8.0, "{answer:#}");
    assert_eq!(planned.get("next_step"), None);
}

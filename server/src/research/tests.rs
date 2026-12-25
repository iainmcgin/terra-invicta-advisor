use std::fs;

use serde_json::json;

use super::report::MONTHS;
use super::*;

const SNAPSHOT: &str = include_str!("../../../contract/samples/snapshot.json");

pub(super) fn record(id: &str, cost: u32, prereqs: &[&str], more: Value) -> Value {
    let mut record = json!({
        "dataName": id,
        "friendlyName": format!("The {id}"),
        "researchCost": cost,
        "prereqs": prereqs,
        "techCategory": "Energy",
        "factionAvailableChance": 40,
        "initialUnlockChance": 5,
        "deltaUnlockChance": 10,
        "maxUnlockChance": 60,
    });
    let fields = more.as_object().unwrap().clone();
    record.as_object_mut().unwrap().extend(fields);
    record
}

/// A game folder and the snapshot of one campaign in it.
pub(super) struct Game {
    pub(super) dir: tempfile::TempDir,
    pub(super) snapshot: Value,
}

impl Game {
    /// Nothing is finished, and every project whose name does not begin with `Secret`
    /// is shown.
    pub(super) fn new(techs: Vec<Value>, projects: Vec<Value>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let visible: Vec<Value> = projects
            .iter()
            .map(|p| p["dataName"].clone())
            .filter(|name| !name.as_str().unwrap().starts_with("Secret"))
            .collect();
        for (file, records) in [
            ("TITechTemplate.json", techs),
            ("TIProjectTemplate.json", projects),
            ("TIHabModuleTemplate.json", Vec::new()),
            ("TIMissionTemplate.json", Vec::new()),
        ] {
            fs::write(dir.path().join(file), Value::from(records).to_string()).unwrap();
        }
        let mut snapshot: Value = serde_json::from_str(SNAPSHOT).unwrap();
        snapshot["research"] = json!({
            "techs": [],
            "finished_techs": [],
            "my_projects": [],
            "available_projects": [],
            "completed_projects": [],
            "visible_projects": visible,
        });
        let mut game = Self { dir, snapshot };
        game.player()["current_projects"] = json!([]);
        game.player()["monthly_income"]["Research"] = json!(100.0);
        game
    }

    pub(super) fn player(&mut self) -> &mut Value {
        &mut self.snapshot["factions"][0]
    }

    pub(super) fn set(mut self, list: &str, value: Value) -> Self {
        self.snapshot["research"][list] = value;
        self
    }

    pub(super) fn templates(&self) -> Templates {
        Templates {
            dir: self.dir.path().to_path_buf(),
        }
    }

    pub(super) fn typed(&self) -> Snapshot {
        serde_json::from_value(self.snapshot.clone()).unwrap()
    }

    fn try_path(&self, target: &str) -> Result<Value, String> {
        research_path(&self.templates(), &self.typed(), target, None)
    }

    fn path(&self, target: &str) -> Value {
        self.try_path(target).unwrap()
    }
}

pub(super) fn none() -> Value {
    json!({})
}

pub(super) fn slot(id: &str, progress: f64, cost: f64) -> Value {
    json!({ "data_name": id, "name": id, "progress": progress, "cost": cost, "leader": null })
}

pub(super) fn own_slot(id: &str, progress: f64, cost: f64) -> Value {
    json!({ "data_name": id, "name": id, "progress": progress, "cost": cost })
}

fn ids(answer: &Value) -> Vec<&str> {
    let steps = answer["steps"].as_array().unwrap();
    steps
        .iter()
        .map(|s| s["data_name"].as_str().unwrap())
        .collect()
}

/// Techs A, B (needs A) and C, and the project P that needs B and C.
pub(super) fn small() -> Game {
    Game::new(
        vec![
            record("A", 100, &[], none()),
            record("B", 200, &["A"], none()),
            record("C", 300, &[], none()),
        ],
        vec![record("P", 1000, &["B", "C"], none())],
    )
}

#[test]
fn every_unfinished_prerequisite_comes_before_what_needs_it() {
    let answer = small().path("P");

    assert_eq!(ids(&answer), ["A", "C", "B", "P"]);
    assert_eq!(answer["total"]["points_left"], 1600.0);
    assert_eq!(answer["total"]["in_global_techs"], 600.0);
    assert_eq!(answer["total"]["in_your_projects"], 1000.0);
    assert_eq!(answer["total"]["at_least"], false);
    assert_eq!(
        answer["total"]["months_if_all_your_research_went_into_it"],
        16.0
    );
    assert_eq!(answer["target"]["status"], "locked");
}

#[test]
fn finished_prerequisites_are_left_out() {
    let answer = small()
        .set("finished_techs", json!(["A", "C"]))
        .path("The P");

    assert_eq!(ids(&answer), ["B", "P"]);
    assert_eq!(answer["steps"][0]["status"], "available");
}

#[test]
fn progress_and_cost_come_from_the_snapshot() {
    let game = small().set("techs", json!([slot("C", 120.0, 300.0)]));

    let answer = game.path("P");

    assert_eq!(ids(&answer)[0], "C", "what is in progress goes first");
    assert_eq!(answer["steps"][0]["points_left"], 180.0);
    assert_eq!(answer["total"]["points_left"], 1480.0);
}

#[test]
fn what_is_in_progress_shows_the_research_speed_for_the_other_costs() {
    let game = small().set("techs", json!([slot("C", 0.0, 150.0)]));

    let answer = game.path("P");

    assert_eq!(answer["inputs"]["research_speed"], 2.0);
    assert_eq!(answer["target"]["cost"], 500.0);
    assert_eq!(answer["total"]["points_left"], 800.0);
}

#[test]
fn disagreeing_costs_give_base_costs_with_a_warning() {
    let slots = json!([slot("A", 0.0, 50.0), slot("C", 0.0, 300.0)]);

    let answer = small().set("techs", slots).path("P");

    assert_eq!(answer["inputs"]["research_speed"], Value::Null);
    assert_eq!(answer["target"]["cost"], 1000.0);
    assert!(
        answer["assumptions"]
            .to_string()
            .contains("They are wrong if")
    );
}

#[test]
fn status_is_said_first() {
    let done = || small().set("finished_techs", json!(["A", "B", "C"]));
    for (game, status, part) in [
        (small(), "locked", "3 global techs and 0 own projects"),
        (done(), "waiting_to_unlock", "not unlocked"),
        (
            done().set("available_projects", json!(["P"])),
            "available",
            "you can start it now",
        ),
        (
            done().set("my_projects", json!([own_slot("P", 250.0, 1000.0)])),
            "in_progress",
            "250 of 1000 points",
        ),
        (
            done().set("completed_projects", json!(["P"])),
            "completed",
            "already completed",
        ),
    ] {
        let answer = game.path("P");

        assert_eq!(answer["target"]["status"], status);
        let text = answer["answer"].as_str().unwrap();
        assert!(text.contains(part), "no {part:?} in: {text}");
    }
}

/// It can come from another faction, without its prerequisites.
#[test]
fn an_available_project_needs_nothing_more() {
    let answer = small().set("available_projects", json!(["P"])).path("P");

    assert_eq!(ids(&answer), ["P"]);
}

/// The first alternative stands in for the first prerequisite only.
#[test]
fn an_alternative_replaces_the_prerequisite_in_its_place() {
    let game = |finished| {
        let techs = ["A", "B", "C"].map(|id| record(id, 100, &[], none()));
        let more = json!({"altPrereq0": "C"});
        Game::new(techs.into(), vec![record("P", 1, &["A", "B"], more)])
            .set("finished_techs", json!([finished]))
    };

    assert_eq!(ids(&game("C").path("P")), ["B", "P"]);
    assert_eq!(ids(&game("B").path("P")), ["A", "P"]);
}

#[test]
fn the_cheaper_alternative_is_taken_and_the_other_named() {
    let game = |first, second| {
        let techs = vec![
            record("A", first, &[], none()),
            record("B", second, &[], none()),
        ];
        let more = json!({"altPrereq0": "B"});
        Game::new(techs, vec![record("P", 1, &["A"], more)]).path("P")
    };

    let (a, b) = (game(10, 20), game(20, 10));

    assert_eq!(ids(&a), ["A", "P"]);
    assert_eq!(a["alternatives"][0]["instead_of"], "The B");
    assert_eq!(ids(&b), ["B", "P"]);
    assert_eq!(b["alternatives"][0]["used"], "The B");
}

/// Alone, A is cheaper than B. But P needs B anyway.
#[test]
fn an_alternative_needed_elsewhere_costs_nothing_more() {
    let techs = vec![record("A", 10, &[], none()), record("B", 50, &[], none())];
    let projects = vec![
        record("Q", 1, &["A"], json!({"altPrereq0": "B"})),
        record("P", 1, &["Q", "B"], none()),
    ];

    let answer = Game::new(techs, projects).path("P");

    assert_eq!(ids(&answer), ["B", "Q", "P"]);
}

#[test]
fn a_circle_is_avoided_or_reported() {
    let projects = |alternative: Value| {
        vec![
            record("P", 1, &["Q"], none()),
            record("Q", 1, &["P"], alternative),
        ]
    };
    let techs = || vec![record("A", 100, &[], none())];

    let around = Game::new(techs(), projects(json!({"altPrereq0": "A"})));
    assert_eq!(ids(&around.path("P")), ["A", "Q", "P"]);
    let stuck = Game::new(techs(), projects(none())).try_path("P");
    assert!(stuck.unwrap_err().contains("circle"));
}

#[test]
fn a_hidden_prerequisite_is_only_said_to_exist() {
    let secret = |id| record(id, 31337, &["C"], none());
    let mut game = small();
    let projects = vec![
        secret("SecretOne"),
        secret("SecretTwo"),
        record("P", 1000, &["B", "SecretOne", "SecretTwo"], none()),
    ];
    fs::write(
        game.dir.path().join("TIProjectTemplate.json"),
        Value::from(projects).to_string(),
    )
    .unwrap();
    game = game.set("visible_projects", json!(["P"]));

    let answer = game.path("P");

    let text = answer.to_string();
    assert!(text.contains("does not show yet"), "{text}");
    for secret in ["Secret", "31337", "The C", "two"] {
        assert!(!text.contains(secret), "{secret} is in: {text}");
    }
    assert_eq!(answer["total"]["at_least"], true);
    assert_eq!(ids(&answer), ["A", "B", "P"]);
}

#[test]
fn a_hidden_alternative_is_not_mentioned() {
    let techs = vec![record("A", 500, &[], none())];
    let projects = vec![
        record("SecretOne", 1, &[], none()),
        record("P", 1, &["SecretOne"], json!({"altPrereq0": "A"})),
    ];

    let answer = Game::new(techs, projects).path("P");

    assert_eq!(ids(&answer), ["A", "P"]);
    assert_eq!(answer.get("alternatives"), None);
    assert_eq!(answer["total"]["at_least"], false);
}

#[test]
fn a_hidden_target_gets_the_answer_of_lookup_template() {
    let game = Game::new(vec![], vec![record("SecretOne", 1, &[], none())]);
    for name in ["SecretOne", "the secretone", "Nonesuch", " "] {
        let lookup = game.templates().lookup(Project, name, Some(&game.typed()));

        assert_eq!(game.try_path(name).unwrap_err(), lookup.unwrap_err());
    }
}

#[test]
fn a_name_of_both_a_tech_and_a_project_is_ambiguous() {
    let twin = |id| record(id, 1, &[], json!({"friendlyName": "Twin"}));
    let game = Game::new(vec![twin("T")], vec![twin("P"), twin("SecretOne")]);

    let error = game.try_path("twin").unwrap_err();

    assert!(error.contains("T, P."), "{error}");
    assert_eq!(game.path("p")["target"]["data_name"], "P");
}

/// Unknown is not zero.
#[test]
fn a_repeated_project_has_an_unknown_cost() {
    let repeatable = || {
        let more = json!({"repeatable": true});
        Game::new(vec![], vec![record("P", 100, &[], more)]).set("available_projects", json!(["P"]))
    };

    assert_eq!(repeatable().path("P")["target"]["cost"], 100.0);
    let again = repeatable()
        .set("completed_projects", json!(["P"]))
        .path("P");
    assert_eq!(again["target"]["status"], "available");
    assert_eq!(again["target"]["cost"], Value::Null);
    assert_eq!(again["target"]["cost_at_least"], 200.0);
    assert_eq!(again["target"]["unknown"], json!(["cost", "points_left"]));
    assert_eq!(again["total"]["at_least"], true);
    assert_eq!(again["total"]["points_left"], 200.0);
}

#[test]
fn a_paused_project_has_unknown_progress() {
    let mut game = small().set("available_projects", json!(["P"]));
    game.player()["current_projects"] = json!(["P"]);

    let answer = game.path("P");

    assert_eq!(answer["target"]["cost"], 1000.0);
    assert_eq!(answer["target"]["points_left"], Value::Null);
    assert_eq!(answer["total"]["at_least"], true);
    let months = "months_if_all_your_research_went_into_it";
    for unknown in ["points_left", "in_your_projects", months] {
        assert_eq!(answer["total"][unknown], Value::Null, "{unknown} is not 0");
    }
    assert_eq!(answer["total"]["in_global_techs"], 0.0);
    assert_eq!(
        answer["total"]["unknown"],
        json!(["in_your_projects", months, "points_left"])
    );
    let summary = answer["answer"].as_str().unwrap();
    assert!(
        summary.contains("started before, progress unknown"),
        "{summary}"
    );
    assert!(answer["assumptions"].to_string().contains("paused"));
}

/// Finished, and the slot closed: the mod leaves it out of `my_projects`.
#[test]
fn a_finished_repeatable_project_in_a_closed_slot_starts_again_from_0() {
    let project = record("P", 1000, &[], json!({"repeatable": true}));
    let mut game = Game::new(vec![], vec![project])
        .set("available_projects", json!(["P"]))
        .set("completed_projects", json!(["P"]))
        .set("project_slots", json!([]));
    game.player()["current_projects"] = json!(["P"]);

    let answer = game.path("P");

    let summary = answer["answer"].as_str().unwrap();
    assert!(!summary.contains("progress unknown"), "{summary}");
    assert!(!summary.contains("paused"), "{summary}");
}

#[test]
fn a_paused_project_counts_with_the_progress_it_has() {
    let mut paused = own_slot("P", 250.0, 1000.0);
    paused["paused"] = json!(true);
    let mut game = small()
        .set("available_projects", json!(["P"]))
        .set("my_projects", json!([paused]));
    game.player()["current_projects"] = json!(["P"]);

    let answer = game.path("P");

    assert_eq!(answer["target"]["status"], "available");
    assert_eq!(answer["target"]["points_left"], 750.0);
    assert_eq!(answer["total"]["points_left"], 750.0);
    let summary = answer["answer"].as_str().unwrap();
    assert!(summary.contains("paused at 250"), "{summary}");
    assert!(!answer["assumptions"].to_string().contains("paused"));
}

/// P can be picked, and the player's projects and slots are as given.
fn with_slots(mine: Value, slots: Value) -> Game {
    small()
        .set("available_projects", json!(["P"]))
        .set("my_projects", mine)
        .set("project_slots", slots)
}

fn open_slot(number: u8, needs_pick: bool) -> Value {
    json!({"slot_number": number, "opened_by": "always", "open": true, "needs_pick": needs_pick})
}

#[test]
fn a_project_that_can_start_says_which_slot_is_free() {
    let closed = json!({"slot_number": 3, "opened_by": "hab", "open": false});
    let answer = |slots| {
        let answer = with_slots(json!([]), slots).path("P");
        answer["answer"].as_str().unwrap().to_string()
    };
    let free = answer(json!([open_slot(1, false), open_slot(2, true), closed]));
    assert!(free.contains("Slot 2 needs a pick"), "{free}");
    let full = answer(json!([open_slot(1, false), closed]));
    assert!(full.contains("Every open slot is in use"), "{full}");
    assert!(full.contains("keeps its progress"), "{full}");
    // The mod could not read them.
    let unread = answer(Value::Null);
    assert!(!unread.to_lowercase().contains("slot"), "{unread}");
}

#[test]
fn a_project_whose_slot_has_no_weight_gets_no_research() {
    let summary = |weight: f64| {
        let mut mine = own_slot("P", 250.0, 1000.0);
        mine["my_weight"] = json!(weight);
        let answer = with_slots(json!([mine]), json!([open_slot(1, false)])).path("P");
        answer["answer"].as_str().unwrap().to_string()
    };
    assert!(summary(0.0).contains("gets no research"));
    assert!(!summary(1.0).contains("gets no research"));
}

/// `SetProjectInSlot` sets the points to 0 when it replaces a finished project.
#[test]
fn a_repeatable_project_that_is_finished_starts_again_from_0() {
    let mut finished = own_slot("R", 200.0, 200.0);
    finished["completed"] = json!(true);
    let game = |mine: Value| {
        let project = record("R", 100, &[], json!({"repeatable": true}));
        Game::new(vec![record("A", 100, &[], none())], vec![project])
            .set("completed_projects", json!(["R"]))
            .set("available_projects", json!(["R"]))
            .set("my_projects", json!([mine]))
    };
    let answer = game(finished.clone()).path("R");
    assert_eq!(answer["target"]["status"], "available");
    // The mod asks for the cost after the count has gone up.
    assert_eq!(answer["target"]["cost"], 200.0);
    assert_eq!(answer["target"]["points_left"], 200.0);
    finished["completed"] = json!(false);
    finished["progress"] = json!(50.0);
    let answer = game(finished).path("R");
    assert_eq!(answer["target"]["status"], "in_progress");
    assert_eq!(answer["target"]["points_left"], 150.0);
    let assumptions = answer["assumptions"].to_string();
    assert!(!assumptions.contains("only just been finished"));
}

/// Four tools speak of the player's projects.
#[test]
fn the_tools_agree_about_the_projects_of_the_player() {
    let project = |id| record(id, 1000, &[], json!({"repeatable": id == "Again"}));
    let mut running = own_slot("Running", 250.0, 1000.0);
    running["paused"] = json!(false);
    let mut paused = own_slot("Paused", 400.0, 1000.0);
    paused["paused"] = json!(true);
    let mut again = own_slot("Again", 2000.0, 2000.0);
    again["paused"] = json!(false);
    again["completed"] = json!(true);
    let ids = ["Running", "Paused", "Again", "New"];
    let mut game = Game::new(vec![record("A", 100, &[], none())], ids.map(project).into())
        .set("available_projects", json!(ids))
        .set("completed_projects", json!(["Again"]))
        .set("my_projects", json!([running, paused, again]))
        .set(
            "project_slots",
            json!([open_slot(1, false), open_slot(2, true)]),
        );
    game.player()["current_projects"] = json!(["Running", "Paused", "Again"]);

    let research = crate::campaign::get_research(&game.typed(), &[]);
    let (rows, _) = table::rows(&game.templates(), &game.typed()).unwrap();
    for (id, status, left, is_paused) in [
        ("Running", "in_progress", 750.0, false),
        ("Paused", "available", 600.0, true),
        ("Again", "available", 2000.0, false),
        ("New", "available", 1000.0, false),
    ] {
        let path = game.path(id)["target"].clone();
        let next =
            next_techs(&game.templates(), &game.typed(), Some(id)).unwrap()["project"].clone();
        let row = rows.iter().find(|row| row["id"] == id).unwrap();
        for answer in [&path, &next, row] {
            assert_eq!(answer["status"], status, "{answer}");
            assert_eq!(answer["points_left"], left, "{answer}");
            let said = answer.get("paused").and_then(Value::as_bool);
            assert_eq!(said.unwrap_or_default(), is_paused, "{answer}");
        }
        let mine = research["my_projects"].as_array().unwrap().iter();
        if let Some(mine) = mine.into_iter().find(|p| p["data_name"] == id) {
            assert_eq!(mine["paused"], is_paused);
            assert_eq!(mine["finished"], id == "Again");
            assert_eq!(mine["cost"], path["cost"]);
        }
    }
}

/// `current_projects` tells it even if the progress is not in the file.
#[test]
fn a_project_paused_under_an_older_mod_is_paused_too() {
    let mut game = small().set("available_projects", json!(["P"]));
    game.player()["current_projects"] = json!(["P"]);
    assert_eq!(game.path("P")["target"]["paused"], true);
}

#[test]
fn an_end_game_tech_needs_every_other_tech_to_be_under_way() {
    let end = || record("End", 1000, &[], json!({"endGameTech": true}));
    let techs = vec![
        end(),
        record("A", 100, &[], none()),
        record("B", 200, &["A"], none()),
        record("C", 300, &[], none()),
    ];
    let game = Game::new(techs, vec![]);

    let answer = game.path("End");
    assert_eq!(ids(&answer), ["A", "C", "B", "End"]);

    let game = game
        .set("finished_techs", json!(["A", "B"]))
        .set("techs", json!([slot("C", 0.0, 300.0)]));
    assert_eq!(game.path("End")["target"]["status"], "available");

    let game = game.set("finished_techs", json!(["A", "B", "C", "End"]));
    assert_eq!(game.path("End")["target"]["cost_at_least"], 2000.0);
}

#[test]
fn a_one_time_project_of_a_rival_is_closed_but_counts_as_done() {
    let once = json!({"oneTimeGlobally": true});
    let mut game = Game::new(
        vec![],
        vec![
            record("Once", 500, &[], once),
            record("P", 1, &["Once"], none()),
        ],
    );
    assert!(
        game.path("P")["conditions"]
            .to_string()
            .contains("The Once")
    );

    game.snapshot["factions"][1]["completed_projects"] = json!(["Once", "P"]);

    assert_eq!(ids(&game.path("P")), ["P"]);
    let closed = game.path("Once");
    assert_eq!(closed["target"]["status"], "closed");
    assert!(closed["answer"].as_str().unwrap().contains("closed to you"));
}

#[test]
fn unlock_chance_is_that_of_the_players_faction() {
    let target = |always: &str, faction: &str| {
        let more = json!({"factionAlways": always});
        let mut game = Game::new(vec![], vec![record("P", 1, &[], more)]);
        game.snapshot["player_faction"]["name"] = json!(faction);
        game.path("P")["target"].clone()
    };
    let chance = |always, faction| target(always, faction)["unlock_chance_at_least"].clone();

    assert_eq!(chance("ResistCouncil", "The Resistance"), 100.0);
    assert_eq!(chance("EscapeCouncil", "The Resistance"), 40.0);
    assert_eq!(chance("Random", "Some Mod"), 40.0);
    let unknown = target("EscapeCouncil", "Some Mod");
    assert_eq!(unknown["unlock_chance_at_least"], Value::Null);
    assert_eq!(unknown["unknown"], json!(["unlock_chance_at_least"]));
}

/// 5, 10 and 60 in the test's files.
#[test]
fn monthly_unlock_numbers_are_left_out() {
    let answer = Game::new(vec![], vec![record("P", 1, &[], none())]).path("P");

    let target = answer["target"].as_object().unwrap();
    let mut fields: Vec<&str> = target.keys().map(String::as_str).collect();
    fields.sort_unstable();
    assert_eq!(
        fields,
        [
            "cost",
            "data_name",
            "name",
            "points_left",
            "status",
            "type",
            "unlock_chance_at_least"
        ]
    );
    let text = answer.to_string();
    assert!(text.contains("rises month by month"), "{text}");
    for field in ["first_month", "monthly_"] {
        assert!(!text.contains(field), "{field} is in: {text}");
    }
}

#[test]
fn a_required_nation_is_a_condition() {
    let more = json!({"requiresNation": "XYZ"});
    let answer = Game::new(vec![], vec![record("P", 1, &[], more)]).path("P");

    let conditions = answer["conditions"].to_string();
    assert!(conditions.contains("nation exists"), "{conditions}");
}

#[test]
fn a_given_research_rate_replaces_the_income() {
    let game = small();
    let ask = |rate| research_path(&game.templates(), &game.typed(), "P", Some(rate));

    let answer = ask(" 320 ").unwrap();

    assert_eq!(answer["inputs"]["research_per_month_from"], "you");
    assert_eq!(
        answer["total"]["months_if_all_your_research_went_into_it"],
        5.0
    );
    for bad in ["", "0", "-5", "many", "inf", "NaN", "1,000"] {
        let error = ask(bad).unwrap_err();
        assert!(error.contains("number above 0"), "{bad}: {error}");
    }
}

#[test]
fn an_unknown_income_gives_no_months() {
    let mut game = small();
    game.player()["monthly_income"]
        .as_object_mut()
        .unwrap()
        .remove("Research");

    let answer = game.path("P");

    assert_eq!(
        answer["total"]["months_if_all_your_research_went_into_it"],
        Value::Null
    );
    assert!(answer["months_note"].is_string());
    assert_eq!(answer["total"]["unknown"], json!([MONTHS]));
    let unknown = answer["inputs"]["unknown"].as_array().unwrap();
    assert!(unknown.contains(&json!("research_per_month")), "{answer}");
}

#[test]
fn a_long_path_is_cut_but_its_totals_are_whole() {
    let names: Vec<String> = (0..150).map(|i| format!("Tech{i:03}")).collect();
    let techs = names.iter().enumerate().map(|(i, name)| {
        let before = i.checked_sub(1).map(|i| names[i].as_str());
        record(name, 10, before.as_slice(), none())
    });

    let answer = Game::new(techs.collect(), vec![]).path("Tech149");

    let (steps, later) = (&answer["steps"], &answer["later_steps"]);
    let shown = steps.as_array().unwrap().len() + later.as_array().unwrap().len();
    assert_eq!(answer["total"]["techs"], 150);
    assert_eq!(answer["total"]["points_left"], 1500.0);
    let cut = answer["cut"].as_str().unwrap();
    assert!(
        cut.contains(&format!("{} are not listed", 150 - shown)),
        "{cut}"
    );
    assert!(answer.to_string().len() < 6000);
}

#[test]
#[ignore = "needs the installed game's files: run `just check-game`"]
fn real_paths_end_in_order_and_name_nothing_hidden() {
    let templates = Templates {
        dir: crate::real_game::templates(),
    };
    let records = templates.read_all().expect("all four files are usable");
    let projects = |shown: &dyn Fn(&Record) -> bool| -> Vec<String> {
        let shown = records.iter().filter(|(t, r)| *t == Project && shown(r));
        shown
            .map(|(_, r)| text(r, "dataName").to_string())
            .collect()
    };
    let enabled = |r: &Record| r.get("disable") != Some(&Value::Bool(true));
    let mut campaigns = vec![
        ("start, all shown", projects(&enabled), vec![], vec![]),
        (
            "start, no xenology",
            projects(&|r| enabled(r) && r["techCategory"] != "Xenology"),
            vec![],
            vec![],
        ),
        (
            "every third shown",
            projects(&enabled).into_iter().step_by(3).collect(),
            vec![],
            vec![],
        ),
    ];
    // A copy of the player's file, if there is one. Never in the repository.
    let live = std::env::var_os("ADVISOR_TEST_SNAPSHOT").map(|path| {
        let bytes = fs::read(path).expect("the snapshot can be read");
        serde_json::from_slice::<Snapshot>(&bytes).expect("a snapshot")
    });
    if let Some(live) = &live {
        let research = &live.research;
        campaigns.push((
            "live",
            research.visible_projects.clone(),
            research.finished_techs.clone(),
            research.completed_projects.clone(),
        ));
    }

    for (label, visible, finished, completed) in campaigns {
        let s = match (&live, label) {
            (Some(live), "live") => live.clone(),
            _ => {
                let game = Game::new(vec![], vec![])
                    .set("visible_projects", json!(visible))
                    .set("finished_techs", json!(finished))
                    .set("completed_projects", json!(completed));
                game.typed()
            }
        };
        let view = View::new(&records, Some(&s));
        let research = Research::new(&records, &view, &s);
        let shown: Vec<Node> = records
            .iter()
            .filter(|(t, r)| matches!(t, Tech | Project) && view.shows(*t, r))
            .map(|(t, record)| Node { t: *t, record })
            .collect();
        let hidden: Vec<String> = records
            .iter()
            .filter(|(t, r)| *t == Project && !view.shows(*t, r))
            .map(|(_, r)| text(r, "dataName").to_string())
            .collect();
        let (mut steps, mut incomplete, mut longest, mut choices) = (0, 0, 0, 0);
        let mut sizes = Vec::new();
        for target in &shown {
            let answer = research_path(&templates, &s, target.id(), None);
            let answer = answer.unwrap_or_else(|e| panic!("{}: {e}", target.id()));
            let text = answer.to_string();
            for id in &hidden {
                assert!(!text.contains(&format!("\"{id}\"")), "{id} in {text}");
            }
            sizes.push((text.chars().count(), target.id()));
            if answer.get("steps").is_none() {
                continue;
            }
            choices = choices.max(research.choices(*target).len());
            let (path, second, all_compared) = research.best_path(*target).expect("no circle");
            assert!(all_compared, "{}", target.id());
            let mut before = HashSet::new();
            for step in &path.steps {
                for (i, need) in research.needs(*step).into_iter().enumerate() {
                    if let Need::AnyOf(options) = need {
                        let used = options[usize::from(second.contains(&(step.id(), i)))];
                        assert!(before.contains(used.id()), "{} is too early", step.id());
                    }
                }
                assert!(before.insert(step.id()), "{} is there twice", step.id());
                let found = view.lookup(step.t, step.id());
                assert!(found.is_ok(), "{} is refused", step.id());
            }
            assert_eq!(path.steps.last().map(|s| s.id()), Some(target.id()));
            steps += path.steps.len();
            longest = longest.max(path.steps.len());
            incomplete += usize::from(path.needs_hidden);
        }
        sizes.sort_unstable();
        println!(
            "{label}: {} targets, {steps} steps, longest {longest}, {incomplete} need something \
             hidden, at most {choices} choices, largest answer {:?}",
            shown.len(),
            sizes.last()
        );
        assert!(sizes.last().is_some_and(|(size, _)| *size <= 6000));
    }
}

#[test]
fn a_certain_unlock_is_never_called_lost() {
    let more = json!({"factionAvailableChance": 100});
    let answer = Game::new(vec![], vec![record("P", 1, &[], more)]).path("P");

    assert_eq!(answer["target"]["status"], "waiting_to_unlock");
    assert_eq!(answer["target"]["unlock_chance_at_least"], 100.0);
    let text = answer.to_string();
    assert!(text.contains("cannot fail"), "{text}");
    for wrong in ["failed", "fails", "made already"] {
        assert!(!text.contains(wrong), "{wrong} is in: {text}");
    }
}

#[test]
fn the_roll_of_a_waiting_project_is_not_still_ahead() {
    let answer = Game::new(vec![], vec![record("P", 1, &[], none())]).path("P");

    for part in ["answer", "assumptions"] {
        let text = answer[part].to_string();
        assert!(text.contains("normally been made already"), "{text}");
    }
    let locked = small().path("P").to_string();
    assert!(!locked.contains("made already"), "{locked}");
}

#[test]
fn a_cut_path_names_the_projects_that_may_not_unlock() {
    let names: Vec<String> = (0..60).map(|i| format!("P{i:03}")).collect();
    let projects = names.iter().enumerate().map(|(i, name)| {
        let before = i.checked_sub(1).map(|i| names[i].as_str());
        let chance = if i == 50 { 40 } else { 100 };
        let more = json!({"factionAvailableChance": chance});
        record(name, 10, before.as_slice(), more)
    });

    let answer = Game::new(vec![], projects.collect()).path("P059");

    assert_eq!(
        answer["cut_projects_with_unlock_chance_below_100"],
        json!(["The P050 (40%)"])
    );
}

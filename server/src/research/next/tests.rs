use std::fs;

use super::super::tests::{Game, none, record, slot, small};
use super::*;

fn next(game: &Game, name: Option<&str>) -> Value {
    next_techs(&game.templates(), &game.typed(), name).expect("an answer")
}

fn names(list: &Value) -> Vec<&str> {
    let list = list.as_array().expect("a list");
    list.iter().map(|n| n["name"].as_str().unwrap()).collect()
}

fn with_file(game: &Game, file: &str, contents: &str) {
    let path = game.dir.path().join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

#[test]
fn only_techs_that_can_be_picked_now_are_listed() {
    let game = small()
        .set("finished_techs", json!(["A"]))
        .set("techs", json!([slot("C", 10.0, 300.0)]));
    let answer = next(&game, None);

    // A is finished and C is in progress.
    let said = answer["answer"].as_str().unwrap();
    assert!(
        said.contains("in progress are not listed: `get_research`"),
        "{said}"
    );
    assert_eq!(names(&answer["techs"]), ["The B"]);
    assert_eq!(answer["techs"][0]["category"], "Energy");
    assert_eq!(answer["techs"][0]["cost"], 200.0);
}

#[test]
fn what_only_it_holds_back_is_apart_from_what_needs_more() {
    let game = small();
    let answer = next(&game, None);
    let techs = &answer["techs"];
    assert_eq!(names(techs), ["The A", "The C"]);
    assert_eq!(names(&techs[0]["opens"]), ["The B"]);
    assert_eq!(techs[0]["also_needed_for"], json!([]));
    assert_eq!(techs[1]["opens"], json!([]));
    assert_eq!(techs[1]["also_needed_for"], json!(["The P"]));
    let answer = next(&game, Some("C"));
    let more = &answer["tech"]["also_needed_for"][0];
    assert_eq!(more["name"], "The P");
    assert_eq!(more["still_needs"], json!(["The B"]));

    let game = small().set("finished_techs", json!(["A", "B"]));
    let answer = next(&game, None);
    let project = &answer["techs"][0]["opens"][0];
    assert_eq!(project["name"], "The P");
    assert_eq!(project["type"], "project");
    assert_eq!(project["unlock_chance_at_least"], 40.0);
}

#[test]
fn either_of_two_prerequisites_opens_what_needs_one() {
    let game = Game::new(
        vec![record("A", 1, &[], none()), record("B", 1, &[], none())],
        vec![record("P", 1, &["A"], json!({"altPrereq0": "B"}))],
    );
    let answer = next(&game, Some("B"));
    let opened = &answer["tech"]["opens"][0];
    assert_eq!(opened["name"], "The P");
    assert_eq!(opened["also_opened_by"], json!(["The A"]));
}

/// The answer must be the same with and without the hidden project in the files.
#[test]
fn a_hidden_project_behind_a_tech_leaves_no_trace() {
    let techs = || vec![record("A", 100, &[], none())];
    let secret = record("Secret", 5, &["A"], none());
    let module = json!([{"dataName": "SecretLab", "requiredProjectName": "Secret"}]).to_string();
    let hiding = Game::new(techs(), vec![secret]);
    with_file(&hiding, "TIHabModuleTemplate.json", &module);
    let plain = Game::new(techs(), vec![]);

    for name in [None, Some("A")] {
        let mut answers = [next(&hiding, name), next(&plain, name)];
        // It names the temporary folder.
        for answer in &mut answers {
            answer.as_object_mut().unwrap().remove("effects_note");
        }
        let [answer, expected] = answers;
        assert_eq!(answer, expected);
        assert!(!answer.to_string().contains("Secret"));
    }
}

#[test]
fn a_hidden_prerequisite_is_only_called_not_yet_visible() {
    let game = Game::new(
        vec![record("A", 100, &[], none())],
        vec![
            record("Secret", 5, &[], none()),
            record("SecretToo", 5, &[], none()),
            record("P", 5, &["A", "Secret", "SecretToo"], none()),
        ],
    );
    let answer = next(&game, Some("A"));
    let tech = &answer["tech"];
    assert_eq!(tech["opens"], json!([]));
    assert_eq!(
        tech["also_needed_for"][0]["still_needs"],
        json!(["something not yet visible"]),
        "how many there are is hidden too"
    );
    assert!(!answer.to_string().contains("Secret"));
}

#[test]
fn what_is_finished_closed_or_already_available_is_not_led_to() {
    let mut game = Game::new(
        vec![record("A", 100, &[], none())],
        vec![
            record("Done", 5, &["A"], none()),
            record("Available", 5, &["A"], none()),
            record("Taken", 5, &["A"], json!({"oneTimeGlobally": true})),
        ],
    )
    .set("completed_projects", json!(["Done"]))
    .set("available_projects", json!(["Available"]));
    game.snapshot["factions"][1]["completed_projects"] = json!(["Taken"]);
    assert_eq!(next(&game, None)["techs"][0]["opens"], json!([]));
}

#[test]
fn effects_and_modules_are_given_in_the_games_words() {
    let game = Game::new(
        vec![record("A", 100, &[], json!({"effects": ["Faster"]}))],
        vec![record(
            "P",
            5,
            &["A"],
            json!({"effects": ["Faster", "Silent"]}),
        )],
    );
    with_file(
        &game,
        "TIHabModuleTemplate.json",
        r#"[{"dataName": "Mine", "friendlyName": "Deep Mine", "requiredProjectName": "P"}]"#,
    );
    // The texts are beside the folder of the templates, as in the game.
    let templates = Templates {
        dir: game.dir.path().join("Templates"),
    };
    fs::create_dir(&templates.dir).unwrap();
    for entry in fs::read_dir(game.dir.path()).unwrap() {
        let path = entry.unwrap().path();
        if path.is_file() {
            fs::copy(&path, templates.dir.join(path.file_name().unwrap())).unwrap();
        }
    }
    with_file(
        &game,
        "Templates/TIEffectTemplate.json",
        r#"[{"dataName": "Faster", "value": 0.2}, {"dataName": "Silent", "value": 1}]"#,
    );
    with_file(
        &game,
        "Localization/en/TIEffectTemplate.en",
        "TIEffectTemplate.description.Faster=-We build {3} faster\n\
         TIEffectTemplate.description.Silent=<skip/>\n",
    );
    let answer = next_techs(&templates, &game.typed(), None).expect("an answer");
    let tech = &answer["techs"][0];
    assert_eq!(tech["effects"], json!(["We build 20% faster"]));
    assert_eq!(tech["opens"][0]["effects"], json!(["We build 20% faster"]));
    assert_eq!(tech["opens"][0]["hab_modules"], json!(["Deep Mine"]));
}

#[test]
fn without_the_effect_files_the_answer_says_so() {
    let answer = next(&small(), None);
    let note = answer["effects_note"].as_str().expect("a note");
    assert!(note.contains("left out"), "{note}");
}

#[test]
fn one_name_works_for_a_tech_that_cannot_be_picked_and_for_a_project() {
    let game = Game::new(
        vec![
            record("A", 100, &[], none()),
            record("B", 100, &["A"], none()),
        ],
        vec![
            record("P", 5, &["B"], none()),
            record("Q", 5, &["P"], none()),
        ],
    );
    let answer = next(&game, Some("the b"));
    assert_eq!(answer["tech"]["status"], "locked");
    assert_eq!(names(&answer["tech"]["opens"]), ["The P"]);
    let answer = next(&game, Some("P"));
    assert_eq!(names(&answer["project"]["opens"]), ["The Q"]);
    let hidden = next_techs(&game.templates(), &game.typed(), Some("Secret"));
    assert_eq!(
        hidden.expect_err("no such name"),
        super::super::research_path(&game.templates(), &game.typed(), "Secret", None)
            .expect_err("no such name")
    );
}

#[test]
fn many_techs_stay_short_and_none_disappears() {
    let techs: Vec<Value> = (0..60)
        .map(|i| record(&format!("Tech{i:02}"), 100, &[], none()))
        .collect();
    let projects = (0..60).map(|i| {
        let needs = format!("Tech{i:02}");
        record(&format!("Project{i:02}"), 5, &[&needs], none())
    });
    let game = Game::new(techs, projects.collect());
    let mut answer = next(&game, None);
    // It quotes a path and the system, so its length is not the same everywhere.
    answer.as_object_mut().unwrap().remove("effects_note");
    assert!(answer.to_string().chars().count() < 6250);
    assert!(answer["answer"].as_str().unwrap().starts_with("60 "));
    let shown = answer["techs"].as_array().unwrap().len();
    let short = answer["not_shown"].as_array().unwrap().len();
    let cut = answer["cut"].as_str().expect("a note");
    let unlisted = 60 - shown - short;
    assert!(cut.contains(&format!("{unlisted} more")), "{cut}");
}

/// A game folder with a long text for the effect `Long`.
fn with_long_effect(game: &Game) -> Templates {
    let templates = Templates {
        dir: game.dir.path().join("Templates"),
    };
    fs::create_dir(&templates.dir).unwrap();
    for entry in fs::read_dir(game.dir.path()).unwrap() {
        let path = entry.unwrap().path();
        if path.is_file() {
            fs::copy(&path, templates.dir.join(path.file_name().unwrap())).unwrap();
        }
    }
    let effect = r#"[{"dataName": "Long", "value": 1}]"#;
    with_file(game, "Templates/TIEffectTemplate.json", effect);
    let line = format!(
        "TIEffectTemplate.description.Long={}\n",
        "a long text ".repeat(20)
    );
    with_file(game, "Localization/en/TIEffectTemplate.en", &line);
    templates
}

/// Techs that each open one project with a long effect.
fn with_opened_effects(count: usize) -> Game {
    let techs = (0..count).map(|i| record(&format!("Tech{i:02}"), 100, &[], none()));
    let projects = (0..count).map(|i| {
        let needs = format!("Tech{i:02}");
        let effects = json!({"effects": ["Long"]});
        record(&format!("Project{i:02}"), 5, &[&needs], effects)
    });
    Game::new(techs.collect(), projects.collect())
}

/// Or the last categories would always be the ones without a word.
#[test]
fn effects_of_what_is_opened_go_before_whole_techs() {
    let game = with_opened_effects(18);
    let templates = with_long_effect(&game);
    let answer = next_techs(&templates, &game.typed(), None).expect("an answer");
    let techs = answer["techs"].as_array().unwrap();
    assert_eq!(techs.len(), 18);
    for tech in techs {
        assert_eq!(tech["opens"][0].get("effects"), None, "{tech}");
    }
    assert_eq!(answer.get("not_shown"), None);
    let cut = answer["cut"].as_str().expect("a note");
    assert!(cut.contains("`effects` of what these open"), "{cut}");

    let game = with_opened_effects(3);
    let templates = with_long_effect(&game);
    let answer = next_techs(&templates, &game.typed(), None).expect("an answer");
    assert!(answer["techs"][2]["opens"][0]["effects"].is_array());
    assert_eq!(answer.get("cut"), None);
}

/// Hidden ones are not counted.
#[test]
fn a_tech_that_is_not_shown_says_how_many_it_opens() {
    let game = with_opened_effects(60);
    let path = game.dir.path().join("TIProjectTemplate.json");
    let mut projects: Vec<Value> =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    for i in 0..60 {
        projects.push(record(
            &format!("Secret{i}"),
            5,
            &[&format!("Tech{i:02}")],
            none(),
        ));
    }
    fs::write(&path, Value::from(projects).to_string()).unwrap();
    let answer = next(&game, None);
    let line = answer["not_shown"][0].as_str().expect("a line");
    assert!(
        line.ends_with("(Energy, 100, opens 1, needed for 0 more)"),
        "{line}"
    );
}

#[test]
fn one_that_nothing_waits_for_alone_says_so() {
    let said = |name| {
        next(&small(), Some(name))["answer"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(
        said("C"),
        "Nothing that the game shows waits for The C alone; 1 needs it and something else."
    );
    assert_eq!(said("P"), "Nothing that the game shows waits for The P.");
    assert!(said("A").starts_with("The A is all that is still missing before 1 step"));
}

/// Whether there are any or not, so that the note does not tell which.
#[test]
fn every_answer_says_that_end_game_techs_are_not_listed() {
    let end = record("End", 1, &[], json!({"endGameTech": true}));
    let with_end = Game::new(vec![record("A", 1, &[], none()), end], vec![]);
    for (game, name) in [
        (&small(), None),
        (&small(), Some("P")),
        (&with_end, Some("A")),
    ] {
        let notes = next(game, name)["notes"].to_string();
        let note = "End-game techs need every other tech and are not listed.";
        assert!(notes.contains(note), "{notes}");
    }
}

#[test]
fn one_that_very_much_needs_is_cut_to_names() {
    let techs = vec![record("A", 1, &[], none()), record("B", 1, &[], none())];
    let projects = (0..80).map(|i| record(&format!("Project{i:02}"), 5, &["A", "B"], none()));
    let game = Game::new(techs, projects.collect());
    let answer = next(&game, Some("A"));
    assert!(answer.to_string().chars().count() < 6000);
    assert_eq!(answer["tech"]["also_needed_for"][79], "The Project79");
    assert!(answer["cut"].is_string());
}

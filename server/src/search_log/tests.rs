use super::*;
use crate::history::History;
use crate::history::tests::World;

const SPEND: f64 = 8.0;

fn ask(world: &World, history: &History, given: Value) -> Result<Value, String> {
    let s = world.typed();
    let given = given.as_object().unwrap().clone();
    let notes = history.notes(&s);
    search_log(
        &s,
        &given,
        &history.chronicle(&world.store(), &s),
        notes.as_ref(),
    )
}

fn found(world: &World, history: &History, given: Value) -> Value {
    ask(world, history, given).expect("an answer")
}

fn texts(answer: &Value) -> Vec<&str> {
    let entries = answer["entries"].as_array().expect("a list");
    entries
        .iter()
        .map(|e| e["text"].as_str().unwrap())
        .collect()
}

fn line(date: &str, text: &str, kind: &str) -> Value {
    json!({"date": date, "text": format!("{} March 2027: {text}", &date[8..]), "kind": kind})
}

/// A campaign with these events, and nothing else in its logs.
fn with_events(events: &[Value]) -> (World, History) {
    let mut world = World::new();
    world.snapshot["events"] = json!(events);
    world.snapshot["mission_log"] = json!([]);
    let history = world.history();
    world.on(&history, "2027-03-20");
    (world, history)
}

#[test]
fn what_the_game_forgot_is_still_found_with_its_report() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-03-15");
    world.snapshot["events"] = json!([]);
    world.snapshot["mission_log"] = json!([]);
    world.on(&history, "2027-06-15");
    let next = world.history();
    next.observe(&world.store());
    for history in [&history, &next] {
        let answer = found(
            &world,
            history,
            json!({"containing": "okafor public campaign"}),
        );
        assert_eq!(answer["found"], 1, "{answer:#}");
        let entry = &answer["entries"][0];
        assert_eq!(
            (&entry["kind"], &entry["date"]),
            (&json!("mission"), &json!("2027-03-01"))
        );
        assert!(
            entry["report"]
                .as_str()
                .unwrap()
                .contains("Success Chance 63%")
        );
        assert!(!entry["text"].as_str().unwrap().contains("2027"), "{entry}");
        assert!(
            answer["known"]
                .as_str()
                .unwrap()
                .contains("2027-03-15 to 2027-06-15"),
            "{answer:#}"
        );
    }
}

#[test]
fn all_words_must_be_there_and_each_begins_a_word() {
    let (world, history) = with_events(&[
        line("2027-03-10", "A purge in Germany.", "purge"),
        line("2027-03-11", "A coup in Germany.", "coup"),
        line(
            "2027-03-12",
            "Agents of the United States of America act in Côte d'Ivoire.",
            "other",
        ),
    ]);
    for (words, count) in [
        ("Germany", 2),
        ("germany PURGE", 1),
        ("purge coup", 0),
        ("many", 0),
        ("cote", 1),
    ] {
        let answer = found(&world, &history, json!({"containing": words}));
        assert_eq!(answer["found"], count, "{words}: {answer:#}");
    }
    let answer = found(&world, &history, json!({"containing": "Germany Atlantis"}));
    assert!(
        answer["notes"]
            .to_string()
            .contains("Nothing at any time has \\\"Atlantis\\\""),
        "{answer:#}"
    );
}

#[test]
fn alien_finds_all_kinds_of_alien_activity() {
    let kinds = [
        "alien_abductions",
        "xenoforming",
        "alien_activity",
        "crackdown",
    ];
    let (world, history) = with_events(&kinds.map(|kind| line("2027-03-10", kind, kind)));
    for word in ["alien", "Aliens"] {
        assert_eq!(
            found(&world, &history, json!({"containing": word}))["found"],
            3,
            "{word}"
        );
    }
    assert_eq!(
        found(&world, &history, json!({"kind": "xenoforming"}))["found"],
        1
    );
}

#[test]
fn time_kind_and_nation_limit_and_the_rest_can_be_reached() {
    let mut events: Vec<Value> = (1..=19)
        .rev()
        .flat_map(|day| {
            let date = format!("2027-03-{day:02}");
            [
                line(&date, "A crackdown in South Korea.", "crackdown"),
                line(&date, "A crackdown in North Korea.", "crackdown"),
            ]
        })
        .collect();
    events.push(line("2027-03-01", "A coup in Sudan.", "coup"));
    let (world, history) = with_events(&events);
    let answer = found(&world, &history, json!({"nation": "South Korea"}));
    assert_eq!(answer["found"], 19, "{answer:#}");
    let answer = found(
        &world,
        &history,
        json!({"from": "2027-03-05", "to": "2027-03-06"}),
    );
    assert_eq!(answer["found"], 4);
    assert_eq!(
        answer["entries"][0]["date"], "2027-03-06",
        "the newest first"
    );
    let answer = found(&world, &history, json!({"limit": 5}));
    assert_eq!(texts(&answer).len(), 5);
    let rest = answer["not_listed"].as_str().expect("a note");
    assert!(
        rest.contains("34 older ones") && rest.contains("`offset`: 5"),
        "{rest}"
    );
    let answer = found(&world, &history, json!({"kind": "coups"}));
    assert_eq!(answer["found"], 0);
    let kinds = answer["kinds"].as_str().expect("a note");
    assert!(
        kinds.contains("coup (1)") && kinds.contains("crackdown (38)"),
        "{kinds}"
    );
}

#[test]
fn many_reports_are_cut_to_a_line_and_few_are_whole() {
    let long = format!(
        "Target: Kenya. {} Success Chance: 66%. Roll: 60%. The end.",
        "Words. ".repeat(100)
    );
    let report = |day: u32| {
        json!({"date": format!("2027-03-{day}"), "text": format!("{day} March 2027: Bo rolled a Success for the Purge mission in Kenya."),
            "report": long, "outcome": "Success"})
    };
    let mut world = World::new();
    world.snapshot["events"] = json!([]);
    world.snapshot["mission_log"] = (10..19).rev().map(report).collect();
    let history = world.history();
    world.on(&history, "2027-03-20");
    let answer = found(&world, &history, json!({"containing": "Kenya"}));
    let short = answer["entries"][0]["report"].as_str().unwrap();
    assert!(short.len() < 250, "{short}");
    for part in ["Target: Kenya", "Success Chance: 66%", "Roll: 60%"] {
        assert!(short.contains(part), "{part}: {short}");
    }
    assert!(answer["notes"].to_string().contains("Reports are cut"));
    let answer = found(&world, &history, json!({"from": "2027-03-17"}));
    assert_eq!(answer["entries"][0]["report"], json!(long));
}

#[test]
fn an_answer_has_room_only_for_so_much() {
    let events: Vec<Value> = (0..60)
        .map(|i| {
            line(
                "2027-03-10",
                &format!("Event {i} {}", "many words ".repeat(20)),
                "purge",
            )
        })
        .collect();
    let (world, history) = with_events(&events);
    let answer = found(&world, &history, json!({"limit": 60}));
    assert!(answer.to_string().chars().count() < 7500);
    assert_eq!(answer["found"], 60);
    assert!(answer["not_listed"].is_string());
}

/// The result of a mission has what was planned, and a plan without a result is there too.
#[test]
fn plans_and_their_results_are_found() {
    let (world, history) = crate::endings::tests::after_a_phase(SPEND);
    let answer = found(
        &world,
        &history,
        json!({"containing": "Okafor", "from": "2027-03-16"}),
    );
    assert_eq!(answer["found"], 1, "{answer:#}");
    let entry = &answer["entries"][0];
    assert_eq!(entry["kind"], "mission");
    assert_eq!(entry["planned"], "North Korea, 32% for 8 Influence");
    let answer = found(&world, &history, json!({"kind": "assigned"}));
    assert_eq!(answer["found"], 2, "{answer:#}");
    let texts = texts(&answer);
    assert!(
        texts.contains(&"Bo Lind: Advise, South Korea: no result yet"),
        "{texts:?}"
    );
}

#[test]
fn notes_of_all_states_are_found_and_nothing_else_is_searched_for_them() {
    let (mut world, history) = with_events(&[]);
    let add = |world: &World, given: Value| {
        crate::notes::notes(&world.typed(), given.as_object().unwrap(), &history).unwrap();
    };
    let strategy = |text: &str| json!({"action": "add", "kind": "strategy", "text": text, "revisit": "if Kenya falls", "state": "open"});
    add(&world, strategy("First Europe"));
    world.on(&history, "2027-04-01");
    add(&world, strategy("First Asia"));
    let answer = found(&world, &history, json!({"kind": "strategy"}));
    assert_eq!(
        texts(&answer),
        [
            "Note 1002, open: First Asia (look again: if Kenya falls)",
            "Note 1001, replaced: the same text. (look again: if Kenya falls)",
            "Note 1001, open: First Europe (look again: if Kenya falls)",
        ]
    );
    assert_eq!(
        found(&world, &history, json!({"containing": "Europe"}))["found"],
        1
    );
}

#[test]
fn the_line_that_opens_a_phase_is_shown_only_if_asked_for() {
    let (world, history) = with_events(&[line(
        "2027-03-16",
        "Assign Councilors to missions.",
        "other",
    )]);
    assert_eq!(found(&world, &history, json!({}))["found"], 0);
    assert_eq!(
        found(&world, &history, json!({"containing": "assign"}))["found"],
        1
    );
}

#[test]
fn an_older_mod_and_no_history_leave_what_the_game_still_has() {
    let mut world = World::new();
    world.snapshot["mod_version"] = json!("0.0.1");
    let history = History::new(None, &[]);
    world.on(&history, "2027-03-20");
    let answer = found(&world, &history, json!({}));
    assert_eq!(answer["found"], 4, "{answer:#}");
    assert!(
        answer["known"]
            .as_str()
            .unwrap()
            .starts_with("Only what the game still has")
    );
    assert!(
        answer["notes"]
            .to_string()
            .contains("No history is kept now"),
        "{answer:#}"
    );
    world.snapshot.as_object_mut().unwrap().remove("events");
    world.on(&history, "2027-03-21");
    let answer = found(&world, &history, json!({}));
    assert!(
        answer["notes"].to_string().contains("not known in full"),
        "{answer:#}"
    );
}

#[test]
fn wrong_arguments_say_what_is_right() {
    let (world, history) = with_events(&[]);
    for (given, expected) in [
        (json!({"word": "x"}), "`containing`"),
        (json!({"from": "soon"}), "such as"),
        (
            json!({"from": "2027-03-02", "to": "2027-03-01"}),
            "is after",
        ),
        (json!({"nation": "Atlantis"}), "Atlantis"),
    ] {
        let error = ask(&world, &history, given).expect_err("refused");
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn many_lines_of_one_day_can_all_be_reached() {
    let events: Vec<Value> = (0..90)
        .map(|i| line("2027-03-10", &format!("Event {i}."), "purge"))
        .collect();
    let (world, history) = with_events(&events);
    let mut all = std::collections::BTreeSet::new();
    let mut offset = 0;
    while offset < 90 {
        let answer = found(&world, &history, json!({"limit": 60, "offset": offset}));
        let page: Vec<String> = texts(&answer).iter().map(|t| (*t).to_string()).collect();
        assert!(!page.is_empty());
        offset += page.len();
        if offset < 90 {
            let rest = answer["not_listed"].as_str().unwrap();
            assert!(rest.contains(&format!("`offset`: {offset}")), "{rest}");
        }
        all.extend(page);
    }
    assert_eq!(all.len(), 90);
}

#[test]
fn reports_are_whole_while_they_fit() {
    let report = "It went well.".repeat(20);
    let mut world = World::new();
    world.snapshot["events"] = json!([]);
    world.snapshot["mission_log"] = (10..19)
        .rev()
        .map(|day| {
            json!({"date": format!("2027-03-{day}"), "report": report, "outcome": "Success",
                "text": format!("{day} March 2027: Bo rolled a Success for the Purge mission in Kenya.")})
        })
        .collect();
    let history = world.history();
    world.on(&history, "2027-03-20");
    let answer = found(&world, &history, json!({"containing": "Kenya"}));
    for entry in answer["entries"].as_array().unwrap() {
        assert_eq!(entry["report"], json!(report), "{answer:#}");
    }
}

/// The game had it before the save and does not have it now, so nobody can tell.
#[test]
fn the_day_of_a_load_is_named_if_a_line_of_it_is_missing() {
    let (mut world, history) = with_events(&[line("2027-03-20", "A coup in Chad.", "coup")]);
    let known = |world: &World, history: &History| {
        let answer = found(world, history, json!({}));
        answer["known"].as_str().unwrap().to_string()
    };
    assert!(!known(&world, &history).contains("left out"));
    world.load_a_save("second");
    world.on(&history, "2027-03-20");
    assert!(
        !known(&world, &history).contains("left out"),
        "it is still there"
    );
    world.snapshot["events"] = json!([]);
    world.load_a_save("third");
    world.on(&history, "2027-03-20");
    let known = known(&world, &history);
    assert!(
        known.contains("of 2027-03-20") && !known.contains("Chad"),
        "{known}"
    );
}

#[test]
fn a_kind_that_is_not_there_says_which_notes_could_not_be_read() {
    let (world, history) = with_events(&[]);
    let s = world.typed();
    let given = json!({"kind": "strategy"}).as_object().unwrap().clone();
    let why = "No access.".to_string();
    let chronicle = history.chronicle(&world.store(), &s);
    let answer = search_log(&s, &given, &chronicle, Err(&why)).unwrap();
    assert!(
        answer["notes"].to_string().contains("No access."),
        "{answer:#}"
    );
}

#[test]
fn plans_that_cannot_be_read_are_named_and_not_missing_in_silence() {
    let (world, _) = with_events(&[]);
    std::fs::write(world.root().join("campaign-1/plans.json"), "{ half").unwrap();
    let history = world.history();
    history.observe(&world.store());
    for given in [json!({"kind": "strategy"}), json!({})] {
        let answer = found(&world, &history, given);
        assert!(
            answer["notes"].to_string().contains("plans.json"),
            "{answer:#}"
        );
    }
}

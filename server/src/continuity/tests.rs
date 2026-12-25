use super::*;
use crate::history::History;
use crate::history::tests::World;

fn told(world: &World, history: &History) -> Value {
    let s = world.typed();
    let answer = continuity(
        &s,
        &history.notes(&s),
        &history.chronicle(&world.store(), &s),
        LENGTH,
    );
    assert!(
        answer.to_string().chars().count() <= LENGTH,
        "{} characters",
        answer.to_string().chars().count()
    );
    answer
}

fn note(world: &World, history: &History, given: Value) -> u64 {
    let answer = crate::notes::notes(&world.typed(), given.as_object().unwrap(), history);
    let answer = answer.expect("a note");
    let note = answer.get("added").unwrap_or(&answer["changed"]);
    note["number"].as_u64().unwrap()
}

fn strategy(text: &str, revisit: &str) -> Value {
    json!({"action": "add", "kind": "strategy", "text": text, "revisit": revisit, "state": "open"})
}

fn decision(text: &str, revisit: &str) -> Value {
    json!({"action": "add", "kind": "decision", "text": text, "revisit": revisit, "state": "open"})
}

#[test]
fn without_a_strategy_it_says_so_and_what_to_do() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-03-20");
    let answer = told(&world, &history);
    let text = answer["strategy"].as_str().unwrap();
    assert!(
        text.contains("None is recorded") && text.contains("player agrees"),
        "{text}"
    );
    assert_eq!(answer.get("how"), None);
}

#[test]
fn a_new_chat_sees_the_plan_what_would_change_it_and_how_the_phase_went() {
    let (mut world, history) = crate::endings::tests::after_a_phase(8.0);
    note(
        &world,
        &history,
        strategy("1. Korea. 2. Boost.", "if we lose South Korea"),
    );
    note(
        &world,
        &history,
        decision("No coup in Sudan: 20% only.", "2027-03-20"),
    );
    note(
        &world,
        &history,
        json!({"action": "add", "kind": "decision", "text": "Buy orgs.",
        "revisit": "when Money is below 50", "state": "proposed"}),
    );
    note(
        &world,
        &history,
        json!({"action": "add", "kind": "goal", "text": "Win"}),
    );
    world.snapshot["events"] = json!([
        {"date": "2027-03-19", "kind": "control_point_lost",
            "text": "19 March 2027: We have lost a control point in South Korea to Humanity First."},
        {"date": "2027-03-18", "kind": "coup", "text": "18 March 2027: A coup in Chad."},
    ]);
    world.on(&history, "2027-03-20");
    let next = world.history();
    next.observe(&world.store());
    let answer = told(&world, &next);
    assert_eq!(answer["strategy"]["text"], "1. Korea. 2. Boost.");
    assert_eq!(
        answer["strategy"]["look_again_if"],
        "if we lose South Korea"
    );
    assert_eq!(
        answer["decisions"],
        json!([
            "1002 (2027-03-17): No coup in Sudan: 20% only. Look again NOW, it is 2027-03-20",
            "1003 (2027-03-17, proposed): Buy orgs. Look again: when Money is below 50 [now: yours: money: stock 1250, 210 a month]",
        ])
    );
    assert_eq!(answer["goals"], json!(["1: Win"]));
    assert_eq!(
        answer["since_then"],
        json!([
            "On what 1001 depends: 2027-03-19 We have lost a control point in South Korea to Humanity First."
        ])
    );
    let missions = answer["last_phase"]["missions"].as_array().unwrap();
    assert!(
        missions[0]
            .as_str()
            .unwrap()
            .contains("32% for 8 Influence: Critical Success")
    );
    let how = answer["how"].as_str().unwrap();
    assert!(
        how.contains("unless a fact has changed")
            && how.contains("which fact changed")
            && how.contains("the player decides")
    );
}

#[test]
fn what_is_cut_is_named_and_what_would_change_the_strategy_is_not_cut() {
    let (world, history) = crate::endings::tests::after_a_phase(8.0);
    let long = |start: &str, most: usize| -> String {
        format!("{start} {}", "many words ".repeat(200))
            .chars()
            .take(most)
            .collect()
    };
    let revisit = long("if", 300);
    note(&world, &history, strategy(&long("Aims", 1200), &revisit));
    for i in 0..12 {
        note(
            &world,
            &history,
            decision(&long(&format!("Decision {i}"), 300), &long("if", 300)),
        );
        note(
            &world,
            &history,
            json!({"action": "add", "kind": "goal", "text": long("Goal", 300)}),
        );
    }
    let answer = told(&world, &history);
    assert_eq!(
        answer["strategy"]["look_again_if"],
        json!(revisit.trim_end())
    );
    let cut = answer["cut"].as_str().unwrap();
    assert!(cut.contains("decision not shown: 1002, ") && cut.contains("cut short: "));
    for number in ["1013", "cut short: 1, 2,", " 12"] {
        assert!(cut.contains(number), "{number}: {cut}");
    }
    let newest = answer["decisions"][0].as_str().unwrap();
    assert!(newest.starts_with("1013"), "{newest}");
}

/// Closed and old ones no longer bind anybody.
#[test]
fn only_what_still_holds_is_shown() {
    let (mut world, history) = crate::endings::tests::after_a_phase(8.0);
    let first = note(&world, &history, strategy("First", "if"));
    note(&world, &history, strategy("Second", "if"));
    let done = note(&world, &history, decision("Done", "if"));
    note(
        &world,
        &history,
        json!({"action": "change", "number": done, "state": "done"}),
    );
    note(&world, &history, decision("Old", "if"));
    note(&world, &history, decision("Dated", "2028-01-01"));
    world.on(&history, "2027-08-01");
    let answer = told(&world, &history);
    assert_eq!(answer["strategy"]["text"], "Second");
    let decisions = answer["decisions"].as_array().unwrap();
    assert_eq!(decisions.len(), 1, "{decisions:?}");
    assert!(decisions[0].as_str().unwrap().contains("Dated"));
    // An older save: the first strategy counts again.
    let s = world.typed();
    let mut all = history.notes(&s).unwrap();
    all.notes.retain(|n| n.number == first);
    assert_eq!(all.notes[0].now().state, "replaced");
}

#[test]
fn notes_that_cannot_be_reached_are_said() {
    let mut world = World::new();
    world.on(&History::new(None, &[]), "2027-03-20");
    let answer = told(&world, &History::new(None, &[]));
    assert!(answer["notes_not_known"].is_string(), "{answer}");
    assert_eq!(answer.get("strategy"), None);
}

/// An advisor in a new chat reads this. The end of the strategy says what must wait, and one line
/// of the news says that a condition for changing it is met.
#[test]
fn a_full_council_and_many_notes_cut_neither_the_strategy_nor_the_news_on_it() {
    let (mut world, history) = crate::endings::tests::after_a_phase(8.0);
    let aims = format!(
        "1. Hold Korea. {} NOT NOW: North Korea.",
        "More to do. ".repeat(40)
    );
    note(
        &world,
        &history,
        strategy(
            &aims,
            "if the executive of North Korea changes hands, or when Boost is above 40",
        ),
    );
    for i in 0..6 {
        note(
            &world,
            &history,
            decision(
                &format!("Decision {i}: {}", "with a reason ".repeat(8)),
                "when Influence income is above 5",
            ),
        );
        note(
            &world,
            &history,
            json!({"action": "add", "kind": "goal", "text": "A goal of the player ".repeat(6)}),
        );
    }
    world.snapshot["events"] = json!([{"date": "2027-03-19", "kind": "executive_consolidated",
        "text": "19 March 2027: The Academy has consolidated executive control in North Korea."}]);
    world.on(&history, "2027-03-20");
    let answer = told(&world, &history);
    assert!(
        answer["strategy"]["text"]
            .as_str()
            .unwrap()
            .ends_with("NOT NOW: North Korea."),
        "{answer:#}"
    );
    assert!(
        answer["since_then"][0]
            .as_str()
            .unwrap()
            .contains("control in North Korea"),
        "{answer:#}"
    );
    assert_eq!(
        answer["last_phase"]["missions"].as_array().unwrap().len(),
        2
    );
    assert!(
        answer["decisions"].as_array().unwrap().len() >= 2,
        "{answer:#}"
    );
}

/// Otherwise a new chat proposes another one after each older save.
#[test]
fn a_strategy_that_a_load_set_aside_is_asked_for_and_not_told() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-03-20");
    note(&world, &history, strategy("Take Chad", "if"));
    world.load_a_save("second");
    world.on(&history, "2027-03-10");
    let answer = told(&world, &history);
    let text = answer["strategy"].as_str().unwrap();
    assert!(
        text.contains("set aside") && text.contains("ask the player"),
        "{text}"
    );
    assert!(!answer.to_string().contains("Chad"), "{answer}");
    let dismiss = json!({"action": "dismiss_set_aside"});
    crate::notes::notes(&world.typed(), dismiss.as_object().unwrap(), &history).unwrap();
    let answer = told(&world, &history);
    assert!(
        answer["strategy"]
            .as_str()
            .unwrap()
            .contains("None is recorded")
    );
}

#[test]
fn every_goal_is_shown_however_many_there_are() {
    let (world, history) = crate::endings::tests::after_a_phase(8.0);
    let words = |n: usize| "a word ".repeat(200).chars().take(n).collect::<String>();
    note(&world, &history, strategy(&words(700), &words(100)));
    for i in 0..4 {
        note(&world, &history, decision(&words(300), &words(300)));
        let text = format!("Goal {i} of the player, in a few words");
        note(
            &world,
            &history,
            json!({"action": "add", "kind": "goal", "text": text}),
        );
    }
    let answer = told(&world, &history);
    let goals = answer["goals"].as_array().unwrap();
    assert!(
        goals.len() == 4 && goals[3].as_str().unwrap().contains("in a few words"),
        "{answer:#}"
    );
    // As many as there can be, and as long as they can be.
    let (world, history) = crate::endings::tests::after_a_phase(8.0);
    note(&world, &history, strategy(&words(1200), &words(300)));
    for _ in 0..39 {
        note(
            &world,
            &history,
            json!({"action": "add", "kind": "goal", "text": words(300)}),
        );
    }
    let answer = told(&world, &history);
    assert_eq!(answer["goals"].as_array().unwrap().len(), 39);
    assert!(answer["strategy"]["look_again_if"].is_string());
}

#[test]
fn the_amounts_that_a_condition_names_stand_beside_it() {
    let (mut world, history) = crate::endings::tests::after_a_phase(8.0);
    let me = &mut world.snapshot["factions"][0];
    me["resources"]["Boost"] = json!(27.798);
    me["monthly_income"]["Boost"] = json!(6.7057);
    me["resources"]["Money"] = json!(120.0);
    me["control_point_capacity"] = json!(219.0);
    me["control_point_use"] = json!(236.996);
    me["mission_control_used"] = json!(6.0);
    me["mission_control_capacity"] = json!(12.0);
    world.on(&history, "2027-03-18");
    let revisit = "The Boost stock reaches 25: then the base comes first, with Money for it.";
    note(&world, &history, strategy("Aims", revisit));
    for (revisit, expected) in [
        (
            "At most 10 over capacity.",
            Some("yours: control points: use 237 of capacity 219, 18 over"),
        ),
        (
            "mission control capacity of 14",
            Some("yours: mission control: 6 of 12 used"),
        ),
        ("when we lose Boost income", None),
        ("2028-01-01, or if Money gets short", None),
        (
            "if Russia falls, or 1000 Money",
            Some("yours: money: stock 120"),
        ),
        // Whose stock is meant is not the player's.
        ("If The Initiative reaches 40 Boost", None),
        ("If Humanity First has 40 Boost and 500 Money", None),
        ("when Initiative stops, or a rival has 40 Boost", None),
        ("South Korea with 3 control points", None),
        (
            "If The Resistance has 40 Boost",
            Some("yours: boost: stock 27.8"),
        ),
    ] {
        let number = note(&world, &history, decision("Wait", revisit));
        let decisions = told(&world, &history)["decisions"].clone();
        let line = decisions[0].as_str().unwrap();
        assert!(line.starts_with(&number.to_string()), "{line}");
        match expected {
            Some(expected) => assert!(line.contains(&format!("[now: {expected}")), "{line}"),
            None => assert!(!line.contains("now:"), "{line}"),
        }
        note(
            &world,
            &history,
            json!({"action": "change", "number": number, "state": "done"}),
        );
    }
    let now = told(&world, &history)["strategy"]["now"].clone();
    assert_eq!(now, "yours: boost: stock 27.8, 6.7 a month");
}

#[test]
fn what_is_only_proposed_is_always_marked() {
    let (world, history) = crate::endings::tests::after_a_phase(8.0);
    let proposed = |mut note: Value| {
        note["state"] = json!("proposed");
        note
    };
    note(&world, &history, strategy("Agreed", "if"));
    note(&world, &history, proposed(strategy("Another", "if")));
    for i in 0..12 {
        let text = format!("Decision {i} {}", "with many words ".repeat(15));
        note(&world, &history, proposed(decision(&text, "if")));
    }
    let answer = told(&world, &history);
    assert_eq!(answer["strategy"]["text"], "Agreed");
    let other = answer["strategy"]["proposed_instead"].as_str().unwrap();
    assert!(other.contains("1002"), "{other}");
    let decisions = answer["decisions"].as_array().unwrap();
    assert!(decisions.len() > 4, "{answer:#}");
    for line in decisions {
        assert!(line.as_str().unwrap().contains("proposed)"), "{line}");
    }
}

#[test]
fn the_outcome_of_a_mission_is_never_cut_and_a_cut_plan_is_named() {
    let (mut world, history) = crate::endings::tests::after_a_phase(8.0);
    let name = "Republic of the Many Distant Islands of the Far and Stormy Southern Ocean and the Capes Beyond";
    world.snapshot["mission_phase_active"] = json!(true);
    world.on(&history, "2027-04-01");
    world.snapshot["mission_phase_active"] = json!(false);
    let mine = world.snapshot["councilors"].as_array_mut().unwrap();
    let bo = mine.iter_mut().find(|c| c["name"] == "Bo Lind").unwrap();
    bo["mission_target"] = json!(name);
    world.on(&history, "2027-04-02");
    let answer = told(&world, &history);
    let missions = answer["last_phase"]["missions"].to_string();
    assert!(missions.contains("…: no result yet"), "{missions}");
    let cut = answer["cut"].as_str().unwrap();
    assert!(cut.contains("`search_log`"), "{cut}");
}

#[test]
fn where_there_is_less_room_it_is_shorter_with_every_goal() {
    let (world, history) = crate::endings::tests::after_a_phase(8.0);
    let ask = |given: Value| note(&world, &history, given);
    ask(strategy(
        &"The plan of the year. ".repeat(40),
        "if Russia falls",
    ));
    for i in 0..4 {
        let text = format!("Aim {i}: {}", "hold on ".repeat(20));
        ask(json!({"action": "add", "kind": "goal", "text": text}));
        ask(decision(
            &format!("Choice {i}: {}", "because ".repeat(30)),
            "never",
        ));
    }
    let s = world.typed();
    let chronicle = history.chronicle(&world.store(), &s);
    let of = |room| continuity(&s, &history.notes(&s), &chronicle, room);
    assert!(of(LENGTH).to_string().chars().count() > 2000);
    let short = of(0);
    assert!(short.to_string().chars().count() <= LEAST, "{short:#}");
    assert_eq!(short["goals"].as_array().unwrap().len(), 4);
}

#[test]
fn what_does_not_fit_at_all_is_named_and_leaves_no_empty_field() {
    let (mut world, history) = crate::endings::tests::after_a_phase(8.0);
    let revisit = format!("South Korea falls {}", "and so on ".repeat(27));
    note(&world, &history, strategy("Aims", &revisit));
    for i in 0..38 {
        let goal = format!("{i}{}", "\"".repeat(40));
        note(
            &world,
            &history,
            json!({"action": "add", "kind": "goal", "text": goal}),
        );
    }
    let s = world.typed();
    let of = |world: &World| {
        let chronicle = history.chronicle(&world.store(), &world.typed());
        continuity(&s, &history.notes(&s), &chronicle, 0)
    };
    world.snapshot["events"] = json!([
        {"date": "2027-03-20", "kind": "coup", "text": "20 March 2027: A coup in South Korea."}]);
    world.on(&history, "2027-03-20");
    let answer = of(&world);
    assert_eq!(answer.get("since_then"), None, "{answer:#}");
    let cut = answer["cut"].as_str().unwrap();
    assert!(
        cut.contains("`since_then`") && cut.contains("`search_log`"),
        "{cut}"
    );
    let fields = answer.as_object().unwrap();
    assert!(fields.values().all(|value| !value.is_null()), "{answer:#}");
    assert_eq!(answer.get("last_phase"), None, "{answer:#}");
    assert!(cut.contains("`last_phase`"), "{cut}");
}

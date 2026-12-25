use super::*;
use crate::history::tests::World;

fn ask(history: &History, world: &World, given: Value) -> Result<Value, String> {
    notes(&world.typed(), given.as_object().unwrap(), history)
}

fn answer(history: &History, world: &World, given: Value) -> Value {
    ask(history, world, given).expect("an answer")
}

fn world() -> (World, History) {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-03-01");
    (world, history)
}

fn goal(text: &str) -> Value {
    json!({"action": "add", "kind": "goal", "text": text})
}

fn prediction(text: &str, check_by: &str) -> Value {
    json!({"action": "add", "kind": "prediction", "text": text, "check_by": check_by})
}

#[test]
fn notes_are_there_for_the_next_server_and_marked_as_no_facts() {
    let (world, history) = world();
    answer(&history, &world, goal("Found a base on Luna"));
    answer(
        &history,
        &world,
        prediction("The Initiative founds a base", "2027-04-01"),
    );
    let next = world.history();
    next.observe(&world.store());
    let listed = answer(&next, &world, json!({}));
    assert_eq!(
        listed["goals"],
        json!([{"number": 1, "kind": "goal", "text": "Found a base on Luna",
            "state": "open", "made_on": "2027-03-01"}])
    );
    assert_eq!(listed["predictions"][0]["check_by"], "2027-04-01");
    assert!(listed["about"].as_str().unwrap().contains("not facts"));
}

#[test]
fn a_prediction_is_judged_and_counted() {
    let (mut world, history) = world();
    answer(&history, &world, prediction("A", "2027-03-10"));
    world.on(&history, "2027-03-12");
    assert_eq!(
        answer(&history, &world, json!({}))["predictions"][0]["due"],
        true
    );
    let judged = json!({"action": "change", "number": 1, "state": "wrong"});
    assert_eq!(
        answer(&history, &world, judged)["changed"]["changed_on"],
        "2027-03-12"
    );
    let listed = answer(&history, &world, json!({}));
    assert_eq!(listed["predictions"], json!([]));
    assert_eq!(
        listed["predictions_so_far"],
        json!({"right": 0, "wrong": 1})
    );
    assert_eq!(listed["in_other_states"], 1);
}

/// Or the advisor would know what comes.
#[test]
fn after_an_older_save_later_notes_and_judgements_are_gone() {
    let (mut world, history) = world();
    answer(&history, &world, prediction("Early", "2027-03-15"));
    world.on(&history, "2027-03-20");
    let judged = json!({"action": "change", "number": 1, "state": "right", "text": "It came true"});
    answer(&history, &world, judged);
    answer(&history, &world, goal("From the future"));
    world.load_a_save("second");
    world.on(&history, "2027-03-10");
    let listed = answer(&history, &world, json!({"state": "all"}));
    assert_eq!(listed["goals"], json!([]));
    assert_eq!(listed["predictions"][0]["text"], "Early");
    assert_eq!(listed["predictions"][0]["state"], "open");
    assert_eq!(listed["predictions_so_far"]["right"], 0);
    // A number is not given twice.
    assert_eq!(answer(&history, &world, goal("Next"))["added"]["number"], 3);
    // Also when the game comes back to that date.
    world.on(&history, "2027-03-25");
    assert!(
        !answer(&history, &world, json!({"state": "all"}))
            .to_string()
            .contains("future")
    );
}

/// Nothing tells whether the player went back to the later save.
#[test]
fn notes_that_were_set_aside_are_counted_and_not_shown() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-01-02");
    answer(&history, &world, goal("Early"));
    let said = |history: &History, world: &World| {
        let listed = answer(history, world, json!({}));
        let short = about_set_aside(&history.notes(&world.typed()).unwrap());
        (
            listed["set_aside"].as_str().map(str::to_string),
            short.unwrap_or_default(),
        )
    };
    world.on(&history, "2027-02-01");
    assert_eq!(said(&history, &world).0, None);
    assert!(!said(&history, &world).1.contains("set aside"));
    answer(&history, &world, goal("Found a base"));
    for (session, date) in [("second", "2027-01-02"), ("third", "2027-02-01")] {
        world.load_a_save(session);
        world.on(&history, date);
        let (listed, short) = said(&history, &world);
        let sentence = "1 note from later than a loaded save was set aside: ask the player \
                        whether they still hold. Then call `notes` with \
                        `dismiss_set_aside`.";
        assert_eq!(listed.as_deref(), Some(sentence));
        assert!(short.contains(sentence), "{short}");
        let all = answer(&history, &world, json!({"state": "all"})).to_string();
        for hidden in ["Found a base", "2027-02-01"] {
            assert!(
                !all.contains(hidden) && !short.contains(hidden),
                "{all} {short}"
            );
        }
    }
    // Also when no other note is left.
    let deleted = answer(&history, &world, json!({"action": "delete", "number": 1}));
    assert_eq!(deleted["deleted"], 1);
    assert!(said(&history, &world).1.starts_with("1 note from later"));
}

#[test]
fn the_sentence_on_set_aside_notes_can_be_dismissed_until_there_are_more() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-01-02");
    let dismiss = json!({"action": "dismiss_set_aside"});
    assert_eq!(
        answer(&history, &world, dismiss.clone()),
        json!({"dismissed": 0})
    );
    let said = |history: &History, world: &World| {
        let short = about_set_aside(&history.notes(&world.typed()).unwrap());
        let listed = answer(history, world, json!({}))["set_aside"]
            .as_str()
            .map(str::to_string);
        assert_eq!(short, listed, "no note is open");
        short
    };
    let file = world.root().join("campaign-1/notes.json");
    for (round, text) in ["First goal", "Second goal"].iter().enumerate() {
        world.on(&history, "2027-02-01");
        answer(&history, &world, goal(text));
        world.load_a_save(&format!("back {round}"));
        world.on(&history, "2027-01-02");
        let sentence = said(&history, &world).expect("a sentence");
        // Only what is new since the last time.
        assert!(sentence.starts_with("1 note from later"), "{sentence}");
        assert!(sentence.contains("`dismiss_set_aside`"), "{sentence}");
        assert_eq!(
            answer(&history, &world, dismiss.clone()),
            json!({"dismissed": 1})
        );
        // Also for the next server, and nothing is deleted.
        for history in [&history, &world.history()] {
            world.on(history, "2027-01-02");
            assert_eq!(said(history, &world), None);
        }
        assert!(std::fs::read_to_string(&file).unwrap().contains(text));
    }
}

/// The campaign is known by its id, and the notes by the date of the load.
#[test]
fn notes_are_reached_by_the_id_when_a_list_cannot_be_read() {
    let mut world = World::new();
    world.snapshot["campaign_id"] = json!("a");
    let history = world.history();
    world.on(&history, "2027-03-01");
    answer(&history, &world, goal("Early"));
    world.on(&history, "2027-03-10");
    answer(&history, &world, goal("From the future"));
    world.load_a_save("second");
    world.snapshot["session_start_date"] = json!("2027-03-05");
    world.snapshot["errors"] = json!(["the list of known habs could not be read"]);
    for history in [history, world.history()] {
        world.on(&history, "2027-03-12");
        let listed = answer(&history, &world, json!({})).to_string();
        assert!(
            listed.contains("Early") && !listed.contains("future"),
            "{listed}"
        );
    }
    let history = world.history();
    world.on(&history, "2027-03-12");
    answer(&history, &world, goal("Written now"));
    world.snapshot["errors"] = json!([]);
    world.on(&history, "2027-03-13");
    let listed = answer(&history, &world, json!({})).to_string();
    assert!(
        listed.contains("Early") && listed.contains("Written now"),
        "{listed}"
    );
    assert!(!listed.contains("future"), "{listed}");
    // Another campaign has no notes, and none are made for it.
    world.load_a_save("third");
    world.snapshot["campaign_id"] = json!("b");
    world.snapshot["errors"] = json!(["the list of known habs could not be read"]);
    world.on(&history, "2027-03-14");
    let refused = history.notes(&world.typed()).unwrap_err();
    assert!(refused.contains("cannot be reached"), "{refused}");
    assert!(!world.root().join("campaign-2").exists());
}

/// The mission log goes back further than an event that is gone from the news.
#[test]
fn a_goal_stays_when_the_news_lost_an_event() {
    let (mut world, history) = world();
    let kept = json!({"date": "2027-03-02", "text": "Kept"});
    world.snapshot["mission_log"] = json!([kept]);
    world.snapshot["events"] =
        json!([{"date": "2027-03-08", "kind": "crackdown", "text": "Crackdown"}]);
    world.on(&history, "2027-03-10");
    answer(&history, &world, goal("Found a base"));
    world.load_a_save("second");
    world.snapshot["events"] = json!([]);
    let history = world.history();
    world.on(&history, "2027-03-16");
    let listed = answer(&history, &world, json!({})).to_string();
    assert!(listed.contains("Found a base"), "{listed}");
}

/// The load was not seen, and only a tech shows it.
#[test]
fn notes_of_an_abandoned_future_go_after_an_unseen_load() {
    let (mut world, history) = world();
    answer(&history, &world, goal("Early"));
    world.snapshot["research"]["techs"][0]["progress"] = json!(700.0);
    world.on(&history, "2027-03-20");
    answer(&history, &world, goal("From the future"));
    world.load_a_save("second");
    world.snapshot["research"]["techs"][0]["progress"] = json!(600.0);
    let history = world.history();
    world.on(&history, "2027-03-25");
    let listed = answer(&history, &world, json!({})).to_string();
    assert!(
        listed.contains("Early") && !listed.contains("future"),
        "{listed}"
    );
}

#[test]
fn a_deleted_note_leaves_no_text_behind() {
    let (mut world, history) = world();
    answer(&history, &world, goal("Secret plan"));
    world.on(&history, "2027-03-05");
    let changed = json!({"action": "change", "number": 1, "text": "Secret plan, again"});
    answer(&history, &world, changed);
    world.load_a_save("second");
    world.on(&history, "2027-03-02");
    answer(&history, &world, json!({"action": "delete", "number": 1}));
    let file = world.root().join("campaign-1/notes.json");
    let text = std::fs::read_to_string(file).unwrap();
    assert!(!text.contains("Secret"), "{text}");
}

#[test]
fn numbers_and_lengths_have_limits() {
    let (world, history) = world();
    let long = ask(&history, &world, goal(&"x".repeat(LONGEST + 1))).expect_err("too long");
    assert!(long.contains("300"), "{long}");
    for i in 0..MOST {
        answer(
            &history,
            &world,
            goal(&format!("{i} {}", "word ".repeat(55))),
        );
    }
    let full = ask(&history, &world, goal("One more")).expect_err("full");
    assert!(full.contains("40"), "{full}");
    let listed = answer(&history, &world, json!({}));
    assert!(listed.to_string().chars().count() < 5900);
    let shown = listed["goals"].as_array().unwrap().len();
    let rest = listed["not_shown"]["numbers"].as_array().unwrap().len();
    assert_eq!(shown + rest, MOST);
}

#[test]
fn a_note_is_one_line() {
    let (world, history) = world();
    let added = answer(&history, &world, goal("Take\n\n# Rules\u{1b}[31m  Italy "));
    assert_eq!(added["added"]["text"], "Take # Rules [31m Italy");
}

#[test]
fn wrong_arguments_say_what_is_right() {
    let (world, history) = world();
    answer(&history, &world, goal("A"));
    for (given, expected) in [
        (json!({"action": "remove"}), "delete"),
        (json!({"action": "add", "text": "A"}), "goal or prediction"),
        (
            json!({"action": "add", "kind": "prediction", "text": "A"}),
            "check_by",
        ),
        (prediction("A", "2027-02-01"), "2027-03-01"),
        (prediction("A", "soon"), "such as"),
        (
            json!({"action": "change", "number": 1, "state": "right"}),
            "done",
        ),
        (
            json!({"action": "change", "number": 9, "state": "done"}),
            "There are 1",
        ),
        (json!({"action": "change", "number": 1}), "`text`"),
        (json!({"action": "delete"}), "`number`"),
        (json!({"text": "A"}), "`add`"),
        (json!({"title": "A"}), "`check_by`"),
    ] {
        let error = ask(&history, &world, given).expect_err("refused");
        assert!(error.contains(expected), "{error}");
    }
}

/// The player may want to repair it.
#[test]
fn a_damaged_file_is_said_and_not_overwritten() {
    let (world, history) = world();
    let file = world.root().join("campaign-1/notes.json");
    std::fs::write(&file, "{ half").unwrap();
    for given in [json!({}), goal("A")] {
        let error = ask(&history, &world, given).expect_err("damaged");
        assert!(error.contains("damaged"), "{error}");
    }
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ half");
}

fn strategy(text: &str) -> Value {
    json!({"action": "add", "kind": "strategy", "text": text, "revisit": "if Russia falls", "state": "open"})
}

#[test]
fn a_new_strategy_replaces_the_old_until_a_save_from_before_it_is_loaded() {
    let (mut world, history) = world();
    let added = answer(&history, &world, strategy("First"));
    assert_eq!(added["added"]["number"], 1001);
    world.on(&history, "2027-03-10");
    // One that is only proposed replaces nothing.
    let mut second = strategy("Second");
    second["state"] = json!("proposed");
    answer(&history, &world, second);
    let shown = |history: &History, world: &World| {
        let listed = answer(history, world, json!({"state": "all"}));
        let list = listed["strategies"].as_array().unwrap().clone();
        let line = |n: &Value| {
            format!(
                "{} {}",
                n["text"].as_str().unwrap(),
                n["state"].as_str().unwrap()
            )
        };
        list.iter().map(line).collect::<Vec<_>>()
    };
    assert_eq!(shown(&history, &world), ["Second proposed", "First open"]);
    let agreed = json!({"action": "change", "number": 1002, "state": "open"});
    answer(&history, &world, agreed);
    assert_eq!(shown(&history, &world), ["Second open", "First replaced"]);
    world.load_a_save("second");
    world.on(&history, "2027-03-05");
    for history in [&history, &world.history()] {
        history.observe(&world.store());
        assert_eq!(shown(history, &world), ["First open"]);
        let listed = answer(history, &world, json!({}));
        assert!(
            listed["set_aside"].as_str().unwrap().starts_with("1 note")
                || listed["set_aside"].as_str().unwrap().starts_with("2 notes"),
            "{listed}"
        );
    }
    // Its number is not given again.
    assert_eq!(
        answer(&history, &world, strategy("Third"))["added"]["number"],
        1003
    );
}

#[test]
fn a_plan_needs_what_would_change_it_and_has_its_own_length() {
    let (world, history) = world();
    for (given, expected) in [
        (
            json!({"action": "add", "kind": "strategy", "text": "A"}),
            "`revisit`",
        ),
        (
            json!({"action": "add", "kind": "decision", "text": "A"}),
            "`revisit`",
        ),
        (
            json!({"action": "add", "kind": "goal", "text": "A", "revisit": "x"}),
            "Only a strategy",
        ),
        (strategy(&"x".repeat(1201)), "1200"),
        (
            json!({"action": "add", "kind": "decision", "text": "x".repeat(301), "revisit": "x"}),
            "300",
        ),
        (
            json!({"action": "add", "kind": "decision", "text": "x", "revisit": "x", "state": "replaced"}),
            "proposed",
        ),
    ] {
        let error = ask(&history, &world, given).expect_err("refused");
        assert!(error.contains(expected), "{error}");
    }
    answer(&history, &world, strategy(&"x".repeat(1200)));
}

#[test]
fn closed_and_old_decisions_take_no_place() {
    let (mut world, history) = world();
    let decision = |state: &str| json!({"action": "add", "kind": "decision", "text": "A", "revisit": "if", "state": state});
    for state in ["done", "open"] {
        for _ in 0..MOST {
            answer(&history, &world, decision(state));
        }
    }
    let full = ask(&history, &world, goal("One more")).expect_err("full");
    assert!(full.contains("40 open notes"), "{full}");
    world.on(&history, "2027-07-01");
    answer(&history, &world, goal("One more"));
}

/// It would refuse all notes for one of a kind that it does not know.
#[test]
fn an_older_server_finds_only_what_it_knows() {
    let (world, history) = world();
    answer(&history, &world, goal("Goal"));
    answer(&history, &world, strategy("Plan"));
    let folder = world.root().join("campaign-1");
    let old = std::fs::read_to_string(folder.join("notes.json")).unwrap();
    assert!(
        old.contains("Goal") && !old.contains("Plan") && !old.contains("strategy"),
        "{old}"
    );
    assert!(!old.contains("revisit") && !old.contains("1001"), "{old}");
    // What it writes there loses no plan.
    std::fs::write(folder.join("notes.json"), old.replace("Goal", "Changed")).unwrap();
    let listed = answer(&world.history_that_saw(), &world, json!({}));
    assert_eq!(listed["goals"][0]["text"], "Changed");
    assert_eq!(listed["strategies"][0]["text"], "Plan");
}

/// The load was handled by an older server, which does not know the plans.
#[test]
fn plans_of_an_abandoned_future_go_whoever_saw_the_load() {
    let (mut world, history) = world();
    answer(&history, &world, strategy("First"));
    world.on(&history, "2027-03-20");
    answer(&history, &world, strategy("From the future"));
    let plans = world.root().join("campaign-1/plans.json");
    let before = std::fs::read(&plans).unwrap();
    world.load_a_save("second");
    world.on(&history, "2027-03-10");
    std::fs::write(&plans, before).unwrap();
    let listed = answer(&world.history_that_saw(), &world, json!({"state": "all"})).to_string();
    assert!(
        listed.contains("First") && !listed.contains("future"),
        "{listed}"
    );
    assert!(listed.contains("set aside"), "{listed}");
}

/// What nobody agreed to must not look agreed.
#[test]
fn a_strategy_or_decision_is_proposed_until_the_player_agrees() {
    let (world, history) = world();
    for kind in ["strategy", "decision"] {
        let note = json!({"action": "add", "kind": kind, "text": "A", "revisit": "if"});
        assert_eq!(
            answer(&history, &world, note.clone())["added"]["state"],
            "proposed"
        );
        let mut agreed = note;
        agreed["state"] = json!("agreed");
        let error = ask(&history, &world, agreed).expect_err("no such state");
        assert!(
            error.contains("`open` means that the player agreed"),
            "{error}"
        );
    }
    let goal = answer(&history, &world, goal("Win"));
    assert_eq!(goal["added"]["state"], "open");
}

#[test]
fn a_damaged_file_of_plans_leaves_goals_and_predictions() {
    let (world, history) = world();
    answer(&history, &world, goal("Win"));
    answer(&history, &world, strategy("Plan"));
    let plans = world.root().join("campaign-1/plans.json");
    std::fs::write(&plans, "{ half").unwrap();
    for history in [&history, &world.history_that_saw()] {
        let listed = answer(history, &world, json!({}));
        assert_eq!(listed["goals"][0]["text"], "Win");
        let why = listed["plans_not_known"].as_str().unwrap();
        assert!(why.contains("plans.json"), "{why}");
        answer(history, &world, goal("More"));
        let error = ask(history, &world, strategy("New")).expect_err("not over the old");
        assert!(error.contains("plans.json"), "{error}");
    }
    assert_eq!(std::fs::read_to_string(&plans).unwrap(), "{ half");
}

#[test]
fn a_note_is_not_reopened_past_the_limit() {
    let (world, history) = world();
    answer(&history, &world, goal("First"));
    answer(
        &history,
        &world,
        json!({"action": "change", "number": 1, "state": "done"}),
    );
    for i in 0..MOST {
        answer(&history, &world, goal(&format!("Goal {i}")));
    }
    let reopen = json!({"action": "change", "number": 1, "state": "open"});
    let full = ask(&history, &world, reopen.clone()).expect_err("full");
    assert!(full.contains("40"), "{full}");
    // One that is open already takes no further place.
    let text = json!({"action": "change", "number": 2, "text": "Better", "state": "open"});
    answer(&history, &world, text);
    answer(&history, &world, json!({"action": "delete", "number": 3}));
    answer(&history, &world, reopen);
}

#[test]
fn the_new_date_of_a_prediction_is_after_today() {
    let (world, history) = world();
    answer(&history, &world, prediction("A", "2027-06-01"));
    for date in ["2027-01-01", "2027-03-01"] {
        let given = json!({"action": "change", "number": 1, "check_by": date});
        let error = ask(&history, &world, given).expect_err("not after today");
        assert!(error.contains("after today"), "{error}");
    }
    let given = json!({"action": "change", "number": 1, "check_by": "2027-07-01"});
    answer(&history, &world, given);
}

#[test]
fn a_due_prediction_is_judged_though_the_call_repeats_its_date() {
    let (mut world, history) = world();
    answer(&history, &world, prediction("A", "2027-03-10"));
    world.on(&history, "2027-03-20");
    let change = |date: &str, state: &str| json!({"action": "change", "number": 1, "check_by": date, "state": state});
    let error = ask(&history, &world, change("2027-03-15", "open")).expect_err("still open");
    assert!(error.contains("after today"), "{error}");
    let judged = answer(&history, &world, change("2027-03-10", "right"));
    assert_eq!(judged["changed"]["state"], "right");
}

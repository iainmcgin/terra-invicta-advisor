use std::fs;

use serde_json::{Value, json};

use super::*;
use crate::history::History;
use crate::history::tests::World;

const LOG_SAMPLE: &str = include_str!("../../../../contract/samples/log.json");

/// A campaign whose logs in the snapshot are empty.
fn world() -> World {
    let mut world = World::new();
    world.snapshot["events"] = json!([]);
    world.snapshot["mission_log"] = json!([]);
    world.snapshot["mod_version"] = json!("0.0.1");
    world
}

fn entry(number: i64, date: &str, text: &str, report: Option<&str>) -> Value {
    json!({"number": number, "date": date, "kind": "purge", "text": text, "report": report,
        "outcome": null})
}

/// Writes the mod's log with these entries, newest first.
fn put_log(world: &mut World, entries: &[Value]) {
    let mut log: Value = serde_json::from_str(LOG_SAMPLE).unwrap();
    log["session"] = world.snapshot["session"].clone();
    log["entries"] = json!(entries);
    log["kept_from"] = entries
        .last()
        .map_or(Value::Null, |entry| entry["date"].clone());
    world.put("log.dat", &log);
}

fn chronicle(history: &History, world: &World) -> Chronicle {
    history.chronicle(&world.store(), &world.typed())
}

/// The lines, newest first, each with its report.
fn told(history: &History, world: &World) -> Vec<String> {
    let entries = chronicle(history, world).entries;
    let line = |told: &Told| match &told.report {
        Some(report) => format!("{} [{report}]", told.text),
        None => told.text.clone(),
    };
    entries.iter().map(line).collect()
}

fn file(world: &World) -> std::path::PathBuf {
    world.root().join("campaign-1/log.jsonl")
}

#[test]
fn every_entry_is_kept_once_whole_and_its_report_can_come_later() {
    let mut world = world();
    let history = world.history();
    put_log(&mut world, &[entry(1, "2027-03-02", "A", None)]);
    world.on(&history, "2027-03-05");
    assert_eq!(told(&history, &world), ["A"]);
    // The date and the phase are the same, and only the log is new.
    put_log(
        &mut world,
        &[
            entry(3, "2027-03-05", "C", Some("Report C")),
            entry(2, "2027-03-04", "B", None),
            entry(1, "2027-03-02", "A", Some("Report A")),
        ],
    );
    history.observe(&world.store());
    let all = ["C [Report C]", "B", "A [Report A]"];
    assert_eq!(told(&history, &world), all);
    let before = fs::read_to_string(file(&world)).unwrap();
    history.observe(&world.store());
    world.on(&history, "2027-03-05");
    assert_eq!(fs::read_to_string(file(&world)).unwrap(), before);
    // Also for the next server, when the game has forgotten them.
    put_log(&mut world, &[]);
    let next = world.history();
    world.on(&next, "2027-03-06");
    assert_eq!(told(&next, &world), all);
}

#[test]
fn two_equal_lines_of_one_day_stay_two() {
    let mut world = world();
    let history = world.history();
    let twice = [
        entry(2, "2027-03-02", "A", None),
        entry(1, "2027-03-02", "A", Some("First")),
    ];
    put_log(&mut world, &twice[1..]);
    world.on(&history, "2027-03-05");
    put_log(&mut world, &twice);
    history.observe(&world.store());
    assert_eq!(told(&history, &world), ["A", "A [First]"]);
    // Each finds its own again.
    let mut later = twice.clone();
    later[0]["report"] = json!("Second");
    put_log(&mut world, &later);
    history.observe(&world.store());
    assert_eq!(told(&history, &world), ["A [Second]", "A [First]"]);
    // Another session numbers them anew, in another order.
    world.load_a_save("second");
    let mut turned = [later[1].clone(), later[0].clone()];
    (turned[0]["number"], turned[1]["number"]) = (json!(2), json!(1));
    put_log(&mut world, &turned);
    world.on(&history, "2027-03-06");
    assert_eq!(told(&history, &world).len(), 2);
}

/// An older mod writes only the lists of the snapshot, in which one message can be twice, and
/// leaves out the log.
#[test]
fn the_lists_of_the_snapshot_are_enough() {
    let mut world = world();
    let history = world.history();
    let line = json!({"date": "2027-03-02", "text": "2 March 2027: A purge."});
    world.snapshot["mission_log"] = json!([line]);
    let mut event = line.clone();
    event["kind"] = json!("purge");
    event["report"] = json!("The report.");
    world.snapshot["events"] = json!([event]);
    world.on(&history, "2027-03-05");
    let all = chronicle(&history, &world);
    assert_eq!(all.entries.len(), 1, "{all:?}");
    assert_eq!(all.entries[0].kind, "purge");
    assert_eq!(all.entries[0].line(), "A purge.");
    assert_eq!(all.entries[0].report.as_deref(), Some("The report."));
}

#[test]
fn the_log_of_another_session_or_a_later_day_waits() {
    let mut world = world();
    let history = world.history();
    put_log(&mut world, &[entry(1, "2027-03-09", "Tomorrow", None)]);
    world.on(&history, "2027-03-08");
    assert_eq!(told(&history, &world), Vec::<String>::new());
    world.load_a_save("second");
    world.on(&history, "2027-03-09");
    assert_eq!(told(&history, &world), Vec::<String>::new());
}

#[test]
fn an_entry_of_an_abandoned_future_goes_and_its_neighbours_stay() {
    let mut world = world();
    let history = world.history();
    let all = [
        entry(3, "2027-03-20", "Never", None),
        entry(2, "2027-03-10", "Same day", Some("Report")),
        entry(1, "2027-03-02", "Early", Some("Report")),
    ];
    put_log(&mut world, &all);
    world.on(&history, "2027-03-20");
    world.load_a_save("second");
    // The save is of the 10th, from before what happened that day.
    put_log(&mut world, &[entry(1, "2027-03-02", "Early", None)]);
    world.on(&history, "2027-03-10");
    for history in [&history, &world.history()] {
        history.observe(&world.store());
        assert_eq!(told(history, &world), ["Early [Report]"]);
    }
    // It happens again, or it was after all before the save.
    put_log(
        &mut world,
        &[
            entry(2, "2027-03-10", "Same day", None),
            entry(1, "2027-03-02", "Early", None),
        ],
    );
    history.observe(&world.store());
    assert_eq!(
        told(&history, &world),
        ["Same day [Report]", "Early [Report]"]
    );
    world.on(&history, "2027-03-25");
    assert!(!told(&history, &world).join("").contains("Never"));
}

/// What an older server kept is in the history only, under each list that had it.
#[test]
fn lines_of_an_older_history_are_there_once() {
    let mut world = world();
    let history = world.history();
    let result = json!({"date": "2027-03-02", "outcome": "Success",
        "text": "2 March 2027: Bo rolled a Success for the Purge mission in Oslo."});
    let both = json!({"date": "2027-03-01", "text": "Both"});
    let mut event = both.clone();
    event["kind"] = json!("coup");
    world.snapshot["mission_log"] = json!([result, both]);
    world.snapshot["events"] = json!([event]);
    world.on(&history, "2027-03-05");
    fs::remove_file(file(&world)).unwrap();
    world.snapshot["mission_log"] = json!([]);
    world.snapshot["events"] = json!([event]);
    let next = world.history();
    world.on(&next, "2027-03-06");
    let all = chronicle(&next, &world).entries;
    let all: Vec<_> = all
        .iter()
        .map(|told| (told.line(), told.kind.as_str()))
        .collect();
    assert_eq!(
        all,
        [
            (
                "Bo rolled a Success for the Purge mission in Oslo.",
                "mission"
            ),
            ("Both", "coup")
        ]
    );
}

#[test]
fn a_time_without_a_server_is_a_gap_unless_the_mod_kept_the_log() {
    let mut world = world();
    let history = world.history();
    world.on(&history, "2027-03-01");
    world.on(&history, "2027-04-01");
    let day = |date: &str| date.parse::<NaiveDate>().unwrap();
    let gap = (day("2027-03-01"), day("2027-04-01"));
    assert_eq!(chronicle(&history, &world).gaps, [gap]);
    world.load_a_save("second");
    put_log(&mut world, &[]);
    world.on(&history, "2027-04-02");
    world.on(&history, "2027-06-01");
    assert_eq!(chronicle(&history, &world).gaps, [gap]);
}

/// So that a full disk or a damaged line costs that line only.
#[test]
fn a_damaged_or_half_line_is_left_out_and_said() {
    let mut world = world();
    let history = world.history();
    put_log(&mut world, &[entry(1, "2027-03-02", "A", None)]);
    world.on(&history, "2027-03-05");
    let mut text = fs::read_to_string(file(&world)).unwrap();
    text.push_str("not JSON\n{\"type\":\"entry\",\"id\":7");
    fs::write(file(&world), text).unwrap();
    put_log(
        &mut world,
        &[
            entry(2, "2027-03-03", "B", None),
            entry(1, "2027-03-02", "A", None),
        ],
    );
    let next = world.history();
    next.observe(&world.store());
    let all = chronicle(&next, &world);
    assert_eq!(told(&next, &world), ["B", "A"]);
    assert!(all.damaged && all.problem.is_none(), "{all:?}");
}

#[test]
fn a_file_of_a_newer_server_is_left_alone_and_said() {
    let mut world = world();
    let history = world.history();
    put_log(&mut world, &[entry(1, "2027-03-02", "A", None)]);
    world.on(&history, "2027-03-05");
    let newer = "{\"type\":\"log\",\"format\":2}\n{\"type\":\"story\"}\n";
    fs::write(file(&world), newer).unwrap();
    let next = world.history();
    world.on(&next, "2027-03-06");
    assert_eq!(told(&next, &world), ["A"], "what the game has now");
    let problem = chronicle(&next, &world).problem.expect("a reason");
    assert!(problem.contains("newer server"), "{problem}");
    assert_eq!(fs::read_to_string(file(&world)).unwrap(), newer);
}

#[test]
fn a_report_is_cut_after_2000_characters() {
    let mut world = world();
    let history = world.history();
    let long = "é".repeat(3000);
    put_log(&mut world, &[entry(1, "2027-03-02", "A", Some(&long))]);
    world.on(&history, "2027-03-05");
    let report = chronicle(&history, &world).entries[0]
        .report
        .clone()
        .unwrap();
    assert_eq!(report.chars().count(), 2001);
    let before = fs::read_to_string(file(&world)).unwrap();
    world.on(&world.history(), "2027-03-05");
    assert_eq!(fs::read_to_string(file(&world)).unwrap(), before);
}

/// Both see the same files at almost the same time.
#[test]
fn two_servers_keep_one_log() {
    let mut world = world();
    let (one, two) = (world.history(), world.history());
    for day in 1..9 {
        let entries: Vec<Value> = (1..=day)
            .rev()
            .map(|n| entry(n, &format!("2027-03-0{n}"), &format!("Event {n}"), None))
            .collect();
        put_log(&mut world, &entries);
        world.on(&one, &format!("2027-03-0{day}"));
        two.observe(&world.store());
    }
    for history in [&one, &two, &world.history()] {
        history.observe(&world.store());
        assert_eq!(told(history, &world).len(), 8);
    }
    let text = fs::read_to_string(file(&world)).unwrap();
    assert_eq!(text.matches("\"entry\"").count(), 8, "{text}");
}

#[test]
fn the_plan_of_a_phase_is_kept_once_and_again_after_a_save_of_its_day() {
    let (mut world, history) = crate::endings::tests::after_a_phase(8.0);
    let phases = |history: &History, world: &World| chronicle(history, world).phases;
    let first = phases(&history, &world);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].missions[0].chance, Some(0.32));
    // Another server, that did not see the phase, adds nothing.
    let next = world.history();
    world.on(&next, "2027-03-18");
    assert_eq!(phases(&next, &world), first);
    // A save from right after the phase: what each mission cost is still known.
    world.load_a_save("second");
    let councilors = world.snapshot["councilors"].as_array_mut().unwrap();
    let amara = councilors.iter_mut().find(|c| c["id"] == 6001).unwrap();
    amara["current_mission"] = json!("Control Nation");
    amara["mission_target"] = json!("North Korea");
    world.snapshot["mission_log"] =
        json!([{"date": "2027-03-16", "text": "16 March 2027: Assign Councilors to missions."}]);
    let next = world.history();
    world.on(&next, "2027-03-16");
    let again = phases(&next, &world);
    assert_eq!(again.len(), 1, "{again:?}");
    assert_eq!(again[0].missions[0].spend, Some(8.0), "{again:?}");
    assert_eq!(again[0].session, "second");
}

/// The answers go on from what the game has now, and the reason is given.
#[test]
fn a_log_that_cannot_be_written_or_is_too_large_is_said_and_costs_no_answer() {
    type Spoil = fn(&std::path::Path);
    let directory: Spoil = |path| fs::create_dir_all(path).unwrap();
    let huge: Spoil = |path| {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let file = fs::File::create(path).unwrap();
        file.set_len(64 * 1024 * 1024 + 1).unwrap();
    };
    for spoil in [directory, huge] {
        let mut world = world();
        put_log(&mut world, &[entry(1, "2027-03-02", "A", Some("Report"))]);
        let first = world.history();
        world.on(&first, "2027-03-05");
        if file(&world).is_file() {
            fs::remove_file(file(&world)).unwrap();
        }
        spoil(&file(&world));
        let size = fs::metadata(file(&world)).unwrap().len();
        let next = world.history();
        world.on(&next, "2027-03-06");
        assert_eq!(told(&next, &world), ["A [Report]"]);
        assert!(chronicle(&next, &world).problem.is_some());
        assert_eq!(fs::metadata(file(&world)).unwrap().len(), size);
    }
}

/// What came of it in the abandoned future does not count for this one.
#[test]
fn what_happens_again_after_an_older_save_is_new() {
    let mut world = world();
    let history = world.history();
    let again = |report| entry(1, "2027-03-20", "Purge", report);
    put_log(&mut world, &[again(Some("Then"))]);
    world.on(&history, "2027-03-20");
    world.load_a_save("second");
    put_log(&mut world, &[]);
    world.on(&history, "2027-03-10");
    put_log(&mut world, &[again(None)]);
    world.on(&history, "2027-03-21");
    assert_eq!(told(&history, &world), ["Purge"]);
    put_log(&mut world, &[]);
    world.on(&history, "2027-03-22");
    assert_eq!(told(&history, &world), ["Purge"], "kept");
}

#[test]
fn a_report_goes_to_its_own_of_two_equal_lines() {
    let mut world = world();
    let history = world.history();
    let first = entry(1, "2027-03-02", "A", Some("First"));
    put_log(&mut world, std::slice::from_ref(&first));
    world.on(&history, "2027-03-05");
    put_log(&mut world, &[entry(2, "2027-03-02", "A", None), first]);
    history.observe(&world.store());
    // The game has only the later one now.
    put_log(&mut world, &[entry(2, "2027-03-02", "A", Some("Second"))]);
    history.observe(&world.store());
    assert_eq!(told(&history, &world), ["A [Second]", "A [First]"]);
}

/// Another session counts them anew, so only the report tells which is which.
#[test]
fn equal_lines_of_another_session_are_told_apart_by_their_reports() {
    let mut world = world();
    let history = world.history();
    let first = entry(1, "2027-03-02", "A", Some("First"));
    put_log(&mut world, std::slice::from_ref(&first));
    world.on(&history, "2027-03-05");
    let both = [entry(2, "2027-03-02", "A", None), first];
    put_log(&mut world, &both);
    history.observe(&world.store());
    world.load_a_save("second");
    put_log(&mut world, &both);
    world.on(&history, "2027-03-06");
    assert_eq!(told(&history, &world), ["A", "A [First]"]);
}

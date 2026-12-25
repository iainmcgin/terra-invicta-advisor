use serde_json::{Value, json};

use super::super::History;
use super::super::tests::World;
use super::*;

const SCREEN: &str = include_str!("../../../../contract/samples/screen.json");
const FIRST: (i64, &str) = (4002, "Humanity First");
const SECOND: (i64, &str) = (4003, "The Initiative");

/// Without any org of another faction.
fn world() -> World {
    let mut world = World::new();
    world.snapshot["other_orgs"] = json!([]);
    world.snapshot["councilors"][1]["orgs"] = json!([]);
    world.snapshot["factions"][2]["pool_orgs"] = json!([]);
    world
}

fn org(id: i64, name: &str) -> Value {
    let screen: Value = serde_json::from_str(SCREEN).unwrap();
    let mut org = screen["trade"]["offers"]["theirs"]["orgs"][0]["org"].clone();
    (org["id"], org["name"]) = (json!(id), json!(name));
    org
}

/// An open trade window, in which `faction` lists `orgs`.
fn window(world: &World, date: &str, faction: (i64, &str), orgs: &[Value]) -> Value {
    let mut screen: Value = serde_json::from_str(SCREEN).unwrap();
    screen["session"] = world.snapshot["session"].clone();
    screen["game_date"] = json!(date);
    let trade = &mut screen["trade"];
    trade["deal"]["faction"] = json!({"id": faction.0, "name": faction.1});
    trade["deal"]["get"] = json!([]);
    let offered = orgs.iter().map(|org| json!({"can_add": true, "org": org}));
    trade["offers"]["theirs"]["orgs"] = offered.collect();
    screen
}

fn trade(world: &mut World, history: &History, date: &str, faction: (i64, &str), orgs: &[Value]) {
    let screen = window(world, date, faction, orgs);
    world.put("screen.dat", &screen);
    world.on(history, date);
    // It closes.
    let mut closed = screen;
    closed.as_object_mut().unwrap().remove("trade");
    world.put("screen.dat", &closed);
}

/// Name, faction, date, and `?` or `-` for one in doubt or missed.
fn known(history: &History, world: &World) -> Vec<String> {
    let known = history.orgs(&world.typed(), None);
    let lines = known.all().map(|seen| {
        let doubt = if seen.in_doubt { "?" } else { "" };
        let missed = if seen.missed.is_some() { "-" } else { "" };
        let (name, faction) = (&seen.org.name, &seen.faction.name);
        format!("{name}, {faction}, {}{doubt}{missed}", seen.date)
    });
    lines.collect()
}

#[test]
fn orgs_of_a_trade_are_remembered_after_it_and_after_a_restart() {
    let mut world = world();
    let history = world.history();
    trade(
        &mut world,
        &history,
        "2027-01-01",
        FIRST,
        &[org(1, "Alpha")],
    );
    world.on(&history, "2027-02-01");
    let expected = ["Alpha, Humanity First, 2027-01-01"];
    assert_eq!(known(&history, &world), expected);
    let again = world.history_that_saw();
    assert_eq!(known(&again, &world), expected);
    let kept = again.orgs(&world.typed(), None);
    let seen = kept.all().next().unwrap();
    assert_eq!(seen.org.attributes.as_ref().unwrap()["Administration"], 3.0);
    assert_eq!(seen.seen_in, SeenIn::TradeWindow);
    assert_eq!(kept.last_window(FIRST.0).unwrap().to_string(), "2027-01-01");
    assert_eq!(kept.last_window(SECOND.0), None);
}

#[test]
fn orgs_of_the_other_screens_are_remembered_with_the_screen() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-01-01");
    world.snapshot["other_orgs"] = json!([]);
    world.snapshot["councilors"][1]["orgs"] = Value::Null;
    world.snapshot["councilors"][1]["unknown"] = json!(["orgs"]);
    world.snapshot["factions"][2]["pool_orgs"] = json!([]);
    world.on(&history, "2027-01-05");
    let kept = history.orgs(&world.typed(), None);
    let seen: Vec<_> = kept
        .all()
        .map(|k| (k.org.name.as_str(), k.seen_in, k.missed))
        .collect();
    assert_eq!(
        seen,
        [
            ("Example Extraction", SeenIn::CouncilorPanel, None),
            ("Example Holdings", SeenIn::TakeoverTargets, None),
        ]
    );
}

#[test]
fn the_newest_look_says_whose_it_is_and_what_it_gives() {
    let mut world = world();
    let history = world.history();
    trade(
        &mut world,
        &history,
        "2027-01-01",
        FIRST,
        &[org(1, "Alpha")],
    );
    let mut changed = org(1, "Alpha");
    changed["tier"] = json!(2);
    trade(&mut world, &history, "2027-01-09", SECOND, &[changed]);
    assert_eq!(
        known(&history, &world),
        ["Alpha, The Initiative, 2027-01-09"]
    );
    let kept = history.orgs(&world.typed(), None);
    assert_eq!(kept.all().next().unwrap().org.tier, 2);
}

#[test]
fn an_org_that_the_player_has_or_can_buy_is_no_longer_theirs() {
    for place in ["market", "pool"] {
        let mut world = world();
        let history = world.history();
        trade(
            &mut world,
            &history,
            "2027-01-01",
            FIRST,
            &[org(1, "Alpha")],
        );
        let own = world.snapshot["orgs"].clone();
        let mut mine = org(1, "Alpha");
        mine["place"] = json!(place);
        world.snapshot["orgs"].as_array_mut().unwrap().push(mine);
        world.on(&history, "2027-01-02");
        assert_eq!(known(&history, &world), [""; 0], "{place}");
        // Nor when it has gone on to somebody whom the player did not see.
        world.snapshot["orgs"] = own;
        world.on(&history, "2027-01-03");
        assert_eq!(known(&world.history_that_saw(), &world), [""; 0], "{place}");
    }
}

#[test]
fn a_later_window_without_it_says_that_it_is_missed() {
    let mut world = world();
    let history = world.history();
    let both = [org(1, "Alpha"), org(2, "Beta")];
    trade(&mut world, &history, "2027-01-01", FIRST, &both);
    trade(&mut world, &history, "2027-01-20", SECOND, &[]);
    trade(&mut world, &history, "2027-01-21", FIRST, &both[1..]);
    let expected = [
        "Alpha, Humanity First, 2027-01-01-",
        "Beta, Humanity First, 2027-01-21",
    ];
    assert_eq!(known(&history, &world), expected);
    assert_eq!(known(&world.history_that_saw(), &world), expected);
    trade(&mut world, &history, "2027-02-01", FIRST, &both);
    assert_eq!(
        known(&history, &world)[0],
        "Alpha, Humanity First, 2027-02-01"
    );
}

/// It might be in the pool of the same faction.
#[test]
fn a_councilor_who_is_seen_without_it_has_lost_it() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-01-01");
    world.snapshot["other_orgs"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    // Its name is there, so only the read failed.
    world.on(&history, "2027-01-02");
    assert_eq!(
        known(&history, &world)[0],
        "Example Extraction, Humanity First, 2027-01-01"
    );
    world.snapshot["councilors"][1]["orgs"] = json!([]);
    world.on(&history, "2027-01-03");
    assert_eq!(
        known(&history, &world)[0],
        "Example Extraction, Humanity First, 2027-01-01-"
    );
}

#[test]
fn an_older_save_takes_back_what_came_after_it() {
    let mut world = world();
    let history = world.history();
    trade(
        &mut world,
        &history,
        "2027-01-01",
        FIRST,
        &[org(1, "Alpha")],
    );
    trade(&mut world, &history, "2027-01-10", FIRST, &[org(2, "Beta")]);
    trade(
        &mut world,
        &history,
        "2027-01-11",
        SECOND,
        &[org(1, "Alpha")],
    );
    world.load_a_save("00000000-0000-0000-0000-000000000002");
    world.on(&history, "2027-01-05");
    let expected = ["Alpha, Humanity First, 2027-01-01"];
    assert_eq!(known(&history, &world), expected);
    assert_eq!(known(&world.history_that_saw(), &world), expected);
}

/// The player often saves, stops, and goes on from the same day.
#[test]
fn a_look_on_the_day_of_a_load_is_kept_with_a_doubt() {
    let mut world = world();
    let history = world.history();
    trade(
        &mut world,
        &history,
        "2027-01-01",
        FIRST,
        &[org(1, "Alpha")],
    );
    let both = [org(2, "Beta")];
    trade(&mut world, &history, "2027-01-10", FIRST, &both);
    world.load_a_save("00000000-0000-0000-0000-000000000002");
    world.on(&history, "2027-01-10");
    assert_eq!(
        known(&history, &world),
        [
            "Alpha, Humanity First, 2027-01-01",
            "Beta, Humanity First, 2027-01-10?",
        ]
    );
    trade(&mut world, &history, "2027-01-10", FIRST, &both);
    assert_eq!(
        known(&history, &world)[1],
        "Beta, Humanity First, 2027-01-10"
    );
}

#[test]
fn a_window_of_another_session_or_without_a_list_tells_nothing() {
    let mut world = world();
    let history = world.history();
    trade(
        &mut world,
        &history,
        "2027-01-01",
        FIRST,
        &[org(1, "Alpha")],
    );
    let mut screen = window(&world, "2027-01-02", FIRST, &[org(2, "Beta")]);
    screen["session"] = json!("00000000-0000-0000-0000-000000000009");
    world.put("screen.dat", &screen);
    world.on(&history, "2027-01-02");
    let mut screen = window(&world, "2027-01-03", FIRST, &[]);
    screen["trade"].as_object_mut().unwrap().remove("offers");
    world.put("screen.dat", &screen);
    world.on(&history, "2027-01-03");
    assert_eq!(
        known(&history, &world),
        ["Alpha, Humanity First, 2027-01-01"]
    );
}

#[test]
fn a_councilor_who_is_not_identified_is_not_kept() {
    let mut world = world();
    let history = world.history();
    let mut held = org(1, "Alpha");
    held["councilor"] = json!({"id": -4, "name": "Unknown (Oslo, Norway)"});
    trade(&mut world, &history, "2027-01-01", FIRST, &[held]);
    let text = std::fs::read_to_string(world.root().join("campaign-1/orgs.jsonl")).unwrap();
    assert!(text.contains("Alpha") && !text.contains("Oslo"), "{text}");
}

/// The window is written every second, and the snapshot every five.
#[test]
fn the_same_look_is_written_once() {
    let mut world = world();
    let history = world.history();
    let size = |world: &World| {
        let file = world.root().join("campaign-1/orgs.jsonl");
        std::fs::read_to_string(file).unwrap().lines().count()
    };
    trade(
        &mut world,
        &history,
        "2027-01-01",
        FIRST,
        &[org(1, "Alpha")],
    );
    let first = size(&world);
    trade(
        &mut world,
        &history,
        "2027-01-01",
        FIRST,
        &[org(1, "Alpha")],
    );
    assert_eq!(size(&world), first);
    trade(
        &mut world,
        &history,
        "2027-01-02",
        FIRST,
        &[org(1, "Alpha")],
    );
    assert_eq!(size(&world), first + 1);
    let text = std::fs::read_to_string(world.root().join("campaign-1/orgs.jsonl")).unwrap();
    assert_eq!(text.matches("Alpha").count(), 1, "{text}");
}

#[test]
fn a_damaged_line_costs_only_itself_and_a_newer_file_is_left_alone() {
    let mut world = world();
    let history = world.history();
    trade(
        &mut world,
        &history,
        "2027-01-01",
        FIRST,
        &[org(1, "Alpha")],
    );
    let file = world.root().join("campaign-1/orgs.jsonl");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, format!("{text}{{\"type\":\"look\"}}\nhalf a li")).unwrap();
    let again = world.history_that_saw();
    trade(
        &mut world,
        &again,
        "2027-01-02",
        FIRST,
        &[org(1, "Alpha"), org(2, "Beta")],
    );
    assert_eq!(known(&world.history_that_saw(), &world).len(), 2);
    let newer = format!("{{\"type\":\"orgs\",\"format\":99}}\n{text}");
    std::fs::write(&file, &newer).unwrap();
    let again = world.history();
    trade(&mut world, &again, "2027-01-03", FIRST, &[org(3, "Gamma")]);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), newer);
    let problem = again.orgs(&world.typed(), None).problem.unwrap();
    assert!(problem.contains("newer server"), "{problem}");
}

/// In the frame in which a window opens, the table can still be that of the one before.
#[test]
fn what_lies_on_the_table_does_not_say_whose_it_is() {
    let mut world = world();
    let history = world.history();
    trade(
        &mut world,
        &history,
        "2027-01-01",
        FIRST,
        &[org(1, "Alpha")],
    );
    let mut screen = window(&world, "2027-01-05", SECOND, &[]);
    screen["trade"]["deal"]["get"] =
        json!([{"kind": "org", "name": "Alpha", "amount": null, "id": 1}]);
    world.put("screen.dat", &screen);
    world.on(&history, "2027-01-05");
    assert_eq!(
        known(&history, &world),
        ["Alpha, Humanity First, 2027-01-01"]
    );
}

/// One org in it could not be read.
#[test]
fn a_list_that_is_not_complete_adds_orgs_and_misses_none() {
    let mut world = world();
    let history = world.history();
    trade(
        &mut world,
        &history,
        "2027-01-01",
        FIRST,
        &[org(1, "Alpha")],
    );
    let mut screen = window(&world, "2027-01-05", FIRST, &[org(2, "Beta")]);
    screen["trade"]["offers"]["theirs"]["unknown"] = json!(["orgs"]);
    world.put("screen.dat", &screen);
    world.on(&history, "2027-01-05");
    let expected = [
        "Alpha, Humanity First, 2027-01-01",
        "Beta, Humanity First, 2027-01-05",
    ];
    assert_eq!(known(&history, &world), expected);
    let kept = world.history_that_saw().orgs(&world.typed(), None);
    assert_eq!(kept.last_window(FIRST.0).unwrap().to_string(), "2027-01-01");
}

/// What a takeover lists depends on where the player's councilors may go, and on its price.
#[test]
fn an_org_that_is_missing_from_the_pool_is_still_theirs() {
    let mut world = world();
    let history = world.history();
    trade(
        &mut world,
        &history,
        "2027-01-01",
        FIRST,
        &[org(1, "Alpha")],
    );
    world.snapshot["factions"][1]["pool_orgs"] = json!(["Alpha"]);
    world.on(&history, "2027-01-02");
    world.snapshot["factions"][1]["pool_orgs"] = json!([]);
    world.on(&history, "2027-01-03");
    assert_eq!(
        known(&history, &world),
        ["Alpha, Humanity First, 2027-01-02"]
    );
}

/// The pool has names only, so what it gives is as it was seen before.
#[test]
fn a_name_in_the_pool_of_another_faction_moves_the_org() {
    let mut world = world();
    let history = world.history();
    trade(
        &mut world,
        &history,
        "2027-01-01",
        FIRST,
        &[org(1, "Alpha")],
    );
    world.snapshot["factions"][2]["pool_orgs"] = json!(["Alpha", "Omega"]);
    world.on(&history, "2027-01-04");
    for history in [&history, &world.history_that_saw()] {
        assert_eq!(
            known(history, &world),
            ["Alpha, The Initiative, 2027-01-04"]
        );
        let kept = history.orgs(&world.typed(), None);
        assert_eq!(kept.all().next().unwrap().seen_in, SeenIn::Pool);
        let names: Vec<_> = kept.names_of(SECOND.0).collect();
        assert_eq!(names, [("Omega", "2027-01-04".parse().unwrap())]);
    }
    // Then in a trade window, with all that it gives.
    trade(
        &mut world,
        &history,
        "2027-01-05",
        SECOND,
        &[org(7, "Omega")],
    );
    let kept = history.orgs(&world.typed(), None);
    assert_eq!(kept.names_of(SECOND.0).count(), 0);
}

#[test]
fn a_pool_that_stays_the_same_is_written_once_a_month() {
    let mut world = world();
    let history = world.history();
    world.snapshot["factions"][2]["pool_orgs"] = json!(["Omega"]);
    for day in 1..=30 {
        world.on(&history, &format!("2027-01-{day:02}"));
    }
    let file = world.root().join("campaign-1/orgs.jsonl");
    let text = std::fs::read_to_string(&file).unwrap();
    assert_eq!(text.matches("Omega").count(), 1, "{text}");
    // The present is told with its own day all the same.
    let kept = history.orgs(&world.typed(), None);
    assert_eq!(
        kept.names_of(SECOND.0).next().unwrap().1.to_string(),
        "2027-01-30"
    );
    world.on(&history, "2027-02-01");
    let text = std::fs::read_to_string(&file).unwrap();
    assert_eq!(text.matches("Omega").count(), 2, "{text}");
}

/// The player bought it, and it is known by its name only.
#[test]
fn a_name_that_the_player_has_is_not_theirs() {
    let mut world = world();
    let history = world.history();
    world.snapshot["factions"][2]["pool_orgs"] = json!(["Omega"]);
    world.on(&history, "2027-01-01");
    world.snapshot["factions"][2]["pool_orgs"] = json!([]);
    let mut mine = org(7, "Omega");
    mine["place"] = json!("pool");
    world.snapshot["orgs"].as_array_mut().unwrap().push(mine);
    world.on(&history, "2027-01-02");
    let kept = world.history_that_saw().orgs(&world.typed(), None);
    assert_eq!(kept.names_of(SECOND.0).count(), 0);
}

/// Both files are written apart, so for a moment one can be behind.
#[test]
fn an_org_of_the_player_in_a_window_that_is_behind_is_not_theirs() {
    let mut world = world();
    let history = world.history();
    let mut mine = org(1, "Alpha");
    mine["place"] = json!("pool");
    world.snapshot["orgs"].as_array_mut().unwrap().push(mine);
    trade(
        &mut world,
        &history,
        "2027-01-01",
        FIRST,
        &[org(1, "Alpha")],
    );
    assert_eq!(known(&history, &world), [""; 0]);
    let text = std::fs::read_to_string(world.root().join("campaign-1/orgs.jsonl")).unwrap();
    assert!(!text.contains("Alpha"), "{text}");
}

/// Later lines have the org by its ID only.
#[test]
fn a_damaged_line_is_said_and_makes_no_window_that_had_nothing() {
    let mut world = world();
    let history = world.history();
    trade(
        &mut world,
        &history,
        "2027-01-01",
        FIRST,
        &[org(1, "Alpha")],
    );
    trade(
        &mut world,
        &history,
        "2027-01-20",
        FIRST,
        &[org(1, "Alpha")],
    );
    let file = world.root().join("campaign-1/orgs.jsonl");
    let text = std::fs::read_to_string(&file).unwrap();
    let mut lines: Vec<&str> = text.lines().collect();
    let full = lines.iter().position(|line| line.contains("Alpha"));
    lines[full.unwrap()] = "{\"type\":\"look\",\"session\":";
    std::fs::write(&file, lines.join("\n") + "\n").unwrap();
    let kept = world.history_that_saw().orgs(&world.typed(), None);
    assert_eq!(kept.all().count(), 0);
    assert_eq!(kept.last_window(FIRST.0), None);
    let problem = kept.problem.expect("a problem");
    assert!(problem.contains("could not be read"), "{problem}");
    // The next window has it in full.
    let again = world.history_that_saw();
    trade(&mut world, &again, "2027-01-21", FIRST, &[org(1, "Alpha")]);
    assert_eq!(
        known(&world.history_that_saw(), &world),
        ["Alpha, Humanity First, 2027-01-21"]
    );
}

/// The rest of the line was not written, as after a crash.
#[test]
fn half_a_line_at_the_end_is_said_too() {
    let mut world = world();
    let history = world.history();
    trade(
        &mut world,
        &history,
        "2027-01-01",
        FIRST,
        &[org(1, "Alpha")],
    );
    assert_eq!(history.orgs(&world.typed(), None).problem, None);
    let file = world.root().join("campaign-1/orgs.jsonl");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, &text[..text.len() - 20]).unwrap();
    let kept = world.history_that_saw().orgs(&world.typed(), None);
    assert!(kept.problem.unwrap().contains("could not be read"));
}

/// Also when there is nothing to write.
#[test]
fn a_file_of_a_newer_server_is_said_and_not_read_as_nothing() {
    let mut world = world();
    let history = world.history();
    trade(
        &mut world,
        &history,
        "2027-01-01",
        FIRST,
        &[org(1, "Alpha")],
    );
    let file = world.root().join("campaign-1/orgs.jsonl");
    let text = std::fs::read_to_string(&file).unwrap();
    let faction = world.snapshot["factions"][2].as_object_mut().unwrap();
    faction.remove("pool_orgs");
    world.on(&history, "2027-01-01");
    std::fs::write(&file, text.replace("\"format\":1", "\"format\":99")).unwrap();
    let kept = world.history_that_saw().orgs(&world.typed(), None);
    let problem = kept.problem.expect("a problem");
    assert!(problem.contains("newer server"), "{problem}");
}

/// Two orgs can have one name.
#[test]
fn an_id_says_more_than_a_name_in_a_pool() {
    let mut world = world();
    let history = world.history();
    trade(
        &mut world,
        &history,
        "2027-01-01",
        FIRST,
        &[org(1, "Alpha")],
    );
    let second = json!({"id": SECOND.0, "name": SECOND.1});
    world.snapshot["factions"][2]["pool_orgs"] = json!(["Alpha"]);
    world.snapshot["other_orgs"] =
        json!([{"faction": second, "seen_in": "takeover_targets", "org": org(2, "Alpha")}]);
    world.on(&history, "2027-01-04");
    let both = [
        "Alpha, Humanity First, 2027-01-01",
        "Alpha, The Initiative, 2027-01-04",
    ];
    assert_eq!(known(&history, &world), both);
    assert_eq!(known(&world.history_that_saw(), &world), both);
}

/// Seen by its ID on the day itself, it does not go to another faction by its name.
#[test]
fn a_name_does_not_move_an_org_that_was_seen_on_the_same_day() {
    let mut world = world();
    let history = world.history();
    trade(
        &mut world,
        &history,
        "2027-01-04",
        FIRST,
        &[org(1, "Alpha")],
    );
    world.snapshot["factions"][2]["pool_orgs"] = json!(["Alpha"]);
    world.on(&history, "2027-01-04");
    assert_eq!(
        known(&history, &world),
        ["Alpha, Humanity First, 2027-01-04"]
    );
}

/// Another server can be in the middle of a line. That one has the lock.
#[test]
fn half_a_line_is_read_again_when_the_writer_is_done() {
    let mut world = world();
    let history = world.history();
    trade(
        &mut world,
        &history,
        "2027-01-01",
        FIRST,
        &[org(1, "Alpha")],
    );
    let file = world.root().join("campaign-1/orgs.jsonl");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, &text[..text.len() - 20]).unwrap();
    let folder = history.lock().folder.clone().unwrap();
    let lock = folder.lock().unwrap();
    let writer = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(100));
        std::fs::write(&file, text).unwrap();
        drop(lock);
    });
    let campaign = history.lock().journal.as_ref().unwrap().campaign;
    let folder = history.lock().folder.clone().unwrap();
    let kept = Memory::open_whole(&folder, campaign).unwrap();
    writer.join().unwrap();
    assert!(!kept.is_torn());
    let timeline = history.lock().journal.as_ref().unwrap().timeline.clone();
    assert_eq!(kept.remembered(&timeline).all().count(), 1);
}

/// The pool has not changed since it was written, but the org was seen elsewhere in between.
#[test]
fn a_pool_that_takes_an_org_back_is_written_again() {
    let mut world = world();
    let history = world.history();
    world.snapshot["factions"][2]["pool_orgs"] = json!(["Alpha"]);
    world.on(&history, "2027-01-01");
    trade(
        &mut world,
        &history,
        "2027-01-02",
        FIRST,
        &[org(1, "Alpha")],
    );
    world.on(&history, "2027-01-04");
    let faction = world.snapshot["factions"][2].as_object_mut().unwrap();
    faction.remove("pool_orgs");
    world.on(&history, "2027-01-05");
    let expected = ["Alpha, The Initiative, 2027-01-04"];
    assert_eq!(known(&history, &world), expected);
    assert_eq!(known(&world.history_that_saw(), &world), expected);
}

/// Else one bad line would be told of in every answer of the campaign.
#[test]
fn a_damaged_line_of_long_ago_is_not_told_of() {
    let mut world = world();
    let history = world.history();
    trade(
        &mut world,
        &history,
        "2027-01-01",
        FIRST,
        &[org(1, "Alpha")],
    );
    trade(
        &mut world,
        &history,
        "2027-01-20",
        FIRST,
        &[org(2, "Omega")],
    );
    let file = world.root().join("campaign-1/orgs.jsonl");
    let text = std::fs::read_to_string(&file).unwrap();
    let mut lines: Vec<&str> = text.lines().collect();
    let full = lines.iter().position(|line| line.contains("Alpha"));
    lines[full.unwrap()] = "{\"type\":\"look\",\"session\":";
    std::fs::write(&file, lines.join("\n") + "\n").unwrap();
    let problem = |date: &str| {
        let mut s = world.typed();
        s.game_date = date.parse().unwrap();
        world.history_that_saw().orgs(&s, None).problem
    };
    assert!(problem("2027-04-01").is_some());
    assert_eq!(problem("2027-04-02"), None);
}

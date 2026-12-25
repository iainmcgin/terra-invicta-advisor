use serde_json::{Value, json};

use super::super::History;
use super::super::tests::World;
use super::*;

const SCREEN: &str = include_str!("../../../../contract/samples/screen.json");
const THEM: (i64, &str) = (4003, "The Initiative");

fn resource(name: &str, amount: f64) -> Value {
    json!([{"kind": "resource", "name": name, "amount": amount, "id": null}])
}

/// An open window with `influence` for 10 Water on the table.
fn table(world: &World, date: &str, influence: f64, accepts: bool) -> Value {
    let mut screen: Value = serde_json::from_str(SCREEN).unwrap();
    screen["session"] = world.snapshot["session"].clone();
    screen["game_date"] = json!(date);
    let trade = &mut screen["trade"];
    trade["can_accept"] = json!(accepts);
    let deal = &mut trade["deal"];
    deal["faction"] = json!({"id": THEM.0, "name": THEM.1});
    deal["give"] = resource("Influence", influence);
    deal["get"] = resource("Water", 10.0);
    deal["treaty"] = Value::Null;
    screen
}

/// One read has it on the table, or two.
fn put(world: &mut World, history: &History, screen: &Value, stays: bool) {
    world.put("screen.dat", screen);
    history.observe(&world.store());
    if stays {
        world.put("screen.dat", screen);
        history.observe(&world.store());
    }
}

fn close(world: &mut World, history: &History, date: &str) {
    let mut screen = table(world, date, 1.0, true);
    screen.as_object_mut().unwrap().remove("trade");
    put(world, history, &screen, false);
}

/// Influence, and `+` if they agreed.
fn known(history: &History, world: &World) -> Vec<String> {
    let answers = history.answers(&world.typed());
    let line = |answer: &Answer| {
        let paid = answer.give[0].amount.unwrap();
        format!("{paid}{}", if answer.accepts { "+" } else { "-" })
    };
    answers.all.iter().map(line).collect()
}

fn started(date: &str) -> (World, History) {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, date);
    (world, history)
}

/// The mod's log with `deal` as a trade that was made on 2027-01-05.
fn log_with(world: &World, deal: &Value) -> Value {
    let mut log: Value =
        serde_json::from_str(include_str!("../../../../contract/samples/log.json")).unwrap();
    log["session"] = world.snapshot["session"].clone();
    let entries = log["entries"].as_array().unwrap();
    let entry = entries.iter().find(|entry| entry["trade"].is_object());
    let mut entry = entry.expect("a trade in the sample").clone();
    entry["date"] = json!("2027-01-05");
    entry["trade"]["completed"] = json!(true);
    entry["trade"]["deal"] = deal.clone();
    log["entries"] = json!([entry]);
    log
}

#[test]
fn each_answer_is_kept_once_with_what_the_price_depended_on() {
    let (mut world, history) = started("2027-01-05");
    for (influence, accepts) in [(4.0, true), (3.0, false), (4.0, true)] {
        let screen = table(&world, "2027-01-05", influence, accepts);
        put(&mut world, &history, &screen, true);
    }
    assert_eq!(known(&history, &world), ["4+", "3-"]);
    let again = world.history_that_saw();
    assert_eq!(known(&again, &world), ["4+", "3-"]);
    let answers = again.answers(&world.typed());
    let answer = &answers.all[0];
    let s = world.typed();
    let them = s.factions.iter().find(|f| f.id == THEM.0).unwrap();
    let screen: Screen = serde_json::from_value(table(&world, "2027-01-05", 4.0, true)).unwrap();
    assert_eq!(
        answer.at,
        Standing::of(&s, them, screen.trade.as_ref()).unwrap()
    );
    assert_eq!(
        (answer.faction.id, answer.date.to_string()),
        (THEM.0, "2027-01-05".to_string())
    );
    // On another day they have other stocks.
    let later = table(&world, "2027-01-06", 4.0, true);
    world.on(&again, "2027-01-06");
    put(&mut world, &again, &later, true);
    assert_eq!(known(&again, &world), ["4+", "3-", "4+"]);
}

#[test]
fn an_amount_that_is_being_typed_is_no_offer() {
    let (mut world, history) = started("2027-01-05");
    for influence in [1.0, 10.0] {
        let screen = table(&world, "2027-01-05", influence, false);
        put(&mut world, &history, &screen, false);
    }
    let screen = table(&world, "2027-01-05", 100.0, true);
    put(&mut world, &history, &screen, true);
    assert_eq!(known(&history, &world), ["100+"]);
}

/// A treaty has no price here, and one side alone is no trade.
#[test]
fn only_a_deal_that_can_be_priced_is_kept() {
    let (mut world, history) = started("2027-01-05");
    let whole = table(&world, "2027-01-05", 5.0, true);
    let changes: [fn(&mut Value); 5] = [
        |deal| deal["treaty"] = json!("Truce"),
        |deal| deal["exchange_intel"] = json!(true),
        |deal| deal["get"] = json!([]),
        |deal| deal["give"] = json!([]),
        |deal| {
            deal["get"] =
                json!([{"kind": "project", "name": "Example Project", "amount": null, "id": null}])
        },
    ];
    for change in changes {
        let mut screen = whole.clone();
        change(&mut screen["trade"]["deal"]);
        put(&mut world, &history, &screen, true);
        assert_eq!(
            known(&history, &world),
            [""; 0],
            "{}",
            screen["trade"]["deal"]
        );
    }
    let mut other = whole.clone();
    other["session"] = json!("another");
    put(&mut world, &history, &other, true);
    assert_eq!(known(&history, &world), [""; 0]);
    put(&mut world, &history, &whole, true);
    assert_eq!(known(&history, &world), ["5+"]);
}

/// The player can confirm at once.
#[test]
fn a_trade_that_was_made_counts_as_accepted() {
    let (mut world, history) = started("2027-01-05");
    let screen = table(&world, "2027-01-05", 5.0, true);
    put(&mut world, &history, &screen, false);
    close(&mut world, &history, "2027-01-05");
    assert_eq!(known(&history, &world), [""; 0]);
    let mut log = log_with(&world, &screen["trade"]["deal"]);
    let entry = &mut log["entries"][0];
    // Another amount is another trade.
    entry["trade"]["deal"]["give"] = resource("Influence", 6.0);
    world.put("log.dat", &log);
    history.observe(&world.store());
    assert_eq!(known(&history, &world), [""; 0]);
    log["entries"][0]["trade"]["deal"] = screen["trade"]["deal"].clone();
    world.put("log.dat", &log);
    history.observe(&world.store());
    assert_eq!(known(&history, &world), ["5+"]);
}

#[test]
fn answers_of_a_future_that_was_given_up_are_gone() {
    let (mut world, history) = started("2027-01-05");
    let early = table(&world, "2027-01-05", 5.0, true);
    put(&mut world, &history, &early, true);
    world.on(&history, "2027-02-05");
    let late = table(&world, "2027-02-05", 6.0, true);
    put(&mut world, &history, &late, true);
    assert_eq!(known(&history, &world), ["5+", "6+"]);
    close(&mut world, &history, "2027-02-05");
    world.load_a_save("2026-12-01T12:00:00Z");
    world.on(&history, "2027-01-15");
    assert_eq!(known(&history, &world), ["5+"]);
}

#[test]
fn a_file_of_a_newer_server_is_said_and_left_alone() {
    let (mut world, history) = started("2027-01-05");
    let screen = table(&world, "2027-01-05", 5.0, true);
    put(&mut world, &history, &screen, true);
    let file = world.root().join("campaign-1/answers.jsonl");
    let text = std::fs::read_to_string(&file).unwrap();
    let newer = text.replace("\"format\":1", "\"format\":99");
    assert_ne!(newer, text);
    std::fs::write(&file, &newer).unwrap();
    let screen = table(&world, "2027-01-05", 6.0, true);
    put(&mut world, &history, &screen, true);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), newer);
    let answers = history.answers(&world.typed());
    assert!(answers.all.is_empty());
    assert!(answers.problem.unwrap().contains("newer server"));
}

#[test]
fn a_damaged_line_costs_only_itself() {
    let (mut world, history) = started("2027-01-05");
    for influence in [5.0, 6.0] {
        let screen = table(&world, "2027-01-05", influence, true);
        put(&mut world, &history, &screen, true);
    }
    let file = world.root().join("campaign-1/answers.jsonl");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(
        &file,
        text.replacen("{\"type\":\"answer\"", "{\"type\":", 1),
    )
    .unwrap();
    assert_eq!(known(&world.history_that_saw(), &world), ["6+"]);
}

/// Each read of the same table must not make it count once more.
#[test]
fn an_answer_that_cannot_be_written_is_said_and_written_once_later() {
    let (mut world, history) = started("2027-01-05");
    let first = table(&world, "2027-01-05", 4.0, true);
    put(&mut world, &history, &first, true);
    let file = world.root().join("campaign-1/answers.jsonl");
    let is_read_only = |yes: bool| {
        let mut rights = std::fs::metadata(&file).unwrap().permissions();
        rights.set_readonly(yes);
        std::fs::set_permissions(&file, rights).unwrap();
    };
    is_read_only(true);
    let second = table(&world, "2027-01-05", 5.0, true);
    let third = table(&world, "2027-01-05", 6.0, true);
    for _ in 0..5 {
        put(&mut world, &history, &second, true);
        put(&mut world, &history, &third, true);
    }
    // The old ones can still be read, and are.
    assert_eq!(known(&history, &world), ["4+"]);
    let problem = history.answers(&world.typed()).problem.expect("a problem");
    assert!(problem.contains("could not be written"), "{problem}");
    is_read_only(false);
    history.observe(&world.store());
    assert_eq!(known(&history, &world), ["4+", "5+", "6+"]);
    assert_eq!(history.answers(&world.typed()).problem, None);
}

#[test]
fn a_table_that_the_next_read_does_not_have_is_not_kept() {
    let (mut world, history) = started("2027-01-05");
    let first = table(&world, "2027-01-05", 4.0, false);
    put(&mut world, &history, &first, false);
    let second = table(&world, "2027-01-05", 5.0, false);
    put(&mut world, &history, &second, false);
    assert_eq!(known(&history, &world), [""; 0]);
}

/// `EvaluateTrade` enables the button for it before it looks at what the deal is worth to them.
#[test]
fn an_offer_of_their_own_says_nothing_of_the_price() {
    for theirs in [json!(true), Value::Null] {
        let (mut world, history) = started("2027-01-05");
        let mut screen = table(&world, "2027-01-05", 5.0, true);
        let trade = screen["trade"].as_object_mut().unwrap();
        match theirs.is_null() {
            true => trade.remove("their_offer"),
            false => trade.insert("their_offer".into(), theirs.clone()),
        };
        put(&mut world, &history, &screen, true);
        close(&mut world, &history, "2027-01-05");
        let log = log_with(&world, &screen["trade"]["deal"]);
        world.put("log.dat", &log);
        history.observe(&world.store());
        assert_eq!(known(&history, &world), [""; 0], "{theirs}");
    }
}

/// The log does not say whose offer it was, so the last table counts.
#[test]
fn a_trade_that_was_made_of_their_own_offer_does_not_count_for_an_earlier_table() {
    let (mut world, history) = started("2027-01-05");
    let mut screen = table(&world, "2027-01-05", 5.0, true);
    put(&mut world, &history, &screen, false);
    close(&mut world, &history, "2027-01-05");
    screen["trade"]["their_offer"] = json!(true);
    put(&mut world, &history, &screen, false);
    close(&mut world, &history, "2027-01-05");
    let log = log_with(&world, &screen["trade"]["deal"]);
    world.put("log.dat", &log);
    history.observe(&world.store());
    assert_eq!(known(&history, &world), [""; 0]);
}

/// The game does not judge the table then, and the button keeps its last answer.
#[test]
fn a_table_with_an_empty_amount_is_not_kept() {
    for side in ["mine", "theirs"] {
        let (mut world, history) = started("2027-01-05");
        let mut screen = table(&world, "2027-01-05", 5.0, true);
        let whole = screen.clone();
        screen["trade"]["offers"][side]["limits"] = Value::Null;
        put(&mut world, &history, &screen, true);
        assert_eq!(known(&history, &world), [""; 0], "{side}");
        put(&mut world, &history, &whole, true);
        assert_eq!(known(&history, &world), ["5+"], "{side}");
    }
}

/// `RevalidateOrgsInTrade` judges the table with the org, and takes it off afterwards.
#[test]
fn a_table_that_lost_an_org_is_not_kept_until_it_changes() {
    for (side, items) in [("mine", "give"), ("theirs", "get")] {
        let (mut world, history) = started("2027-01-05");
        let mut with = table(&world, "2027-01-05", 5.0, true);
        let offered: Value = serde_json::from_str(SCREEN).unwrap();
        let offered = offered["trade"]["offers"]["theirs"]["orgs"][0].clone();
        let org = &offered["org"];
        let item = json!({"kind": "org", "name": org["name"], "amount": null, "id": org["id"]});
        with["trade"]["offers"]["mine"]["orgs"] = json!([]);
        with["trade"]["offers"]["theirs"]["orgs"] = json!([]);
        let mut lost = with.clone();
        with["trade"]["offers"][side]["orgs"] = json!([offered]);
        let deal = with["trade"]["deal"][items].as_array_mut().unwrap();
        deal.push(item);
        put(&mut world, &history, &with, false);
        put(&mut world, &history, &lost, true);
        put(&mut world, &history, &lost, true);
        assert_eq!(known(&history, &world), [""; 0], "{side}");
        // The player changes something, and the game judges it.
        lost["trade"]["deal"]["give"][0]["amount"] = json!(6.0);
        put(&mut world, &history, &lost, true);
        assert_eq!(known(&history, &world), ["6+"], "{side}");
        // The player takes the org off: it is still in the list.
        let mut off = with.clone();
        off["trade"]["deal"] = lost["trade"]["deal"].clone();
        put(&mut world, &history, &with, false);
        off["trade"]["deal"]["give"][0]["amount"] = json!(5.0);
        put(&mut world, &history, &off, true);
        assert_eq!(known(&history, &world), ["6+", "5+"], "{side}");
    }
}

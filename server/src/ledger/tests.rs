use serde_json::{Value, json};

use crate::endings::{
    Results,
    tests::{seen_in_the_phase, with_prices},
};
use crate::history::History;
use crate::history::tests::World;

const DAY: &str = "2027-03-16";

fn payment(date: &str, reason: &str, resource: &str, amount: f64) -> Value {
    json!({"date": date, "reason": reason, "resource": resource, "amount": amount})
}

fn trade(number: i64, date: &str, completed: Option<bool>) -> Value {
    json!({"number": number, "date": date, "kind": "trade", "report": null, "outcome": null,
        "text": "Trade with Humanity First. You gave: 5 Influence. You got: Example Shipping (org). Treaty: Truce.",
        "trade": {"completed": completed, "deal": {
            "faction": {"id": 4002, "name": "Humanity First"},
            "give": [{"kind": "resource", "name": "Influence", "amount": 5.0, "id": null}],
            "get": [{"kind": "org", "name": "Example Shipping", "amount": null, "id": 9002}],
            "treaty": "Truce", "exchange_intel": false, "improves_relations": true}}})
}

/// The mod's log with these, seen on `date`.
fn told(world: &mut World, history: &History, date: &str, entries: &[Value], payments: &[Value]) {
    let log = include_str!("../../../contract/samples/log.json");
    let mut log: Value = serde_json::from_str(log).unwrap();
    log["session"] = world.snapshot["session"].clone();
    log["game_date"] = json!(date);
    log["entries"] = json!(entries);
    log["payments"] = json!(payments);
    world.put("log.dat", &log);
    world.on(history, date);
}

fn endings(world: &World, history: &History) -> (Vec<String>, Option<String>) {
    let s = world.typed();
    let chronicle = history.chronicle(&world.store(), &s);
    let phase = Results::of(&chronicle).of_phase(&s, DAY.parse().unwrap());
    let texts = phase.endings.iter().map(|e| e.text(phase.running));
    (texts.collect(), phase.paid.clone())
}

fn found(world: &World, history: &History, given: Value) -> Value {
    let s = world.typed();
    let chronicle = history.chronicle(&world.store(), &s);
    let given = given.as_object().unwrap();
    crate::search_log::search_log(&s, given, &chronicle, Err(&String::new())).unwrap()
}

/// Amara, and Bo if there are two targets, ended a Contact mission on 18 March. Eve is of
/// Humanity First, and Tom of The Initiative.
fn after_contacts(targets: &[Option<&str>]) -> (World, History) {
    let (mut world, _) = seen_in_the_phase(8.0, "confirmed");
    let councilors = world.snapshot["councilors"].as_array_mut().unwrap();
    for (id, name, faction) in [
        (1, "Eve", (4002, "Humanity First")),
        (2, "Tom", (4003, "The Initiative")),
    ] {
        let mut other = councilors[0].clone();
        (other["id"], other["name"], other["is_mine"]) =
            (json!(7000 + id), json!(name), json!(false));
        other["faction"] = json!({"id": faction.0, "name": faction.1});
        councilors.push(other);
    }
    for councilor in councilors.iter_mut() {
        councilor["current_mission"] = Value::Null;
        councilor["mission_target"] = Value::Null;
    }
    let mut lines = Vec::new();
    for (name, target) in ["Amara Okafor", "Bo Lind"].iter().zip(targets) {
        let report = target.map(|target| format!("Contact. Target: {target}. Done."));
        let mut line = json!({"date": "2027-03-18", "outcome": "Success",
            "text": format!("18 March 2027: {name} completed their Contact mission in the Bangkok region of Thailand.")});
        if let Some(report) = report {
            line["report"] = json!(report);
        }
        lines.push(line);
    }
    lines.push(json!({"date": DAY, "text": "16 March 2027: Assign Councilors to missions."}));
    world.snapshot["mission_log"] = json!(lines);
    (world, History::new(None, &[]))
}

#[test]
fn a_contact_mission_tells_the_trade_of_its_day() {
    let of = |targets: &[Option<&str>], entries: &[Value], payments: &[Value]| {
        let (mut world, history) = after_contacts(targets);
        told(&mut world, &history, "2027-03-20", entries, payments);
        let of_search = found(&world, &history, json!({"containing": "Contact Amara"}));
        let texts = endings(&world, &history).0;
        let trade = of_search["entries"][0]["trade"].as_str();
        let trade = trade.expect("beside its result");
        assert!(
            texts[0].ends_with(&format!("; {trade}")),
            "{trade}: {texts:?}"
        );
        let trade_of = |text: &String| text.split_once("; ").unwrap().1.to_string();
        texts.iter().map(trade_of).collect::<Vec<_>>()
    };
    let eve = Some("Eve");
    let made = [trade(9, "2027-03-18", Some(true))];
    let paid = [payment("2027-03-18", "trade", "Influence", -5.0)];
    let deal = "traded with Humanity First: 5 Influence for Example Shipping (org), a truce, better relations";
    let perhaps = "a trade that day, perhaps not from this mission: ";
    assert_eq!(of(&[eve], &made, &paid), [deal]);
    // The target is of another faction, or nobody knows of which.
    for target in [Some("Tom"), Some("Unknown (Oslo, Norway)"), None] {
        assert_eq!(
            of(&[target], &made, &paid),
            [format!("{perhaps}{deal}")],
            "{target:?}"
        );
    }
    // Of two with that faction, nobody can tell whose it was. With another, it is known.
    let both = format!("(by one of 2 Contact missions that day) {deal}");
    assert_eq!(of(&[eve, eve], &made, &[]), [both.clone(), both.clone()]);
    assert_eq!(
        of(&[eve, None], &made, &[]),
        [both, format!("{perhaps}{deal}")]
    );
    assert_eq!(
        of(&[eve, Some("Tom")], &made, &[]),
        [deal.to_string(), format!("{perhaps}{deal}")]
    );
    let offered = of(&[eve], &[trade(9, "2027-03-18", None)], &[]);
    assert!(
        offered[0]
            .starts_with("offered to Humanity First, not known if it was agreed: 5 Influence for")
    );
    // The ledger does not say with whom.
    let text = format!("{perhaps}paid 5 Influence, the rest of it is not known");
    assert_eq!(of(&[eve], &[], &paid), [text]);
    let other_day = [trade(9, "2027-03-19", Some(true))];
    assert_eq!(of(&[eve], &other_day, &[]), ["no trade known"]);
}

/// The councilor can change sides or be gone when somebody asks.
#[test]
fn the_faction_of_a_contact_is_kept_with_the_plan() {
    let (mut world, _) = after_contacts(&[]);
    let history = world.history();
    world.snapshot["mission_phase_active"] = json!(true);
    world.on(&history, "2027-04-01");
    world.snapshot["mission_phase_active"] = json!(false);
    let amara = &mut world.snapshot["councilors"][0];
    (amara["current_mission"], amara["mission_target"]) = (json!("Contact"), json!("Eve"));
    world.on(&history, "2027-04-02");
    let councilors = world.snapshot["councilors"].as_array_mut().unwrap();
    councilors.retain(|c| c["name"] != "Eve");
    councilors[0]["current_mission"] = Value::Null;
    councilors[0]["mission_target"] = Value::Null;
    world.snapshot["mission_log"] = json!([{"date": "2027-04-03", "outcome": "Success",
        "text": "3 April 2027: Amara Okafor completed their Contact mission in Seoul."}]);
    let made = [trade(9, "2027-04-03", Some(true))];
    told(&mut world, &history, "2027-04-04", &made, &[]);
    let answer = found(
        &world,
        &history,
        json!({"containing": "Contact Amara", "kind": "mission"}),
    );
    let trade = answer["entries"][0]["trade"].as_str().unwrap();
    assert!(
        trade.starts_with("traded with Humanity First"),
        "{answer:#}"
    );
}

/// Only then is it known what each mission costs, and what it is paid with.
#[test]
fn the_ledger_names_a_mission_only_after_a_confirmed_screen_and_in_its_resource() {
    for (state, resource, is_named) in [
        ("confirmed", "Influence", true),
        ("assigning", "Influence", false),
        ("confirmed", "Operations", false),
    ] {
        // Of Amara's the screen shows no price, and Bo's is free.
        let (mut world, history) = with_prices(Value::Null, ("South Korea", 0.0), state);
        told(
            &mut world,
            &history,
            "2027-03-20",
            &[],
            &[payment(DAY, "mission", resource, -16.0)],
        );
        let (texts, paid) = endings(&world, &history);
        assert_eq!(
            texts[0].contains("16 Influence by the ledger"),
            is_named,
            "{texts:?}"
        );
        assert!(is_named || !texts.concat().contains("ledger"), "{texts:?}");
        let together = format!("paid 16 {resource} for missions, not known for which");
        assert_eq!(paid, (!is_named).then_some(together));
    }
}

#[test]
fn the_ledger_has_the_price_only_where_one_mission_can_have_cost_it() {
    // Amara's spend was last seen before the player confirmed, and Bo's not at all.
    let of = |payments: &[Value]| {
        let (mut world, history) = seen_in_the_phase(8.0, "assigning");
        told(&mut world, &history, "2027-03-20", &[], payments);
        endings(&world, &history)
    };
    let mission = |amount: f64| payment(DAY, "mission", "Influence", amount);
    let (texts, paid) = of(&[mission(-16.0), mission(-10.0)]);
    assert!(texts[0].contains("8 Influence (last seen)"), "{texts:?}");
    let paid = paid.expect("the sum of the day");
    assert_eq!(
        paid,
        "paid 10 Influence, 16 Influence for missions, not known for which"
    );
    let (texts, paid) = of(&[
        payment("2027-03-17", "mission", "Influence", -16.0),
        payment(DAY, "org_bought", "Influence", -16.0),
    ]);
    assert!(texts[0].contains("(last seen)"), "another day or reason");
    assert_eq!(paid, None);

    // One payment, but of missions that nobody recorded.
    let (mut world, history) = after_contacts(&[None]);
    told(&mut world, &history, "2027-03-20", &[], &[mission(-10.0)]);
    let (texts, paid) = endings(&world, &history);
    assert!(!texts.concat().contains("ledger"), "{texts:?}");
    assert_eq!(
        paid.unwrap(),
        "paid 10 Influence for missions, not known for which"
    );

    use super::{Payment, Price, Spent, spent};
    let row = |reason: &str, amount: f64| Payment {
        session: String::new(),
        date: DAY.parse().unwrap(),
        reason: reason.into(),
        resource: "Influence".into(),
        amount,
    };
    let price = |spend: Option<f64>| Price {
        spend,
        resource: Some("Influence"),
    };
    let day = DAY.parse().unwrap();
    let one = [row("mission", -16.0)];
    let of = |rows: &[Payment], prices: &[Option<f64>]| {
        let prices: Vec<Price> = prices.iter().map(|spend| price(*spend)).collect();
        spent(rows, day, &prices, true)
    };
    assert!(matches!(of(&one, &[Some(0.0), None]), Spent::By(1, price) if price == "16 Influence"));
    let back = [row("mission", -16.0), row("other", 16.0)];
    let two = [row("mission", -16.0), row("mission", -1.0)];
    for (rows, prices) in [
        (&one[..], &[None, None][..]),
        (&one, &[Some(5.0), None]),
        (&one, &[]),
        (&back, &[Some(0.0), None]),
        (&two, &[Some(0.0), None]),
    ] {
        assert!(matches!(of(rows, prices), Spent::Together(_)));
    }
    assert!(matches!(of(&one, &[Some(16.0), Some(0.0)]), Spent::Nothing));
}

#[test]
fn payments_are_kept_once_each_and_those_of_an_abandoned_future_go() {
    let mut world = World::new();
    let history = world.history();
    let count = |world: &World, history: &History| {
        let answer = found(world, history, json!({"kind": "payment"}));
        let texts = answer["entries"].as_array().unwrap().iter();
        texts
            .map(|e| e["text"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    let hire = payment("2027-03-17", "councilor_hired", "Influence", -60.0);
    let ship = payment("2027-03-19", "ship", "Money", -100.0);
    told(
        &mut world,
        &history,
        "2027-03-18",
        &[],
        std::slice::from_ref(&hire),
    );
    // Two equal ones are two.
    told(
        &mut world,
        &history,
        "2027-03-20",
        &[],
        &[ship.clone(), ship.clone(), hire.clone()],
    );
    told(
        &mut world,
        &history,
        "2027-03-21",
        &[],
        &[ship.clone(), ship.clone(), ship.clone(), hire.clone()],
    );
    let all = [
        "ship: paid 100 Money, 100 Money, 100 Money",
        "councilor hired: paid 60 Influence",
    ];
    assert_eq!(count(&world, &history), all);
    // The ledger of the game goes back a year, this one does not forget.
    told(&mut world, &history, "2027-03-22", &[], &[]);
    assert_eq!(count(&world, &world.history_that_saw()), all);
    world.load_a_save("second");
    told(
        &mut world,
        &history,
        "2027-03-18",
        &[],
        std::slice::from_ref(&hire),
    );
    assert_eq!(count(&world, &history), all[1..]);
}

#[test]
fn trades_and_the_price_of_a_choice_are_found_and_payments_only_if_asked_for() {
    let mut world = World::new();
    world.snapshot["events"] = json!([]);
    world.snapshot["mission_log"] = json!([]);
    let history = world.history();
    let choice = json!({"number": 3, "date": "2027-03-14", "kind": "choice", "report": "Pay them?",
        "outcome": null, "text": "14 March 2027: A strike."});
    let paid = [
        payment("2027-03-15", "trade", "Influence", -5.0),
        payment("2027-03-14", "event_choice", "Operations", -10.0),
        payment("2027-03-14", "effect", "Money", -3.0),
    ];
    told(
        &mut world,
        &history,
        "2027-03-20",
        &[trade(4, "2027-03-15", None), choice],
        &paid,
    );
    let answer = found(&world, &history, json!({}));
    assert_eq!(answer["found"], 2, "{answer:#}");
    let entries = answer["entries"].as_array().unwrap();
    assert_eq!(entries[0]["kind"], "trade");
    assert!(
        entries[0]["text"]
            .as_str()
            .unwrap()
            .contains("not known if it was agreed")
    );
    assert_eq!(
        entries[1]["paid_for_choices_that_day"],
        "paid 10 Operations"
    );
    let answer = found(&world, &history, json!({"containing": "paid Influence"}));
    assert_eq!(answer["entries"][0]["text"], "trade: paid 5 Influence");
}

#[test]
fn changes_has_trades_with_their_day_and_the_sums_that_were_paid() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-03-10");
    let paid = [
        payment("2027-03-18", "trade", "Influence", -5.0),
        payment("2027-03-17", "org_sold", "Money", 120.0),
        payment("2027-03-16", "mission", "Influence", -8.0),
        payment("2027-03-15", "mission", "Influence", -2.0),
        payment("2027-03-09", "mission", "Influence", -90.0),
    ];
    told(
        &mut world,
        &history,
        "2027-03-20",
        &[trade(4, "2027-03-18", Some(true))],
        &paid,
    );
    let s = world.typed();
    let chronicle = history.chronicle(&world.store(), &s);
    let answer = history.read(&s, |past, problem| {
        let given = json!({"since": "2027-03-10"});
        crate::changes::changes(
            &s,
            given.as_object().unwrap(),
            past,
            problem,
            &[],
            &chronicle,
        )
    });
    let answer = answer.unwrap();
    assert_eq!(
        answer["payments"],
        json!([
            "mission: paid 10 Influence",
            "org sold: got 120 Money",
            "trade: paid 5 Influence"
        ])
    );
    let log = answer["game_log"].to_string();
    assert!(
        log.contains("2027-03-18: traded with Humanity First: 5 Influence for"),
        "{log}"
    );
}

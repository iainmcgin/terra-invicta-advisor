use std::path::PathBuf;

use serde_json::{Value, json};

use super::appetite::Files;
use super::cases::{DAYS_PER_MONTH, own_use, use_a_day};
use super::market::bases_on_mars;
use super::model::{
    Appetite, BASE, LATE_BOOST, MOST_ORGS_MORE, OrgFacts, Side, Strongest, distrust, least_part,
    their_part,
};
use super::prices::least;
use super::*;
use crate::history::orgs::Sightings;
use crate::history::tests::World;
use crate::trade_window::{
    BOOST, COUNT, FISSILES, INFLUENCE, MONEY, OPERATIONS, Of, RESOURCES, Standing, WATER, amounts,
};

pub(super) const THEM: &str = "The Initiative";

// The formula.

fn wants() -> Appetite {
    Appetite {
        money: 1.2,
        influence: 1.5,
        operations: 1.0,
        science: 1.0,
        facilities: 1.0,
        space_war: 1.25,
        councilors: 1.0,
        human_life: 1.0,
        popularity: 1.0,
        earth_war: 1.0,
        cynical: false,
    }
}

const STOCK: [f64; COUNT] = [
    1000.0, 50.0, 20.0, 10.0, 300.0, 0.0, 80.0, 5.0, 2.0, 0.0, 0.0,
];
const A_DAY: [f64; COUNT] = [20.0, 2.0, 1.0, 0.3, 1.0, 2.0, 0.0, 0.0, 0.1, 0.0, 0.0];

fn side() -> Side {
    Side::new(STOCK, A_DAY, wants(), BASE[BOOST], false)
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() <= 0.001 * b.abs(), "{a} is not {b}");
}

/// The numbers are from a second port of the same disassembly, written apart from this one.
#[test]
fn both_ports_of_the_game_agree() {
    let side = side();
    for (r, amount, expected) in [
        (MONEY, 100.0, 302.991),
        (MONEY, -400.0, -1205.6619),
        (INFLUENCE, 3.0, 74.0537),
        (INFLUENCE, 84.0, 1232.3626),
        (BOOST, 3.0, 713.4192),
        (BOOST, -4.0, -998.4715),
        (WATER, 14.0, 45.0714),
        (WATER, -120.0, -376.7187),
        (WATER + 1, 10.0, 0.25),
        (WATER + 1, -3.0, -3.3769),
        (WATER + 2, -1.0, -3.1456),
        (WATER + 3, 2.0, 33.5903),
        (WATER + 4, -1.0, -76.1883),
    ] {
        close(side.value(r, amount, 0.0), expected);
    }
    let twice = Side::new(STOCK, A_DAY, wants(), BASE[BOOST], true);
    close(twice.value(BOOST, 3.0, 0.0), 2.0 * 713.4192);
    let late = Side::new(STOCK, A_DAY, wants(), LATE_BOOST, false);
    close(late.value(BOOST, 3.0, 0.0), 713.4192 / 6.0);
}

#[test]
fn each_part_of_an_org_counts_by_itself() {
    let side = side();
    let bare = OrgFacts::default;
    close(side.org(&bare()), 100.0);
    let more = |org: OrgFacts| side.org(&org) - 100.0;
    close(
        more(OrgFacts {
            persuasion: 2.0,
            ..bare()
        }),
        300.0,
    );
    close(
        more(OrgFacts {
            administration: 1.0,
            ..bare()
        }),
        920.0,
    );
    close(
        more(OrgFacts {
            science: 1.0,
            ..bare()
        }),
        200.0,
    );
    close(
        more(OrgFacts {
            missions: 1.0,
            ..bare()
        }),
        200.0,
    );
    close(
        more(OrgFacts {
            research_bonuses: 0.1,
            ..bare()
        }),
        200.0,
    );
    close(
        more(OrgFacts {
            mining: 0.02,
            ..bare()
        }),
        80.0,
    );
    let funding = vec![("Funding".to_string(), 0.05)];
    close(
        more(OrgFacts {
            priorities: funding,
            ..bare()
        }),
        12.0,
    );
    // A monthly income counts for half a year, at the price of what comes after it.
    let mut income = [0.0; COUNT];
    income[MONEY] = 10.0;
    close(
        more(OrgFacts { income, ..bare() }),
        2.0 * side.value(MONEY, 60.0, 60.0),
    );
}

/// `AIEvaluators.EvaluateOrgForTrade`. A point is 100 else, as the test above has it.
#[test]
fn investigation_and_espionage_can_count_for_much_more() {
    let points = |side: &Side, investigation: f64, espionage: f64| {
        let org = OrgFacts {
            investigation,
            espionage,
            ..OrgFacts::default()
        };
        side.org(&org) - side.org(&OrgFacts::default())
    };
    let usual = side();
    close(points(&usual, 1.0, 0.0), 100.0);
    close(points(&usual, 0.0, 1.0), 100.0);
    let more = side().searching(true);
    close(points(&more, 1.0, 0.0), 500.0);
    close(points(&more, 0.0, 1.0), 400.0);
    let persuasion = OrgFacts {
        persuasion: 1.0,
        ..OrgFacts::default()
    };
    close(usual.org(&persuasion), more.org(&persuasion));
}

/// Both are tried. The middle one counts them for more: real refusals fit only that.
#[test]
fn an_org_with_investigation_has_a_wide_price() {
    let world = world();
    let investigator = an_org(
        504,
        "Search Group",
        json!({"Investigation": 2.0}),
        json!({}),
    );
    let screen = window_with(&world, &[investigator]);
    let given =
        json!({"faction": THEM, "give": ["Seoul Policy Institute"], "get": ["Search Group"]});
    let answer = ask_with(&world, given, Some(&screen), &[]).unwrap();
    let worth = answer["worth_to_them"].as_array().unwrap();
    let mut worth = worth.iter().filter_map(Value::as_str);
    let worth = worth.find(|line| line.contains("Search Group")).unwrap();
    let numbers = worth.split_once("Search Group: ").unwrap().1;
    let numbers = numbers.split_once(')').unwrap().0.replace([',', '('], "");
    let numbers: Vec<f64> = numbers.split(' ').filter_map(|x| x.parse().ok()).collect();
    let [middle, a, b] = numbers[..] else {
        panic!("{worth}");
    };
    // 100 for the org, and two points at 100 or 500 each.
    let (most, least) = (a.abs().max(b.abs()), a.abs().min(b.abs()));
    assert!(most > 3.0 * least, "{worth}");
    assert!(middle.abs() > 3.0 * least, "{worth}");
}

#[test]
fn a_deal_that_is_not_likely_says_how_to_try_it() {
    let world = world();
    let refused = deal(&world, json!(["1 Water"]), json!(["500 Money"]));
    assert_eq!(refused["estimate"], "likely refused");
    let text = refused["try"].as_str().unwrap();
    assert!(
        text.contains("costs nothing until you confirm") && text.contains("cheap side"),
        "{text}"
    );
    let borderline = (1..200).map(|x| {
        deal(
            &world,
            json!([format!("{x} Influence")]),
            json!(["200 Money"]),
        )
    });
    let mut borderline = borderline.filter(|answer| answer["estimate"] == "borderline");
    let borderline = borderline.next().expect("one between");
    let text = borderline["try"].as_str().unwrap();
    assert!(
        text.contains("costs nothing until you confirm") && text.contains("as it is"),
        "{text}"
    );
    for answer in [&refused, &borderline] {
        let text = answer["try"].as_str().unwrap();
        assert!(text.contains("only if it is worth it to you"), "{text}");
    }
    // Nothing to try: it is good already, or refused whatever it is worth.
    let good = deal(&world, json!(["20 Influence"]), json!(["20 Water"]));
    assert_eq!(good["estimate"], "likely accepted");
    assert_eq!(good.get("try"), None);
    let never = deal(&world, json!(["300 Influence"]), json!(["361 Water"]));
    assert_eq!(never.get("try"), None);
}

#[test]
fn a_kind_in_which_a_side_loses_counts_three_times() {
    let side = side();
    let nothing = [0.0; COUNT];
    close(side.score(&nothing, 0.0, 100.0, 1.0), -3.0 * 107.0);
    close(side.score(&nothing, 200.0, 100.0, 1.0), 93.0);
    let mut pays = nothing;
    pays[MONEY] = -400.0;
    let paid = 1.2 * 1205.6619;
    close(side.score(&pays, 5000.0, 0.0, 1.2), 5000.0 - 3.0 * paid);
}

#[test]
fn distrust_raises_the_part_that_they_want() {
    close(least_part(1.0), 0.30);
    close(least_part(1.7), 0.395);
    close(least_part(3.0), 0.49);
    close(distrust(2.0, 0.5, Strongest::Neither), 1.5);
    close(distrust(2.0, 0.5, Strongest::Itself), 1.25);
    close(distrust(2.0, 0.5, Strongest::TheOther), 1.8);
    assert_eq!(their_part(-1.0, 50.0), None);
    assert_eq!(their_part(5.0, -50.0), Some(1.0));
    assert_eq!(their_part(25.0, 75.0), Some(0.25));
}

// The tool.

pub(super) fn templates() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/Templates")
}

/// They have much Water and little Influence. The player has much Influence.
pub(super) fn world() -> World {
    let mut world = World::new();
    let them = &mut world.snapshot["factions"][2];
    assert_eq!(them["name"], THEM);
    them["resources"] = json!({
        "Money": 3000.0, "Influence": 5.0, "Operations": 60.0, "Boost": 20.0, "Water": 900.0,
        "Volatiles": 0.0, "Metals": 200.0, "NobleMetals": 30.0, "Fissiles": 4.0,
    });
    them["monthly_income"] = json!({
        "Money": 400.0, "Influence": 40.0, "Operations": 5.0, "Boost": 6.0, "Water": 10.0,
        "Volatiles": 1.0, "Metals": 1.0, "NobleMetals": 1.0, "Fissiles": 0.1,
    });
    them["treaties"] = json!([]);
    them["unknown"] = json!([]);
    world
}

pub(super) fn typed(world: &World) -> Snapshot {
    serde_json::from_value(world.snapshot.clone()).unwrap()
}

fn ask_with(
    world: &World,
    given: Value,
    screen: Option<&Screen>,
    payments: &[Payment],
) -> Result<Value, String> {
    let given = given.as_object().unwrap().clone();
    let s = typed(world);
    let seen = Sightings::default().with_the_present(screen, &s);
    trade_value(
        &s,
        &given,
        &templates(),
        screen,
        payments,
        &seen,
        &Answers::default(),
    )
}

fn ask(world: &World, given: Value) -> Result<Value, String> {
    ask_with(world, given, None, &[])
}

fn deal(world: &World, give: Value, get: Value) -> Value {
    ask(world, json!({"faction": THEM, "give": give, "get": get})).expect("an answer")
}

fn all_text(value: &Value) -> String {
    value.to_string()
}

/// A window with `them`, with one resource on each side.
fn window(them: (i64, &str), session: &str) -> Screen {
    let mut screen: Value =
        serde_json::from_str(include_str!("../../../contract/samples/screen.json")).unwrap();
    screen["session"] = json!(session);
    let resource = |name: &str, amount: f64| json!([{"kind": "resource", "name": name, "amount": amount, "id": null}]);
    screen["trade"]["deal"]["faction"] = json!({"id": them.0, "name": them.1});
    screen["trade"]["deal"]["give"] = resource("Influence", 20.0);
    screen["trade"]["deal"]["get"] = resource("Water", 20.0);
    screen["trade"]["answer"] = json!("Acceptable.");
    serde_json::from_value(screen).unwrap()
}

#[test]
fn a_good_price_is_likely_and_a_bad_one_is_not() {
    let world = world();
    let good = deal(&world, json!(["20 Influence"]), json!(["20 Water"]));
    assert_eq!(good["estimate"], "likely accepted", "{good}");
    assert!(good["still_likely_if_you_change_one"].is_array(), "{good}");
    let bad = deal(&world, json!(["1 Water"]), json!(["500 Money"]));
    assert_eq!(bad["estimate"], "likely refused", "{bad}");
    assert!(
        all_text(&bad["why"]).contains("lose by their own count"),
        "{bad}"
    );
    assert!(bad["to_make_it_likely"].is_array(), "{bad}");
    // Each worth is a middle and a range.
    assert!(good["worth_to_them"][0].as_str().unwrap().contains(" to "));
}

#[test]
fn a_suggested_change_makes_the_deal_likely() {
    let world = world();
    let bad = deal(&world, json!(["1 Influence"]), json!(["50 Money"]));
    let changes = bad["to_make_it_likely"].as_array().unwrap();
    let more = changes.iter().filter_map(Value::as_str).find_map(|change| {
        let amount = change
            .strip_prefix("give ")?
            .strip_suffix(" Influence more")?;
        amount.parse::<f64>().ok()
    });
    let more = more.unwrap_or_else(|| panic!("no Influence in {bad}"));
    let price = |more: f64| json!([format!("{} Influence", 1.0 + more)]);
    let enough = deal(&world, price(more), json!(["50 Money"]));
    assert_eq!(enough["estimate"], "likely accepted", "{enough}");
    let less = deal(&world, price(more - 1.0), json!(["50 Money"]));
    assert_ne!(less["estimate"], "likely accepted", "{less}");
}

#[test]
fn more_than_two_fifths_of_a_stock_is_refused_at_any_price() {
    let world = world();
    let answer = deal(&world, json!(["300 Influence"]), json!(["361 Water"]));
    assert_eq!(answer["estimate"], "refused");
    let why = all_text(&answer["why"]);
    assert!(
        why.contains("at most 360 Water") && why.contains("40% of their 900"),
        "{why}"
    );
    let change = answer["to_make_it_likely"][0].as_str().unwrap();
    assert!(change.contains("take 360 Water or less"), "{change}");
    let within = deal(&world, json!(["300 Influence"]), json!(["360 Water"]));
    assert_ne!(within["estimate"], "refused", "{within}");
    let too_much = deal(&world, json!(["341 Influence"]), json!(["1 Water"]));
    assert!(
        all_text(&too_much["why"]).contains("You have only 340"),
        "{too_much}"
    );
}

#[test]
fn a_hidden_stock_is_said_to_be_hidden() {
    let mut world = world();
    let refused = ask(&world, json!({"faction": "Humanity First"})).unwrap_err();
    assert!(refused.contains("are hidden"), "{refused}");
    let them = &mut world.snapshot["factions"][2];
    them["unknown"] = json!(["resources.Water"]);
    let answer = deal(&world, json!(["20 Influence"]), json!(["20 Water"]));
    let why = all_text(&answer["estimate"]);
    assert!(why.contains("their stock of Water is hidden"), "{why}");
    assert!(!all_text(&answer).contains("900"), "{answer}");
}

#[test]
fn what_their_orgs_are_worth_is_not_estimated() {
    let world = world();
    let answer = deal(
        &world,
        json!(["20 Influence"]),
        json!(["Some Org Of Theirs"]),
    );
    assert!(
        answer["estimate"]
            .as_str()
            .unwrap()
            .starts_with("not known"),
        "{answer}"
    );
    assert_eq!(answer.get("accepted_in"), None);
    let four = json!(["A One", "B Two", "C Three", "D Four"]);
    let answer = deal(&world, json!(["Seoul Policy Institute"]), four);
    let limit = format!("at most {MOST_ORGS_MORE} orgs more");
    assert!(all_text(&answer["why"]).contains(&limit), "{answer}");
}

#[test]
fn only_what_is_wanted_gives_up_to_three_ways_to_pay() {
    let world = world();
    let answer = ask(&world, json!({"faction": THEM, "get": ["100 Water"]})).unwrap();
    let ways = answer["pay_with"].as_array().unwrap();
    assert!((1..=3).contains(&ways.len()), "{answer}");
    for way in ways {
        let give = way["give"].clone();
        let paid = deal(&world, json!([give]), json!(["100 Water"]));
        assert_eq!(paid["estimate"], "likely accepted", "{way}: {paid}");
    }
}

#[test]
fn only_a_payment_gives_what_to_ask_for() {
    let world = world();
    let answer = ask(&world, json!({"faction": THEM, "give": "20 Influence"})).unwrap();
    let asks = answer["ask_for_one_of"].as_array().unwrap();
    let water = asks
        .iter()
        .find(|ask| ask["resource"] == "Water")
        .expect("Water");
    let (likely, middle, best) = (&water["likely"], &water["middle"], &water["at_best"]);
    let amounts = [likely, middle, best].map(|x| x.as_f64().unwrap());
    assert!(amounts.is_sorted() && amounts[2] <= 360.0, "{water}");
    assert!(
        !asks.iter().any(|ask| ask["resource"] == "Volatiles"),
        "none to give"
    );
}

#[test]
fn without_a_deal_it_says_what_they_lack_and_what_to_offer() {
    let world = world();
    let answer = ask(&world, json!({"faction": THEM})).unwrap();
    assert!(
        all_text(&answer["short_of"]).contains("Influence"),
        "{answer}"
    );
    assert!(all_text(&answer["plenty_of"]).contains("Water"), "{answer}");
    assert!(
        answer["has_none_of"]
            .as_str()
            .unwrap()
            .contains("Volatiles")
    );
    let exchanges = answer["good_exchanges"].as_array().unwrap();
    assert!((1..=5).contains(&exchanges.len()), "{answer}");
    let yours = all_text(&answer["orgs"]["yours"]);
    assert!(yours.contains("Orbital Survey Trust (pool)"), "{yours}");
    assert!(
        yours.contains("Seoul Policy Institute (Amara Okafor)"),
        "{yours}"
    );
    let market = all_text(&answer["orgs"]["on_your_market"]);
    assert!(!market.contains("Orbital"), "{market}");
    assert!(all_text(&answer).chars().count() < 8000);
}

#[test]
fn an_org_on_the_market_must_be_bought_first() {
    let world = world();
    let answer = deal(
        &world,
        json!(["Lakeside Mercantile Group"]),
        json!(["1 Water"]),
    );
    assert_eq!(answer["estimate"], "refused");
    assert!(
        all_text(&answer["why"]).contains("buy it first"),
        "{answer}"
    );
    assert_no_price(&answer);
}

/// No price changes what a rule refuses.
fn assert_no_price(answer: &Value) {
    assert_eq!(answer["estimate"], "refused", "{answer}");
    assert_eq!(answer.get("to_make_it_likely"), None, "{answer}");
}

#[test]
fn an_amount_above_a_limit_still_gets_the_amount_that_is_possible() {
    let answer = deal(&world(), json!(["30 Influence"]), json!(["100000 Water"]));
    assert_eq!(answer["estimate"], "refused", "{answer}");
    assert!(
        all_text(&answer["to_make_it_likely"]).contains("Water or less"),
        "{answer}"
    );
}

#[test]
fn what_cannot_be_read_is_not_called_a_hidden_stock() {
    let world = world();
    let s = typed(&world);
    let screen = window_with(&world, &[weak()]);
    let seen = Sightings::default().with_the_present(Some(&screen), &s);
    let given = json!({"find": "orgs"}).as_object().unwrap().clone();
    let nowhere = templates().join("not here");
    let answer = trade_value(&s, &given, &nowhere, None, &[], &seen, &Answers::default()).unwrap();
    let row = answer["found"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["faction"] == THEM)
        .unwrap_or_else(|| panic!("{answer}"));
    let why = all_text(&row["they_would_take"]);
    assert!(!why.contains("hidden") && why.contains("not here"), "{why}");
}

#[test]
fn the_open_window_is_used_and_its_words_are_given() {
    let world = world();
    let s = typed(&world);
    let screen = window((4003, THEM), &s.session.to_string());
    let answer = ask_with(&world, json!({}), Some(&screen), &[]).unwrap();
    assert_eq!(answer["faction"], THEM);
    assert_eq!(answer["window"]["answer"], "Acceptable.");
    assert!(all_text(&answer["window"]["note"]).contains("counts for more"));
    assert!(all_text(&answer["worth_to_them"]).contains("they get 20 Influence"));
    // The sample has a treaty on the table.
    assert!(
        all_text(&answer["not_estimated"]).contains("treaty (Truce)"),
        "{answer}"
    );
    // The words are for the deal on the table, not for another.
    let other = json!({"give": ["1 Influence"], "get": ["1 Water"]});
    let answer = ask_with(&world, other, Some(&screen), &[]).unwrap();
    assert_eq!(answer.get("window"), None);
    // Of another session: from before a save was loaded.
    let old = window((4003, THEM), "00000000-0000-0000-0000-000000000000");
    let error = ask_with(&world, json!({}), Some(&old), &[]).unwrap_err();
    assert!(error.contains("needs `faction`"), "{error}");
}

#[test]
fn the_window_answers_even_if_the_stocks_are_hidden() {
    let world = world();
    let s = typed(&world);
    let mut screen = window((4002, "Humanity First"), &s.session.to_string());
    // The list of resources is folded.
    let offers = screen.trade.as_mut().unwrap().offers.as_mut().unwrap();
    offers.theirs.resources = None;
    let answer = ask_with(&world, json!({}), Some(&screen), &[]).unwrap();
    assert_eq!(answer["window"]["answer"], "Acceptable.");
    assert!(
        answer["estimate"].as_str().unwrap().contains("hidden"),
        "{answer}"
    );
}

#[test]
fn it_warns_of_what_the_player_needs() {
    let mut world = world();
    let me = &mut world.snapshot["factions"][0];
    me["monthly_income"]["Water"] = json!(-10.0);
    me["resources"]["Water"] = json!(40.0);
    let boost = deal(&world, json!(["5 Boost"]), json!(["100 Money"]));
    assert!(
        all_text(&boost["warnings"]).contains("ask for Water before"),
        "{boost}"
    );
    let ideas = ask(&world, json!({"faction": THEM})).unwrap();
    assert!(
        all_text(&ideas["warnings"]).contains("ask for Water before"),
        "{ideas}"
    );
    let water = deal(&world, json!(["5 Boost"]), json!(["50 Water"]));
    assert!(
        !all_text(&water["warnings"]).contains("ask for Water before"),
        "{water}"
    );
    let short = deal(&world, json!(["10 Water"]), json!(["1 Money"]));
    let warning = all_text(&short["warnings"]);
    assert!(
        warning.contains("lose 10 Water a month") && warning.contains("30 left"),
        "{warning}"
    );
    let org = deal(
        &world,
        json!(["Seoul Policy Institute"]),
        json!(["1 Money"]),
    );
    let warning = all_text(&org["warnings"]);
    assert!(
        warning.contains("give 1 of your control point capacity"),
        "{warning}"
    );
}

#[test]
fn what_is_assumed_is_said() {
    let mut world = world();
    let answer = deal(&world, json!(["1 Influence"]), json!(["1 Water"]));
    let assumed = all_text(&answer["assumed"]);
    assert!(
        assumed.contains("Hidden") && assumed.contains("distrust"),
        "{assumed}"
    );
    assert!(
        !assumed.contains("is not known, so a usual one"),
        "{assumed}"
    );
    let them = &mut world.snapshot["factions"][2];
    them["unknown"] = json!(["monthly_income.Money"]);
    let answer = deal(&world, json!(["1 Influence"]), json!(["1 Water"]));
    let assumed = all_text(&answer["assumed"]);
    assert!(
        assumed.contains("income of Money is not known"),
        "{assumed}"
    );
}

#[test]
fn what_the_player_spends_makes_it_dear_to_them() {
    let world = world();
    let s = typed(&world);
    let payments: Vec<Payment> = (0..10)
        .map(|week| Payment {
            session: s.session.to_string(),
            date: s.game_date - chrono::Duration::days(7 * week),
            reason: "Example".into(),
            resource: "Influence".into(),
            amount: -100.0,
        })
        .collect();
    let of_mine = |payments: &[Payment]| {
        let me = s
            .factions
            .iter()
            .find(|f| f.id == s.player_faction.id)
            .unwrap();
        let income = RESOURCES.map(|name| amounts(me, Of::Income)(name).unwrap_or(0.0));
        own_use(&s, payments, &income).map(|used| used[INFLUENCE])
    };
    // The low one is the ledger alone: 1000 in the 63 days that it covers.
    assert_eq!(of_mine(&[])[1], 0.0);
    close(of_mine(&payments)[1], 1000.0 / 63.0);
    // The others have what the ledger lacks.
    for case in [0, 2] {
        assert!(of_mine(&[])[case] > 0.0, "{case}");
        assert!(of_mine(&payments)[case] > 1.2 * 1000.0 / 63.0, "{case}");
    }
}

#[test]
fn wrong_questions_say_what_is_right() {
    let world = world();
    for (given, part) in [
        (json!({}), "needs `faction`"),
        (
            json!({"faction": "The Aliens"}),
            "not a faction whose trades",
        ),
        (
            json!({"faction": "The Resistance"}),
            "not a faction whose trades",
        ),
        (
            json!({"faction": THEM, "give": ["Influence"]}),
            "needs an amount",
        ),
        (json!({"faction": THEM, "give": ["0 Influence"]}), "above 0"),
        (
            json!({"faction": THEM, "give": ["-3 Influence"]}),
            "above 0",
        ),
        (
            json!({"faction": THEM, "give": ["NaN Influence"]}),
            "above 0",
        ),
        (
            json!({"faction": THEM, "give": ["No Such Org"]}),
            "is no org of yours",
        ),
        (json!({"faction": THEM, "surprise": 1}), "surprise"),
    ] {
        let error = ask(&world, given.clone()).unwrap_err();
        assert!(error.contains(part), "{given}: {error}");
    }
    // Other names of the same thing.
    for name in ["cash", "Money", "money"] {
        let answer = deal(
            &world,
            json!(["5 Influence"]),
            json!([format!("10 {name}")]),
        );
        assert!(all_text(&answer).contains("they give 10 Money"), "{answer}");
    }
}

#[test]
fn a_missing_or_changed_file_is_an_error_that_names_it() {
    let world = world();
    let empty = tempfile::tempdir().unwrap();
    let given = json!({"faction": THEM}).as_object().unwrap().clone();
    let error = trade_value(
        &typed(&world),
        &given,
        empty.path(),
        None,
        &[],
        &Sightings::default(),
        &Answers::default(),
    )
    .unwrap_err();
    assert!(error.contains("TIFactionTemplate.json"), "{error}");
}

/// The institute brings most of the player's Influence, and has a rival of little weight.
fn world_with_a_dear_org() -> World {
    let mut world = world();
    let orgs = world.snapshot["orgs"].as_array_mut().unwrap();
    let dear = &mut orgs[2];
    assert_eq!(dear["name"], "Seoul Policy Institute");
    dear["monthly_income"] = json!({"Influence": 20.0, "Money": -5.0, "Research": 40.0});
    dear["attributes"] = json!({"Administration": 6.0});
    world
}

#[test]
fn giving_an_org_says_what_income_and_capacity_go_with_it() {
    let world = world_with_a_dear_org();
    let answer = deal(
        &world,
        json!(["Seoul Policy Institute"]),
        json!(["300 Money"]),
    );
    let warnings = all_text(&answer["warnings"]);
    assert!(warnings.contains("20 of your 45 Influence"), "{warnings}");
    assert!(warnings.contains("40 of your 320 Research"), "{warnings}");
    assert!(
        warnings.contains("give 6 of your control point capacity"),
        "{warnings}"
    );
    // What it costs is no loss.
    assert!(!warnings.contains("Money"), "{warnings}");
    // One in the pool brings nothing now.
    let pool = deal(&world, json!(["Orbital Survey Trust"]), json!(["1 Money"]));
    assert!(!all_text(&pool["warnings"]).contains("Boost"), "{pool}");
}

#[test]
fn an_org_that_the_player_lives_on_is_not_offered_first() {
    let world = world_with_a_dear_org();
    let answer = ask(&world, json!({"faction": THEM})).unwrap();
    let yours = answer["orgs"]["yours"].as_array().unwrap();
    let yours: Vec<&str> = yours.iter().filter_map(Value::as_str).collect();
    let dear = yours.last().unwrap();
    assert!(dear.starts_with("Seoul Policy Institute"), "{yours:?}");
    assert!(
        dear.contains("you lose 20 Influence, 40 Research a month"),
        "{dear}"
    );
    assert!(
        dear.contains("6 control point capacity") && dear.contains("keep"),
        "{dear}"
    );
    let range = |text: &str| text.contains('(') && text.contains(" to ");
    let worth = yours[0].split_once("): ").unwrap().1;
    assert!(range(worth), "{worth}");
    assert!(!yours[0].contains("keep"), "{yours:?}");
}

/// The player loses Influence and has little left. It would be the cheapest payment by stock.
fn world_that_runs_out() -> World {
    let mut world = world();
    let me = &mut world.snapshot["factions"][0];
    me["monthly_income"]["Influence"] = json!(-20.0);
    me["resources"]["Influence"] = json!(30.0);
    world
}

#[test]
fn a_payment_of_what_runs_out_comes_last_with_its_warning() {
    let world = world_that_runs_out();
    let answer = ask(&world, json!({"faction": THEM, "get": ["100 Water"]})).unwrap();
    let ways = answer["pay_with"].as_array().unwrap();
    assert!(ways[0].get("warnings").is_none(), "{answer}");
    let warned: Vec<bool> = ways.iter().map(|way| way["warnings"].is_array()).collect();
    assert!(warned.is_sorted(), "{answer}");
    for way in ways
        .iter()
        .filter(|way| way["give"].as_str().unwrap().contains("Influence"))
    {
        assert!(
            all_text(&way["warnings"]).contains("lose 20 Influence a month"),
            "{way}"
        );
    }
    let bad = deal(&world, json!(["1 Metals"]), json!(["50 Money"]));
    let changes = bad["to_make_it_likely"].as_array().unwrap();
    let influence = |text: &Value| text.as_str().unwrap().contains("Influence more");
    assert!(!influence(&changes[0]), "{changes:?}");
    for change in changes.iter().filter(|change| influence(change)) {
        assert!(
            change
                .as_str()
                .unwrap()
                .contains("lose 20 Influence a month"),
            "{change}"
        );
    }
    // Were there no other payment, it would still be told, with its warning.
    let mut poor = world_that_runs_out();
    let me = &mut poor.snapshot["factions"][0];
    let influence = me["resources"]["Influence"].clone();
    me["resources"] = json!({"Influence": influence});
    let answer = ask(&poor, json!({"faction": THEM, "get": ["50 Water"]})).unwrap();
    let way = &answer["pay_with"][0];
    assert!(
        all_text(&way["warnings"]).contains("lose 20 Influence a month"),
        "{answer}"
    );
}

#[test]
fn what_needs_a_hidden_stock_gets_no_price() {
    let mut world = world();
    world.snapshot["factions"][2]["unknown"] = json!(["resources.Influence"]);
    for (give, get) in [
        (json!(["20 Influence"]), json!(["20 Water"])),
        (json!(["20 Metals"]), json!(["1 Influence"])),
    ] {
        let answer = deal(&world, give, get);
        let estimate = answer["estimate"].as_str().unwrap();
        assert!(
            estimate.starts_with("not known") && estimate.contains("Influence"),
            "{answer}"
        );
        assert_eq!(answer.get("worth_to_them"), None, "{answer}");
    }
    let only = ask(&world, json!({"faction": THEM, "give": ["20 Influence"]})).unwrap();
    assert!(
        only["estimate"].as_str().unwrap().contains("Influence"),
        "{only}"
    );
    // Nor is it proposed.
    let water = ask(&world, json!({"faction": THEM, "get": ["100 Water"]})).unwrap();
    assert!(
        !all_text(&water["pay_with"]).contains("Influence"),
        "{water}"
    );
    let all = ask(&world, json!({"faction": THEM})).unwrap();
    assert!(
        !all_text(&all["good_exchanges"]).contains("Influence"),
        "{all}"
    );
    assert!(
        all_text(&all["assumed"]).contains("stock of Influence is hidden"),
        "{all}"
    );
}

#[test]
fn a_hidden_stock_does_not_change_the_other_prices_to_nonsense() {
    let mut stock = STOCK;
    stock[INFLUENCE] = f64::NAN;
    let side = Side::new(stock, A_DAY, wants(), BASE[BOOST], false);
    let full = side_value(WATER);
    let value = side.value(WATER, 14.0, 0.0);
    assert!((0.5..2.0).contains(&(value / full)), "{value} {full}");
    let mut income = [0.0; COUNT];
    income[INFLUENCE] = 2.0;
    assert!(
        side.org(&OrgFacts {
            income,
            ..OrgFacts::default()
        }) > 100.0
    );
}

fn side_value(r: usize) -> f64 {
    side().value(r, 14.0, 0.0)
}

#[test]
fn the_words_of_the_answer_are_explained_in_one_line() {
    let world = world();
    for given in [
        json!({"faction": THEM}),
        json!({"faction": THEM, "give": ["5 Influence"]}),
        json!({"faction": THEM, "get": ["5 Water"]}),
        json!({"faction": THEM, "give": ["5 Influence"], "get": ["5 Water"]}),
    ] {
        let answer = ask(&world, given).unwrap();
        let how = answer["how"].as_str().unwrap();
        assert!(
            how.contains("likely: at least 80%") && how.contains("at best: at least one"),
            "{how}"
        );
    }
    let answer = ask(&world, json!({"faction": THEM})).unwrap();
    let short = answer["short_of"][0].as_str().unwrap();
    let (_, pays) = short.split_once("pays ").unwrap();
    assert!(
        pays.contains(" to ") && pays.contains("times the usual"),
        "{short}"
    );
}

#[test]
fn operations_can_count_for_up_to_twice_as_much() {
    let world = world();
    let answer = deal(&world, json!(["4 Operations"]), json!(["1 Water"]));
    let worth = answer["worth_to_them"].as_array().unwrap();
    let worth = worth
        .iter()
        .filter_map(Value::as_str)
        .find(|w| w.contains("Operations"))
        .unwrap();
    let range = worth.split_once('(').unwrap().1.trim_end_matches(')');
    let (low, high) = range.split_once(" to ").unwrap();
    let (low, high): (f64, f64) = (low.parse().unwrap(), high.parse().unwrap());
    assert!(high >= 2.0 * low, "{worth}");
    assert!(
        all_text(&answer["assumed"]).contains("can count for more at times"),
        "{answer}"
    );
}

#[test]
fn the_limit_on_boost_can_be_lower() {
    let world = world();
    let answer = ask(
        &world,
        json!({"faction": THEM, "give": ["200 Influence", "500 Money"]}),
    )
    .unwrap();
    let asks = answer["ask_for_one_of"].as_array().unwrap();
    let boost = asks.iter().find(|ask| ask["resource"] == "Boost").unwrap();
    assert_eq!(boost["they_give_at_most"], "8, can be less", "{boost}");
    let water = asks.iter().find(|ask| ask["resource"] == "Water").unwrap();
    assert_eq!(water["they_give_at_most"], 360, "{water}");
}

#[test]
fn who_offers_more_than_they_have_is_told_what_is_enough() {
    let world = world();
    let answer = deal(&world, json!(["400 Influence"]), json!(["20 Water"]));
    assert_eq!(answer["estimate"], "refused");
    // A count of who accepts would contradict it.
    assert_eq!(answer.get("accepted_in"), None, "{answer}");
    let changes = answer["to_make_it_likely"].as_array().unwrap();
    assert_eq!(changes.len(), 1, "{answer}");
    let change = changes[0].as_str().unwrap();
    let amount = change
        .strip_prefix("give only ")
        .and_then(|c| c.strip_suffix(" Influence"));
    let amount: f64 = amount
        .unwrap_or_else(|| panic!("{change}"))
        .parse()
        .unwrap();
    assert!(amount <= 340.0, "{change}");
    let enough = deal(
        &world,
        json!([format!("{amount} Influence")]),
        json!(["20 Water"]),
    );
    assert_eq!(enough["estimate"], "likely accepted", "{enough}");
}

#[test]
fn a_project_slot_counts_by_the_want_for_science() {
    let slot = OrgFacts {
        projects: 1.0,
        ..OrgFacts::default()
    };
    let worth = |science: f64| {
        let wants = Appetite { science, ..wants() };
        Side::new(STOCK, A_DAY, wants, BASE[BOOST], false).org(&slot) - 100.0
    };
    close(worth(2.0), 2.0 * worth(1.0));
}

#[test]
fn the_guesses_about_the_player_are_said() {
    let answer = deal(&world(), json!(["1 Influence"]), json!(["1 Water"]));
    let assumed = all_text(&answer["assumed"]);
    assert!(
        assumed.contains("own wants") && assumed.contains("part of your ledger"),
        "{assumed}"
    );
}

/// The one such quote that is known was accepted, and called unlikely here.
#[test]
fn one_or_two_of_a_rare_resource_are_called_least_certain() {
    let world = world();
    for (give, get, is_rare) in [
        (json!(["3 Influence"]), json!(["1 Fissiles"]), true),
        (json!(["3 Influence"]), json!(["2 NobleMetals"]), true),
        (json!(["3 Influence"]), json!(["3 NobleMetals"]), false),
        (json!(["3 Influence"]), json!(["1 Water"]), false),
    ] {
        let answer = deal(&world, give, get.clone());
        let note = answer["least_certain"].as_str();
        assert_eq!(
            note.is_some_and(|n| n.contains("Try it in the window")),
            is_rare,
            "{get}"
        );
    }
    let only = ask(&world, json!({"faction": THEM, "get": ["1 Fissiles"]})).unwrap();
    assert!(only["least_certain"].is_string(), "{only}");
    let ideas = ask(&world, json!({"faction": THEM, "give": ["3 Influence"]})).unwrap();
    assert!(ideas["least_certain"].is_string(), "{ideas}");
}

#[test]
fn orgs_to_keep_that_do_not_fit_are_named() {
    let mut world = world_with_a_dear_org();
    let orgs = world.snapshot["orgs"].as_array_mut().unwrap();
    for n in 0..4 {
        let mut org = orgs[1].clone();
        org["id"] = json!(12000 + n);
        org["name"] = json!(format!("Example Trust {n}"));
        orgs.push(org);
    }
    let answer = ask(&world, json!({"faction": THEM})).unwrap();
    assert!(
        !all_text(&answer["orgs"]["yours"]).contains("Seoul"),
        "{answer}"
    );
    let kept = answer["orgs"]["better_keep"].as_str().unwrap();
    assert!(kept.contains("Seoul Policy Institute"), "{kept}");
}

/// 121 Influence came before 2 Boost, only because of the Water.
#[test]
fn the_warning_about_water_does_not_move_boost_to_the_end() {
    let mut world = world();
    let me = &mut world.snapshot["factions"][0];
    me["monthly_income"]["Water"] = json!(-10.0);
    me["resources"]["Boost"] = json!(400.0);
    let answer = ask(&world, json!({"faction": THEM, "get": ["50 Money"]})).unwrap();
    assert!(answer["pay_with"].as_array().unwrap().len() > 1, "{answer}");
    let first = &answer["pay_with"][0];
    assert!(
        first["give"].as_str().unwrap().contains("Boost"),
        "{answer}"
    );
    assert!(
        all_text(&first["warnings"]).contains("ask for Water before"),
        "{answer}"
    );
    let bad = deal(&world, json!(["1 Metals"]), json!(["50 Money"]));
    let change = bad["to_make_it_likely"][0].as_str().unwrap();
    assert!(
        change.contains("Boost more") && change.contains("ask for Water before"),
        "{bad}"
    );
    // Boost that runs out itself still comes last.
    let me = &mut world.snapshot["factions"][0];
    me["monthly_income"]["Boost"] = json!(-100.0);
    let answer = ask(&world, json!({"faction": THEM, "get": ["50 Money"]})).unwrap();
    let first = answer["pay_with"][0]["give"].as_str().unwrap();
    assert!(!first.contains("Boost"), "{answer}");
}

#[test]
fn what_the_player_has_none_of_is_to_be_left_out() {
    let mut world = world();
    world.snapshot["factions"][0]["resources"]["Money"] = json!(-300.0);
    let answer = deal(&world, json!(["50 Money"]), json!(["20 Water"]));
    let changes = all_text(&answer["to_make_it_likely"]);
    assert!(changes.contains("leave out Money"), "{changes}");
    assert!(
        !changes.contains("-300") && !changes.contains("only 0"),
        "{changes}"
    );
}

/// The institute gives 2 mission control, and nothing else of weight.
fn with_mission_control(used: f64, capacity: f64) -> World {
    let mut world = world();
    let me = &mut world.snapshot["factions"][0];
    me["mission_control_used"] = json!(used);
    me["mission_control_capacity"] = json!(capacity);
    let org = &mut world.snapshot["orgs"][2];
    assert_eq!(org["name"], "Seoul Policy Institute");
    org["monthly_income"] = json!({"MissionControl": 2.0});
    org["attributes"] = json!({});
    world
}

#[test]
fn mission_control_is_a_capacity_and_not_an_income() {
    let of = |world: &World| {
        let sold = deal(world, json!(["Seoul Policy Institute"]), json!(["1 Money"]));
        let ideas = ask(world, json!({"faction": THEM})).unwrap();
        let yours = ideas["orgs"]["yours"].as_array().unwrap().clone();
        let place = yours
            .iter()
            .position(|org| org.as_str().unwrap().starts_with("Seoul"));
        let place = place.unwrap_or_else(|| panic!("{ideas}"));
        let text = yours[place].as_str().unwrap().to_string();
        (all_text(&sold["warnings"]), place + 1 == yours.len(), text)
    };
    // 12 of 13 used: 11 are left without it. That is under a tenth of 30, too.
    for (used, capacity, keep) in [
        (12.0, 13.0, true),
        (29.0, 30.0, true),
        (11.0, 13.0, false),
        (5.0, 15.0, false),
    ] {
        let (warnings, is_last, text) = of(&with_mission_control(used, capacity));
        let place = format!("{used} of {capacity}");
        assert!(
            !warnings.contains("each month") && !text.contains("a month"),
            "{warnings} {text}"
        );
        assert!(
            warnings.contains(&format!("2 of your mission control: you use {place}")),
            "{warnings}"
        );
        assert_eq!(
            warnings.contains("more than you would have left"),
            keep,
            "{warnings}"
        );
        assert!(text.contains("you lose 2 mission control"), "{text}");
        assert_eq!(text.contains("better keep it"), keep, "{place}: {text}");
        assert!(is_last || !keep, "{place}");
    }
}

/// Fitted to five limits and four accepted offers of a real window, on two days. A change here
/// must be compared with such limits again.
#[test]
fn the_middle_case_is_the_one_that_was_measured() {
    let a_month = |x: f64| Some(x * DAYS_PER_MONTH);
    close(use_a_day(MONEY, a_month(10.0))[0], 42.5);
    close(use_a_day(INFLUENCE, a_month(10.0))[0], 14.5);
    close(use_a_day(BOOST, a_month(10.0))[0], 23.0);
    for r in [MONEY, INFLUENCE, OPERATIONS, BOOST] {
        let [middle, low, high] = use_a_day(r, a_month(10.0));
        // Room for a faction that spends in another way.
        assert!(low <= middle / 2.0 && high >= 1.5 * middle, "{r}");
    }
    // The first set of the file is the one that a faction begins with. The last wants more.
    let wants = Files::read(&templates()).unwrap().of(THEM).unwrap();
    close(wants.sets[0].space_war, 1.0);
    close(wants.sets[1].space_war, 1.5);
}

#[test]
fn a_pact_leaves_little_room_for_distrust() {
    let mut world = world();
    let distrust = |world: &World| {
        let answer = ask(world, json!({"faction": THEM})).unwrap();
        let text = all_text(&answer["assumed"]);
        let range = text.split_once("their distrust (").unwrap().1;
        range.split_once(')').unwrap().0.to_string()
    };
    assert_eq!(distrust(&world), "1.05 to 1.98");
    world.snapshot["factions"][2]["treaties"] = json!(["NAP"]);
    assert_eq!(distrust(&world), "1.05 to 1.52");
}

/// Four in five combinations refuse one Fissiles where the measured middle one takes it, and so
/// did the game.
#[test]
fn what_the_middle_case_accepts_is_never_called_likely_refused() {
    let mut world = world();
    world.snapshot["factions"][2]["treaties"] = json!(["NAP"]);
    world.snapshot["factions"][0]["resources"]["Fissiles"] = json!(1.0);
    let mut seen = false;
    for stock in [2.5, 2.7, 3.0, 3.5, 4.0, 5.0, 6.0, 8.0, 12.0] {
        world.snapshot["factions"][2]["resources"]["Fissiles"] = json!(stock);
        for paid in 1..40 {
            let s = typed(&world);
            let them = find_faction(&s, THEM).unwrap();
            let orgs = Sightings::default();
            let market = Market::new(&s, them, &templates(), &[], None, &orgs, &[]).unwrap();
            let mut deal = Deal::default();
            deal.give[INFLUENCE] = f64::from(paid);
            deal.get[FISSILES] = 1.0;
            if market.middle(&deal).accepts() && market.accepted(&deal) <= 1.0 - LIKELY {
                seen = true;
                let answer = market.judge(&deal);
                assert_eq!(answer["estimate"], "borderline", "{stock} {paid}: {answer}");
            }
        }
    }
    assert!(seen, "no such deal among these");
}

/// The game counts all bases on Mars, also those that the player does not know of.
#[test]
fn a_taken_site_on_mars_counts_as_a_base_whoever_has_it() {
    let mut world = world();
    let site = world.snapshot["space_bodies"][0]["sites"][0].clone();
    let mars = &mut world.snapshot["space_bodies"][1];
    assert_eq!(mars["name"], "Mars");
    mars["survey"] = json!("done");
    let mut site = site;
    (site["base"], site["base_owner"], site["free"]) = (Value::Null, Value::Null, json!(false));
    mars["sites"] = json!(vec![site; 16]);
    assert_eq!(bases_on_mars(&typed(&world)), 16);
}

// Their orgs.

fn an_org(id: i64, name: &str, attributes: Value, income: Value) -> Value {
    let mut org = world().snapshot["other_orgs"][1]["org"].clone();
    (org["id"], org["name"]) = (json!(id), json!(name));
    (org["attributes"], org["monthly_income"]) = (attributes, income);
    org
}

/// An open window of theirs that lists `theirs` and all of the player's orgs.
fn window_with(world: &World, theirs: &[Value]) -> Screen {
    let session = world.snapshot["session"].as_str().unwrap();
    let mut screen = json!(window((4003, THEM), session));
    let offered = |orgs: &[Value]| -> Value {
        orgs.iter()
            .map(|org| json!({"can_add": true, "org": org}))
            .collect()
    };
    let own = world.snapshot["orgs"].as_array().unwrap();
    let own: Vec<Value> = own
        .iter()
        .filter(|org| org["place"] != "market")
        .cloned()
        .collect();
    let offers = &mut screen["trade"]["offers"];
    offers["theirs"]["orgs"] = offered(theirs);
    offers["mine"]["orgs"] = offered(&own);
    offers["theirs"]["limits"] = json!({});
    serde_json::from_value(screen).unwrap()
}

fn strong() -> Value {
    an_org(
        501,
        "Strong Group",
        json!({"Administration": 2.0}),
        json!({}),
    )
}

fn weak() -> Value {
    an_org(502, "Weak Group", json!({}), json!({"Money": 1.0}))
}

#[test]
fn orgs_that_were_seen_are_counted_on_both_sides() {
    let world = world();
    let screen = window_with(&world, &[strong(), weak()]);
    let swap = |get: &str| {
        let given = json!({"faction": THEM, "give": ["Seoul Policy Institute"], "get": [get]});
        ask_with(&world, given, Some(&screen), &[]).unwrap()
    };
    let good = swap("Weak Group");
    assert_eq!(good["estimate"], "likely accepted", "{good}");
    assert!(
        all_text(&good["worth_to_them"]).contains("they give Weak Group"),
        "{good}"
    );
    let bad = swap("Strong Group");
    assert_eq!(bad["estimate"], "likely refused", "{bad}");
    // By hand: 100, or 100 + 2 x 2 x (400 + 50 x their want of Money), times 1.07 and distrust.
    let given = json!({"faction": THEM, "get": ["Weak Group"]});
    let ways = ask_with(&world, given, Some(&screen), &[]).unwrap();
    assert!(ways["pay_with"].is_array(), "{ways}");
}

#[test]
fn the_data_of_an_org_seen_before_has_its_day() {
    let mut world = world();
    let history = world.history();
    world.put("screen.dat", &json!(window_with(&world, &[strong()])));
    world.on(&history, "2027-03-15");
    let mut closed = json!(window_with(&world, &[]));
    closed.as_object_mut().unwrap().remove("trade");
    world.put("screen.dat", &closed);
    world.on(&history, "2027-04-14");
    let s = typed(&world);
    let seen = history.orgs(&s, None);
    let ask = |given: Value| {
        let given = given.as_object().unwrap().clone();
        trade_value(
            &s,
            &given,
            &templates(),
            None,
            &[],
            &seen,
            &Answers::default(),
        )
        .unwrap()
    };
    let deal = ask(json!({"faction": THEM, "give": ["900 Money"], "get": ["Strong Group"]}));
    let text = all_text(&deal["worth_to_them"]);
    assert!(text.contains("last seen 2027-03-15, 30 days ago"), "{deal}");
    let all = ask(json!({"faction": THEM}));
    assert!(
        all_text(&all["their_orgs"]).contains("last seen 2027-03-15, 30 days ago"),
        "{all}"
    );
    let found = ask(json!({"find": "Administration"}));
    let row = found["found"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["org"] == "Strong Group");
    assert!(
        all_text(row.unwrap()).contains("last seen 2027-03-15, 30 days ago"),
        "{found}"
    );
}

#[test]
fn an_org_that_nobody_saw_has_no_price_and_says_so() {
    let answer = deal(
        &world(),
        json!(["20 Influence"]),
        json!(["Some Org Of Theirs"]),
    );
    let text = answer["estimate"].as_str().unwrap();
    assert!(
        text.contains("not known") && text.contains("not been seen"),
        "{answer}"
    );
    assert_eq!(answer.get("accepted_in"), None);
}

/// Its bonuses are hidden, so its price would be too low.
#[test]
fn an_org_with_a_hidden_part_has_no_price() {
    let world = world();
    let mut hidden = strong();
    hidden["unknown"] = json!(["attributes"]);
    hidden["attributes"] = Value::Null;
    let screen = window_with(&world, &[hidden]);
    let given = json!({"faction": THEM, "give": ["20 Influence"], "get": ["Strong Group"]});
    let answer = ask_with(&world, given, Some(&screen), &[]).unwrap();
    assert!(
        answer["estimate"].as_str().unwrap().contains("not known"),
        "{answer}"
    );
}

#[test]
fn what_the_open_window_does_not_list_is_not_on_offer() {
    let mut world = world();
    world.snapshot["other_orgs"][1]["faction"] = json!({"id": 4003, "name": THEM});
    let screen = window_with(&world, &[strong()]);
    let given =
        json!({"faction": THEM, "give": ["Seoul Policy Institute"], "get": ["Example Holdings"]});
    let answer = ask_with(&world, given, Some(&screen), &[]).unwrap();
    assert_eq!(answer["estimate"], "refused", "{answer}");
    let why = all_text(&answer["why"]);
    assert!(
        why.contains("not on offer now") && !why.contains("no longer"),
        "{why}"
    );
}

/// `IsAgreementAcceptable` adds what the orgs that they get bring.
#[test]
fn they_do_not_give_an_org_that_brings_much_of_an_income() {
    let mut world = world();
    world.snapshot["factions"][2]["monthly_income"]["Influence"] = json!(10.0);
    let rich = an_org(503, "Rich Group", json!({}), json!({"Influence": 5.0}));
    let screen = window_with(&world, &[rich]);
    let ask = |world: &World| {
        let given =
            json!({"faction": THEM, "give": ["Seoul Policy Institute"], "get": ["Rich Group"]});
        ask_with(world, given, Some(&screen), &[]).unwrap()
    };
    // The institute brings 1: a loss of 4 of 10 is just allowed, of 5 is not.
    assert_ne!(ask(&world)["estimate"], "refused");
    world.snapshot["orgs"][2]["monthly_income"] = json!({});
    let refused = ask(&world);
    assert_eq!(refused["estimate"], "refused", "{refused}");
    assert!(
        all_text(&refused["why"]).contains("5 Influence a month of 10"),
        "{refused}"
    );
}

#[test]
fn the_limit_in_the_window_counts_for_more_than_the_rule() {
    let world = world();
    let mut screen = window_with(&world, &[]);
    let offers = screen.trade.as_mut().unwrap().offers.as_mut().unwrap();
    offers.theirs.limits = Some([("Water".to_string(), 25.0)].into());
    let given = json!({"faction": THEM, "give": ["300 Influence"], "get": ["26 Water"]});
    let answer = ask_with(&world, given, Some(&screen), &[]).unwrap();
    let why = all_text(&answer["why"]);
    assert!(
        why.contains("at most 25 Water") && why.contains("window"),
        "{why}"
    );
}

#[test]
fn the_window_shows_stocks_that_are_hidden_elsewhere() {
    let mut world = world();
    let stocks = world.snapshot["factions"][2]["resources"].clone();
    world.snapshot["factions"][2]["resources"] = Value::Null;
    world.snapshot["factions"][2]["unknown"] = json!(["resources"]);
    let mut screen = json!(window_with(&world, &[]));
    screen["trade"]["offers"]["theirs"]["resources"] = stocks;
    let screen: Screen = serde_json::from_value(screen).unwrap();
    let given = json!({"faction": THEM, "give": ["20 Influence"], "get": ["20 Water"]});
    let answer = ask_with(&world, given, Some(&screen), &[]).unwrap();
    assert_eq!(answer["estimate"], "likely accepted", "{answer}");
    assert!(
        all_text(&answer["assumed"]).contains("from the open window"),
        "{answer}"
    );
}

#[test]
fn without_a_deal_it_says_which_of_their_orgs_to_get_for_which() {
    let world = world();
    let screen = window_with(&world, &[weak(), strong()]);
    let answer = ask_with(
        &world,
        json!({"faction": THEM, "give": [], "get": []}),
        None,
        &[],
    );
    assert!(answer.unwrap()["their_orgs"].is_object());
    // Empty lists and an open window mean the table, so the orgs are asked for by `find`.
    let given = json!({"faction": THEM, "find": "orgs"});
    let answer = ask_with(&world, given, Some(&screen), &[]).unwrap();
    let rows = answer["found"].as_array().unwrap();
    let names: Vec<&str> = rows
        .iter()
        .map(|row| row["org"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Example Holdings", "Strong Group", "Weak Group"]);
    assert!(
        all_text(&rows[0]["seen"]).contains("Not on offer"),
        "{answer}"
    );
    let weak = rows.iter().find(|row| row["org"] == "Weak Group").unwrap();
    let buys = all_text(&weak["they_would_take"]);
    assert!(buys.contains("Seoul Policy Institute"), "{weak}");
    assert!(
        all_text(&weak["seen"]).contains("in the window now"),
        "{weak}"
    );
}

#[test]
fn find_looks_at_all_factions_and_says_who_was_not_seen() {
    let mut world = world();
    // Seen with a councilor of the other one, whose stocks are hidden.
    world.snapshot["other_orgs"][0]["org"]["attributes"] = json!({"Science": 2.0});
    world.snapshot["other_orgs"][0]["org"]["missions"] = json!(["Hostile Takeover"]);
    world.snapshot["other_orgs"][0]["org"]["monthly_income"] =
        json!({"Boost": 1.0, "MissionControl": 1.0});
    for what in [
        "Science",
        "science",
        "Boost",
        "mission control",
        "MissionControl",
        "Hostile Takeover",
        "takeover",
        "Example Extraction",
    ] {
        let answer = ask(&world, json!({"find": what})).unwrap();
        let rows = answer["found"].as_array().unwrap();
        assert_eq!(rows.len(), 1, "{what}: {answer}");
        assert_eq!(rows[0]["org"], "Example Extraction");
        assert_eq!(rows[0]["faction"], "Humanity First");
        assert!(
            all_text(&rows[0]["they_would_take"]).contains("hidden"),
            "{answer}"
        );
    }
    let answer = ask(&world, json!({"find": "Science"})).unwrap();
    let seen = &answer["what_was_seen"];
    assert!(
        all_text(&seen["Humanity First"]).contains("no trade window"),
        "{answer}"
    );
    assert_eq!(seen.get("The Aliens"), None);
    assert_eq!(seen.get("The Resistance"), None);
    world.snapshot["other_orgs"] = json!([]);
    world.snapshot["factions"][2]["pool_orgs"] = json!(["Omega"]);
    let answer = ask(&world, json!({"find": "Science"})).unwrap();
    assert_eq!(answer["found"], json!([]), "{answer}");
    let seen = &answer["what_was_seen"];
    assert!(
        all_text(&seen["Humanity First"]).contains("nothing"),
        "{answer}"
    );
    assert!(all_text(&seen[THEM]).contains("Omega"), "{answer}");
    let note = all_text(&answer["note"]);
    assert!(note.contains("does not mean that they have none"), "{note}");
    // A word that means nothing is not "nobody has it".
    let error = ask(&world, json!({"find": "Sciense"})).unwrap_err();
    assert!(
        error.contains("Science") && error.contains("Administration"),
        "{error}"
    );
}

/// Of an older mod.
#[test]
fn without_the_new_fields_it_says_what_is_missing() {
    let mut world = world();
    world.snapshot["mod_version"] = json!("0.0.1");
    world.snapshot.as_object_mut().unwrap().remove("other_orgs");
    world.snapshot["factions"][2]
        .as_object_mut()
        .unwrap()
        .remove("pool_orgs");
    let answer = ask(&world, json!({"find": "Science"})).unwrap();
    assert!(all_text(&answer["note"]).contains("older"), "{answer}");
    let all = ask(&world, json!({"faction": THEM})).unwrap();
    assert!(all_text(&all["their_orgs"]).contains("older"), "{all}");
}

// Resources that the game shows only late.

#[test]
fn late_resources_are_named_only_if_the_player_has_a_number_for_them() {
    let world = world();
    for given in [
        json!({"faction": THEM}),
        json!({"faction": THEM, "give": ["Nonsense"]}),
        json!({"faction": THEM, "give": ["1 Exotics"]}),
        json!({"faction": THEM, "get": ["5 Water"]}),
        json!({"faction": THEM, "get": ["1 Exotics"]}),
        json!({"faction": THEM, "find": "Exotics"}),
        json!({"find": "Nonsense"}),
    ] {
        let named = given.to_string().contains("Exotics");
        let text = match ask(&world, given) {
            Ok(answer) => answer.to_string(),
            Err(error) => error,
        };
        assert!(!text.contains("Antimatter"), "{text}");
        assert!(named || !text.contains("Exotics"), "{text}");
        assert!(!text.contains("stock of Exotics"), "{text}");
    }
}

/// `GetMaximumTradeQuantity`: a quarter of one, 15% of the other.
#[test]
fn they_give_less_of_the_late_resources() {
    let mut world = world();
    for faction in [0, 2] {
        let faction = &mut world.snapshot["factions"][faction];
        faction["resources"]["Antimatter"] = json!(100.0);
        faction["resources"]["Exotics"] = json!(100.0);
        let unknown = faction["unknown"].as_array_mut().unwrap();
        unknown.retain(|field| !field.as_str().unwrap().starts_with("resources."));
    }
    for (name, most) in [("Antimatter", 25), ("Exotics", 15)] {
        let ask = |amount: i32| {
            deal(
                &world,
                json!(["300 Influence"]),
                json!([format!("{amount} {name}")]),
            )
        };
        assert_ne!(ask(most)["estimate"], "refused", "{name}");
        let refused = ask(most + 1);
        assert_eq!(refused["estimate"], "refused", "{name}");
        let why = all_text(&refused["why"]);
        assert!(why.contains(&format!("{most}% of their 100")), "{why}");
    }
}

/// Nor may a swap be proposed that the game refuses whatever it is worth.
#[test]
fn a_swap_that_costs_them_too_much_income_is_not_proposed() {
    let mut world = world();
    let rich = an_org(503, "Rich Group", json!({}), json!({"Influence": 5.0}));
    world.snapshot["orgs"][2]["attributes"] = json!({"Administration": 9.0});
    let screen = window_with(&world, &[rich]);
    let partners = |world: &World| {
        let given = json!({"faction": THEM, "find": "Rich Group"});
        let answer = ask_with(world, given, Some(&screen), &[]).unwrap();
        all_text(&answer["found"][0]["they_would_take"])
    };
    assert!(partners(&world).contains("Seoul"), "{}", partners(&world));
    world.snapshot["factions"][2]["monthly_income"]["Influence"] = json!(9.0);
    assert!(!partners(&world).contains("Seoul"), "{}", partners(&world));
}

/// The most that they give, by the open window, of a stock that is hidden elsewhere. `theirs`: what
/// its list shows. `known`: their stock of Influence, if the player knows it.
fn most_money_by_the_window(theirs: Value, known: Option<f64>, limits: Value) -> (String, String) {
    let mut world = world();
    let them = &mut world.snapshot["factions"][2];
    them["resources"] = known.map_or(Value::Null, |x| json!({"Influence": x}));
    let hidden = RESOURCES.iter().filter(|name| **name != "Influence");
    let hidden: Vec<String> = hidden.map(|name| format!("resources.{name}")).collect();
    them["unknown"] = known.map_or(json!(["resources"]), |_| json!(hidden));
    let mut screen = json!(window_with(&world, &[]));
    screen["trade"]["offers"]["theirs"]["resources"] = theirs;
    screen["trade"]["offers"]["theirs"]["limits"] = limits;
    let screen: Screen = serde_json::from_value(screen).unwrap();
    let ask = |get: i32| {
        let given =
            json!({"faction": THEM, "give": ["300 Influence"], "get": [format!("{get} Money")]});
        ask_with(&world, given, Some(&screen), &[]).unwrap()
    };
    let mut most = [1500, 601, 600, 241, 240, 96, 1].into_iter();
    let most = most.find(|x| ask(*x)["estimate"] != "refused");
    let most = most.expect("a limit");
    let over = ask(most + 1);
    assert!(
        all_text(&over["why"]).contains(&format!("at most {most} Money")),
        "{over}"
    );
    (most.to_string(), all_text(&ask(1)["assumed"]))
}

/// `DiplomacyController.UpdateResourceLimit`: the list has two fifths of 1,500 then, and two fifths
/// of that would be taken off twice.
#[test]
fn what_the_window_lists_is_not_cut_a_second_time() {
    let theirs = json!({"Money": 600.0, "Influence": 10.0});
    let (most, assumed) = most_money_by_the_window(theirs, Some(25.0), json!({}));
    assert_eq!(most, "600");
    assert!(
        assumed.contains("shows the most that they give"),
        "{assumed}"
    );
}

/// `DiplomacyController.LoadBankValues`, before the first change of a stock.
#[test]
fn the_window_can_list_the_whole_stock() {
    let theirs = json!({"Money": 600.0, "Influence": 25.0});
    let (most, assumed) = most_money_by_the_window(theirs, Some(25.0), json!({}));
    assert_eq!(most, "240");
    assert!(!assumed.contains("40%"), "{assumed}");
}

/// Then both are tried, and nothing is refused that one of them allows.
#[test]
fn it_is_said_when_the_window_can_list_either() {
    let theirs = json!({"Money": 600.0, "Influence": 5.0});
    for (known, limits) in [
        (None, json!({})),
        // Of a stock as small as this, both are few.
        (Some(5.0), json!({})),
    ] {
        let (most, assumed) = most_money_by_the_window(theirs.clone(), known, limits);
        assert_eq!(most, "600");
        assert!(assumed.contains("both were tried"), "{assumed}");
        assert!(assumed.contains("so 324 combinations"), "{assumed}");
    }
    // The row on the table tells which it is.
    let (most, assumed) = most_money_by_the_window(theirs, None, json!({"Money": 240.0}));
    assert_eq!(most, "240");
    assert!(!assumed.contains("both were tried"), "{assumed}");
}

/// The list can be the whole stock, and of a known one the rule is certain.
#[test]
fn a_known_stock_limits_what_the_window_may_show_whole() {
    let mut world = world();
    world.snapshot["factions"][2]["resources"]["Fissiles"] = json!(8.0);
    let mut screen = json!(window_with(&world, &[]));
    screen["trade"]["offers"]["theirs"]["resources"] = json!({"Fissiles": 8.0});
    let screen: Screen = serde_json::from_value(screen).unwrap();
    let ask = |get: &str| {
        let given = json!({"faction": THEM, "give": ["300 Influence"], "get": [get]});
        ask_with(&world, given, Some(&screen), &[]).unwrap()["estimate"].clone()
    };
    assert_ne!(ask("3 Fissiles"), "refused");
    assert_eq!(ask("4 Fissiles"), "refused");
}

#[test]
fn a_refused_deal_is_not_said_to_be_always_accepted() {
    let answer = deal(&world(), json!(["341 Influence"]), json!(["1 Water"]));
    assert_eq!(answer["estimate"], "refused");
    let why = all_text(&answer["why"]);
    assert!(why.contains("You lose by the game's count"), "{why}");
    assert!(!why.contains("always agree"), "{why}");
    let taken = deal(&world(), json!(["300 Influence"]), json!(["1 Water"]));
    assert!(all_text(&taken["why"]).contains("always agree"), "{taken}");
}

/// Else "has not been seen with them" would be read as a fact.
#[test]
fn a_deal_with_an_org_that_was_not_seen_says_if_the_memory_is_damaged() {
    let world = world();
    let s = typed(&world);
    let mut seen = Sightings::default();
    seen.problem = Some("1 line could not be read.".to_string());
    let given = json!({"faction": THEM, "give": ["5 Influence"], "get": ["Some Org"]});
    let given = given.as_object().unwrap().clone();
    let answer = trade_value(
        &s,
        &given,
        &templates(),
        None,
        &[],
        &seen,
        &Answers::default(),
    )
    .unwrap();
    assert!(
        all_text(&answer["missing"]).contains("could not be read"),
        "{answer}"
    );
}

#[test]
fn nothing_seen_is_not_said_when_the_memory_is_damaged() {
    let mut world = world();
    world.snapshot["other_orgs"] = json!([]);
    let mut seen = Sightings::default();
    seen.problem = Some("1 line could not be read.".to_string());
    let given = json!({"find": "Science"}).as_object().unwrap().clone();
    let answer = trade_value(
        &typed(&world),
        &given,
        &templates(),
        None,
        &[],
        &seen,
        &Answers::default(),
    )
    .unwrap();
    let them = answer["what_was_seen"][THEM].as_str().unwrap();
    assert!(them.starts_with("not known"), "{answer}");
    assert!(all_text(&answer["note"]).contains("could not be read"));
}

#[test]
fn it_is_said_when_nothing_can_be_learned_from_the_window() {
    let world = world();
    let mut screen = json!(window_with(&world, &[]));
    let learned = |screen: &Value| {
        let screen: Screen = serde_json::from_value(screen.clone()).unwrap();
        let given = json!({"faction": THEM, "give": ["5 Influence"], "get": ["5 Water"]});
        let answer = ask_with(&world, given, Some(&screen), &[]).unwrap();
        answer.get("learned").map(Value::to_string)
    };
    assert_eq!(learned(&screen), None);
    screen["trade"]["their_offer"] = json!(true);
    assert!(learned(&screen).unwrap().contains("their own offer"));
    screen["trade"]
        .as_object_mut()
        .unwrap()
        .remove("their_offer");
    let text = learned(&screen).unwrap();
    assert!(text.contains("nothing is learned"), "{text}");
}

/// What could be read counts, and that the newest is missing is said beside it.
#[test]
fn a_problem_with_the_answers_is_said_beside_what_was_learned() {
    let world = world();
    let given = json!({"faction": THEM, "give": ["5 Influence"], "get": ["5 Water"]});
    let s = typed(&world);
    let them = find_faction(&s, THEM).unwrap();
    let item = |name: &str| json!([{"kind": "resource", "name": name, "amount": 5.0, "id": null}]);
    let answer = json!({
        "session": s.session.to_string(), "date": s.game_date,
        "faction": {"id": them.id, "name": them.name},
        "give": item("Influence"), "get": item("Water"), "accepts": true,
        "at": Standing::of(&s, them, None).unwrap(),
    });
    let answers = Answers {
        all: vec![serde_json::from_value(answer).unwrap()],
        problem: Some("Something is wrong.".to_string()),
    };
    let seen = Sightings::default();
    let given = given.as_object().unwrap();
    let answer = trade_value(&s, given, &templates(), None, &[], &seen, &answers).unwrap();
    let learned = answer["learned"].as_str().unwrap();
    assert!(learned.contains("1 answer(s)"), "{learned}");
    assert!(learned.contains("Something is wrong."), "{learned}");
}

/// The button keeps its last answer while an amount is empty, and works for an offer of theirs.
#[test]
fn the_words_of_the_window_say_when_they_are_not_about_this_deal() {
    let world = world();
    let note = |change: &dyn Fn(&mut Value)| {
        let mut screen = json!(window_with(&world, &[]));
        change(&mut screen["trade"]);
        let screen: Screen = serde_json::from_value(screen).unwrap();
        let answer = ask_with(&world, json!({}), Some(&screen), &[]).unwrap();
        all_text(&answer["window"]["note"])
    };
    assert!(note(&|_| ()).contains("counts for more"));
    let empty = note(&|trade| trade["offers"]["mine"]["limits"] = Value::Null);
    assert!(empty.contains("the deal before"), "{empty}");
    let theirs = note(&|trade| trade["their_offer"] = json!(true));
    assert!(theirs.contains("their own offer"), "{theirs}");
}

/// Whole numbers above 2^53 are further apart than 1, and an amount is what somebody writes.
#[test]
fn the_search_for_an_amount_ends_for_any_number() {
    for most in [1e6, 9_007_199_254_740_993.0, 1e17, 1e300, f64::MAX] {
        for limit in [1.0, 3.0, most / 3.0, most] {
            let calls = std::cell::Cell::new(0);
            let found = least(most, |x| {
                calls.set(calls.get() + 1);
                assert!(calls.get() < 5000, "{most} {limit}: no end");
                x >= limit
            });
            let found = found.expect("the largest is enough");
            assert!(
                found >= limit && found <= limit.ceil() * 1.000_001,
                "{found} {limit}"
            );
        }
    }
}

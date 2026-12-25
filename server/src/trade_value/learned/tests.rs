use serde_json::{Value, json};

use super::super::tests::{THEM, templates, typed, world};
use super::super::trade_value;
use super::*;
use crate::campaign::find_faction;
use crate::contract::Snapshot;
use crate::history::answers::Answers;
use crate::history::orgs::Sightings;
use crate::history::tests::World;

/// What they said `days` ago to resources against resources, with the stocks of `world`.
fn said(world: &World, days: i64, give: &str, get: &str, accepts: bool) -> Answer {
    let s = typed(world);
    let item = |text: &str| {
        let (amount, name) = text.split_once(' ').unwrap();
        let item = json!({"kind": "resource", "name": name, "amount": amount.parse::<f64>().unwrap(), "id": null});
        vec![serde_json::from_value(item).unwrap()]
    };
    let them = find_faction(&s, THEM).unwrap();
    Answer {
        session: s.session.to_string(),
        date: s.game_date - chrono::Duration::days(days),
        faction: serde_json::from_value(json!({"id": them.id, "name": them.name})).unwrap(),
        give: item(give),
        get: item(get),
        orgs: Vec::new(),
        accepts,
        at: Standing::of(&s, them, None).unwrap(),
    }
}

fn ask(s: &Snapshot, give: &str, get: &str, answers: Vec<Answer>) -> Value {
    let given = json!({"faction": THEM, "give": [give], "get": [get]});
    let answers = Answers {
        all: answers,
        problem: None,
    };
    let given = given.as_object().unwrap();
    let seen = Sightings::default();
    trade_value(s, given, &templates(), None, &[], &seen, &answers).unwrap()
}

fn influence(amount: u32) -> String {
    format!("{amount} Influence")
}

/// For 200 Money: an amount of Influence that is borderline without any answer.
fn borderline(world: &World) -> u32 {
    let s = typed(world);
    let mut all = (1..200)
        .filter(|x| ask(&s, &influence(*x), "200 Money", vec![])["estimate"] == "borderline");
    let first = all.next().expect("one");
    let last = all.next_back().expect("another");
    assert!(
        last >= first + 6,
        "too narrow for these tests: {first} to {last}"
    );
    (first + last) / 2
}

#[test]
fn what_they_said_yesterday_decides_what_was_open() {
    let world = world();
    let s = typed(&world);
    let x = borderline(&world);
    let ask = |answers| ask(&s, &influence(x), "200 Money", answers);
    assert_eq!(ask(vec![]).get("learned"), None);
    // Each makes the combinations that disagree count for half.
    let four = |amount: u32, accepts| {
        let answer = |days| said(&world, days, &influence(amount), "200 Money", accepts);
        (1..5).map(answer).collect::<Vec<_>>()
    };
    let yes = ask(four(x * 2 / 3, true));
    assert_eq!(yes["estimate"], "likely accepted", "{yes}");
    let learned = yes["learned"].as_str().unwrap();
    assert!(
        learned.starts_with("4 answer(s) of their trade window were used, 0 of them of today."),
        "{learned}"
    );
    let no = ask(four(x * 3 / 2, false));
    assert_eq!(no["estimate"], "likely refused", "{no}");
}

/// No combination can agree with both, and the calculator must go on.
#[test]
fn answers_that_contradict_each_other_leave_something() {
    let world = world();
    let x = borderline(&world);
    let mut answers = Vec::new();
    for days in 1..8 {
        answers.push(said(&world, days, &influence(x / 4), "200 Money", true));
        answers.push(said(&world, days, &influence(x * 4), "200 Money", false));
    }
    let answer = ask(&typed(&world), &influence(x), "200 Money", answers);
    let learned = answer["learned"].as_str().unwrap();
    assert!(learned.starts_with("14 answer(s)"), "{learned}");
    let left = learned.split_once("today. ").unwrap().1;
    let left: usize = left.split_once(" of").unwrap().0.parse().unwrap();
    assert!(left > 0, "{learned}");
    assert!(
        answer["accepted_in"].as_str().unwrap().contains('%'),
        "{answer}"
    );
}

#[test]
fn an_answer_of_other_times_is_not_used() {
    let mut world = world();
    let x = borderline(&world);
    let of = |days| said(&world, days, &influence(x * 3 / 2), "200 Money", false);
    let mut other = of(1);
    other.faction.id = 4002;
    let (old, still, future) = (of(DAYS + 1), of(DAYS), of(-1));
    let learned = |world: &World, answer: &Answer| {
        let answer = ask(
            &typed(world),
            &influence(x),
            "200 Money",
            vec![answer.clone()],
        );
        answer.get("learned").is_some()
    };
    assert!(learned(&world, &still));
    for (what, answer) in [
        ("old", &old),
        ("other faction", &other),
        ("future", &future),
    ] {
        assert!(!learned(&world, answer), "{what}");
    }
    // With a treaty they distrust less.
    let treaties = &mut world.snapshot["factions"][2]["treaties"];
    *treaties = json!(["NAP"]);
    assert!(!learned(&world, &still));
}

/// Three orgs for one are refused whatever they are worth.
#[test]
fn a_refusal_by_a_rule_says_nothing_of_the_price() {
    let world = world();
    let x = borderline(&world);
    let mut barred = said(&world, 1, &influence(x), "1 Water", false);
    let org = typed(&world).orgs.unwrap()[0].clone();
    for id in 601..604 {
        let mut org = org.clone();
        org.id = id;
        let item = json!({"kind": "org", "name": org.name, "amount": null, "id": id});
        barred.get.push(serde_json::from_value(item).unwrap());
        barred.orgs.push(org);
    }
    let s = typed(&world);
    let answer = ask(&s, &influence(x), "200 Money", vec![barred.clone()]);
    assert_eq!(answer.get("learned"), None);
    barred.accepts = true;
    let answer = ask(&s, &influence(x), "200 Money", vec![barred]);
    assert!(answer.get("learned").is_some());
}

/// The words of the window count for more than any estimate.
#[test]
fn what_they_said_today_to_no_better_a_deal_settles_it() {
    let mut world = world();
    let s = typed(&world);
    // An answer that no combination would give.
    let no = vec![said(&world, 0, "100 Influence", "10 Water", false)];
    for (give, get, settled) in [
        ("100 Influence", "10 Water", true),
        ("90 Influence", "12 Water", true),
        ("101 Influence", "10 Water", false),
        ("100 Influence", "9 Water", false),
    ] {
        let answer = ask(&s, give, get, no.clone());
        assert_eq!(answer.get("window_said").is_some(), settled, "{give} {get}");
        if settled {
            assert_eq!(answer["estimate"], "likely refused");
            assert_eq!(answer.get("accepted_in"), None);
            assert_eq!(answer.get("still_likely_if_you_change_one"), None);
            let text = answer["window_said"].as_str().unwrap();
            assert!(
                text.contains("refused in the window: 100 Influence for 10 Water"),
                "{text}"
            );
        }
    }
    let yes = vec![said(&world, 0, "1 Influence", "200 Money", true)];
    for (give, get, settled) in [
        ("1 Influence", "200 Money", true),
        ("2 Influence", "150 Money", true),
        ("1 Influence", "201 Money", false),
    ] {
        let answer = ask(&s, give, get, yes.clone());
        assert_eq!(answer.get("window_said").is_some(), settled, "{give} {get}");
        if settled {
            assert_eq!(answer["estimate"], "likely accepted");
            assert_eq!(answer.get("to_make_it_likely"), None);
            assert_eq!(answer.get("try"), None);
        }
    }
    // Something was bought since.
    world.snapshot["factions"][0]["resources"]["Influence"] = json!(200.0);
    let answer = ask(&typed(&world), "1 Influence", "200 Money", yes);
    assert_eq!(answer.get("window_said"), None);
}

/// What is refused all the same stays refused.
#[test]
fn an_answer_of_today_does_not_lift_a_limit() {
    let mut world = world();
    let yes = vec![said(&world, 0, "300 Influence", "361 Water", true)];
    world.snapshot["factions"][2]["resources"]["Water"] = json!(900.0);
    let answer = ask(&typed(&world), "300 Influence", "361 Water", yes);
    assert_eq!(answer["estimate"], "refused", "{answer}");
}

/// Something changed on the same day.
#[test]
fn an_answer_of_today_settles_nothing_once_a_stock_or_income_differs() {
    let world = world();
    let yes = said(&world, 0, "1 Influence", "200 Money", true);
    let is_settled = |world: &World| {
        let answer = ask(&typed(world), "1 Influence", "200 Money", vec![yes.clone()]);
        answer.get("window_said").is_some()
    };
    assert!(is_settled(&world));
    for (faction, field) in [
        (0, "resources"),
        (0, "monthly_income"),
        (2, "resources"),
        (2, "monthly_income"),
    ] {
        let mut world = self::world();
        world.snapshot["factions"][faction][field]["Money"] = json!(777.0);
        assert!(!is_settled(&world), "{faction} {field}");
    }
    // What is hidden now and was seen in the window is no difference.
    let mut hidden = self::world();
    hidden.snapshot["factions"][2]["unknown"] = json!(["resources.Water"]);
    assert!(is_settled(&hidden));
}

/// The rest of the answer is a guess, and what they said is not.
#[test]
fn nothing_beside_what_they_said_today_says_the_opposite() {
    let world = world();
    let s = typed(&world);
    let yes = vec![said(&world, 0, "1 Influence", "200 Money", true)];
    let never = ask(&s, "9999 Influence", "200 Money", yes.clone());
    assert_eq!(never["estimate"], "refused");
    assert_eq!(never.get("window_said"), None, "{never}");
    let accepted = ask(&s, "1 Influence", "200 Money", yes);
    assert_eq!(accepted["estimate"], "likely accepted");
    let text = accepted.to_string();
    assert!(!text.contains("lose by their own count"), "{text}");
    assert!(!text.contains("want at least"), "{text}");
    let no = vec![said(&world, 0, "300 Influence", "1 Water", false)];
    let refused = ask(&s, "300 Influence", "1 Water", no);
    assert_eq!(refused["estimate"], "likely refused");
    let text = refused.to_string();
    assert!(!text.contains("always agree"), "{text}");
    assert!(!text.contains("you lose on this deal"), "{text}");
}

#[test]
fn what_they_took_today_is_the_price_that_is_named() {
    let world = world();
    let s = typed(&world);
    let ask = |answers: Vec<Answer>| {
        let given = json!({"faction": THEM, "get": ["84 Money"]});
        let answers = Answers {
            all: answers,
            problem: None,
        };
        let seen = Sightings::default();
        let given = given.as_object().unwrap();
        trade_value(&s, given, &templates(), None, &[], &seen, &answers).unwrap()
    };
    let influence = |answers| {
        let answer = ask(answers);
        let ways = answer["pay_with"].as_array().unwrap();
        let mut ways = ways.iter().filter_map(|way| way["give"].as_str());
        let way = ways.find_map(|way| way.strip_suffix(" Influence")).unwrap();
        way.parse::<u32>().unwrap()
    };
    let before = influence(vec![]);
    // So much less that this one answer moves the estimate only a part of the way.
    let less = before / 4;
    assert!(less > 1, "{before}");
    let took = said(&world, 0, &format!("{less} Influence"), "84 Money", true);
    assert!(influence(vec![took]) <= less);
    let more = before + 5;
    let left = said(&world, 0, &format!("{more} Influence"), "84 Money", false);
    assert!(influence(vec![left]) > more);
}

use serde_json::{Value, json};

use super::*;

const SAMPLE: &str = include_str!("../../../contract/samples/snapshot.json");

/// One a day.
const DAILY: f64 = DAYS_PER_YEAR / 12.0;

/// The sample, on 2027-03-15, with every stock and income 0 except those given
/// as (resource, stock, income per month).
fn holding(given: &[(&str, f64, f64)]) -> Value {
    let mut v: Value = serde_json::from_str(SAMPLE).expect("the sample is JSON");
    let me = &mut v["factions"][0];
    for name in &RESOURCES[..FIRST_GATED] {
        me["resources"][name] = json!(0.0);
        me["monthly_income"][name] = json!(0.0);
    }
    for (name, stock, income) in given {
        me["resources"][name] = json!(stock);
        me["monthly_income"][name] = json!(income);
    }
    v
}

/// Hides one field of the player's faction, such as `resources.Water`.
fn hide(v: &mut Value, field: &str) {
    let (map, key) = field.split_once('.').expect("map.key");
    let me = &mut v["factions"][0];
    me[map].as_object_mut().expect("a map").remove(key);
    me["unknown"]
        .as_array_mut()
        .expect("a list")
        .push(json!(field));
}

fn ask(v: &Value, question: Value) -> Result<Value, String> {
    let snapshot = serde_json::from_value(v.clone()).expect("a snapshot");
    let Value::Object(question) = question else {
        panic!("arguments are an object");
    };
    forecast(&snapshot, &question)
}

fn answer(v: &Value, question: Value) -> Value {
    ask(v, question).expect("an answer")
}

fn error(question: Value) -> String {
    ask(&holding(&[]), question).expect_err("a refusal")
}

fn out<'a>(answer: &'a Value, resource: &str) -> &'a Value {
    let rows = answer["runs_out"].as_array().expect("a list");
    rows.iter()
        .find(|r| r["resource"] == resource)
        .unwrap_or_else(|| panic!("{resource} does not run out: {answer}"))
}

#[test]
fn income_arrives_daily_as_a_365th_of_the_year_and_not_as_a_30th_of_the_month() {
    let v = holding(&[("Influence", 0.0, 30.0)]);
    // 30 a month is 0.98563 a day: 29.569 after 30 days, 30.555 after 31.
    let a = answer(&v, json!({"costs": {"Influence": 30}}));
    assert_eq!(a["afford"]["date"], "2027-04-15", "31 days later");
    assert_eq!(a["afford"]["when"], "in about 31 days");

    let a = answer(&v, json!({"months": 12}));
    assert_eq!(a["stocks_then"]["date"], "about March 2028");
    let stock = a["stocks_then"]["stocks"]["Influence"]["then"].as_f64();
    assert_eq!(stock, Some(359.7613), "365 of the year's 365.2422 days");
}

#[test]
fn a_stock_equal_to_the_cost_is_enough_despite_rounding_errors() {
    let v = holding(&[("Influence", 0.0, DAILY)]);
    let a = answer(&v, json!({"costs": {"Influence": 80}}));
    assert_eq!(a["afford"]["date"], "2027-06-03", "80 days later");

    let v = holding(&[("Money", 500.0, 0.0)]);
    let a = answer(&v, json!({"costs": {"Money": 500}}));
    assert_eq!(a["afford"]["when"], "now");
    assert_eq!(a["afford"]["count_affordable_now"], 1);
}

#[test]
fn the_last_resource_to_be_enough_decides_and_is_named() {
    let v = holding(&[
        ("Money", 0.0, DAILY),
        ("Influence", 0.0, 2.0 * DAILY),
        ("Boost", 50.0, 0.0),
    ]);
    let a = answer(
        &v,
        json!({"costs": {"Money": 10, "Influence": 10, "Boost": 5}}),
    );
    assert_eq!(a["afford"]["date"], "2027-03-25");
    assert_eq!(a["afford"]["blocked_by"], json!(["Money"]));
    let rows = &a["afford"]["resources"];
    assert_eq!(rows[1]["date"], "2027-03-20", "{rows}");
    assert_eq!(rows[2]["when"], "now", "{rows}");
}

#[test]
fn count_multiplies_the_costs_but_not_what_is_kept() {
    let v = holding(&[("Money", 100.0, DAILY)]);
    let a = answer(
        &v,
        json!({"costs": {"Money": 40}, "count": 3, "keep": {"Money": 15}}),
    );
    assert_eq!(a["afford"]["resources"][0]["need"], 135.0);
    assert_eq!(a["afford"]["date"], "2027-04-19", "35 days later");
    assert_eq!(a["afford"]["count_affordable_now"], 2, "(100 - 15) / 40");
}

#[test]
fn a_short_resource_without_income_is_never_reached() {
    for income in [0.0, -1.0] {
        let v = holding(&[("Operations", 5.0, income), ("Money", 0.0, 10.0)]);
        let a = answer(&v, json!({"costs": {"Operations": 6, "Money": 10}}));
        assert_eq!(a["afford"]["when"], "never", "{income}");
        assert_eq!(a["afford"]["blocked_by"], json!(["Operations"]));
        assert_eq!(a["afford"].get("date"), None);
    }
}

#[test]
fn slow_income_is_not_called_never() {
    let v = holding(&[("Boost", 0.0, 0.01)]);
    let a = answer(&v, json!({"costs": {"Boost": 100}}));
    assert_eq!(a["afford"]["when"], "not within 120 months");
}

#[test]
fn a_falling_stock_can_be_gone_before_the_others_are_ready() {
    let v = holding(&[("Money", 20.0, -DAILY), ("Influence", 0.0, DAILY)]);
    let cost =
        |money: i64, influence: i64| json!({"costs": {"Money": money, "Influence": influence}});

    let a = answer(&v, cost(10, 10));
    assert_eq!(a["afford"]["date"], "2027-03-25", "both have 10 that day");
    assert_eq!(a["afford"]["resources"][0]["enough_until"], "2027-03-25");

    let a = answer(&v, cost(10, 11));
    assert_eq!(a["afford"]["when"], "never");
    assert_eq!(a["afford"]["blocked_by"], json!(["Money"]));
    let because = a["afford"]["because"].as_str().expect("a reason");
    assert!(because.contains("Never all at once"), "{because}");
}

#[test]
fn a_falling_stock_blocks_for_ever_even_beside_an_unknown_or_a_slow_one() {
    let mut v = holding(&[("Money", 20.0, -DAILY), ("Influence", 0.0, 0.01)]);
    let a = answer(&v, json!({"costs": {"Money": 10, "Influence": 10}}));
    assert_eq!(a["afford"]["when"], "never");
    assert_eq!(a["afford"]["blocked_by"], json!(["Money"]));

    v["factions"][0]["monthly_income"]["Influence"] = json!(DAILY);
    hide(&mut v, "resources.Water");
    let a = answer(
        &v,
        json!({"costs": {"Money": 10, "Influence": 11, "Water": 1}}),
    );
    assert_eq!(a["afford"]["when"], "never");
}

#[test]
fn assumed_changes_are_added_to_stock_and_income() {
    let v = holding(&[("Influence", 10.0, 2.0 * DAILY)]);
    let a = answer(
        &v,
        json!({
            "costs": {"Influence": 20},
            "one_time": {"Influence": -5},
            "monthly": {"Influence": -DAILY},
        }),
    );
    assert_eq!(a["afford"]["date"], "2027-03-30", "(20 - 5) / 1");
    assert_eq!(a["inputs"]["one_time"], json!({"Influence": -5}));
}

#[test]
fn a_loss_larger_than_the_stock_is_refused_except_for_money() {
    let v = holding(&[("Boost", 3.0, 0.0), ("Money", 3.0, 0.0)]);
    let e = ask(&v, json!({"one_time": {"Boost": -4}})).expect_err("a refusal");
    assert_eq!(e, "`one_time` takes more Boost than you have (3).");

    let a = answer(&v, json!({"one_time": {"Money": -4}, "months": 1}));
    assert_eq!(a["stocks_then"]["stocks"]["Money"]["then"], -1.0);
}

#[test]
fn only_money_goes_below_zero() {
    let v = holding(&[
        ("Money", 10.0, -DAILY),
        ("Influence", 5.0, -DAILY),
        ("Operations", 0.0, 0.0),
    ]);
    let a = answer(&v, json!({"months": 1}));
    assert_eq!(
        a["stocks_then"]["stocks"]["Money"]["then"], -20.0,
        "30 days"
    );
    assert_eq!(a["stocks_then"]["stocks"]["Influence"]["then"], 0.0);
    let order: Vec<_> = a["runs_out"].as_array().expect("a list").iter().collect();
    assert_eq!(order.len(), 2, "no income is not running out: {a}");
    assert_eq!(order[0]["resource"], "Influence");
    assert_eq!(order[0]["date"], "2027-03-20");
    assert_eq!(order[1]["resource"], "Money");
    assert_eq!(order[1]["date"], "2027-03-25");
    assert!(
        order[1]["then"]
            .as_str()
            .is_some_and(|t| t.contains("below 0"))
    );
}

#[test]
fn a_stock_that_falls_too_slowly_to_run_out_is_still_listed() {
    let v = holding(&[("Water", 1000.0, -1.0)]);
    let a = answer(&v, json!({}));
    assert_eq!(out(&a, "Water")["when"], "not within 120 months");
}

/// The shortfall starts on the day after Water reaches 0.
#[test]
fn boost_pays_for_a_space_resource_from_when_it_runs_out() {
    let v = holding(&[("Water", 10.0, -DAILY), ("Boost", 5.0, 0.0)]);
    let a = answer(&v, json!({"costs": {"Boost": 6}}));
    assert_eq!(out(&a, "Water")["date"], "2027-03-25");
    let boost = out(&a, "Boost");
    assert_eq!(boost["date"], "2027-03-30", "5 more days at 1 a day");
    assert_eq!(boost["income_per_month"], 0.0, "today");
    let later = json!([{
        "from": "2027-03-25",
        "income_per_month": -30.4368,
        "runs_out": ["Water"],
    }]);
    assert_eq!(boost["income_later"], later);
    assert_eq!(a["afford"]["resources"][0]["income_later"], later);
    assert_eq!(a["afford"]["when"], "never", "Boost never rises");
}

#[test]
fn the_part_of_a_day_that_the_stock_cannot_cover_is_paid_by_boost() {
    let v = holding(&[("Water", 1.5, -DAILY), ("Boost", 5.0, 0.0)]);
    // Two days of Water take 2: Boost pays 0.5 on the second, then 1 a day.
    let a = answer(&v, json!({"months": 3.0 / DAILY}));
    assert_eq!(a["stocks_then"]["date"], "2027-03-18");
    assert_eq!(a["stocks_then"]["stocks"]["Boost"]["then"], 3.5);
}

/// The snapshot's Boost income already has today's shortfall taken off.
#[test]
fn a_shortfall_of_today_is_not_counted_twice() {
    let v = holding(&[
        ("Water", 0.0, -DAILY),
        ("Volatiles", 0.0, -DAILY),
        ("Boost", 0.0, DAILY),
    ]);
    let a = answer(&v, json!({"costs": {"Boost": 10}}));
    assert_eq!(a["afford"]["date"], "2027-03-25", "1 a day, as reported");
    assert_eq!(out(&a, "Water")["when"], "now");

    let a = answer(
        &v,
        json!({"costs": {"Boost": 10}, "monthly": {"Water": DAILY}}),
    );
    assert_eq!(
        a["afford"]["date"], "2027-03-20",
        "without the shortfall of Water, Boost earns 2 a day"
    );
}

#[test]
fn the_income_shown_for_boost_is_the_one_the_forecast_uses() {
    let v = holding(&[("Boost", 5.0, 2.0)]);
    let question = json!({"costs": {"Boost": 10}, "monthly": {"Water": -10}, "months": 1});
    let a = answer(&v, question);
    assert_eq!(a["afford"]["when"], "never");
    for row in [
        &a["afford"]["resources"][0],
        &a["stocks_then"]["stocks"]["Boost"],
        out(&a, "Boost"),
    ] {
        assert_eq!(row["income_per_month"], -8.0, "2 - 10: {row}");
        assert_eq!(row["stock"], 5.0, "{row}");
        assert_eq!(row.get("income_later"), None, "it starts today: {row}");
    }
}

#[test]
fn a_rising_boost_that_space_resources_will_stop_says_so() {
    let v = holding(&[("Water", 10.0, -DAILY), ("Boost", 5.0, DAILY / 2.0)]);
    let a = answer(&v, json!({"costs": {"Boost": 50}}));
    assert_eq!(a["afford"]["when"], "never");
    let because = a["afford"]["because"].as_str().expect("a reason");
    assert!(because.contains("`income_later`"), "{because}");
    let row = &a["afford"]["resources"][0];
    assert_eq!(row["income_per_month"], 15.2184);
    assert_eq!(row["income_later"][0]["income_per_month"], -15.2184);
}

#[test]
fn space_resources_that_run_out_together_are_one_change() {
    let v = holding(&[
        ("Water", 10.0, -DAILY),
        ("Metals", 10.0, -DAILY),
        ("Volatiles", 5.0, -DAILY),
        ("Boost", 5.0, 0.0),
    ]);
    let a = answer(&v, json!({"costs": {"Boost": 1}}));
    assert_eq!(
        a["afford"]["resources"][0]["income_later"],
        json!([
            {"from": "2027-03-20", "income_per_month": -30.4368, "runs_out": ["Volatiles"]},
            {"from": "2027-03-25", "income_per_month": -91.3105, "runs_out": ["Water", "Metals"]},
        ])
    );
}

#[test]
fn a_far_date_is_a_month_with_a_note() {
    let v = holding(&[("Money", 100.0, -DAILY), ("Influence", 0.0, DAILY)]);
    let at = |days: i64| answer(&v, json!({"costs": {"Influence": days}}))["afford"].clone();
    let near = at(91);
    assert_eq!(near["date"], "2027-06-14");
    assert_eq!(near["when"], "in about 3.0 months");
    assert_eq!(near.get("note"), None);
    let far = at(92);
    assert_eq!(far["date"], "about June 2027");
    assert_eq!(far["when"], "in about 3 months");
    assert_eq!(far["note"], FAR);
    assert_eq!(at(1)["when"], "in about 1 day");

    let a = answer(&v, json!({"months": 12}));
    assert_eq!(a["stocks_then"]["note"], FAR);
    assert_eq!(out(&a, "Money")["date"], "about June 2027");
    assert_eq!(
        answer(&v, json!({"months": 1}))["stocks_then"].get("note"),
        None
    );
}

#[test]
fn stocks_and_incomes_are_shown_with_what_they_become() {
    let v = holding(&[("Money", 100.0, -DAILY)]);
    let a = answer(&v, json!({"months": 1, "one_time": {"Money": -10}}));
    let expected = json!({"stock": 90.0, "income_per_month": -30.4368, "then": 60.0});
    assert_eq!(a["stocks_then"]["stocks"]["Money"], expected);
    assert_eq!(out(&a, "Money")["stock"], 90.0);
    assert_eq!(out(&a, "Money")["income_per_month"], -30.4368);
}

/// `lookup_template` lists them.
#[test]
fn costs_of_zero_are_ignored() {
    let mut v = holding(&[("Money", 10.0, 0.0)]);
    hide(&mut v, "resources.Water");
    let a = answer(
        &v,
        json!({"costs": {"Money": 5, "Water": 0, "Exotics": 0, "MissionControl": 0}}),
    );
    assert_eq!(a["afford"]["when"], "now");
    assert_eq!(a["afford"]["resources"].as_array().map(Vec::len), Some(1));

    let a = answer(&v, json!({"costs": {"Operations": 0}}));
    assert_eq!(a["afford"]["when"], "now", "it costs nothing");
}

#[test]
fn a_whole_count_is_accepted_however_it_is_written() {
    let v = holding(&[("Money", 10.0, 0.0)]);
    for count in [json!(3), json!(3.0), json!("3")] {
        let a = answer(&v, json!({"costs": {"Money": 2}, "count": count}));
        assert_eq!(a["afford"]["resources"][0]["need"], 6.0, "{count}");
    }
}

#[test]
fn a_huge_affordable_count_is_capped() {
    let v = holding(&[("Money", 10.0, 0.0)]);
    let a = answer(&v, json!({"costs": {"Money": 1e-300}, "months": 1}));
    assert_eq!(a["afford"]["count_affordable_now"], "more than 1000000");
    assert_eq!(a["stocks_then"]["count_affordable"], "more than 1000000");
}

#[test]
fn an_unknown_resource_is_refused_and_the_rest_answered() {
    let mut v = holding(&[("Money", 0.0, DAILY), ("Water", 0.0, 0.0)]);
    hide(&mut v, "resources.Water");
    let a = answer(&v, json!({"costs": {"Money": 10, "Water": 1}, "months": 1}));
    assert_eq!(a["afford"]["when"], "unknown");
    assert_eq!(a["afford"]["blocked_by"], json!(["Water"]));
    assert_eq!(a["afford"]["the_others_are_enough_from"], "2027-03-25");
    assert_eq!(a["afford"]["count_affordable_now"], Value::Null);
    assert_eq!(a["afford"]["resources"][1]["stock"], Value::Null);
    assert_eq!(a["stocks_then"]["stocks"]["Money"]["then"], 30.0);
    assert_eq!(a["stocks_then"]["stocks"].get("Water"), None);
    assert_eq!(
        a["unknown"],
        json!(["Water: its stock is hidden or not ready yet"])
    );
    let notes = a["notes"].to_string();
    assert!(notes.contains("Boost"), "it may pay for Water: {notes}");
}

#[test]
fn a_known_stock_is_enough_now_even_if_its_income_is_unknown() {
    let mut v = holding(&[("Money", 10.0, 0.0), ("Influence", 0.0, DAILY)]);
    hide(&mut v, "monthly_income.Money");
    let a = answer(&v, json!({"costs": {"Money": 10}}));
    assert_eq!(a["afford"]["when"], "now");

    let a = answer(&v, json!({"costs": {"Money": 10, "Influence": 5}}));
    assert_eq!(a["afford"]["when"], "unknown", "Money may fall meanwhile");
}

#[test]
fn what_is_never_reached_stays_never_beside_an_unknown() {
    let mut v = holding(&[("Money", 0.0, 0.0)]);
    hide(&mut v, "resources.Water");
    let a = answer(&v, json!({"costs": {"Money": 10, "Water": 1}}));
    assert_eq!(a["afford"]["when"], "never");
}

#[test]
fn a_value_in_unknown_is_not_used_even_if_present() {
    let mut v = holding(&[("Money", 50.0, 1.0)]);
    let unknown = v["factions"][0]["unknown"].as_array_mut();
    unknown.expect("a list").push(json!("resources.Money"));
    let a = answer(&v, json!({"costs": {"Money": 10}}));
    assert_eq!(a["afford"]["when"], "unknown");
}

#[test]
fn hidden_maps_make_everything_unknown() {
    let mut v = holding(&[]);
    v["factions"][0]["resources"] = Value::Null;
    v["factions"][0]["monthly_income"] = Value::Null;
    let a = answer(&v, json!({"months": 1}));
    assert_eq!(a["stocks_then"]["stocks"], json!({}));
    assert_eq!(a["unknown"].as_array().map(Vec::len), Some(FIRST_GATED));
}

#[test]
fn secret_resources_are_named_only_if_the_question_or_the_snapshot_does() {
    let v = holding(&[]);
    let secret = |text: &str| text.contains("Antimatter") || text.contains("Exotics");
    for question in [json!({}), json!({"months": 3, "costs": {"Boost": 1}})] {
        let a = answer(&v, question).to_string();
        assert!(!secret(&a), "{a}");
    }
    let e = error(json!({"costs": {"Unobtainium": 1}}));
    assert!(!secret(&e), "{e}");
    assert!(!secret(DESCRIPTION));
    assert!(!secret(&json!(schema()).to_string()));

    let a = answer(&v, json!({"costs": {"Exotics": 1}}));
    assert_eq!(a["afford"]["when"], "unknown");
    let seen = holding(&[("Exotics", 1.0, 0.0)]);
    let mut seen = seen;
    seen["factions"][0]["unknown"] = json!([]);
    let a = answer(&seen, json!({"costs": {"Exotics": 1}}));
    assert_eq!(a["afford"]["when"], "now");
}

#[test]
fn what_is_not_a_stock_is_explained() {
    for (name, part) in [
        ("MissionControl", "a limit, not a stock"),
        ("mission control", "`get_resources`"),
        ("Research", "`get_research`"),
        ("Projects", "not a stock"),
    ] {
        let e = error(json!({"costs": {(name): 5}}));
        assert!(e.contains(part), "{e}");
        assert!(e.contains("NobleMetals"), "no list of resources: {e}");
    }
}

#[test]
fn resource_names_are_matched_loosely_and_never_dropped() {
    let v = holding(&[("NobleMetals", 5.0, 0.0)]);
    let a = answer(&v, json!({"costs": {"noble metals": 5}}));
    assert_eq!(a["afford"]["when"], "now");
    let e = error(json!({"costs": {"Influense": 5}}));
    assert!(e.contains("Close names: Influence"), "{e}");
    let e = error(json!({"costs": {"Noble Metals": 5, "NobleMetals": 5}}));
    assert!(e.contains("twice"), "{e}");
}

#[test]
fn wrong_arguments_say_what_is_allowed() {
    for (question, part) in [
        (json!({"cost": {"Money": 1}}), "It takes costs, count"),
        (json!({"costs": 5}), "such as {\"Money\": 500}"),
        (json!({"costs": {}}), "at least one"),
        (json!({"costs": {"Money": -1}}), "0 or more"),
        (
            json!({"costs": {"Money": 5}, "count": "x"}),
            "a whole number",
        ),
        (
            json!({"costs": {"Money": 5}, "count": 1_000_001}),
            "to 1000000",
        ),
        (json!({"costs": {"Money": "5"}}), "must be a number"),
        (
            json!({"costs": {"Money": 5}, "count": 1.5}),
            "a whole number",
        ),
        (json!({"costs": {"Money": 5}, "count": 0}), "from 1 to"),
        (json!({"count": 2}), "`count` needs `costs`"),
        (json!({"keep": {"Money": 2}}), "`keep` needs `costs`"),
        (
            json!({"costs": {"Money": 5}, "keep": {"Money": -1}}),
            "0 or more",
        ),
        (json!({"months": 0}), "at most 120"),
        (json!({"months": 121}), "at most 120"),
    ] {
        let e = error(question.clone());
        assert!(e.contains(part), "{question}: {e}");
    }
}

#[test]
fn keeping_a_resource_that_is_not_spent_is_said_to_do_nothing() {
    let v = holding(&[("Money", 5.0, 0.0)]);
    let a = answer(&v, json!({"costs": {"Money": 5}, "keep": {"Boost": 9}}));
    assert_eq!(a["afford"]["when"], "now");
    assert!(a["notes"].to_string().contains("`keep` for Boost"), "{a}");
}

#[test]
fn the_longest_answer_is_short() {
    let all: Vec<_> = RESOURCES[..FIRST_GATED]
        .iter()
        .map(|r| (*r, 5.0, -1.0))
        .collect();
    let amounts: Value = RESOURCES[..FIRST_GATED]
        .iter()
        .map(|r| (r.to_string(), json!(2.25)))
        .collect::<serde_json::Map<_, _>>()
        .into();
    let a = answer(
        &holding(&all),
        json!({"costs": amounts, "keep": amounts, "one_time": amounts, "monthly": {"Money": -1}, "months": 9}),
    );
    let length = a.to_string().chars().count();
    assert!(length < 6000, "{length} characters");
}

#[test]
fn another_faction_is_forecast_from_what_is_visible_of_it() {
    let mut v = holding(&[("Boost", 1.0, 1.0)]);
    let rival = answer(
        &v,
        json!({"faction": "The Initiative", "costs": {"Boost": 100}}),
    );
    let boost = &rival["afford"]["resources"][0];
    assert_eq!(
        (&boost["stock"], &boost["income_per_month"]),
        (&json!(88.0), &json!(6.25))
    );
    assert_eq!(rival["faction"], "The Initiative");
    let unknown = rival["unknown"].to_string();
    assert!(
        unknown.contains("Fissiles") && !unknown.contains("Antimatter"),
        "{unknown}"
    );
    assert!(rival["notes"].to_string().contains("rounded"), "{rival}");
    // The income of the player is not used for it.
    v["factions"][2]["monthly_income"] = Value::Null;
    v["factions"][2]["unknown"] = json!(["monthly_income"]);
    let rival = answer(
        &v,
        json!({"faction": "The Initiative", "costs": {"Boost": 100}}),
    );
    assert_eq!(rival["afford"]["when"], "unknown", "{rival}");
    let hidden = ask(&v, json!({"faction": "Humanity First"})).unwrap_err();
    assert!(hidden.contains("not visible"), "{hidden}");
    let own = answer(
        &v,
        json!({"faction": "The Resistance", "costs": {"Boost": 1}}),
    );
    assert!(
        own.get("notes")
            .is_none_or(|n| !n.to_string().contains("rounded")),
        "{own}"
    );
}

use super::table::ROWS;
use super::*;
use crate::nation_value::tests::{nation, rules, world};
use crate::priorities::progress;

/// The answer with its rows as records again.
fn ask(s: &Snapshot, given: Value) -> Value {
    fn records(value: &mut Value, columns: &Value) {
        let columns = value.get("columns").unwrap_or(columns).clone();
        for (name, value) in value.as_object_mut().into_iter().flatten() {
            let rows = value.as_array_mut().filter(|_| name == "nations");
            for row in rows.into_iter().flatten() {
                let columns = columns.as_array().expect("columns").iter();
                let columns = columns.map(|name| name.as_str().expect("a name").to_string());
                let cells = row.as_array().expect("a row").iter().cloned();
                let cells = columns.zip(cells).filter(|(_, cell)| !cell.is_null());
                *row = Value::Object(cells.collect());
            }
            if name != "nation" {
                records(value, &columns);
            }
        }
    }
    let mut answer = ask_raw(s, given);
    records(&mut answer, &Value::Null);
    answer
}

fn ask_raw(s: &Snapshot, given: Value) -> Value {
    let given = given.as_object().expect("an object");
    nation_potential(s, given, &rules()).expect("an answer")
}

/// Two free points on the equator, without a space program.
fn equator(id: i64, name: &str) -> Value {
    let mut n = nation(id, name, "--");
    n["regions"] = json!(["SaoTome"]);
    n["space_program"] = json!(false);
    n["investment_points_month"] = json!(3.46);
    n["priority_progress"] = json!({});
    n.as_object_mut()
        .expect("a record")
        .remove("boost_per_completion");
    n
}

/// All points the player's, with a program and 10 investment points a month.
fn mine_with_program(id: i64, name: &str) -> Value {
    let mut n = nation(id, name, "mm");
    n["space_program"] = json!(true);
    n["boost_per_completion"] = json!(0.03);
    n["investment_points_month"] = json!(10.0);
    n
}

#[test]
fn a_nation_without_a_program_founds_one_first() {
    let s = world(vec![equator(1, "Congo")], &[]);
    let answer = ask(&s, json!({"goal": "boost", "nation": "Congo", "target": 1}));
    let row = &answer["nation"];
    // 50 for the program, which gives 0.00833, then 30 completions of 1/30 for 2 points each.
    assert_eq!(row["investment_points"], 110.0, "{answer:#}");
    assert_eq!(row["months"], 31.79);
    assert_eq!(row["first"]["investment_points"], 50.0);
    assert_eq!(row["first"]["adds_for_you"], 0.0083);
    assert_eq!(row["each_completion"]["adds_for_you"], 0.0333);
    assert!(row["each_completion"]["source"].is_string());
    // The points gathered for Boost are not shown there, so they are not 0.
    assert!(row["each_completion"].get("already_gathered").is_none());
    let not_known = answer["not_known"].to_string();
    assert!(
        not_known.contains("already gathered for Boost"),
        "{not_known}"
    );
    assert!(row["the_same_by_direct_investment"].is_string());
}

#[test]
fn what_the_program_gives_counts_from_its_founding() {
    let s = world(vec![equator(1, "Congo")], &[]);
    let boost = |given: Value| {
        let mut all = json!({"goal": "boost", "nation": "Congo"});
        for (name, value) in given.as_object().expect("an object") {
            all[name] = value.clone();
        }
        ask(&s, all)["nation"].clone()
    };
    // 0.0083 of the program and 0.0333 of one completion.
    assert_eq!(boost(json!({"target": 0.0416}))["investment_points"], 52.0);
    assert_eq!(boost(json!({"target": 0.008}))["investment_points"], 50.0);
    // 48.4 points, and 51.9.
    assert_eq!(boost(json!({"months": 14}))["adds_for_you"], 0.0);
    assert_eq!(boost(json!({"months": 15}))["adds_for_you"], 0.0083);
}

#[test]
fn points_for_boost_without_a_program_are_not_known() {
    let mut n = equator(1, "Congo");
    let of = |n: &Value, priority| progress(&world(vec![n.clone()], &[]).nations[0], priority);
    assert_eq!(of(&n, "Boost"), None);
    assert_eq!(of(&n, "Funding"), Some(0.0));
    n["space_program"] = json!(true);
    assert_eq!(of(&n, "Boost"), Some(0.0));
}

#[test]
fn what_is_already_gathered_counts() {
    let mut n = equator(1, "Congo");
    n["priority_progress"] = json!({"Found Space Program": 20.0});
    let s = world(vec![n], &[]);
    let answer = ask(&s, json!({"goal": "boost", "nation": "Congo", "target": 1}));
    assert_eq!(answer["nation"]["investment_points"], 90.0, "{answer:#}");

    let mut n = mine_with_program(1, "Mine");
    n["priority_progress"] = json!({"Boost": 1.5});
    let s = world(vec![n], &[]);
    let answer = ask(
        &s,
        json!({"goal": "boost", "nation": "Mine", "target": 0.06}),
    );
    assert_eq!(answer["nation"]["investment_points"], 2.5, "{answer:#}");
    assert_eq!(answer["nation"]["months"], 0.25);
    let answer = ask(
        &s,
        json!({"goal": "boost", "nation": "Mine", "months": 0.05}),
    );
    assert_eq!(answer["nation"]["adds_for_you"], 0.03, "{answer:#}");
}

#[test]
fn a_facility_away_from_the_equator_gives_a_range() {
    let mut n = mine_with_program(1, "Mine");
    n["boost_per_completion_low"] = json!(0.02);
    let ask_it = |n: &Value| {
        let s = world(vec![n.clone()], &[]);
        ask(
            &s,
            json!({"goal": "boost", "nation": "Mine", "target": 0.6}),
        )["nation"]
            .clone()
    };
    // Without a facility, the first goes to the best region.
    assert!(ask_it(&n).get("months_if_in_its_worst_region").is_none());
    n["boost_month"] = json!(0.5);
    let row = ask_it(&n);
    assert_eq!(row["months"], 4.0, "{row:#}");
    assert_eq!(row["months_if_in_its_worst_region"], 6.0);

    let s = world(vec![n], &[]);
    let answer = ask(&s, json!({"goal": "boost", "nation": "Mine", "months": 4}));
    assert_eq!(answer["nation"]["adds_for_you"], 0.6, "{answer:#}");
    assert_eq!(answer["nation"]["adds_if_in_its_worst_region"], 0.4);
}

#[test]
fn a_federation_takes_its_part_and_gives_that_of_the_other_members() {
    let mut small = mine_with_program(1, "Small");
    small["control_points"] = nation(1, "Small", "--")["control_points"].clone();
    let s = world(vec![small, nation(2, "Large", "mmrr")], &[1, 2]);
    let answer = ask(&s, json!({"goal": "boost", "nation": "Small", "months": 1}));
    // (8 + 64 x 2/4) / 72 of 5 x 0.03.
    assert_eq!(answer["nation"]["adds_for_you"], 0.0833, "{answer:#}");
}

#[test]
fn money_stops_at_the_limit_of_the_nation() {
    let mut n = nation(1, "Bank", "--");
    n["funding_month"] = json!(8.0);
    n["funding_limit_month"] = json!(10.5);
    n["investment_points_month"] = json!(2.0);
    let s = world(vec![n], &[]);
    // The two points give 8 at once, and each completion 1 a month for 1 point.
    let two = ask(&s, json!({"goal": "money", "nation": "Bank", "target": 10}));
    assert_eq!(two["nation"]["months"], 1.0, "{two:#}");
    let three = ask(&s, json!({"goal": "money", "nation": "Bank", "target": 11}));
    assert_eq!(three["nation"]["months"], "cannot reach it", "{three:#}");
    assert_eq!(three["nation"]["most_it_can_add_for_you"], 10.5);
    assert_eq!(three["nation"]["most_that_investment_can_add_for_you"], 2.5);
    assert_eq!(three["nation"]["money_month_limit_of_the_nation"], 10.5);
    let long = ask(&s, json!({"goal": "money", "nation": "Bank", "months": 50}));
    assert_eq!(long["nation"]["adds_for_you"], 10.5, "{long:#}");
}

#[test]
fn the_price_of_direct_investment_is_for_all_points_needed() {
    let mut n = mine_with_program(1, "Mine");
    n["direct_investment"] = json!([
        {"priority": "Boost", "cost": {"Money": 100.0, "Influence": 5.0}, "can_buy": 3},
    ]);
    n["direct_investment_limit"] = json!(3);
    n["direct_investment_left"] = json!(1);
    let s = world(vec![n], &[]);
    let answer = ask(
        &s,
        json!({"goal": "boost", "nation": "Mine", "target": 0.06}),
    );
    let direct = &answer["nation"]["the_same_by_direct_investment"];
    assert_eq!(direct["investment_points"], 4.0, "{answer:#}");
    let price = json!({"Money": 400.0, "Influence": 20.0});
    assert_eq!(direct["price_at_todays_prices"], price);
    assert_eq!(direct["years_by_that_limit"], 2.0);
    assert_eq!(direct["points_left_this_year"], 1);
}

#[test]
fn the_best_nation_held_uses_only_the_points_held_now() {
    let mut half = mine_with_program(1, "Half");
    half["control_points"] = nation(1, "Half", "mr")["control_points"].clone();
    let mut slow = mine_with_program(2, "Slow");
    slow["investment_points_month"] = json!(1.0);
    let s = world(vec![slow, half, equator(3, "Congo")], &[]);
    let answer = ask(
        &s,
        json!({"goal": "boost", "nation": "Congo", "target": 0.15}),
    );
    let best = &answer["best_you_hold"];
    // 0.015 for the player of each, so 20 points at 5 a month.
    assert_eq!(best["name"], "Half", "{answer:#}");
    assert_eq!(best["your_points"], "1 of 2");
    assert_eq!(best["months"], 4.0);

    let mut disabled = mine_with_program(1, "Half");
    disabled["control_points"] = nation(1, "Half", "dm")["control_points"].clone();
    let s = world(vec![disabled], &[]);
    let answer = ask(&s, json!({"goal": "boost", "target": 0.15}));
    // It still invests, but the player gets only the part of the other: 20 points at 10.
    assert_eq!(answer["best_you_hold"]["months"], 2.0, "{answer:#}");
}

#[test]
fn small_nations_show_beside_the_quickest() {
    let mut nations: Vec<Value> = (1..=9)
        .map(|i| {
            let mut n = equator(i, &format!("Big{i}"));
            n["investment_points_month"] = json!(30.0 + i as f64);
            n["control_point_cost"] = json!(40.0);
            n
        })
        .collect();
    let mut small = equator(20, "Small");
    small["control_point_cost"] = json!(1.0);
    nations.push(small);
    // 82 months: too slow to be named for its small use.
    let mut slow = equator(23, "Slow");
    slow["investment_points_month"] = json!(1.0);
    slow["control_point_cost"] = json!(0.5);
    nations.push(slow);
    let mut never = equator(21, "Tiny");
    never["investment_points_month"] = json!(0.1);
    nations.push(never);
    let mut unread = equator(22, "Unread");
    unread["regions"] = json!(["NoMap"]);
    nations.push(unread);
    let whole = ask(
        &with_capacity(nations, 0.0, 1000.0),
        json!({"goal": "boost"}),
    );
    let answer = &whole;
    let answer = &answer["fits_capacity"];
    let best = answer["quickest"]["nations"].as_array().expect("rows");
    assert_eq!(best.len(), ROWS);
    assert_eq!(best[0]["name"], "Big9", "{answer:#}");
    let others = answer["others"]["nations"].as_array().expect("rows");
    let names: Vec<_> = others.iter().map(|n| &n["name"]).collect();
    assert_eq!(names, ["Small", "Big1", "Big2", "Big3"]);
    let answer = whole;
    assert_eq!(
        answer["left_out"],
        "Nations: 1 can do it too: pass `nation` for one of them; 1 need more than 120 months; 1 are left out because something is not known."
    );
    assert!(
        answer["question"]
            .as_str()
            .is_some_and(|q| q.contains("only the default"))
    );
}

/// Without `federations` the player's part is not known, so no time may be given.
#[test]
fn a_file_of_an_older_mod_gives_no_time_for_boost_or_money() {
    let mut s = world(vec![mine_with_program(1, "Mine")], &[]);
    s.federations = None;
    for goal in ["boost", "money"] {
        let one = ask(&s, json!({"goal": goal, "nation": "Mine"}));
        assert!(one["nation"].get("months").is_none(), "{one:#}");
        assert!(
            one["not_known"].to_string().contains("federation"),
            "{one:#}"
        );
        let all = ask(&s, json!({"goal": goal}));
        assert_eq!(all["nations"], "not known", "{all:#}");
        assert_eq!(all["best_you_hold"], "not known");
        assert!(all.get("left_out").is_none(), "{all:#}");
        assert!(!all.to_string().contains("can do it"), "{all:#}");
        assert!(
            all["not_known"].to_string().contains("federation"),
            "{all:#}"
        );
    }
}

/// A nation with many people and good schools, its numbers set so that the rule gives the exported research.
fn school(id: i64) -> Value {
    let mut n = nation(id, "School", "mm");
    n["control_points"][0]["type"] = json!("MassMedia");
    for (field, value) in [
        ("population", 20e6),
        ("per_capita_gdp", 15_000.0),
        ("education", 8.0),
        ("democracy", 1.0),
        ("cohesion", 6.0),
        ("unrest", 2.0),
        ("investment_points_month", 10.0),
    ] {
        n[field] = json!(value);
    }
    // (20 x 1 x 8 x 8 x 0.0075 + 2 + 8 + 0.5) x 1.15 x 0.96.
    n["research_month"] = json!((9.6 + 10.5) * 1.15 * 0.96);
    n
}

#[test]
fn research_follows_the_rule_of_the_game() {
    let s = world(vec![school(1)], &[]);
    let answer = ask(
        &s,
        json!({"goal": "research", "nation": "School", "months": 1}),
    );
    let row = &answer["nation"];
    // Cohesion: 1.25 for 1.15. Unrest: 1 for 0.96.
    let now = 20.1 * 1.15 * 0.96;
    let other = &row["other_ways_add_for_you"];
    assert_eq!(
        other["cohesion_at_5"],
        round2(now * (1.25 / 1.15 - 1.0)),
        "{answer:#}"
    );
    assert_eq!(other["unrest_at_0"], round2(now * (1.0 / 0.96 - 1.0)));
    // One completion: 0.005 x 0.4^-0.35 x 8.5/8 of education.
    let first = 0.005 * 0.4f64.powf(-0.35) * 8.5 / 8.0;
    let more = (20.0 * 0.0075 * ((8.0 + first).powi(2) - 64.0) + first) * 1.15 * 0.96;
    assert_eq!(
        row["each_completion"]["the_first_adds_for_you"],
        round4(more)
    );
    let ten = row["adds_for_you"].as_f64().expect("a number");
    assert!(ten > 9.8 * more && ten < 10.2 * more, "{ten}");

    // Cohesion of 4 is as far from 5 as 6 is.
    let mut low = school(1);
    low["cohesion"] = json!(4.0);
    let far = json!({"goal": "research", "nation": "School", "target": 9000});
    let far = ask(&s, far)["nation"].clone();
    assert_eq!(far["months"], "more than 120", "{far:#}");
    assert!(far["adds_for_you_in_120_months"].is_number());
    let all = ask(&s, json!({"goal": "research", "target": 9000}));
    assert_eq!(all["left_out"], "Nations: 1 need more than 120 months.");
    let given = json!({"goal": "research", "nation": "School", "months": 1});
    let low = ask(&world(vec![low], &[]), given);
    assert_eq!(low["nation"]["other_ways_add_for_you"], *other);

    // The time to the same gain.
    let target = json!({"goal": "research", "nation": "School", "target": ten - 1e-4});
    assert_eq!(ask(&s, target)["nation"]["months"], 1.0);
}

#[test]
fn research_that_does_not_follow_the_rule_gives_no_time() {
    let mut n = school(1);
    n["research_month"] = json!(5.0);
    let s = world(vec![n], &[]);
    let answer = ask(&s, json!({"goal": "research", "nation": "School"}));
    assert!(answer["nation"].get("months").is_none(), "{answer:#}");
    assert!(answer["not_known"].to_string().contains("known rule"));
}

#[test]
fn an_army_needs_a_military_first() {
    let mut n = nation(1, "Peace", "--");
    n["military_tech"] = Value::Null;
    n["armies"] = json!(0);
    n["navies_max"] = json!(0);
    n["investment_points_month"] = json!(10.0);
    let s = world(vec![n], &[]);
    let answer = ask(&s, json!({"goal": "military", "nation": "Peace"}));
    let row = &answer["nation"];
    // 40 for the military and 60 for the army.
    assert_eq!(row["months"], 10.0, "{answer:#}");
    assert_eq!(row["first"]["priority"], "Found Military");
    assert_eq!(row["military_tech"], "no military");
    let rules = answer["assumes"].to_string();
    assert!(
        rules.contains("no coast, no military or too few"),
        "{rules}"
    );
}

#[test]
fn a_military_that_is_not_known_is_not_called_none() {
    let mut n = nation(1, "Quiet", "--");
    n["military_tech"] = Value::Null;
    n["unknown"] = json!(["military_tech"]);
    let s = world(vec![n], &[]);
    let answer = ask(&s, json!({"goal": "military", "nation": "Quiet"}));
    assert_eq!(answer["nation"]["military_tech"], "not known", "{answer:#}");
}

#[test]
fn a_small_gain_of_boost_from_one_point_is_not_zero() {
    let mut n = nation(1, "Small", "mr");
    n["boost_month"] = json!(0.004);
    let s = world(vec![n], &[]);
    let answer = ask(&s, json!({"goal": "boost"}));
    let row = &answer["one_more_point"]["nations"][0];
    assert_eq!(row["adds_month"], 0.002, "{answer:#}");
}

#[test]
fn latitudes_that_cannot_be_read_are_the_reason_that_is_given() {
    let folder = tempfile::tempdir().expect("a folder");
    let config = "TIGlobalConfig.json";
    let fixtures =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/Templates");
    std::fs::copy(fixtures.join(config), folder.path().join(config)).expect("a copy");
    let priorities = Priorities::read(folder.path());
    let mut n = equator(1, "Congo");
    n["space_program"] = json!(true);
    let s = world(vec![n], &[]);
    for given in [
        json!({"goal": "boost", "nation": "Congo"}),
        json!({"goal": "boost"}),
    ] {
        let given = given.as_object().expect("an object");
        let answer = nation_potential(&s, given, &priorities).expect("an answer");
        assert!(
            answer["not_known"]
                .to_string()
                .contains("TIMapRegionTemplate.json"),
            "{answer:#}"
        );
    }
    let given = json!({"goal": "money"});
    let answer = nation_potential(&s, given.as_object().expect("an object"), &priorities);
    let answer = answer.expect("an answer").to_string();
    assert!(!answer.contains("TIMapRegionTemplate"), "{answer}");
}

#[test]
fn a_navy_shows_only_where_there_is_room_for_one() {
    let mut n = nation(1, "Coast", "--");
    n["investment_points_month"] = json!(10.0);
    n["priority_progress"] = json!({"Build Navy": 30.0});
    let navy = |now: i64, most: i64| {
        let mut n = n.clone();
        n["navies"] = json!(now);
        n["navies_max"] = json!(most);
        let s = world(vec![n], &[]);
        ask(&s, json!({"goal": "military", "nation": "Coast"}))["nation"]["one_more_navy"].clone()
    };
    assert_eq!(navy(1, 2)["investment_points"], 70.0);
    assert_eq!(navy(1, 2)["months"], 7.0);
    assert!(navy(2, 2).is_null());
}

#[test]
fn only_the_executive_commands_an_army() {
    let mut n = nation(1, "Held", "mr");
    n["investment_points_month"] = json!(10.0);
    let s = world(vec![n], &[]);
    let answer = ask(&s, json!({"goal": "military"}));
    assert!(answer["best_you_hold"].is_string(), "{answer:#}");
}

#[test]
fn unclear_arguments_are_refused() {
    let s = world(vec![equator(1, "Congo")], &[]);
    for (given, part) in [
        (json!({}), "`goal` must be one of"),
        (json!({"goal": "science"}), "`goal` must be one of"),
        (
            json!({"goal": "boost", "target": 1, "months": 2}),
            "not both",
        ),
        (json!({"goal": "boost", "target": 0}), "more than 0"),
        (json!({"goal": "boost", "target": 1e9}), "up to 10000"),
        (json!({"goal": "boost", "months": 121}), "up to 120"),
        (json!({"goal": "boost", "nation": "Atlantis"}), "Atlantis"),
        (json!({"goal": "boost", "nations": 1}), "takes no `nations`"),
    ] {
        let given = given.as_object().expect("an object");
        let error = nation_potential(&s, given, &rules()).expect_err("refused");
        assert!(error.contains(part), "{error}");
    }
}

/// The player uses `used` of `capacity`.
fn with_capacity(nations: Vec<Value>, used: f64, capacity: f64) -> Snapshot {
    let mut s = world(nations, &[]);
    let me = s.player_faction.id;
    let me = s
        .factions
        .iter_mut()
        .find(|f| f.id == me)
        .expect("the player");
    me.control_point_use = Some(used);
    me.control_point_capacity = Some(capacity);
    s
}

/// The USA led the table with 211 points of capacity that the player did not have.
#[test]
fn nations_above_the_capacity_stand_apart_with_their_price() {
    let priced = |id: i64, name: &str, points: &str, cost: f64| {
        let mut n = equator(id, name);
        n["control_points"] = nation(id, name, points)["control_points"].clone();
        n["control_point_cost"] = json!(cost);
        n
    };
    let mut large = priced(1, "Large", "--", 50.0);
    large["investment_points_month"] = json!(30.0);
    let nations = vec![
        large,
        priced(2, "Small", "--", 5.0),
        priced(3, "Half", "m-", 15.0),
    ];
    let s = with_capacity(nations.clone(), 85.0, 100.0);
    let answer = ask(&s, json!({"goal": "boost"}));
    assert_eq!(answer["control_point_budget"]["free"], 15.0, "{answer:#}");
    let names = |group: &str| {
        let rows = answer[group]["quickest"]["nations"]
            .as_array()
            .expect("rows");
        rows.iter().map(|r| r["name"].clone()).collect::<Vec<_>>()
    };
    // Equally quick, so by capacity: 10, and 15 for the one point of Half that is not the
    // player's.
    assert_eq!(names("fits_capacity"), ["Small", "Half"]);
    assert_eq!(names("needs_more_capacity"), ["Large"]);
    let large = &answer["needs_more_capacity"]["quickest"]["nations"][0];
    assert_eq!(large["capacity_still_needed"], 100.0);
    // (185 - 100) squared, a year.
    assert_eq!(large["extra_influence_lost_a_month"], 602.08);
    assert!(answer["influence_income_month"].is_number());

    let one = ask(&s, json!({"goal": "boost", "nation": "Large"}));
    assert_eq!(
        one["nation"]["extra_influence_lost_a_month"], 602.08,
        "{one:#}"
    );
    assert!(one["nation"]["capacity_warning"].is_string());
    let one = ask(&s, json!({"goal": "boost", "nation": "Small"}));
    assert_eq!(one["nation"]["extra_influence_lost_a_month"], 0.0);
    assert!(one["nation"].get("capacity_warning").is_none());

    // Above it already: only the more counts. 105 to 120.
    let s = with_capacity(nations, 105.0, 100.0);
    let one = ask(&s, json!({"goal": "boost", "nation": "Half"}));
    assert_eq!(
        one["nation"]["extra_influence_lost_a_month"], 31.25,
        "{one:#}"
    );
}

#[test]
fn without_a_known_capacity_no_nation_is_said_to_fit() {
    let mut s = with_capacity(vec![equator(1, "Congo")], 0.0, 0.0);
    let me = s.player_faction.id;
    let me = s
        .factions
        .iter_mut()
        .find(|f| f.id == me)
        .expect("the player");
    me.control_point_capacity = None;
    let answer = ask(&s, json!({"goal": "boost"}));
    assert!(answer.get("fits_capacity").is_none(), "{answer:#}");
    let rows = &answer["capacity_not_known"]["quickest"]["nations"];
    assert_eq!(rows[0]["extra_influence_lost_a_month"], "not known");
}

#[test]
fn missing_progress_is_not_known_and_not_zero() {
    let mut n = mine_with_program(1, "Mine");
    n.as_object_mut()
        .expect("a record")
        .remove("priority_progress");
    let s = world(vec![n], &[]);
    let answer = ask(&s, json!({"goal": "boost", "nation": "Mine"}));
    assert_eq!(
        answer["nation"]["each_completion"]["already_gathered"], "not known",
        "{answer:#}"
    );
    assert!(
        answer["not_known"]
            .to_string()
            .contains("already gathered for Boost")
    );

    let mut n = equator(1, "Congo");
    n.as_object_mut()
        .expect("a record")
        .remove("priority_progress");
    let s = world(vec![n], &[]);
    let answer = ask(&s, json!({"goal": "boost", "nation": "Congo"}));
    assert!(
        answer["not_known"]
            .to_string()
            .contains("Found Space Program"),
        "{answer:#}"
    );
    let table = ask(&s, json!({"goal": "boost"}));
    assert!(
        table["not_known"].to_string().contains("already gathered"),
        "{table:#}"
    );
}

/// Boost is not open yet, so only the program has a price.
#[test]
fn the_direct_price_of_a_space_program_is_named() {
    let mut n = equator(1, "Congo");
    n["direct_investment"] = json!([
        {"priority": "Found Space Program", "cost": {"Money": 30.0}, "can_buy": 90},
    ]);
    let s = world(vec![n.clone()], &[]);
    let answer = ask(&s, json!({"goal": "boost", "nation": "Congo", "target": 1}));
    let direct = &answer["nation"]["the_same_by_direct_investment"];
    let program = json!({"priority": "Found Space Program", "investment_points": 50.0,
        "price_at_todays_prices": {"Money": 1500.0}});
    assert_eq!(direct["first"], program, "{answer:#}");
    let then = direct["then"].as_str().expect("a text");
    assert!(
        then.contains("Boost") && then.contains("no price yet"),
        "{then}"
    );

    n["direct_investment"][0]["cost"] = json!({"Money": 10.0});
    let boost = json!({"priority": "Boost", "cost": {"Money": 100.0}, "can_buy": 90});
    n["direct_investment"]
        .as_array_mut()
        .expect("a list")
        .push(boost);
    let s = world(vec![n], &[]);
    let answer = ask(&s, json!({"goal": "boost", "nation": "Congo", "target": 1}));
    let direct = &answer["nation"]["the_same_by_direct_investment"];
    assert_eq!(direct["first"]["price_at_todays_prices"]["Money"], 500.0);
    assert_eq!(
        direct["price_at_todays_prices"]["Money"], 6500.0,
        "{answer:#}"
    );
}

#[test]
fn a_nation_held_whole_needs_no_capacity_but_a_disabled_point_does() {
    let mut n = mine_with_program(1, "Mine");
    n["control_point_cost"] = json!(10.0);
    let s = with_capacity(vec![n.clone()], 110.0, 100.0);
    let answer = ask(&s, json!({"goal": "boost"}));
    let row = &answer["fits_capacity"]["quickest"]["nations"][0];
    assert_eq!(row["capacity_still_needed"], 0.0, "{answer:#}");

    n["control_points"][0]["benefits_disabled"] = json!(true);
    let s = with_capacity(vec![n], 100.0, 100.0);
    let answer = ask(&s, json!({"goal": "boost"}));
    let row = &answer["needs_more_capacity"]["quickest"]["nations"][0];
    assert_eq!(row["capacity_still_needed"], 10.0, "{answer:#}");
}

#[test]
fn a_nation_that_fits_only_until_disabled_points_recover_does_not_fit() {
    let mut held = mine_with_program(1, "Held");
    held["control_point_cost"] = json!(10.0);
    held["control_points"][0]["benefits_disabled"] = json!(true);
    let mut free = equator(2, "Free");
    free["control_point_cost"] = json!(5.0);
    // 85 and 10 for Free is 95, and 105 once the point of Held recovers.
    let s = with_capacity(vec![held.clone(), free.clone()], 85.0, 100.0);
    let answer = ask(&s, json!({"goal": "boost"}));
    let row = |answer: &Value, group: &str, name: &str| {
        let rows = answer[group]["quickest"]["nations"].as_array().cloned();
        let rows = rows.unwrap_or_default();
        rows.into_iter().find(|n| n["name"] == name)
    };
    let shown = row(&answer, "needs_more_capacity", "Free").expect("a row");
    let note = shown["capacity_note"].as_str().expect("a note");
    assert!(note.contains("only until"), "{note}");
    // Its own point counts once: 85 and 10.
    assert!(
        row(&answer, "fits_capacity", "Held").is_some(),
        "{answer:#}"
    );
    let one = ask(&s, json!({"goal": "boost", "nation": "Free"}));
    assert!(one["nation"]["capacity_note"].is_string());
    assert!(one["nation"].get("capacity_warning").is_none(), "{one:#}");

    let s = with_capacity(vec![held, free], 80.0, 100.0);
    let answer = ask(&s, json!({"goal": "boost"}));
    let shown = row(&answer, "fits_capacity", "Free").expect("a row");
    assert!(shown.get("capacity_note").is_none());
}

#[test]
fn it_is_said_which_nations_that_fit_are_held_and_if_no_other_fits() {
    let mut mine = mine_with_program(1, "Mine");
    mine["control_point_cost"] = json!(10.0);
    let mut free = equator(2, "Free");
    free["control_point_cost"] = json!(5.0);
    let note = |nations: Vec<Value>, used: f64| {
        let answer = ask(
            &with_capacity(nations, used, 100.0),
            json!({"goal": "boost"}),
        );
        let group = &answer["fits_capacity"];
        group["note"]
            .as_str()
            .or(group.as_str())
            .map(str::to_string)
    };
    let (held, none) = ("are already the player's", "No other nation");
    let both = note(vec![mine.clone(), free.clone()], 50.0).expect("a note");
    assert!(both.contains(held) && !both.contains(none), "{both}");
    let only_mine = note(vec![mine, free.clone()], 100.0).expect("a note");
    assert!(
        only_mine.contains(held) && only_mine.contains(none),
        "{only_mine}"
    );
    let nothing = note(vec![free.clone()], 100.0).expect("a text");
    assert!(
        nothing.contains("No nation") && !nothing.contains(held),
        "{nothing}"
    );
    assert_eq!(note(vec![free], 50.0), None);
}

/// Six free points, 8.05 Boost and 35 capacity each, as the United States.
fn producer(id: i64, name: &str) -> Value {
    let mut n = nation(id, name, "------");
    n["space_program"] = json!(true);
    n["boost_per_completion"] = json!(0.03);
    n["investment_points_month"] = json!(10.0);
    n["boost_month"] = json!(8.05);
    n["control_point_cost"] = json!(35.0);
    n
}

#[test]
fn what_taking_the_points_gives_at_once_counts_towards_the_target() {
    let s = with_capacity(vec![producer(1, "Large")], 120.0, 100.0);
    let ask_it = |given: Value| {
        let mut all = json!({"goal": "boost", "nation": "Large"});
        for (name, value) in given.as_object().expect("an object") {
            all[name] = value.clone();
        }
        ask(&s, all)["nation"].clone()
    };
    let row = ask_it(json!({"target": 1}));
    assert_eq!(row["taking_all_points_adds_at_once"], 8.05, "{row:#}");
    assert_eq!(row["investment_points"], 0.0);
    assert_eq!(row["months"], 0.0);
    assert!(row.get("the_same_by_direct_investment").is_none());
    // 0.06 more: two completions of 2 points each.
    let row = ask_it(json!({"target": 8.11}));
    assert_eq!(row["investment_points"], 4.0, "{row:#}");
    assert_eq!(ask_it(json!({"months": 0.4}))["adds_for_you"], 8.11);
}

#[test]
fn a_new_program_is_not_needed_if_the_points_alone_are_enough() {
    let mut n = equator(1, "Congo");
    n["boost_month"] = json!(2.0);
    let s = world(vec![n], &[]);
    let row = ask(&s, json!({"goal": "boost", "nation": "Congo", "target": 1}));
    assert_eq!(row["nation"]["investment_points"], 0.0, "{row:#}");
    assert_eq!(
        ask(&s, json!({"goal": "boost", "nation": "Congo", "months": 1}))["nation"]["adds_for_you"],
        2.0
    );
}

#[test]
fn of_nations_that_give_enough_at_once_the_cheapest_leads() {
    let mut small = producer(2, "Small");
    small["control_point_cost"] = json!(5.0);
    small["boost_month"] = json!(1.5);
    let mut mine = mine_with_program(3, "Mine");
    mine["boost_month"] = json!(9.0);
    let nations = vec![producer(1, "Large"), small, mine];
    let s = with_capacity(nations, 100.0, 100.0);
    let answer = ask(&s, json!({"goal": "boost", "target": 1}));
    let quickest = &answer["needs_more_capacity"]["quickest"];
    assert_eq!(quickest["nations"][0]["name"], "Small", "{answer:#}");
    assert_eq!(quickest["nations"][1]["name"], "Large");
    let rule = quickest["sorted_by"].as_str().expect("a rule");
    assert!(rule.contains("capacity_still_needed"), "{rule}");

    // The large one gives the most for one point, and its price stands beside it.
    let one = &answer["one_more_point"];
    assert_eq!(one["sorted_by"], "adds_month, the most first");
    assert_eq!(
        one["nations"][0],
        json!({"name": "Large", "adds_month": 1.3417, "capacity_use": 35.0,
            "extra_influence_lost_a_month": 102.08}),
        "{answer:#}"
    );
    assert_eq!(one["nations"][1]["name"], "Small");
    // No more point in what is held whole.
    assert_eq!(one["nations"].as_array().map(Vec::len), Some(2));
}

#[test]
fn money_and_research_count_what_the_points_give_at_once_too() {
    let mut n = producer(1, "Large");
    n["funding_month"] = json!(60.0);
    let s = world(vec![n], &[]);
    let answer = ask(&s, json!({"goal": "money", "nation": "Large"}));
    assert_eq!(answer["nation"]["months"], 0.0, "{answer:#}");
    let mut free = school(1);
    free["control_points"] = nation(1, "School", "m-")["control_points"].clone();
    let s = world(vec![free], &[]);
    let answer = ask(
        &s,
        json!({"goal": "research", "nation": "School", "target": 5}),
    );
    // Half of 22.19.
    assert_eq!(
        answer["nation"]["taking_all_points_adds_at_once"], 11.0952,
        "{answer:#}"
    );
    assert_eq!(answer["nation"]["months"], 0.0);
    let answer = ask(&s, json!({"goal": "military"}));
    assert!(answer.get("one_more_point").is_none());
}

#[test]
fn if_what_the_points_give_is_not_known_it_is_said() {
    let mut n = producer(1, "Large");
    n["unknown"] = json!(["boost_month"]);
    let s = world(vec![n], &[]);
    let answer = ask(&s, json!({"goal": "boost", "nation": "Large"}));
    assert_eq!(
        answer["nation"]["taking_all_points_adds_at_once"], "not known",
        "{answer:#}"
    );
    assert!(answer["not_known"].to_string().contains("at once"));
}

/// A nation held whole, with two of three points disabled.
#[test]
fn what_returns_with_disabled_points_is_no_gain_from_taking_points() {
    let bank = |points: &str| {
        let mut n = nation(1, "Bank", points);
        n["funding_month"] = json!(12.0);
        n["funding_limit_month"] = json!(100.0);
        n["investment_points_month"] = json!(2.0);
        n
    };
    let one = |points: &str| {
        let s = world(vec![bank(points)], &[]);
        ask(&s, json!({"goal": "money", "nation": "Bank", "target": 3}))["nation"].clone()
    };
    let returns = "returns_when_your_disabled_points_recover";
    let held = one("mdd");
    assert_eq!(held["taking_all_points_adds_at_once"], 0.0, "{held:#}");
    assert_eq!(held[returns], 8.0);
    assert!(
        held["months"].as_f64().is_some_and(|months| months > 0.0),
        "{held:#}"
    );

    // Only the free one is a gain.
    let part = one("md-");
    assert_eq!(part["taking_all_points_adds_at_once"], 4.0, "{part:#}");
    assert_eq!(part[returns], 4.0);
    assert!(one("mm-").get(returns).is_none());

    // The table says it too.
    let s = with_capacity(vec![bank("mdd")], 10.0, 1000.0);
    let answer = ask(&s, json!({"goal": "money", "target": 3}));
    let row = &answer["fits_capacity"]["quickest"]["nations"][0];
    assert_eq!(row[returns], 8.0, "{answer:#}");
    assert_eq!(row["taking_all_points_adds_at_once"], 0.0);
}

#[test]
fn the_list_for_one_more_point_has_the_price_after_a_recovery_too() {
    let mut held = mine_with_program(2, "Held");
    held["control_point_cost"] = json!(10.0);
    held["control_points"][0]["benefits_disabled"] = json!(true);
    let s = with_capacity(vec![producer(1, "Large"), held], 100.0, 100.0);
    let answer = ask(&s, json!({"goal": "boost"}));
    let row = &answer["one_more_point"]["nations"][0];
    assert_eq!(row["extra_influence_lost_a_month"], 102.08, "{answer:#}");
    // 110 to 145: (2025 - 100) / 12.
    assert_eq!(
        row["extra_influence_lost_a_month_once_your_disabled_points_recover"],
        160.42
    );
}

#[test]
fn rows_have_their_field_names_once() {
    let mut held = equator(2, "Held");
    held["control_points"] = nation(2, "Held", "m-")["control_points"].clone();
    let s = with_capacity(vec![equator(1, "Congo"), held], 0.0, 1000.0);
    let answer = ask_raw(&s, json!({"goal": "boost"}));
    let columns = answer["fits_capacity"]["quickest"]["columns"].as_array();
    let columns = columns.expect("names with their table");
    assert_eq!(columns[..2], ["name", "months"]);
    assert_eq!(answer.get("columns"), None);
    let rows = answer["fits_capacity"]["quickest"]["nations"].as_array();
    for row in rows.expect("rows") {
        assert_eq!(row.as_array().map(Vec::len), Some(columns.len()), "{row}");
    }
    let text = answer["fits_capacity"].to_string();
    assert!(text.contains("nobody 1, you 1"), "{text}");
}

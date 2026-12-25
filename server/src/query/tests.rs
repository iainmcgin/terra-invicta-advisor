use super::records::{Kind, kind};
use super::*;

const SAMPLE: &str = include_str!("../../../contract/samples/snapshot.json");

fn sample() -> Value {
    serde_json::from_str(SAMPLE).expect("the sample is JSON")
}

fn templates() -> Templates {
    Templates {
        dir: concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/Templates").into(),
    }
}

fn run_on(snapshot: Value, call: Value) -> Result<Value, String> {
    let snapshot: Snapshot = serde_json::from_value(snapshot).expect("a snapshot");
    query(
        &templates(),
        &snapshot,
        call.as_object().expect("arguments"),
    )
}

fn answer(call: Value) -> Value {
    run_on(sample(), call).expect("an answer")
}

fn error(call: Value) -> String {
    run_on(sample(), call).expect_err("a refusal")
}

fn names(answer: &Value) -> Vec<&str> {
    let rows = answer["rows"].as_array().expect("rows");
    rows.iter().map(name).collect()
}

/// One condition on one table.
fn matching(table: &str, field: &str, op: &str, value: Value) -> Value {
    answer(json!({
        "table": table,
        "where": [{"field": field, "op": op, "value": value}],
    }))
}

fn notes(answer: &Value) -> String {
    answer["notes"].to_string()
}

/// A snapshot with `count` copies of South Korea, whose unrest is their number.
fn many_nations(count: usize) -> Value {
    let mut v = sample();
    let nations = (0..count).map(|i| {
        let mut nation = v["nations"][1].clone();
        nation["id"] = json!(9000 + i);
        nation["name"] = json!(format!("Nation {i:03}"));
        nation["unrest"] = json!(i);
        nation
    });
    v["nations"] = nations.collect();
    v
}

#[test]
fn nations_where_i_hold_a_point_are_sorted_and_show_only_what_was_asked() {
    let answer = answer(json!({
        "table": "nations",
        "where": [{"field": "my_control_points", "op": ">=", "value": 1}],
        "sort": {"field": "unrest", "descending": true},
        "fields": ["unrest", "executive_faction"],
    }));
    assert_eq!(
        answer["rows"],
        json!([{"name": "South Korea", "id": 5002, "unrest": 1.5,
            "executive_faction": "The Resistance"}])
    );
    assert_eq!(answer["matched"], 1);
    assert_eq!(answer["query"]["where"], json!(["my_control_points >= 1"]));
    assert_eq!(answer["query"]["sort"], "unrest, highest first");
}

#[test]
fn without_fields_a_row_shows_what_the_call_used() {
    let answer = answer(json!({
        "table": "nations",
        "where": [{"field": "armies", "op": ">", "value": 0}],
        "sort": {"field": "gdp", "descending": false},
    }));
    assert_eq!(
        answer["rows"][0],
        json!({"name": "North Korea", "id": 5003, "armies": 4, "gdp": 40_000_000_000_i64})
    );
}

#[test]
fn control_points_are_counted_for_all_nobody_me_and_a_faction() {
    let answer = answer(json!({
        "table": "nations",
        "where": [{"field": "name", "op": "=", "value": "south korea"}],
        "fields": ["control_point_count", "free_control_points", "my_control_points",
            "control_points_held.humanity", "gdp_per_control_point", "control_points"],
    }));
    let row = &answer["rows"][0];
    assert_eq!(row["control_point_count"], 3);
    assert_eq!(row["free_control_points"], 1);
    assert_eq!(row["my_control_points"], 2);
    assert_eq!(row["control_points_held.Humanity First"], 0);
    assert_eq!(row["gdp_per_control_point"], 833_333_000_000_i64);
    assert_eq!(
        row["control_points"],
        json!([
            "MassMedia: The Resistance",
            "Executive: The Resistance, defended until 2027-09-14",
            "Corporations: free"
        ])
    );
}

#[test]
fn a_disabled_control_point_says_when_it_recovers_if_that_is_known() {
    let mut v = sample();
    let point = &mut v["nations"][1]["control_points"][0];
    point["benefits_disabled"] = json!(true);
    let call = json!({"table": "nations", "fields": ["control_points"], "where": [
        {"field": "control_points", "op": "contains", "value": "disabled"}]});
    let points = |v: Value| {
        run_on(v, call.clone()).expect("an answer")["rows"][0]["control_points"][0].clone()
    };
    assert_eq!(
        points(v.clone()),
        "MassMedia: The Resistance, benefits disabled"
    );
    v["nations"][1]["control_points"][0]["disabled_until"] = json!("2027-04-14");
    assert_eq!(
        points(v),
        "MassMedia: The Resistance, benefits disabled until 2027-04-14"
    );
}

#[test]
fn fleets_are_sorted_by_arrival() {
    let mut v = sample();
    let mut later = v["fleets"][0].clone();
    later["id"] = json!(8009);
    later["name"] = json!("Slow Fleet");
    later["arrival"] = json!("2028-01-02");
    v["fleets"].as_array_mut().expect("fleets").insert(0, later);
    let call = json!({"table": "fleets", "sort": {"field": "arrival", "descending": false}});
    let answer = run_on(v, call).expect("an answer");
    assert_eq!(names(&answer), ["First Survey Fleet", "Slow Fleet"]);
    assert_eq!(answer["rows"][0]["arrival"], "2027-11-02");
    assert_eq!(
        answer["left_out"][0]["why"],
        "Matched, but not ranked or listed: `arrival` unknown."
    );
}

#[test]
fn a_docked_fleet_has_no_arrival_and_one_in_transit_may_have_an_unknown_one() {
    let ids = |v: &Value, op: &str| -> Vec<i64> {
        // As the store loads a file.
        let mut snapshot: Snapshot = serde_json::from_value(v.clone()).expect("a snapshot");
        crate::older_files::list_what_is_missing(&mut snapshot);
        let condition = match op {
            "none" => json!({"field": "arrival", "op": "=", "value": null}),
            op => json!({"field": "arrival", "op": op}),
        };
        let call = json!({"table": "fleets", "where": [condition]});
        let answer = query(&templates(), &snapshot, call.as_object().unwrap()).expect("an answer");
        let rows = answer["rows"].as_array().expect("rows").iter();
        rows.map(|row| row["id"].as_i64().unwrap()).collect()
    };
    let mut v = sample();
    v["fleets"][1]["unknown"] = json!([]);
    assert_eq!(ids(&v, "none"), [8002], "docked");
    assert_eq!(ids(&v, "is_unknown"), [0; 0]);

    // An older mod writes no arrival for the one in transit.
    v["fleets"][0].as_object_mut().unwrap().remove("arrival");
    assert_eq!(ids(&v, "none"), [8002], "docked");
    assert_eq!(ids(&v, "is_unknown"), [8001], "in transit");
}

/// "Executive: Humanity First" is the whole text of an undefended point, and
/// must still find the defended ones.
#[test]
fn a_search_for_a_control_point_finds_it_whatever_its_state() {
    let mut v = sample();
    v["nations"][0]["control_points"][0]["type"] = json!("Executive");
    v["nations"][0]["control_points"][0]["defended"] = json!(true);
    v["nations"][2]["control_points"][0]["type"] = json!("Executive");
    v["nations"][2]["control_points"][0]["faction"] = Value::Null;
    let call = json!({"table": "nations", "where": [
        {"field": "control_points", "op": "contains", "value": "Executive: free"}]});
    let answer = run_on(v, call).expect("an answer");
    assert_eq!(answer["matched"], 2, "{answer}");
}

#[test]
fn null_asks_for_none_and_is_not_the_same_as_unknown() {
    let nobody = matching("nations", "executive_faction", "=", Value::Null);
    assert_eq!(names(&nobody), ["São Tomé and Príncipe"]);
    assert_eq!(nobody["left_out"], json!([]));
    assert_eq!(nobody["rows"][0].get("unknown"), None);
    let somebody = matching("nations", "executive_faction", "!=", Value::Null);
    assert_eq!(names(&somebody), ["South Korea", "North Korea"]);

    // Amara has no mission. That of the other two is hidden.
    let idle = matching("councilors", "current_mission", "=", Value::Null);
    assert_eq!(names(&idle), ["Amara Okafor"]);
    assert_eq!(idle["left_out"][0]["count"], 2);
    assert_eq!(
        idle["left_out"][0]["names"],
        json!(["Viktor Hale", "Unknown (id -1)"])
    );
    assert!(notes(&idle).contains("2 more may match"), "{idle}");
}

#[test]
fn a_hidden_value_is_null_in_a_row_and_listed_as_unknown() {
    let answer = answer(json!({
        "table": "fleets",
        "fields": ["location", "destination"],
    }));
    let rows = &answer["rows"];
    // In transit, which is known.
    assert_eq!(rows[0]["location"], Value::Null);
    assert_eq!(rows[0].get("unknown"), None);
    assert_eq!(rows[1]["destination"], Value::Null);
    assert_eq!(rows[1]["unknown"], json!(["destination"]));
}

#[test]
fn a_condition_that_surely_fails_settles_a_row_with_unknown_values() {
    let answer = answer(json!({
        "table": "councilors",
        "where": [
            {"field": "is_mine", "op": "=", "value": true},
            {"field": "current_mission", "op": "=", "value": null},
        ],
    }));
    assert_eq!(names(&answer), ["Amara Okafor"]);
    assert_eq!(answer["left_out"], json!([]), "the others are not mine");
}

#[test]
fn a_hidden_faction_may_match_any_faction_and_its_opposite() {
    for op in ["=", "!="] {
        let answer = matching("councilors", "faction", op, json!("Humanity First"));
        assert_eq!(answer["matched"], 1, "{op}");
        assert_eq!(
            answer["left_out"][0]["names"],
            json!(["Unknown (id -1)"]),
            "{op}"
        );
    }
}

#[test]
fn unknown_values_are_not_ranked_as_zero() {
    let answer = answer(json!({
        "table": "factions",
        "sort": {"field": "resources.Money", "descending": false},
        "totals": ["resources.Money"],
    }));
    assert_eq!(names(&answer), ["The Resistance", "The Initiative"]);
    assert_eq!(answer["matched"], 4);
    assert_eq!(
        answer["left_out"][0]["names"],
        json!(["Humanity First", "The Aliens"])
    );
    let total = &answer["totals"]["resources.Money"];
    assert_eq!(total["sum"], 6650);
    assert_eq!(total["average"], 3325);
    assert_eq!(total["over"], 2);
    assert_eq!(total["unknown"], 2);
    assert!(total["note"].is_string(), "{total}");
}

#[test]
fn a_total_of_only_unknown_values_is_null() {
    let answer = answer(json!({
        "table": "factions",
        "where": [{"field": "is_alien", "op": "=", "value": true}],
        "totals": ["resources.Money", "resources.Antimatter"],
    }));
    for field in ["resources.Money", "resources.Antimatter"] {
        let total = &answer["totals"][field];
        assert_eq!(total["sum"], Value::Null, "{field}");
        assert_eq!(total["average"], Value::Null, "{field}");
        assert_eq!(total["unknown"], 1, "{field}");
    }
}

/// São Tomé has no military, which is neither 0 nor unknown.
#[test]
fn a_value_that_does_not_exist_is_not_compared_ranked_or_averaged() {
    let below = matching("nations", "military_tech", "<", json!(4));
    assert_eq!(names(&below), ["North Korea"]);
    assert_eq!(below["left_out"][0]["count"], 1);
    let why = below["left_out"][0]["why"].as_str().expect("a reason");
    assert!(why.contains("none") && !why.contains("unknown"), "{why}");

    let ranked = answer(json!({
        "table": "nations",
        "sort": {"field": "military_tech", "descending": true},
        "totals": ["military_tech"],
    }));
    assert_eq!(names(&ranked), ["South Korea", "North Korea"]);
    assert_eq!(
        ranked["left_out"][0]["names"],
        json!(["São Tomé and Príncipe"])
    );
    assert_eq!(ranked["totals"]["military_tech"]["over"], 2);
    assert_eq!(ranked["totals"]["military_tech"]["none"], 1);
    assert_eq!(ranked["totals"]["military_tech"].get("unknown"), None);
}

#[test]
fn totals_cover_all_matches_not_only_those_listed() {
    let answer = run_on(
        many_nations(30),
        json!({"table": "nations", "limit": 0, "totals": ["unrest"]}),
    )
    .expect("an answer");
    assert_eq!(answer["rows"], json!([]));
    assert_eq!(answer["matched"], 30);
    assert_eq!(answer["totals"]["unrest"]["sum"], 435);
    assert_eq!(answer["totals"]["unrest"]["over"], 30);
}

#[test]
fn a_shortened_list_says_so() {
    let sorted = json!({"field": "unrest", "descending": true});
    let short = run_on(
        many_nations(30),
        json!({"table": "nations", "sort": sorted}),
    )
    .expect("an answer");
    assert_eq!(names(&short)[..2], ["Nation 029", "Nation 028"]);
    assert_eq!(short["listed"], 10);
    assert!(notes(&short).contains("20 more matches"), "{short}");

    let fields = json!([
        "allies",
        "public_opinion",
        "control_points",
        "wars",
        "rivals"
    ]);
    for (limit, most) in [(None, 6000), (Some(300), 21_500)] {
        let mut call = json!({"table": "nations", "sort": sorted, "fields": fields});
        if let Some(limit) = limit {
            call["limit"] = json!(limit);
        }
        let mut v = many_nations(300);
        for nation in v["nations"].as_array_mut().expect("nations") {
            nation["allies"] = (0..20)
                .map(|i| json!({"id": i, "name": format!("Ally number {i}")}))
                .collect();
        }
        let long = run_on(v, call).expect("an answer");
        assert!(long.to_string().chars().count() < most, "limit {limit:?}");
        assert!(notes(&long).contains("cut for length"), "limit {limit:?}");
        assert_eq!(long["matched"], 300);
        assert_eq!(long["listed"], names(&long).len());
    }
}

#[test]
fn a_tie_at_the_end_of_the_list_is_reported() {
    let mut v = many_nations(12);
    for nation in v["nations"].as_array_mut().expect("nations") {
        nation["unrest"] = json!(0);
    }
    let call = json!({"table": "nations", "sort": {"field": "unrest", "descending": true}});
    let answer = run_on(v, call).expect("an answer");
    assert!(notes(&answer).contains("2 of them tie"), "{answer}");
}

#[test]
fn names_match_without_case_and_accents_and_a_list_means_any() {
    let one = matching("nations", "name", "=", json!("SAO TOME AND principe"));
    assert_eq!(one["matched"], 1);
    let both = matching(
        "nations",
        "name",
        "=",
        json!(["south korea", "North Korea"]),
    );
    assert_eq!(both["matched"], 2);
    let neither = matching(
        "nations",
        "name",
        "!=",
        json!(["south korea", "North Korea"]),
    );
    assert_eq!(names(&neither), ["São Tomé and Príncipe"]);
    let part = matching("nations", "name", "contains", json!("korea"));
    assert_eq!(part["matched"], 2);
}

#[test]
fn a_value_that_no_row_has_is_pointed_out() {
    let answer = matching("nations", "name", "=", json!(["South Korea", "Korea"]));
    assert_eq!(answer["matched"], 1);
    let notes = notes(&answer);
    for part in ["Korea\\\" in `name`", "North Korea"] {
        assert!(notes.contains(part), "no {part}: {notes}");
    }
    let answer = matching("habs", "location", "contains", json!("Mars"));
    assert!(self::notes(&answer).contains("check the spelling"));
}

#[test]
fn a_faction_that_does_not_exist_is_an_error_with_the_factions() {
    let error = error(json!({
        "table": "fleets",
        "where": [{"field": "faction", "op": "=", "value": "Humanty"}],
    }));
    assert!(error.contains("Humanity First"), "{error}");
    let answer = matching("fleets", "faction.name", "=", json!("initiative"));
    assert_eq!(names(&answer), ["Initiative Guard"]);
    assert_eq!(
        answer["query"]["where"],
        json!(["faction = \"The Initiative\""])
    );
}

/// "Niger" must not find the allies of Nigeria.
#[test]
fn contains_prefers_a_whole_item_and_says_when_it_used_a_part() {
    let mut v = sample();
    v["nations"][0]["allies"] = json!([{"id": 1, "name": "Niger"}]);
    v["nations"][1]["allies"] = json!([{"id": 2, "name": "Nigeria"}]);
    let call = |value: &str| {
        json!({"table": "nations", "where": [
            {"field": "allies", "op": "contains", "value": value}]})
    };
    let whole = run_on(v.clone(), call("niger")).expect("an answer");
    assert_eq!(names(&whole), ["São Tomé and Príncipe"]);
    let part = run_on(v, call("nige")).expect("an answer");
    assert_eq!(part["matched"], 2);
    assert!(notes(&part).contains("Niger, Nigeria"), "{part}");
}

#[test]
fn a_partial_list_can_prove_that_an_item_is_there_but_not_that_it_is_missing() {
    let mut v = sample();
    v["councilors"][1]["unknown"] = json!(["traits"]);
    v["councilors"][2]["traits"] = json!([]);
    let run = |op: &str, field: &str, value: Value| {
        let condition = json!({"field": field, "op": op, "value": value});
        let call = json!({"table": "councilors", "where": [condition], "fields": ["traits"]});
        run_on(v.clone(), call).expect("an answer")
    };
    let criminal = run("contains", "traits", json!("Criminal"));
    assert_eq!(names(&criminal), ["Viktor Hale"]);
    assert_eq!(criminal["rows"][0]["unknown"], json!(["traits"]));
    let government = run("contains", "traits", json!("Government"));
    assert_eq!(government["matched"], 1);
    assert_eq!(government["left_out"][0]["count"], 2);
    let none = run("=", "traits", Value::Null);
    assert_eq!(none["matched"], 0);
    assert_eq!(none["left_out"][0]["names"], json!(["Unknown (id -1)"]));
    let count = run(">=", "traits.count", json!(0));
    assert_eq!(names(&count), ["Amara Okafor"]);
}

#[test]
fn lists_can_be_counted_and_asked_whether_they_are_empty() {
    let answer = answer(json!({
        "table": "habs",
        "sort": {"field": "modules.count", "descending": true},
    }));
    assert_eq!(answer["rows"][0]["name"], "Shackleton Base");
    assert_eq!(answer["rows"][0]["modules.count"], 3);
    let at_war = matching("nations", "wars", "!=", Value::Null);
    assert_eq!(names(&at_war), ["South Korea", "North Korea"]);
}

#[test]
fn is_unknown_tells_hidden_from_none() {
    let hidden = answer(json!({
        "table": "fleets",
        "where": [{"field": "destination", "op": "is_unknown"}],
    }));
    assert_eq!(names(&hidden), ["Initiative Guard"]);
    let in_transit = matching("fleets", "location", "is_unknown", Value::Null);
    assert_eq!(in_transit["matched"], 0);
    let known = matching(
        "councilors",
        "attributes.Loyalty",
        "is_unknown",
        json!(false),
    );
    assert_eq!(known["matched"], 0);
}

#[test]
fn a_whole_map_carries_its_hidden_keys() {
    let answer = answer(json!({"table": "councilors", "fields": ["attributes"]}));
    assert_eq!(answer["rows"][0]["attributes"]["Persuasion"], 12);
    assert_eq!(answer["rows"][0]["unknown"], json!(["attributes.Loyalty"]));
    assert_eq!(answer["rows"][2]["attributes"], Value::Null);
    assert_eq!(answer["rows"][2]["unknown"], json!(["attributes"]));
}

#[test]
fn records_that_may_be_undetected_carry_the_incomplete_note() {
    for table in ["councilors", "habs", "fleets"] {
        assert_eq!(answer(json!({"table": table}))["incomplete"], INCOMPLETE);
    }
    let councilors = answer(json!({"table": "councilors"}));
    assert!(notes(&councilors).contains("negative id is temporary"));
    assert_eq!(
        answer(json!({"table": "nations"})).get("incomplete"),
        None,
        "every nation is listed"
    );
}

#[test]
fn a_mistake_is_an_error_that_says_what_is_allowed() {
    let on = |field: &str, op: &str, value: Value| json!({"table": "nations", "where": [{"field": field, "op": op, "value": value}]});
    for (call, part) in [
        (json!({}), "`table` must be one of nations"),
        (json!({"table": "orgs"}), "councilors, habs"),
        (
            json!({"table": "nations", "filter": []}),
            "takes no `filter`",
        ),
        (
            json!({"table": "nations", "where": "gdp > 1"}),
            "[{\"field\": \"unrest\"",
        ),
        (
            json!({"table": "nations", "where": [{"feild": "gdp"}]}),
            "Each has `field`",
        ),
        (
            json!({"table": "nations", "fields": [1]}),
            "[\"gdp\", \"unrest\"]",
        ),
        (json!({"table": "nations", "limit": 1.5}), "whole number"),
        (json!({"table": "nations", "limit": "all"}), "whole number"),
        (
            json!({"table": "nations", "fields": ["unrset"]}),
            "Closest: unrest",
        ),
        (
            json!({"table": "habs", "fields": ["my_control_points"]}),
            "Fields: ",
        ),
        (json!({"table": "nations", "limit": -1}), "`limit`"),
        (
            json!({"table": "nations", "sort": {"field": "gdp"}}),
            "needs both `field` and `descending`",
        ),
        (
            json!({"table": "nations", "sort": {"field": "wars", "descending": true}}),
            "`wars.count`",
        ),
        (
            json!({"table": "nations", "totals": ["name"]}),
            "not an amount",
        ),
        (
            json!({"table": "nations", "totals": ["id"]}),
            "not an amount",
        ),
        (on("gdp", "=>", json!(1)), "`where[0].op`"),
        (on("gdp", ">", json!("much")), "must be a number"),
        (on("gdp", "contains", json!(1)), "Allowed: =, !=, <"),
        (on("gdp", ">", Value::Null), "only with = and !="),
        (on("name", ">", json!("A")), "Allowed: =, !=, contains"),
        (on("wars", "=", json!("South Korea")), "Allowed: contains"),
        (on("name", "contains", json!(" ")), "must be a text"),
        (
            on("public_opinion", ">", json!(0.3)),
            "`public_opinion.<key>`",
        ),
        (on("public_opinion.Nobody", ">", json!(0.3)), "Undecided"),
        (on("public_opinion.Undecided", ">", json!(30)), "30% is 0.3"),
        (on("control_points_held", ">", json!(1)), "needs a faction"),
        (
            json!({"table": "nations", "where": [{"field": "gdp", "op": ">"}]}),
            "needs a `value`",
        ),
    ] {
        let error = error(call.clone());
        assert!(error.contains(part), "no {part:?} for {call}: {error}");
        for term in ["variant", "sequence", "map", "usize", "expected"] {
            assert!(!error.contains(term), "{term:?} for {call}: {error}");
        }
    }
}

#[test]
fn arguments_sent_as_json_text_are_read() {
    let answer = answer(json!({
        "table": "nations",
        "where": "[{\"field\": \"gdp\", \"op\": \">\", \"value\": \"1e12\"}]",
        "fields": "[\"gdp\"]",
        "sort": null,
    }));
    assert_eq!(names(&answer), ["South Korea"]);
}

#[test]
fn every_field_the_schema_offers_can_be_asked_for() {
    for table in [
        Table::Nations,
        Table::Councilors,
        Table::Habs,
        Table::Fleets,
        Table::Factions,
    ] {
        let fields: Vec<String> = table
            .field_names()
            .into_iter()
            .map(|name| {
                let key = match name.split('.').next() {
                    Some("public_opinion") => "Undecided",
                    Some("attributes") => "Persuasion",
                    Some("priority_progress") => "Boost",
                    _ => "Money",
                };
                name.replace("<key>", key).replace("<faction>", "4001")
            })
            .collect();
        let answer = answer(json!({"table": table, "fields": fields, "limit": 100}));
        let row = answer["rows"][0].as_object().expect("a row");
        for field in fields {
            let field = field.replace("4001", "The Resistance");
            assert!(row.contains_key(&field), "{} lacks {field}", table.name());
        }
    }
}

/// `Cell` and `judge` rely on it: a `Ref` in a field of its own is a faction.
#[test]
fn every_kind_in_the_contract_is_one_that_is_handled() {
    for table in [Table::Nations, Table::Councilors, Table::Fleets] {
        for (name, property) in table.properties() {
            if kind(&property) == Kind::Faction {
                assert!(name.ends_with("faction"), "{name} is not a faction");
                assert_eq!(property["anyOf"][0]["$ref"], "#/definitions/Ref", "{name}");
            }
        }
    }
}

#[test]
fn the_ops_are_listed_in_the_order_of_the_enum() {
    for text in Op::ALL {
        let op: Op = serde_json::from_value(json!(text)).expect("an op");
        assert_eq!(op.text(), text);
    }
}

/// The game stores 32-bit numbers, so 3.3 arrives as 3.299999952.
#[test]
fn numbers_compare_and_rank_as_they_are_shown() {
    let mut v = sample();
    v["nations"][1]["military_tech"] = json!(3.299999952316284);
    v["nations"][2]["military_tech"] = json!(3.3);
    v["nations"][1]["cohesion"] = json!(4.999999046);
    v["nations"][2]["cohesion"] = json!(5.0);
    v["nations"][0]["cohesion"] = json!(5.00001);
    let on = |field: &str, op: &str, value: f64| {
        let call = json!({"table": "nations", "where": [
            {"field": field, "op": op, "value": value}]});
        run_on(v.clone(), call).expect("an answer")["matched"].clone()
    };
    for (op, matched) in [
        (">=", 2),
        ("=", 2),
        ("<=", 2),
        (">", 0),
        ("<", 0),
        ("!=", 1),
    ] {
        assert_eq!(
            on("military_tech", op, 3.3),
            matched,
            "military_tech {op} 3.3"
        );
    }
    assert_eq!(on("military_tech", ">=", 3.299999952316284), 2);
    for (op, matched) in [("<", 0), ("=", 2), (">", 1)] {
        assert_eq!(on("cohesion", op, 5.0), matched, "cohesion {op} 5");
    }

    let call = json!({"table": "nations", "limit": 2,
        "sort": {"field": "cohesion", "descending": true}});
    let ranked = run_on(v, call).expect("an answer");
    // Those shown as 5 tie, so their names decide.
    assert_eq!(names(&ranked), ["São Tomé and Príncipe", "North Korea"]);
    assert!(notes(&ranked).contains("1 of them tie"), "{ranked}");
}

#[test]
fn ids_compare_exactly_however_long() {
    let mut v = sample();
    v["nations"][0]["id"] = json!(12_345_678);
    v["nations"][1]["id"] = json!(12_345_679);
    let call = json!({"table": "nations",
        "where": {"field": "id", "op": "=", "value": 12_345_679}});
    assert_eq!(names(&run_on(v, call).expect("an answer")), ["South Korea"]);
}

#[test]
fn items_that_only_contain_an_exact_match_are_named() {
    let mut v = sample();
    v["habs"][0]["modules"] = json!(["Farm"]);
    v["habs"][1]["modules"] = json!(["Farm Complex"]);
    let call = |value: &str| {
        json!({"table": "habs", "where": [
            {"field": "modules", "op": "contains", "value": value}]})
    };
    let exact = run_on(v.clone(), call("farm")).expect("an answer");
    assert_eq!(names(&exact), ["Meridian Station"]);
    assert!(notes(&exact).contains("so not: Farm Complex."), "{exact}");
    let complete = run_on(v, call("farm complex")).expect("an answer");
    assert!(!notes(&complete).contains("so not"), "{complete}");
}

#[test]
fn a_single_value_is_a_list_of_one_and_a_limit_may_be_any_whole_number() {
    for limit in [json!("2"), json!(2.0), json!(2)] {
        let answer = answer(json!({
            "table": "nations",
            "where": {"field": "gdp", "op": ">", "value": 0},
            "fields": "unrest",
            "totals": "gdp",
            "limit": limit,
        }));
        assert_eq!(answer["listed"], 2, "{limit}");
        assert_eq!(answer["totals"]["gdp"]["over"], 3);
        assert_eq!(answer["rows"][0]["unrest"], 2);
    }
}

#[test]
fn asking_for_unknown_values_says_how_many_are_none() {
    let of = |faction: &str| {
        answer(json!({"table": "fleets", "where": [
            {"field": "location", "op": "is_unknown"},
            {"field": "faction", "op": "=", "value": faction}]}))
    };
    let mine = of("The Resistance");
    assert_eq!(mine["matched"], 0);
    assert!(
        notes(&mine).contains("not matched: 1. To find them, use = with null"),
        "{mine}"
    );
    let theirs = of("The Initiative");
    assert!(
        !notes(&theirs).contains("is none"),
        "it is in orbit: {theirs}"
    );
}

#[test]
fn a_map_with_a_hidden_key_is_partly_unknown() {
    let hidden = answer(json!({"table": "councilors",
        "where": {"field": "attributes", "op": "is_unknown"}}));
    assert_eq!(hidden["matched"], 3);
    assert_eq!(
        hidden["query"]["where"],
        json!(["attributes is unknown, at least in part"])
    );
    let known = matching("councilors", "attributes", "is_unknown", json!(false));
    assert_eq!(known["matched"], 0);
}

#[test]
fn a_temporary_id_that_is_only_left_out_is_explained_too() {
    let answer = matching("councilors", "faction", "=", json!("Humanity First"));
    assert_eq!(names(&answer), ["Viktor Hale"]);
    assert!(
        notes(&answer).contains("negative id is temporary"),
        "{answer}"
    );
}

#[test]
fn investment_points_can_be_ranked_and_are_unknown_in_a_file_of_an_older_mod() {
    let call = json!({
        "table": "nations",
        "sort": {"field": "investment_points_month", "descending": true},
    });
    let new = answer(call.clone());
    assert_eq!(names(&new)[..2], ["South Korea", "São Tomé and Príncipe"]);
    assert_eq!(new["rows"][0]["investment_points_month"], 66.12);
    assert_eq!(new["left_out"][0]["count"], 1, "{new}");

    let mut old = sample();
    for nation in old["nations"].as_array_mut().expect("a list") {
        let nation = nation.as_object_mut().expect("a nation");
        nation.remove("investment_points_month");
        nation["unknown"] = json!([]);
    }
    let old = run_on(old, call).expect("an answer");
    assert_eq!(old["left_out"][0]["count"], 3, "{old}");
}

#[test]
fn nations_can_be_ranked_by_where_unrest_goes_and_show_what_investing_costs() {
    let answer = answer(json!({
        "table": "nations",
        "fields": ["unrest_rest_value", "direct_investment_left", "direct_investment"],
        "sort": {"field": "unrest_rest_value", "descending": true},
    }));
    let row = &answer["rows"][0];
    assert_eq!(row["name"], "South Korea");
    assert_eq!(row["unrest_rest_value"], 3.4);
    assert_eq!(row["direct_investment_left"], 83);
    let prices = row["direct_investment"].to_string();
    assert!(prices.contains("11.2 Influence"), "{prices}");
    assert!(prices.contains("per point, can buy 83"), "{prices}");
    assert_eq!(answer["rows"][1]["unknown"], json!(["direct_investment"]));
}

#[test]
fn nations_can_be_chosen_by_what_a_control_point_there_uses() {
    let answer = answer(json!({
        "table": "nations",
        "where": [{"field": "control_point_cost", "op": "<", "value": 10}],
        "sort": {"field": "control_point_cost", "descending": true},
    }));
    assert_eq!(names(&answer), ["North Korea", "São Tomé and Príncipe"]);
    assert_eq!(answer["rows"][0]["control_point_cost"], 4.57);
}

#[test]
fn the_control_point_capacity_of_other_factions_is_unknown() {
    let answer = answer(json!({
        "table": "factions",
        "where": [{"field": "control_point_capacity", "op": "is_unknown"}],
        "fields": ["control_point_use"],
    }));
    assert_eq!(answer["matched"], 3, "{answer}");
}

/// An older mod does not write the field, nor name it in `unknown`.
#[test]
fn a_field_that_the_file_lacks_is_unknown_and_not_none() {
    let mut v = sample();
    for nation in v["nations"].as_array_mut().expect("nations") {
        let nation = nation.as_object_mut().expect("a nation");
        nation.remove("control_point_cost");
    }
    let call = json!({
        "table": "nations",
        "where": [{"field": "control_point_cost", "op": "is_unknown"}],
    });
    let answer = run_on(v, call).expect("an answer");
    assert_eq!(answer["matched"], 3, "{answer}");
}

/// As in `campaign_summary` and `get_resources`.
#[test]
fn a_finished_project_of_mine_is_not_current() {
    let mut v = sample();
    v["research"]["my_projects"][0]["progress"] = json!(250.0);
    v["research"]["completed_projects"] = json!(["Project_OutpostCoreModule"]);
    v["research"]["available_projects"] = json!(["Project_OutpostMiningComplex"]);
    let call = json!({
        "table": "factions",
        "where": [{"field": "is_player", "op": "=", "value": true}],
        "fields": ["current_projects", "current_projects.count"],
    });
    let row = run_on(v, call.clone()).expect("an answer")["rows"][0].clone();
    assert_eq!(
        row["current_projects"],
        json!(["Project_OutpostMiningComplex"]),
        "the paused one stays"
    );
    assert_eq!(row["current_projects.count"], 1);

    let row = &answer(call)["rows"][0];
    assert_eq!(
        row["current_projects"],
        json!(["Project_OutpostCoreModule", "Project_OutpostMiningComplex"])
    );
}

/// Lantern is finished and Kite is shown but locked. HushedBeacon is hidden.
fn with_research() -> Value {
    let mut v = sample();
    v["research"]["finished_techs"] = json!([]);
    v["research"]["techs"] = json!([]);
    v["research"]["my_projects"] = json!([]);
    v["research"]["available_projects"] = json!([]);
    v["research"]["completed_projects"] = json!(["Project_Lantern"]);
    v["research"]["visible_projects"] = json!(["Project_Kite"]);
    v
}

#[test]
fn shown_techs_and_projects_can_be_searched() {
    let research = |call: Value| run_on(with_research(), call).expect("an answer");
    let answer = research(json!({
        "table": "research",
        "where": [{"field": "type", "op": "=", "value": "project"}],
        "fields": ["status", "category", "cost", "points_left"],
        "sort": {"field": "cost", "descending": false},
    }));
    let rows = answer["rows"].as_array().expect("rows");
    assert_eq!(rows.len(), 2, "{answer}");
    assert_eq!(rows[0]["id"], "Project_Lantern");
    assert_eq!(rows[0]["name"], "Lantern");
    assert_eq!(rows[0]["status"], "completed");
    assert_eq!(rows[0]["cost"], 10);
    // None is left, which is known.
    assert_eq!(rows[0]["points_left"], Value::Null);
    assert_eq!(rows[0].get("unknown"), None);
    assert_eq!(rows[1]["id"], "Project_Kite");
    assert_eq!(rows[1]["status"], "locked");
    assert_eq!(rows[1]["points_left"], 20);
    assert!(notes(&answer).contains("base costs"), "{answer}");
    assert!(answer["incomplete"].is_string());

    let answer = research(json!({
        "table": "research",
        "where": [{"field": "type", "op": "=", "value": "tech"}],
        "limit": 100,
    }));
    assert!(names(&answer).contains(&"Clear Skies"), "{answer}");
    assert!(!notes(&answer).contains("temporary"), "{answer}");
}

#[test]
fn a_hidden_project_is_in_no_row_and_in_no_count() {
    let all = json!({"table": "research", "limit": 100, "fields": ["effects", "status"]});
    let answer = run_on(with_research(), all).expect("an answer");
    assert!(!answer.to_string().contains("Hushed"), "{answer}");
    let count = json!({
        "table": "research",
        "where": [{"field": "name", "op": "contains", "value": "Hushed"}],
    });
    let answer = run_on(with_research(), count).expect("an answer");
    assert_eq!(answer["matched"], 0);
    assert!(notes(&answer).contains("check the spelling"));
    assert_eq!(answer["searched"], rows_shown());
    assert!(!notes(&answer).contains("temporary"), "{answer}");
}

/// Every tech of the fixtures, and the two shown projects.
fn rows_shown() -> usize {
    let techs = include_str!("../../tests/fixtures/Templates/TITechTemplate.json");
    let techs: Value = serde_json::from_str(techs).expect("JSON");
    techs.as_array().expect("a list").len() + 2
}

#[test]
fn a_repeated_projects_cost_is_unknown_and_not_ranked() {
    let mut v = with_research();
    v["research"]["completed_projects"] = json!(["Project_Kite"]);
    v["research"]["available_projects"] = json!(["Project_Kite"]);
    let answer = run_on(
        v,
        json!({
            "table": "research",
            "where": [{"field": "id", "op": "=", "value": "project_kite"}],
            "fields": ["cost", "status"],
        }),
    )
    .expect("an answer");
    assert_eq!(answer["rows"][0]["status"], "available");
    assert_eq!(answer["rows"][0]["cost"], Value::Null);
    assert_eq!(answer["rows"][0]["unknown"], json!(["cost"]));
}

/// No screen of the game lists them for all habs together.
#[test]
fn habs_can_be_asked_for_what_they_build() {
    let answer = answer(json!({
        "table": "habs",
        "fields": ["name", "under_construction"],
        "where": [{"field": "under_construction.count", "op": ">", "value": 0}],
    }));
    assert_eq!(names(&answer), ["Meridian Station", "Shackleton Base"]);
    let building = answer["rows"][0]["under_construction"].to_string();
    assert!(building.contains("Solar Collector"), "{building}");
    assert!(building.contains("2027-04-02"), "{building}");
}

/// A federation is no faction, and a nation in none makes what it has.
#[test]
fn nations_are_found_by_federation_and_by_what_they_have_after_sharing() {
    let mut v = sample();
    let mut alone = v["nations"][1].clone();
    for field in [
        "federation",
        "boost_month_shared",
        "funding_month_shared",
        "boost_per_completion_low",
    ] {
        alone.as_object_mut().expect("a record").remove(field);
    }
    alone["id"] = json!(9001);
    alone["name"] = json!("Alone");
    alone["boost_month"] = json!(7.5);
    let mut barren = alone.clone();
    barren["id"] = json!(9002);
    barren["name"] = json!("Barren");
    barren["boost_month"] = json!(0.0);
    barren["space_program"] = json!(false);
    barren
        .as_object_mut()
        .expect("a record")
        .remove("boost_per_completion");
    v["nations"] = json!([v["nations"][1], alone, barren]);
    let ask = |field: &str, op: &str, value: Value| {
        let call =
            json!({"table": "nations", "where": [{"field": field, "op": op, "value": value}]});
        run_on(v.clone(), call).expect("an answer")
    };
    let found = ask("federation", "=", json!("pacific union"));
    assert_eq!(names(&found), ["South Korea"]);
    assert_eq!(found["rows"][0]["federation"], "Pacific Union", "{found:#}");
    assert_eq!(
        names(&ask("federation", "=", Value::Null)),
        ["Alone", "Barren"]
    );
    assert_eq!(names(&ask("boost_month_shared", ">", json!(5))), ["Alone"]);
    let gain = v["nations"][1]["boost_per_completion"].clone();
    assert_eq!(
        names(&ask("boost_per_completion_low", "=", gain)),
        ["Alone"]
    );
    // Without a space program there is none: that is known.
    assert_eq!(
        names(&ask("boost_per_completion", "=", Value::Null)),
        ["Barren"]
    );

    // The hidden number stays hidden under its other name.
    v["nations"][1]["unknown"] = json!(["boost_month"]);
    v["nations"][1]["boost_month"] = json!(0.0);
    let call = json!({"table": "nations", "fields": ["boost_month_shared"],
        "where": [{"field": "name", "op": "=", "value": "Alone"}]});
    let found = run_on(v.clone(), call).expect("an answer");
    let shown = &found["rows"][0]["boost_month_shared"];
    assert!(!shown.is_number(), "{found:#}");

    v.as_object_mut().expect("a snapshot").remove("federations");
    let call = json!({"table": "nations", "where": [
        {"field": "federation", "op": "=", "value": null}]});
    assert_eq!(run_on(v, call).expect("an answer")["matched"], 0);
}

#[test]
fn nations_that_can_leave_a_federation_name_those_whose_leader_can_refuse() {
    let of = |veto: bool, call: Value| {
        let mut v = sample();
        v["federations"][0]["leader_can_veto"] = json!(veto);
        let nations = v["nations"].as_array_mut().expect("a list");
        let nation = nations.iter_mut().find(|n| n["name"] == "South Korea");
        nation.expect("a nation")["can_leave_federation"] = json!(true);
        notes(&run_on(v, call).expect("an answer"))
    };
    let shown = json!({"table": "nations", "fields": ["can_leave_federation"]});
    let asked = json!({"table": "nations", "where": [
        {"field": "can_leave_federation", "op": "=", "value": true}]});
    let mut other_field = asked.clone();
    other_field["fields"] = json!(["unrest"]);
    for call in [shown.clone(), asked, other_field] {
        let text = of(true, call);
        assert!(
            text.contains("can still refuse") && text.contains("South Korea"),
            "{text}"
        );
    }
    assert!(!of(false, shown).contains("can still refuse"));
    assert!(!of(true, json!({"table": "nations"})).contains("can still refuse"));
}

#[test]
fn the_priorities_of_my_points_are_there_by_nation() {
    let call = json!({"table": "nations", "fields": ["my_priorities"],
        "where": [{"field": "my_control_points", "op": ">=", "value": 1}]});
    let row = |v: Value| run_on(v, call.clone()).expect("an answer")["rows"][0].clone();
    // Only of the player's two points, the one with the most weight first.
    assert_eq!(
        row(sample())["my_priorities"],
        json!([
            "Mission Control 3, Economy 1 (MassMedia)",
            "Boost 2, Knowledge 1 (Executive)",
        ])
    );
    let mut v = sample();
    let points = &mut v["nations"][1]["control_points"];
    points[0]["priorities"] = points[1]["priorities"].clone();
    assert_eq!(
        row(v)["my_priorities"],
        json!(["Boost 2, Knowledge 1 (MassMedia, Executive)"])
    );
    let mut v = sample();
    v["nations"][1]["control_points"][0]["priorities"] = json!({});
    assert_eq!(row(v)["my_priorities"][0], "none set (MassMedia)");

    let found = matching("nations", "my_priorities", "contains", json!("boost"));
    assert_eq!(names(&found), ["South Korea"]);
}

#[test]
fn rounding_is_mentioned_only_where_it_can_decide() {
    let ask = |op: &str| notes(&matching("nations", "gdp", op, json!(5)));
    assert!(ask("=").contains("rounded to 6 digits"));
    assert!(!ask(">").contains("rounded"));
}

#[test]
fn a_short_name_of_a_nation_finds_it_and_a_federation_is_no_nation() {
    let mut v = sample();
    v["nations"][0]["name"] = json!("United States of America");
    v["nations"][1]["name"] = json!("Belarus");
    let ask = |op: &str, value: Value| {
        run_on(
            v.clone(),
            json!({"table": "nations", "where": [{"field": "name", "op": op, "value": value}]}),
        )
    };
    for (op, value) in [
        ("=", json!("USA")),
        ("contains", json!("US")),
        ("=", json!(["usa"])),
    ] {
        let found = ask(op, value).expect("an answer");
        assert_eq!(names(&found), ["United States of America"], "{found}");
        assert!(found.to_string().contains("name "), "{found}");
    }
    for name in ["EU", "Pacific Union"] {
        let why = ask("=", json!(name)).expect_err("a refusal");
        assert!(
            why.contains("not a nation") && why.contains("`federation`"),
            "{why}"
        );
    }
}

#[test]
fn short_names_work_in_the_fields_that_hold_nations_and_federations() {
    let mut v = sample();
    v["nations"][0]["name"] = json!("United States of America");
    v["nations"][1]["allies"] = json!([{"id": 1, "name": "United States of America"}]);
    v["nations"][2]["rivals"] = json!([{"id": 1, "name": "United States of America"}]);
    v["federations"][0]["name"] = json!("European Union");
    v["nations"][1]["federation"]["name"] = json!("European Union");
    v["councilors"][0]["location"] = json!("Lusaka");
    v["councilors"][1]["location"] = json!("Washington");
    let ask = |table: &str, field: &str, op: &str, value: &str| {
        let condition = json!([{"field": field, "op": op, "value": value}]);
        run_on(v.clone(), json!({"table": table, "where": condition})).expect("an answer")
    };
    for (field, op, value, expected) in [
        ("allies", "contains", "USA", "South Korea"),
        ("rivals", "contains", "us", "North Korea"),
        ("federation", "=", "EU", "South Korea"),
        ("federation", "contains", "eu", "South Korea"),
    ] {
        let found = ask("nations", field, op, value);
        assert_eq!(names(&found), [expected], "{field}: {found}");
        assert!(!notes(&found).contains("spelling"), "{found}");
    }
    let echo = &ask("nations", "allies", "contains", "USA")["query"]["where"][0];
    assert_eq!(*echo, "allies contains \"United States of America\"");
    // Lusaka is not in it, and Washington is a place without its nation.
    let found = ask("councilors", "location", "contains", "USA");
    assert_eq!(found["matched"], 0, "{found}");
    assert!(notes(&found).contains("without its nation"), "{found}");
}

#[test]
fn a_repeated_project_has_the_least_that_it_can_cost() {
    let mut v = with_research();
    v["research"]["completed_projects"] = json!(["Project_Kite", "Project_Lantern"]);
    v["research"]["available_projects"] = json!(["Project_Kite"]);
    let answer = run_on(
        v,
        json!({"table": "research", "where": [{"field": "type", "op": "=", "value": "project"}],
            "fields": ["cost", "cost_at_least"]}),
    )
    .expect("an answer");
    let rows = answer["rows"].as_array().unwrap();
    let row = |id: &str| rows.iter().find(|row| row["id"] == id).unwrap();
    assert_eq!(row("Project_Kite")["cost"], Value::Null);
    assert_eq!(row("Project_Kite")["cost_at_least"], 40);
    assert_eq!(row("Project_Lantern")["cost_at_least"], Value::Null);
    assert!(notes(&answer).contains("each time"), "{answer}");
}

/// The description of the fields has them so.
#[test]
fn a_list_can_be_asked_for_as_the_tool_writes_it() {
    let rows = |field: &str| answer(json!({"table": "nations", "fields": [field]}))["rows"].clone();
    assert_eq!(rows("control_points[]"), rows("control_points"));
    assert_eq!(rows("control_points[].count"), rows("control_points.count"));
    let error = error(json!({"table": "nations", "fields": ["unrest[]"]}));
    assert!(error.contains("no field"), "{error}");
}

#[test]
fn free_sites_can_be_ranked_by_what_they_give() {
    let a = answer(json!({
        "table": "sites",
        "where": [{"field": "free", "op": "=", "value": true}],
        "sort": {"field": "monthly_output.Water", "descending": true},
        "fields": ["body", "outpost_boost"],
    }));
    assert_eq!(names(&a), ["Peary Crater"], "{a:#}");
    assert_eq!(a["rows"][0]["body"], "Luna");
    assert_eq!(a["rows"][0]["outpost_boost"], 5.2);
    // Those that are not surveyed may be free. The taken one is not.
    let left_out = a["left_out"].to_string();
    assert!(left_out.contains("May match: `free` unknown"), "{left_out}");
    assert!(!left_out.contains("Tycho Crater"), "{left_out}");
}

#[test]
fn a_site_has_its_base_by_name_and_hides_what_is_not_surveyed() {
    let a = answer(json!({
        "table": "sites",
        "where": [{"field": "base_owner", "op": "=", "value": "Humanity First"}],
        "fields": ["base", "free"],
    }));
    assert_eq!(a["rows"][0]["base"], "Tycho Station", "{a:#}");
    assert_eq!(a["rows"][0]["free"], false);
    let a = answer(json!({
        "table": "sites",
        "where": [{"field": "body", "op": "=", "value": "Mars"}],
        "fields": ["monthly_output.Water", "free"],
    }));
    let unknown = json!(["free", "monthly_output.Water"]);
    assert_eq!(a["rows"][0]["unknown"], unknown, "{a:#}");
    let mut old = sample();
    old["space_bodies"] = Value::Null;
    let why = run_on(old, json!({"table": "sites"})).expect_err("a refusal");
    assert!(why.contains("Not known"), "{why}");
}

/// Luna has a free site and one whose base is not known. Mars is not surveyed.
#[test]
fn a_base_that_is_not_known_is_not_called_none() {
    let mut snapshot = sample();
    let taken = &mut snapshot["space_bodies"][0]["sites"][0];
    assert_eq!(taken["site"], "Tycho Crater");
    for field in ["base", "base_owner"] {
        taken[field] = Value::Null;
    }
    taken["free"] = json!(false);
    let without = |snapshot: &Value, field: &str| {
        run_on(
            snapshot.clone(),
            json!({
                "table": "sites",
                "where": [{"field": field, "op": "=", "value": null}],
                "fields": ["base", "base_owner"],
            }),
        )
        .expect("an answer")
    };
    for field in ["base", "base_owner"] {
        let a = without(&snapshot, field);
        assert_eq!(names(&a), ["Peary Crater"], "{field}: {a:#}");
        assert_eq!(a["rows"][0].get("unknown"), None, "{a:#}");
        assert!(a["left_out"].to_string().contains("Tycho Crater"), "{a:#}");
    }
    let a = run_on(
        snapshot.clone(),
        json!({
            "table": "sites",
            "where": [{"field": "free", "op": "=", "value": false}],
            "fields": ["base", "base_owner"],
        }),
    )
    .expect("an answer");
    assert_eq!(
        a["rows"][0]["unknown"],
        json!(["base", "base_owner"]),
        "{a:#}"
    );
    // An older mod: nothing says which of them is free.
    for body in snapshot["space_bodies"].as_array_mut().unwrap() {
        for site in body["sites"].as_array_mut().unwrap() {
            site.as_object_mut().unwrap().remove("free");
        }
    }
    let a = without(&snapshot, "base");
    assert_eq!(names(&a), [""; 0], "{a:#}");
}

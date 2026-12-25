use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

use advisor_server::contract::{Log, Odds, Screen, Snapshot};
use advisor_server::store::Store;
use serde_json::{Value, json};

const SNAPSHOT_SCHEMA: &str = include_str!("../../contract/snapshot.schema.json");
const ODDS_SCHEMA: &str = include_str!("../../contract/odds.schema.json");
const SNAPSHOT: &str = include_str!("../../contract/samples/snapshot.json");
const ODDS: &str = include_str!("../../contract/samples/odds.json");
const SCREEN_SCHEMA: &str = include_str!("../../contract/screen.schema.json");
const SCREEN: &str = include_str!("../../contract/samples/screen.json");
const LOG_SCHEMA: &str = include_str!("../../contract/log.schema.json");
const LOG: &str = include_str!("../../contract/samples/log.json");

const SAMPLES: [(&str, &str); 4] = [
    (SNAPSHOT_SCHEMA, SNAPSHOT),
    (ODDS_SCHEMA, ODDS),
    (SCREEN_SCHEMA, SCREEN),
    (LOG_SCHEMA, LOG),
];

fn parse(text: &str) -> Value {
    serde_json::from_str(text).expect("valid JSON")
}

/// Every `FactionResource` a stockpile can hold. `docs/visibility.md`, "resources".
const RESOURCES: [&str; 11] = [
    "Money",
    "Influence",
    "Operations",
    "Boost",
    "Water",
    "Volatiles",
    "Metals",
    "NobleMetals",
    "Fissiles",
    "Antimatter",
    "Exotics",
];

const ATTRIBUTES: [&str; 9] = [
    "Persuasion",
    "Investigation",
    "Espionage",
    "Command",
    "Administration",
    "Science",
    "Security",
    "Loyalty",
    "ApparentLoyalty",
];

/// Objects whose keys are data rather than fields.
const MAPS: [&str; 14] = [
    "limits",
    "priority_progress",
    "resources",
    "monthly_income",
    "attributes",
    "public_opinion",
    "cost",
    "priority_bonuses",
    "research_bonuses",
    "monthly_output",
    "lowest_output",
    "highest_output",
    "priorities",
    "contributions",
];

/// Every field, in any schema, that may be null.
const NULLABLE: [(&str, &[&str]); 28] = [
    ("TradeSide", &["resources", "limits"]),
    ("OfferedItem", &["id", "data_name"]),
    (
        "Faction",
        &[
            "resources",
            "monthly_income",
            "mission_control_used",
            "mission_control_capacity",
            "control_point_capacity",
            "control_point_use",
            "current_projects",
            "completed_projects",
            "objectives",
        ],
    ),
    (
        "Nation",
        &[
            "military_tech",
            "control_point_cost",
            "research_month",
            "executive_faction",
        ],
    ),
    ("ControlPoint", &["faction"]),
    (
        "Councilor",
        &[
            "faction",
            "job",
            "location",
            "attributes",
            "traits",
            "orgs",
            "missions",
            "current_mission",
            "mission_target",
            "turned",
        ],
    ),
    ("Hab", &["faction", "modules"]),
    ("Construction", &["completion"]),
    (
        "Fleet",
        &[
            "faction",
            "location",
            "destination",
            "ship_count",
            "ship_classes",
            "delta_v_kps",
        ],
    ),
    (
        "Org",
        &[
            "councilor",
            "active",
            "cost",
            "monthly_income",
            "attributes",
            "priority_bonuses",
            "research_bonuses",
            "mining_bonus",
            "missions",
            "project",
            "requires_traits",
            "prohibits_traits",
            "requires_nation",
            "can_take",
        ],
    ),
    (
        "SpaceBody",
        &[
            "orbits",
            "survey_due",
            "can_send_probe",
            "mine_boost",
            "launches",
        ],
    ),
    ("Augmentation", &["attribute", "gains", "loses"]),
    ("Launch", &["to", "days"]),
    (
        "HabSite",
        &[
            "irradiated",
            "monthly_output",
            "lowest_output",
            "highest_output",
            "base",
            "base_owner",
        ],
    ),
    ("Tech", &["leader"]),
    ("Alien", &["threat_lights"]),
    ("Entry", &["resource"]),
    (
        "Screen",
        &[
            "paused",
            "speed",
            "waiting_for_answer",
            "screen",
            "tab",
            "own_panel",
            "detail_panel",
            "mission_phase",
            "mission_being_assigned",
        ],
    ),
    ("Shown", &["id", "data_name", "nation"]),
    ("Dialog", &["title"]),
    ("AssignedMission", &["target", "resource", "spend"]),
    ("Option", &["detail", "available"]),
    ("Log", &["kept_from"]),
    ("LogEntry", &["report", "outcome"]),
    ("MadeTrade", &["completed"]),
    ("Deal", &["treaty"]),
    ("DealItem", &["amount", "id"]),
    ("Trade", &["answer", "attitude"]),
];

/// Fields that a file of an older mod can lack. The present one writes them as null when they
/// have no value.
const OPTIONAL: [(&str, &[&str]); 2] = [
    ("Faction", &["control_point_capacity", "control_point_use"]),
    ("Nation", &["control_point_cost"]),
];

/// More of these, which the present mod leaves out when they have no value.
const ADDED: [(&str, &[&str]); 22] = [
    (
        "Snapshot",
        &[
            "campaign_id",
            "session_start_date",
            "orgs",
            "space_bodies",
            "mission_log",
            "events",
            "federations",
            "player_objectives",
            "other_orgs",
        ],
    ),
    (
        "Nation",
        &[
            "investment_points_month",
            "unrest_rest_value",
            "unrest_change_month",
            "direct_investment_limit",
            "direct_investment_left",
            "direct_investment",
            "federation",
            "can_leave_federation",
            "leave_federation_blocked_by",
            "boost_month_shared",
            "funding_month_shared",
            "funding_limit_month",
            "space_program",
            "boost_per_completion",
            "boost_per_completion_low",
            "priority_progress",
            "regions",
            "navies",
            "navies_max",
        ],
    ),
    ("PlayerObjective", &["count", "progress"]),
    ("Needed", &["or"]),
    ("HabSite", &["outpost", "free"]),
    ("OutpostPrice", &["days"]),
    (
        "ControlPoint",
        &["disabled_until", "defended_until", "priorities"],
    ),
    ("Councilor", &["xp", "augmentations"]),
    ("Hab", &["under_construction"]),
    ("Fleet", &["arrival"]),
    ("Tech", &["contributions", "my_weight", "my_share"]),
    (
        "Project",
        &[
            "my_weight",
            "my_share",
            "slot_number",
            "paused",
            "completed",
        ],
    ),
    ("Research", &["project_slots"]),
    ("ProjectSlot", &["project", "needs_pick"]),
    ("ToldEvent", &["report"]),
    ("MissionReport", &["outcome", "report"]),
    ("Chance", &["worked_out", "above_stock"]),
    ("Screen", &["choice", "trade"]),
    ("Log", &["campaign_id", "payments"]),
    ("LogEntry", &["trade"]),
    ("Faction", &["treaties", "pool_orgs"]),
    ("Trade", &["offers", "their_offer"]),
];

fn was_added(definition: &str, field: &str) -> bool {
    ADDED
        .iter()
        .chain(&OPTIONAL)
        .any(|(name, fields)| *name == definition && fields.contains(&field))
}

/// `file` without its optional fields that are null, or without all of them. A
/// missing one and a null one load alike, so a loaded file cannot tell them apart.
fn without_optional(mut file: Value, only_null: bool) -> Value {
    for (section, (_, fields)) in ["factions", "nations"].iter().zip(OPTIONAL) {
        for record in file[section].as_array_mut().into_iter().flatten() {
            let record = record.as_object_mut().expect("a record");
            for field in fields {
                if !only_null || record.get(*field) == Some(&Value::Null) {
                    record.remove(*field);
                }
            }
        }
    }
    file
}

/// The keys a map field may have.
fn map_keys(field: &str) -> Vec<&'static str> {
    match field {
        "resources" => RESOURCES.to_vec(),
        "monthly_income" => RESOURCES.into_iter().chain(["Research"]).collect(),
        "attributes" => ATTRIBUTES.to_vec(),
        _ => panic!("`{field}` has no dotted names"),
    }
}

/// The JSON pointer of every object with fixed fields in `value`.
fn object_pointers(value: &Value, pointer: String, found: &mut Vec<String>) {
    match value {
        Value::Object(fields) => {
            for (key, child) in fields {
                if !MAPS.contains(&key.as_str()) {
                    object_pointers(child, format!("{pointer}/{key}"), found);
                }
            }
            found.push(pointer);
        }
        Value::Array(items) => {
            for (index, child) in items.iter().enumerate() {
                object_pointers(child, format!("{pointer}/{index}"), found);
            }
        }
        _ => {}
    }
}

fn keys(object: &Value) -> BTreeSet<&str> {
    let fields = object.as_object().expect("an object");
    fields.keys().map(String::as_str).collect()
}

/// Every object in `sample` with the name of the definition it instantiates.
/// Panics unless the sample has at least one of each, so that a mutation test
/// over the result covers the whole schema.
fn records(schema: &str, sample: &Value) -> Vec<(String, String)> {
    let schema = parse(schema);
    let title = schema["title"].as_str().expect("a title");
    let definitions = schema["definitions"].as_object().expect("definitions");
    let shapes: Vec<(&str, BTreeSet<&str>, BTreeSet<&str>)> = definitions
        .iter()
        .map(|(name, definition)| (name.as_str(), definition))
        .chain([(title, &schema)])
        .map(|(name, definition)| {
            let all = keys(&definition["properties"]);
            let required = all.iter().filter(|field| !was_added(name, field));
            (name, required.copied().collect(), all)
        })
        .collect();

    let mut pointers = Vec::new();
    object_pointers(sample, String::new(), &mut pointers);
    let records: Vec<(String, String)> = pointers
        .into_iter()
        .map(|pointer| {
            let found = keys(sample.pointer(&pointer).expect("just walked"));
            let (name, ..) = shapes
                .iter()
                .find(|(_, required, all)| required.is_subset(&found) && found.is_subset(all))
                .unwrap_or_else(|| panic!("{pointer:?} matches no definition"));
            (name.to_string(), pointer)
        })
        .collect();
    for (name, ..) in &shapes {
        assert!(
            records.iter().any(|(found, _)| found == name),
            "the sample has no `{name}`, so it is not tested"
        );
    }
    records
}

/// For each object in each sample, validates a copy of the sample in which
/// `mutate` changed that object, and gives `check` the paths that failed.
fn for_each_record(
    mut mutate: impl FnMut(&str, &mut serde_json::Map<String, Value>) -> Vec<Value>,
    mut check: impl FnMut(&[String], &str, &str),
) {
    for (schema, sample) in SAMPLES {
        let validator = validator(schema);
        let sample = parse(sample);
        for (definition, pointer) in records(schema, &sample) {
            let mut original = sample.pointer(&pointer).expect("a record").clone();
            let fields = original.as_object_mut().expect("an object");
            for mutant in mutate(&definition, fields) {
                let mut instance = sample.clone();
                *instance.pointer_mut(&pointer).expect("a record") = mutant;
                let failed: Vec<String> = validator
                    .iter_errors(&instance)
                    .map(|e| e.instance_path().to_string())
                    .collect();
                check(&failed, &definition, &pointer);
            }
        }
    }
}

fn validator(schema: &str) -> jsonschema::Validator {
    jsonschema::options()
        .should_validate_formats(true)
        .build(&parse(schema))
        .expect("valid schema")
}

fn errors(schema: &str, instance: &Value) -> Vec<String> {
    validator(schema)
        .iter_errors(instance)
        .map(|e| format!("{}: {e}", e.instance_path()))
        .collect()
}

#[test]
fn samples_validate() {
    let none: Vec<String> = Vec::new();
    for (schema, sample) in SAMPLES {
        assert_eq!(errors(schema, &parse(sample)), none);
    }
}

#[test]
fn samples_deserialize() {
    let snapshot: Snapshot = serde_json::from_str(SNAPSHOT).expect("snapshot sample");
    assert_eq!(
        serde_json::to_value(snapshot).unwrap(),
        without_optional(parse(SNAPSHOT), true)
    );
    let odds: Odds = serde_json::from_str(ODDS).expect("odds sample");
    assert_eq!(serde_json::to_value(odds).unwrap(), parse(ODDS));
    let screen: Screen = serde_json::from_str(SCREEN).expect("screen sample");
    assert_eq!(serde_json::to_value(screen).unwrap(), parse(SCREEN));
    let log: Log = serde_json::from_str(LOG).expect("log sample");
    assert_eq!(serde_json::to_value(log).unwrap(), parse(LOG));
}

#[test]
fn a_file_of_a_mod_without_the_optional_fields_still_loads() {
    let old = without_optional(parse(SNAPSHOT), false);
    assert_eq!(errors(SNAPSHOT_SCHEMA, &old), Vec::<String>::new());
    let snapshot: Snapshot = serde_json::from_value(old.clone()).expect("an old file");
    assert_eq!(snapshot.factions[0].control_point_capacity, None);
    assert_eq!(snapshot.factions[0].control_point_use, None);
    assert_eq!(snapshot.nations[0].control_point_cost, None);
    assert_eq!(serde_json::to_value(snapshot).unwrap(), old);
}

#[test]
fn maps_iterate_in_key_order() {
    let snapshot: Snapshot = serde_json::from_str(SNAPSHOT).expect("snapshot sample");
    let _: Option<&BTreeMap<String, f64>> = snapshot.factions[0].resources.as_ref();
    let _: Option<&BTreeMap<String, f64>> = snapshot.factions[0].monthly_income.as_ref();
    let _: Option<&BTreeMap<String, f64>> = snapshot.councilors[0].attributes.as_ref();
    let _: &BTreeMap<String, f64> = &snapshot.nations[0].public_opinion;
}

#[test]
fn unknown_field_is_rejected() {
    for (schema, sample) in SAMPLES {
        let mut instance = parse(sample);
        instance["surprise"] = json!(1);
        let found = errors(schema, &instance);
        assert!(
            found.iter().any(|e| e.contains("surprise")),
            "expected `surprise` to be rejected, got {found:?}"
        );
    }
}

#[test]
fn nested_objects_reject_unknown_fields() {
    for_each_record(
        |_, fields| {
            let mut extended = fields.clone();
            extended.insert("surprise".to_string(), json!(1));
            vec![Value::Object(extended)]
        },
        |failed, definition, at| {
            assert!(
                !failed.is_empty(),
                "{definition} at {at:?} accepts an unknown field"
            )
        },
    );
}

#[test]
fn required_fields_cannot_be_removed() {
    for_each_record(
        |definition, fields| {
            fields
                .keys()
                .filter(|key| !was_added(definition, key))
                .map(|key| {
                    let mut reduced = fields.clone();
                    reduced.remove(key);
                    Value::Object(reduced)
                })
                .collect()
        },
        |failed, definition, at| {
            assert!(
                !failed.is_empty(),
                "{definition} at {at:?} may omit a field"
            )
        },
    );
}

/// The installed mod can be older than the server.
#[test]
fn fields_added_later_can_be_missing() {
    let old = |schema: &str, sample: &str| {
        let mut file = parse(sample);
        for (definition, pointer) in records(schema, &file) {
            let record = file.pointer_mut(&pointer).expect("a record");
            let fields = record.as_object_mut().expect("an object");
            fields.retain(|field, _| !was_added(&definition, field));
        }
        assert_eq!(errors(schema, &file), Vec::<String>::new());
        file
    };
    serde_json::from_value::<Snapshot>(old(SNAPSHOT_SCHEMA, SNAPSHOT)).expect("it loads");
    serde_json::from_value::<Odds>(old(ODDS_SCHEMA, ODDS)).expect("it loads");
    serde_json::from_value::<Screen>(old(SCREEN_SCHEMA, SCREEN)).expect("it loads");
    serde_json::from_value::<Log>(old(LOG_SCHEMA, LOG)).expect("it loads");
}

#[test]
fn exactly_the_nullable_fields_accept_null() {
    for (definition, nullable) in NULLABLE {
        for field in nullable {
            let mut tried = 0;
            let mut accepted = 0;
            for_each_record(
                |found, fields| {
                    if found != definition || !fields.contains_key(*field) {
                        return Vec::new();
                    }
                    let mut nulled = fields.clone();
                    nulled.insert(field.to_string(), Value::Null);
                    vec![Value::Object(nulled)]
                },
                |failed, _, at| {
                    tried += 1;
                    let path = format!("{at}/{field}");
                    accepted += usize::from(!failed.iter().any(|f| f.starts_with(&path)));
                },
            );
            assert!(tried > 0, "{definition}.{field} was not found");
            assert_eq!(accepted, tried, "{definition}.{field} rejects null");
        }
    }

    // And no other field does.
    for (schema, sample) in SAMPLES {
        let validator = validator(schema);
        let sample = parse(sample);
        for (definition, pointer) in records(schema, &sample) {
            for field in keys(sample.pointer(&pointer).expect("a record")) {
                let listed = NULLABLE
                    .iter()
                    .any(|(name, fields)| *name == definition && fields.contains(&field));
                if listed {
                    continue;
                }
                let mut instance = sample.clone();
                instance.pointer_mut(&pointer).expect("a record")[field] = Value::Null;
                assert!(
                    !validator.is_valid(&instance),
                    "{definition}.{field} accepts null but is not in NULLABLE"
                );
            }
        }
    }
}

#[test]
fn hidden_fields_are_listed() {
    let snapshot = parse(SNAPSHOT);
    let sections = [
        "factions",
        "nations",
        "councilors",
        "habs",
        "fleets",
        "orgs",
        "space_bodies",
    ];
    let mut records: Vec<&Value> = sections
        .iter()
        .flat_map(|section| snapshot[section].as_array().expect("a section"))
        .collect();
    records.push(&snapshot["alien"]);

    for record in records {
        for entry in record["unknown"].as_array().expect("`unknown`") {
            let entry = entry.as_str().expect("a field name");
            if let Some((field, key)) = entry.split_once('.') {
                assert!(
                    map_keys(field).contains(&key),
                    "{entry} names no key of `{field}`"
                );
                let map = record
                    .get(field)
                    .unwrap_or_else(|| panic!("{entry}: no field `{field}` in {record}"));
                assert!(
                    map.get(key).is_none(),
                    "{entry} is listed but present in {record}"
                );
            } else if entry == "name" {
                assert_eq!(record["name"], "Unknown", "{record}");
            } else if entry != "traits" {
                assert!(
                    record.get(entry).is_none_or(Value::is_null),
                    "{entry} is listed but has a value in {record}"
                );
            }
        }

        // Those of an org list only what is not 0.
        if record.get("place").is_some() {
            continue;
        }
        // A stockpile or income map has every key it does not list as hidden.
        for field in ["resources", "monthly_income"] {
            let Some(map) = record.get(field).and_then(Value::as_object) else {
                continue;
            };
            let mut accounted: Vec<&str> = map.keys().map(String::as_str).collect();
            for entry in record["unknown"].as_array().expect("`unknown`") {
                let entry = entry.as_str().expect("a field name");
                if let Some((_, key)) = entry.split_once('.').filter(|(f, _)| *f == field) {
                    accounted.push(key);
                }
            }
            accounted.sort_unstable();
            let mut expected = map_keys(field);
            expected.sort_unstable();
            assert_eq!(accounted, expected, "{field} of {record}");
        }
    }

    let unknown = |section: &str, id: i64| {
        snapshot[section]
            .as_array()
            .expect("a section")
            .iter()
            .find(|r| r["id"] == id)
            .unwrap_or_else(|| panic!("no {section} record {id}"))["unknown"]
            .clone()
    };
    // The known enemy councilor.
    assert_eq!(
        unknown("councilors", 6002),
        json!([
            "current_mission",
            "mission_target",
            "turned",
            "attributes.Loyalty",
            "xp",
            "augmentations"
        ])
    );
    // The low-intel faction.
    assert_eq!(
        unknown("factions", 4002),
        json!([
            "resources",
            "monthly_income",
            "mission_control_used",
            "mission_control_capacity",
            "control_point_capacity",
            "control_point_use",
            "current_projects",
            "completed_projects",
            "objectives",
            "pool_orgs"
        ])
    );
    // The councilor known only by location.
    assert_eq!(
        unknown("councilors", -1),
        json!([
            "name",
            "faction",
            "job",
            "attributes",
            "traits",
            "orgs",
            "missions",
            "current_mission",
            "mission_target",
            "turned",
            "xp",
            "augmentations"
        ])
    );
    // The fleet whose destination is hidden.
    assert_eq!(unknown("fleets", 8002), json!(["destination", "arrival"]));
}

/// Loads the files that `EmitSample` in tests/Advisor.Tests wrote to `folder`,
/// after checking that they validate and that loading loses nothing.
fn load_emitted(folder: &str) -> (Snapshot, Odds, Screen, Log, Value) {
    let data_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../build/emitted")
        .join(folder);
    let text = |name: &str| {
        let path = data_dir.join(name);
        fs::read_to_string(&path).unwrap_or_else(|error| {
            panic!(
                "{}: {error}. The mod's tests make this file: run `just check-join`.",
                path.display()
            )
        })
    };
    let (snapshot_json, odds_json) = (parse(&text("snapshot.dat")), parse(&text("odds.dat")));
    let screen_json = parse(&text("screen.dat"));
    let log_json = parse(&text("log.dat"));
    let none: Vec<String> = Vec::new();
    assert_eq!(errors(LOG_SCHEMA, &log_json), none);
    assert_eq!(errors(SNAPSHOT_SCHEMA, &snapshot_json), none);
    assert_eq!(errors(ODDS_SCHEMA, &odds_json), none);
    assert_eq!(errors(SCREEN_SCHEMA, &screen_json), none);

    let store = Store { data_dir };
    let snapshot = store.snapshot().expect("the mod's snapshot loads").value;
    let odds = store.odds().expect("the mod's odds load").value;
    assert_eq!(
        serde_json::to_value(&snapshot).unwrap(),
        without_optional(snapshot_json.clone(), true)
    );
    assert_eq!(serde_json::to_value(&odds).unwrap(), odds_json);
    let screen = store.screen().expect("the mod's screen loads").value;
    assert_eq!(serde_json::to_value(&screen).unwrap(), screen_json);
    let log = store.log().expect("the mod's log loads").value;
    assert_eq!(serde_json::to_value(&log).unwrap(), log_json);
    (snapshot, odds, screen, log, snapshot_json)
}

/// The values are those in tests/Advisor.Tests/EmitSample.cs.
#[test]
#[ignore = "needs files written by the mod's tests: run `just check-join`"]
fn csharp_output_loads() {
    let name = "Zoë \"Ace\" O\\Brien, Łódź 王小明 🚀\u{2028}end";
    let (snapshot, odds, screen, told, snapshot_json) = load_emitted("");

    assert_eq!(snapshot.game_date.to_string(), "2027-03-01");
    let start = snapshot.session_start_date.expect("a date");
    assert_eq!(start.to_string(), "2027-02-27");
    let id = snapshot.campaign_id.as_ref().expect("an id");
    assert_eq!(id.as_str(), "00c0ffee00c0ffee");
    assert_eq!(
        snapshot.notes,
        ["There may be others.\nSecond line\twith a tab."]
    );

    let resources = snapshot.factions[0].resources.as_ref().expect("a map");
    assert_eq!(resources["Money"], -1234.5);
    assert_eq!(resources["Boost"], 7.0);
    assert_eq!(resources["Influence"], 0.1);
    let income = snapshot.factions[0].monthly_income.as_ref().expect("a map");
    assert_eq!(income["Money"], -0.000001);
    assert_eq!(income["Research"], 1e21);
    assert_eq!(snapshot.factions[0].control_point_capacity, Some(202.0));
    assert_eq!(snapshot.factions[0].control_point_use, Some(204.5));
    assert_eq!(snapshot.factions[1].control_point_capacity, None);
    assert_eq!(snapshot.factions[0].current_projects, Some(vec![]));
    assert_eq!(snapshot.factions[1].current_projects, None);

    let nation = &snapshot.nations[0];
    assert_eq!(nation.id, i64::from(i32::MAX));
    assert_eq!(nation.name, "Côte d'Ivoire");
    assert_eq!(nation.gdp, f64::MAX);
    assert_eq!(nation.per_capita_gdp, f64::from_bits(1));
    assert_eq!(nation.population, 9007199254740993_f64);
    assert_eq!(nation.cohesion, 1.0 / 3.0);
    assert_eq!(nation.unrest, 1e-7);
    assert_eq!(nation.military_tech, Some(5.0));
    assert_eq!(nation.investment_points_month, Some(41.25));
    assert_eq!(nation.unrest_change_month, Some(-0.5));
    let prices = nation.direct_investment.as_ref().expect("a list");
    assert_eq!(prices[0].cost["Operations"], 0.05);
    assert!(snapshot.nations[1].direct_investment.is_none());
    let priorities = nation.control_points[0].priorities.as_ref();
    assert_eq!(priorities.expect("a map")["Mission Control"], 3.0);
    assert!(nation.control_points[1].priorities.is_none());
    assert_eq!(nation.control_point_cost, Some(6.25));
    assert_eq!(nation.mission_control, -3);
    assert_eq!(snapshot.nations[1].research_month, None);

    assert_eq!(snapshot.councilors[0].name, name);
    assert_eq!(snapshot.councilors[0].turned, Some(false));
    assert_eq!(snapshot.councilors[1].turned, None);
    assert_eq!(snapshot.habs[0].name, "Alpha \\ Base");
    let building = snapshot.habs[0].under_construction.as_ref();
    let building = building.expect("a list");
    assert_eq!(
        building[0].completion.map(|d| d.to_string()).as_deref(),
        Some("2027-04-02")
    );
    assert_eq!(building[1].completion, None);
    assert_eq!(snapshot.fleets[0].name, "First 🚀");
    assert_eq!(snapshot.alien.threat_lights, Some(5));

    assert_eq!(odds.entries[0].councilor.name, name);
    assert_eq!(odds.entries[0].resource.as_deref(), Some("Influence"));
    assert_eq!(odds.entries[0].chances[0].chance, 0.07);
    assert_eq!(odds.entries[0].chances[1].worked_out, Some(true));
    assert_eq!(odds.entries[0].chances[2].spend, 1024.0);
    assert_eq!(odds.entries[1].resource, None);
    let missing: Vec<(String, i64)> = odds
        .not_computed
        .iter()
        .map(|row| (row.spend_level.to_string(), row.targets_missing))
        .collect();
    let expected = [("zero", 1), ("max", 2), ("half", 3), ("quarter", 4)];
    assert_eq!(missing, expected.map(|(level, n)| (level.to_string(), n)));
    assert_eq!(odds.skipped_missions[0].mission_name, "Skipped \"One\"");

    let tech = &snapshot.research.techs[0];
    let contributions = tech.contributions.as_ref().expect("a map");
    assert_eq!(contributions["Humanity First"], 0.0);
    assert_eq!((tech.my_weight, tech.my_share), (Some(3.0), Some(0.75)));
    let projects = &snapshot.research.my_projects;
    assert_eq!(projects[0].my_share, Some(0.25));
    assert_eq!(projects[0].slot_number.map(|n| n.get()), Some(1));
    assert_eq!(
        (projects[1].slot_number, projects[1].paused),
        (None, Some(true))
    );
    let slots = snapshot.research.project_slots.as_ref().expect("a list");
    assert_eq!(slots[0].project.as_deref(), Some("Project_B"));
    assert_eq!((slots[1].open, slots[1].needs_pick), (true, Some(true)));
    assert_eq!((slots[2].open, slots[2].needs_pick), (false, None));

    let log = snapshot.mission_log.as_ref().expect("a log");
    assert_eq!(log[0].outcome.as_deref(), Some("Success"));
    assert_eq!(log[1].report, None);

    let events = snapshot.events.as_ref().expect("a list");
    assert_eq!(
        (events[0].kind.as_str(), events[1].kind.as_str()),
        ("crackdown", "coup")
    );
    assert_eq!(events[1].report, None);

    assert_eq!(screen.dialogs[0].title.as_deref(), Some("Council \"A\""));
    let choice = screen.mission_being_assigned.as_ref().expect("a mission");
    assert_eq!(choice.councilor.name, name);
    assert_eq!(choice.spend, Some(0.5));
    assert_eq!(choice.target.as_ref().expect("a target").id, None);
    assert_eq!(screen.without_mission[0].name, name);

    let (empty, empty_odds, empty_screen, empty_log, _) = load_emitted("empty");
    assert!(empty_log.entries.is_empty() && empty_log.kept_from.is_none());
    assert!(empty_screen.chosen.is_empty() && empty_screen.screen.is_none());
    assert!(empty.campaign_id.is_none() && empty.session_start_date.is_none());
    assert!(empty.mission_log.is_none() && empty.events.is_none());
    assert!(empty.factions.is_empty() && empty.habs.is_empty());
    assert!(empty_odds.complete && empty_odds.entries.is_empty());

    // So that a nullable field added later cannot be left out of the samples.
    let documents = [
        (SNAPSHOT_SCHEMA, snapshot_json),
        (ODDS_SCHEMA, serde_json::to_value(&odds).unwrap()),
        (SCREEN_SCHEMA, serde_json::to_value(&screen).unwrap()),
        (LOG_SCHEMA, serde_json::to_value(&told).unwrap()),
    ];
    let mut seen = BTreeSet::new();
    for (schema, document) in &documents {
        for (definition, pointer) in records(schema, document) {
            let record = document.pointer(&pointer).expect("a record");
            for (field, value) in record.as_object().expect("an object") {
                seen.insert((definition.clone(), field.clone(), value.is_null()));
            }
        }
    }
    // The snapshot has one alien record, so its null is in the other file.
    assert_eq!(empty.alien.threat_lights, None);
    seen.insert(("Alien".to_string(), "threat_lights".to_string(), true));
    // Nor can one screen hold both.
    for (field, value) in serde_json::to_value(&empty_screen)
        .unwrap()
        .as_object()
        .unwrap()
    {
        seen.insert(("Screen".to_string(), field.clone(), value.is_null()));
    }
    // Nor one screen two trades.
    let silent = empty_screen.trade.as_ref().expect("a trade");
    assert!(silent.answer.is_none() && silent.attitude.is_none());
    for field in ["answer", "attitude"] {
        seen.insert(("Trade".to_string(), field.to_string(), true));
    }
    seen.insert(("Log".to_string(), "kept_from".to_string(), true));
    for (definition, fields) in NULLABLE {
        for field in fields {
            for null in [true, false] {
                assert!(
                    seen.contains(&(definition.to_string(), field.to_string(), null)),
                    "EmitSample has no {definition}.{field} that is {}",
                    if null { "null" } else { "a value" }
                );
            }
        }
    }
}

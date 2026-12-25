use super::*;

/// A game folder with one effect, `Effect_Test`.
fn game(effect: Value, line: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let mut record = json!({ "dataName": "Effect_Test", "duration_months": -1 });
    let fields = effect.as_object().unwrap().clone();
    record.as_object_mut().unwrap().extend(fields);
    for (file, contents) in [
        (
            "Templates/TIEffectTemplate.json",
            json!([record]).to_string(),
        ),
        (
            "Localization/en/TIEffectTemplate.en",
            format!("TIEffectTemplate.description.Effect_Test={line}\n"),
        ),
        (
            "Templates/TIRegionTemplate.json",
            json!([
                { "dataName": "North", "mapRegionName": "map_North" },
                { "dataName": "North_Later", "mapRegionName": "map_North",
                  "localizationAlias": "North" },
                { "dataName": "South", "mapRegionName": "map_South" },
                { "dataName": "South_Later", "mapRegionName": "map_South" },
            ])
            .to_string(),
        ),
        (
            "Localization/en/TIRegionTemplate.en",
            "TIRegionTemplate.displayName.North=Northtown\n\
             TIRegionTemplate.displayName.South=Southtown\n\
             TIRegionTemplate.displayName.South_Later=New Southtown\n"
                .to_string(),
        ),
        (
            "Localization/en/TITraitTemplate.en",
            "TITraitTemplate.displayName.EarlyBird=Early Bird\n".to_string(),
        ),
    ] {
        let path = dir.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    dir
}

fn shown(effect: Value, line: &str) -> Value {
    described(effect, line)["text"].clone()
}

fn described(effect: Value, line: &str) -> Value {
    let game = game(effect, line);
    let mut answer = json!({ "effects": ["Effect_Test"] });
    add_texts(
        &game.path().join("Templates"),
        &mut answer,
        Some("The Resistance"),
    );
    answer["effects"][0].clone()
}

#[test]
fn each_placeholder_shows_the_value_as_the_game_does() {
    for (value, line, expected) in [
        (
            0.9,
            "-Tugs speed up delivery by {18}",
            "Tugs speed up delivery by 11%",
        ),
        (
            0.5,
            "-Probes arrive {18} faster",
            "Probes arrive 100% faster",
        ),
        (-5.0, "-Capacity grows by {19}", "Capacity grows by 5"),
        (6.0, "-{0} more modules", "6 more modules"),
        (2.6, "-A velocity of {0} kps", "A velocity of 2.6 kps"),
        (
            0.5,
            "-Raises the maximum by {0}",
            "Raises the maximum by 0.5",
        ),
        (0.05, "-Up by {3}", "Up by 5%"),
        (0.35, "-Up by {3}", "Up by 35%"),
        (0.95, "-Down by {4}", "Down by 5%"),
        (1.02, "-A further {8}", "A further 2%"),
        (-0.5, "-Change by {29}", "Change by -50%"),
        (0.25, "-Change by {29}", "Change by +25%"),
        (1.5, "-Change by {28}", "Change by +50%"),
        (-0.2, "-Off by {25}", "Off by 20%"),
        (2.0, "-Less {27}", "Less 50%"),
        (0.125, "-Up by {3}", "Up by 13%"),
    ] {
        assert_eq!(shown(json!({ "value": value }), line), expected, "{value}");
    }
}

#[test]
fn a_value_that_rounding_changes_a_lot_is_also_given_exactly() {
    for (value, line, text, exact) in [
        (0.005, "-Up by {3}", "Up by 1%", Some("0.5%")),
        (1.025, "-Up by {8}", "Up by 2%", Some("2.5%")),
        (0.004, "-Up by {3}", "Up by 0%", Some("0.4%")),
        (0.9, "-Faster by {18}", "Faster by 11%", None),
        (0.05, "-Up by {3}", "Up by 5%", None),
        (0.005, "-Up by {0}", "Up by 0.005", None),
    ] {
        let effect = described(json!({ "value": value }), line);
        assert_eq!(effect["text"], text);
        assert_eq!(
            effect.get("exact").and_then(Value::as_str),
            exact,
            "{value}"
        );
    }
}

#[test]
fn a_duration_and_the_players_faction_are_filled_in() {
    let effect = json!({ "value": 10, "duration_months": 6 });
    assert_eq!(
        shown(effect, "-Support for {14} for {7} months"),
        "Support for The Resistance for 6 months"
    );
}

#[test]
fn a_region_or_trait_is_called_what_the_game_calls_it() {
    let named = |id: &str| shown(json!({ "strValue": id }), "-{13} gains");
    assert_eq!(named("map_North"), "Northtown gains");
    assert_eq!(named("EarlyBird"), "Early Bird gains");
}

/// A guess would read like a fact.
#[test]
fn a_placeholder_without_a_proven_value_is_marked() {
    let marked = "By (value not available)";
    for (effect, line) in [
        (json!({ "value": 1 }), "-By {5}"),
        (json!({ "value": 1 }), "-By {23}"),
        (json!({ "value": 1 }), "-By {30}"),
        (json!({}), "-By {3}"),
        (json!({ "value": 0 }), "-By {18}"),
        (json!({ "value": 20000 }), "-By {0}"),
        (json!({ "strValue": "Unheard" }), "-By {13}"),
        // Two scenarios call it by different names.
        (json!({ "strValue": "map_South" }), "-By {13}"),
    ] {
        assert_eq!(shown(effect.clone(), line), marked, "{effect} {line}");
    }
}

#[test]
fn markup_and_translators_notes_are_removed() {
    let line = "-The <color=#FFFFFFFF><sprite name=\"mission_control\"></color> cost falls by {4}\t\t// 4: a decrease";
    assert_eq!(
        shown(json!({ "value": 0.85 }), line),
        "The Mission Control cost falls by 15%"
    );
    let line = "-Our mines produce {8} more <color=#FFFFFFFF><sprite name=\"radioactive\"></color>";
    assert_eq!(
        shown(json!({ "value": 1.15 }), line),
        "Our mines produce 15% more Fissiles"
    );
}

#[test]
fn an_effect_that_the_game_shows_no_line_for_has_none() {
    let line = "<skip/> \t// TRANSLATORS: RETAIN -Increases the level by {0}";
    assert_eq!(shown(json!({ "value": 1 }), line), Value::Null);
}

#[test]
fn an_effect_missing_from_the_files_says_so() {
    let game = game(json!({}), "-Text");
    let mut answer = json!({ "effects": ["Effect_Other"] });
    add_texts(&game.path().join("Templates"), &mut answer, None);
    assert_eq!(answer["effects"][0]["id"], "Effect_Other");
    assert_eq!(answer["effects"][0]["text"], MISSING_TEXT);
}

#[test]
fn without_the_effect_file_the_ids_stay_and_a_note_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let mut answer = json!({ "effects": ["Effect_Test"] });
    add_texts(dir.path(), &mut answer, None);
    assert_eq!(answer["effects"], json!([{ "id": "Effect_Test" }]));
    let note = answer["effects_note"].as_str().unwrap();
    assert!(note.contains("TIEffectTemplate.json"), "{note}");
}

#[test]
#[ignore = "needs the installed game's files: run `just check-game`"]
fn every_effect_of_a_real_tech_or_project_is_filled_in() {
    let templates = crate::real_game::templates();
    let files = Files::read(&templates).unwrap();
    let mut seen = std::collections::BTreeMap::new();
    for file in ["TITechTemplate.json", "TIProjectTemplate.json"] {
        for record in records(&templates.join(file)).unwrap() {
            let effects = record.get("effects").and_then(Value::as_array);
            for id in effects.into_iter().flatten().filter_map(Value::as_str) {
                seen.insert(id.to_string(), files.describe(id, Some("The Resistance")));
            }
        }
    }
    for (id, line) in &seen {
        let exact = files.exact(id).unwrap_or_default();
        println!("{id}: {} {exact}", line.as_deref().unwrap_or("-"));
        let line = line.as_deref().unwrap_or_default();
        for mark in [NOT_AVAILABLE, MISSING_TEXT, "{", "<"] {
            assert!(!line.contains(mark), "{id}: {line}");
        }
    }
    println!("{} effects", seen.len());
}

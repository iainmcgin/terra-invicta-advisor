use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::PathBuf;

use serde_json::json;

use super::chosen::TOOLTIPS;
use super::files::{
    CODEX_FILE, CONFIG_FILE, DEPENDS_ON_NATION, MAX_TITLE_CHARS, TEXT_FILES, TRADE,
};
use super::search::{split, stem, tokens};
use super::*;
use crate::templates::text;

const SNAPSHOT: &str = include_str!("../../../contract/samples/snapshot.json");

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/Templates")
}

/// A copy of the fixtures. The path is its `Templates` folder.
fn copy() -> (tempfile::TempDir, PathBuf) {
    let game = tempfile::tempdir().unwrap();
    for folder in ["Templates", "Localization/en"] {
        let to = game.path().join(folder);
        fs::create_dir_all(&to).unwrap();
        for entry in fs::read_dir(fixtures().join("..").join(folder)).unwrap() {
            let entry = entry.unwrap();
            fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
        }
    }
    let templates = game.path().join("Templates");
    (game, templates)
}

fn snapshot(techs: &[&str], projects: &[&str]) -> Snapshot {
    let mut sample: Value = serde_json::from_str(SNAPSHOT).unwrap();
    sample["research"]["finished_techs"] = json!(techs);
    sample["research"]["completed_projects"] = json!(projects);
    serde_json::from_value(sample).unwrap()
}

/// The answer from the fixtures, with none of the needed research done.
fn ask(query: &str) -> Value {
    lookup(&fixtures(), Some(query), None, Some(&snapshot(&[], &[])))
        .unwrap_or_else(|e| panic!("{query}: {e}"))
}

fn text_of(query: &str) -> String {
    let answer = ask(query);
    let text = answer["text"].as_str();
    text.unwrap_or_else(|| panic!("{query} is not one topic: {answer}"))
        .to_string()
}

fn found(answer: &Value) -> Vec<&str> {
    let results = answer["results"].as_array();
    let results = results.unwrap_or_else(|| panic!("not a list of results: {answer}"));
    results
        .iter()
        .map(|r| r["title"].as_str().unwrap())
        .collect()
}

#[test]
fn a_topic_is_plain_text_up_to_the_first_missing_line() {
    assert_eq!(
        text_of(" STORES "),
        "Barn\nHolds what you gather.\nCost of Influence to run, marked with a symbol \
         (wet floor). Less if x <3 or y > 4."
    );
}

#[test]
fn a_question_finds_the_topic_it_names() {
    for query in ["What is a lamp?", "how do lamps work", "lamps"] {
        assert_eq!(ask(query)["title"], "Lamps", "{query}");
    }
}

#[test]
fn references_are_resolved_and_a_missing_one_is_stated() {
    assert_eq!(
        text_of("Grain (Stores)"),
        format!("Grain feeds people.\n{MISSING_TEXT}")
    );
}

#[test]
fn placeholders_are_filled_only_from_the_game_file() {
    assert_eq!(
        text_of("lamps"),
        "A lamp needs 4 wicks and (value not available) oil, or (value not available)."
    );
    let unrest = text_of("unrest");
    assert!(
        unrest.contains("It moves by (value depends on the nation) per 6 Investment Points"),
        "{unrest}"
    );
    let points = text_of("investment points");
    assert!(
        points.contains("costs 0.25, in all (value depends on the nation)"),
        "{points}"
    );
}

#[test]
fn a_gated_topic_is_answered_like_one_that_does_not_exist() {
    let locked = snapshot(&["OtherTech"], &["Project_Other"]);
    for s in [None, Some(&locked)] {
        let normalized = |query: &str| {
            lookup(&fixtures(), Some(query), None, s).map_err(|e| e.replace(query, "?"))
        };
        for query in [
            "Ember",
            "zorbium",
            "fx_ember",
            "Shield Wall",
            "Tide",
            "moons",
            "EmberCraft",
        ] {
            let hidden = normalized(query);
            assert!(hidden.is_err(), "{query} is revealed: {hidden:?}");
            assert_eq!(hidden, normalized("Qqqq"), "{query} is told apart");
        }
        let list = lookup(&fixtures(), None, None, s).unwrap().to_string();
        for word in ["Ember", "Tide", "Shield"] {
            assert!(!list.contains(word), "{word} is listed: {list}");
        }
    }
}

#[test]
fn finished_research_shows_the_topics_it_unlocks() {
    for (techs, projects, query) in [
        (&["EmberCraft"][..], &[][..], "ember"),
        (&[], &["Project_Lantern"], "tide"),
    ] {
        let s = snapshot(techs, projects);
        let answer = lookup(&fixtures(), Some(query), None, Some(&s)).unwrap();
        assert!(answer["text"].is_string(), "{answer}");
        let list = lookup(&fixtures(), None, None, Some(&s)).unwrap();
        assert!(list.to_string().to_lowercase().contains(query), "{list}");
    }
}

/// "Habits" is also the title of a gated entry.
#[test]
fn a_gated_topic_with_the_same_title_does_not_change_the_answer() {
    assert_eq!(ask("habits")["title"], "Habits");

    let s = snapshot(&["EmberCraft"], &[]);
    let both = lookup(&fixtures(), Some("habits"), None, Some(&s)).unwrap();
    assert_eq!(found(&both), ["Habits (Stores)", "Habits (Work)"]);
}

#[test]
fn topics_that_share_a_title_can_each_be_asked_for() {
    let answer = ask("grain");
    assert_eq!(found(&answer), ["Grain (Stores)", "Grain (Work)"]);
    for name in found(&answer) {
        assert_eq!(ask(name)["title"], name);
    }
}

#[test]
fn a_question_that_names_no_topic_searches_the_text() {
    let answer = ask("How do I reduce or lower fatigue?");

    assert_eq!(found(&answer)[0], "Work");
    let extract = answer["results"][0]["extract"].as_str().unwrap();
    assert!(extract.contains("lowers their fatigue"), "{extract}");
}

#[test]
fn an_extract_has_the_sentences_that_answer_and_marks_what_it_leaves_out() {
    let filler = "Nothing to see in this sentence at all. ".repeat(20);
    let text = format!("{filler}Anger is bad. Songs reduce it. {filler}");
    let words = [Word::new("reduce"), Word::new("anger")];

    let short = extract(&text, &words, 80);
    assert!(short.contains("Anger is bad. Songs reduce it."), "{short}");
    assert!(
        short.starts_with("... ") && short.ends_with(" ..."),
        "{short}"
    );
    assert!(short.chars().count() <= 88, "{short}");
    assert_eq!(extract("Anger is bad.", &words, 5), "Anger is bad.");
}

/// A tooltip that says "unrest is reducing this nation's income" must not be taken
/// for news about a nation.
#[test]
fn tooltips_are_marked_as_general_wherever_they_are_quoted() {
    for query in ["unrest", "how angry are people"] {
        let answer = ask(query);
        let note = answer["how_to_read"].as_str();
        assert!(note.is_some_and(|n| n.contains("general")), "{answer}");
    }
    assert_eq!(ask("stores").get("how_to_read"), None);
}

#[test]
fn forms_of_one_word_match() {
    for (a, b) in [
        ("reduces", "reducing"),
        ("policy", "policies"),
        ("armies", "army"),
        ("missile", "missiles"),
        ("orgs", "org"),
    ] {
        assert_eq!(stem(a), stem(b), "{a}, {b}");
    }
    assert_eq!(Word::new("ops").count(&tokens("open the shop")), 0);
    assert_eq!(Word::new("power").count(&tokens("powerful")), 0);
    assert_eq!(Word::new("reduce").count(&tokens("a reduction")), 1);
}

#[test]
fn a_topic_says_who_has_the_list_the_game_adds_to_it() {
    let work = ask("work");
    assert!(
        work["list_not_shown"]
            .as_str()
            .unwrap()
            .contains("`lookup_template`")
    );
    assert_eq!(work["subtopics"], json!(["Habits", "Grain (Work)"]));
    let habits = ask("habits");
    assert!(
        habits["list_not_shown"]
            .as_str()
            .unwrap()
            .contains("type `trait`")
    );
    let policies = super::files::list_not_shown("TIPolicyTemplate").unwrap();
    assert!(policies.contains("No tool"), "{policies}");
}

#[test]
fn long_text_is_cut_and_the_parts_join_up() {
    let (_game, templates) = copy();
    let path = templates.join("../Localization/en/UICodex.en");
    let long: String = (0..3000).map(|n| format!("word{n} é ")).collect();
    let mut codex = fs::read_to_string(&path).unwrap();
    codex.push_str(&format!("UI.Codex.fx_intro1={long}\n"));
    fs::write(&path, codex).unwrap();
    let get = |part| lookup(&templates, Some("getting started"), part, None);

    let first = get(None).unwrap();
    assert_eq!(first["part"], "1 of 5");
    assert!(first["cut"].as_str().unwrap().contains("`part`"), "{first}");
    let mut words = 0;
    for part in ["1", "2", "3", "4", "5"] {
        let answer = get(Some(part)).unwrap();
        let text = answer["text"].as_str().unwrap();
        assert!(text.chars().count() <= MAX_CHARS);
        words += text.matches("word").count();
    }
    assert_eq!(words, 3000, "text was lost between the parts");
    for part in ["0", "6", "x"] {
        assert!(get(Some(part)).is_err(), "part {part}");
    }
    let whole = ask("stores");
    assert_eq!(whole.get("part"), None, "{whole}");
}

#[test]
fn a_part_of_a_list_of_topics_is_refused() {
    for query in [None, Some("grain")] {
        let error = lookup(&fixtures(), query, Some("2"), None).unwrap_err();
        assert!(error.contains("`part`"), "{error}");
    }
}

#[test]
fn constants_come_with_their_meaning_and_only_if_chosen() {
    let text = text_of("priority costs");
    assert!(text.contains("Economy: 4 (priority_ECO)"), "{text}");
    assert!(
        text.contains(&format!("Welfare: {NOT_AVAILABLE} (priority_WEL)")),
        "{text}"
    );
    assert!(
        !text.contains("priority_DEF"),
        "its codex entry is gated: {text}"
    );

    let s = snapshot(&["EmberCraft"], &[]);
    let answer = lookup(&fixtures(), Some("priority costs"), None, Some(&s)).unwrap();
    assert!(
        answer["text"]
            .as_str()
            .unwrap()
            .contains("77 (priority_DEF)")
    );

    for query in ["debug_secret", "quibble"] {
        assert!(
            lookup(&fixtures(), Some(query), None, None).is_err(),
            "{query}"
        );
    }
}

#[test]
fn the_list_has_the_primer_and_every_topic() {
    for query in [None, Some("  ")] {
        let list = lookup(&fixtures(), query, None, None).unwrap();
        // Keys are written in alphabetical order.
        assert_eq!(list.as_object().unwrap().keys().next().unwrap(), "primer");
        assert_eq!(list["primer"], include_str!("../primer.md"));
        assert_eq!(
            list["topics"]["codex"][1],
            json!({"topic": "Stores", "subtopics": ["Grain (Stores)", "Lamps"]})
        );
        assert_eq!(
            list["topics"]["tooltips"].as_array().unwrap().len(),
            TOOLTIPS.len()
        );
        assert!(list["topics_note"].as_str().unwrap().contains("research"));
    }
}

#[test]
fn a_missing_or_changed_file_is_an_error_that_names_it() {
    let texts = TEXT_FILES.map(|name| format!("../Localization/en/{name}"));
    let files = [CODEX_FILE.to_string(), CONFIG_FILE.to_string()];
    for name in files.iter().chain(&texts) {
        let (_game, templates) = copy();
        fs::remove_file(templates.join(name)).unwrap();
        let error = lookup(&templates, Some("stores"), None, None).unwrap_err();
        assert!(error.contains(name.rsplit('/').next().unwrap()), "{error}");
        assert!(error.contains("verify"), "{error}");
    }
    let entry = |rest: &str| format!(r#"[{{"dataName": "Secret", {rest}}}]"#);
    let codex = [
        "[".to_string(),
        "{}".to_string(),
        r#"["Secret"]"#.to_string(),
        r#"[{"index": 1}]"#.to_string(),
        entry(r#""index": 1, "unlockTech": "Secret""#),
        entry(r#""locPath": "Secret", "unlockTech": "Secret""#),
        // The field that says what is secret has gone.
        entry(r#""index": 1, "locPath": "UI.Codex.fx_ember""#),
        entry(r#""index": 1, "locPath": "UI.Codex.fx_ember", "unlockTech": ["Secret"]"#),
    ];
    let bad = codex.iter().map(|json| (CODEX_FILE, json.as_str()));
    for (name, json) in bad.chain([(CONFIG_FILE, "[] /* no end"), (CONFIG_FILE, "[]")]) {
        let (_game, templates) = copy();
        fs::write(templates.join(name), json).unwrap();
        let error = lookup(&templates, Some("stores"), None, None).unwrap_err();
        assert!(error.contains(name), "{json}: {error}");
        assert!(!error.contains("Secret"), "quotes the file: {error}");
    }
}

/// Every topic, from the game's own files, with all research done.
#[test]
#[ignore = "needs the installed game's files: run `just check-game`"]
fn real_files_give_clean_text() {
    let templates = crate::real_game::templates();
    let files = Files::read(&templates).unwrap();
    let gates: BTreeSet<&str> = files.codex.iter().map(|e| text(e, "unlockTech")).collect();
    let gates: Vec<&str> = gates.into_iter().filter(|gate| !gate.is_empty()).collect();
    let all = snapshot(&gates, &[]);

    let topics = files.topics(Some(&all)).unwrap();
    let open = files.topics(Some(&snapshot(&[], &[]))).unwrap();
    let count = |topics: &[Topic], source| topics.iter().filter(|t| t.source == source).count();
    for source in [CODEX, TOOLTIP, CONSTANTS_FILE] {
        println!(
            "{source}: {} ({} at the start)",
            count(&topics, source),
            count(&open, source)
        );
    }
    assert_eq!(count(&topics, CODEX), files.codex.len());
    let keys: usize = TOOLTIPS.iter().map(|t| t.lines.len()).sum();
    let longest = topics
        .iter()
        .max_by_key(|t| t.text.chars().count())
        .unwrap();
    println!(
        "{keys} tooltip keys; longest: {} ({})",
        longest.name,
        longest.text.chars().count()
    );

    let mut bad = Vec::new();
    let (mut unavailable, mut by_nation) = (0, 0);
    for topic in &topics {
        let braces = topic.text.contains(['{', '}']);
        let markup = topic.text.contains(['<', '>']) || topic.text.contains("//");
        let missing = topic.text.contains(MISSING_TEXT) || topic.text.contains("UI.");
        if braces || markup || missing || topic.text.trim().is_empty() || topic.title.is_empty() {
            bad.push(format!("{}: {}", topic.name, topic.text));
        }
        unavailable += topic.text.matches(NOT_AVAILABLE).count();
        by_nation += topic.text.matches(DEPENDS_ON_NATION).count();
        let answer = lookup(&templates, Some(&topic.name), None, Some(&all)).unwrap();
        assert_eq!(
            answer["title"],
            topic.name.as_str(),
            "cannot be asked for by name"
        );
    }
    println!("{unavailable} x {NOT_AVAILABLE}, {by_nation} x {DEPENDS_ON_NATION}");
    assert!(bad.is_empty(), "{} unclean: {bad:#?}", bad.len());

    let shown: Vec<&str> = open.iter().map(|t| t.name.as_str()).collect();
    for hidden in topics.iter().filter(|t| !shown.contains(&t.name.as_str())) {
        let start = snapshot(&[], &[]);
        let ask = |query: &str| {
            lookup(&templates, Some(query), None, Some(&start))
                .map(|answer| answer["title"].clone())
        };
        let answer = ask(&hidden.name);
        assert!(
            answer != Ok(json!(hidden.name)),
            "{} is revealed",
            hidden.name
        );
        println!("gated: {}", hidden.name);
    }
}

/// Fixtures in which `change` was applied to the text of one `.en` file.
fn with_texts(name: &str, change: impl FnOnce(String) -> String) -> (tempfile::TempDir, PathBuf) {
    let (game, templates) = copy();
    let path = templates.join("../Localization/en").join(name);
    fs::write(&path, change(fs::read_to_string(&path).unwrap())).unwrap();
    (game, templates)
}

/// The topic can be the wrong one, and an answer in full does not say so.
#[test]
fn part_of_a_title_gives_results_even_if_only_one_title_has_it() {
    assert_eq!(found(&ask("shifting")), ["Shifting public opinion"]);
    // In a title, and in the text of another topic.
    assert_eq!(found(&ask("nation spend"))[0], "Investment Points");
    assert_eq!(found(&ask("milling"))[0], "Grain (Work)");
}

#[test]
fn short_queries_match_whole_words_and_known_short_forms() {
    let error = lookup(&fixtures(), Some("amp"), None, None);
    assert!(
        error.is_err(),
        "\"amp\" is only part of \"lamp\": {error:?}"
    );
    for query in ["IP", "ip"] {
        assert_eq!(ask(query)["title"], "Investment Points");
    }
}

#[test]
fn misspelt_words_are_read_as_words_of_shown_topics_only() {
    let answer = ask("reduce fatigeu");
    assert_eq!(found(&answer)[0], "Work");
    assert_eq!(
        answer["unknown_words_read_as"],
        json!({"fatigeu": "fatigue"})
    );

    // A guess is stated even if it gives one full title.
    let answer = ask("gettign started");
    assert_eq!(found(&answer), ["Getting Started"]);

    let s = snapshot(&["EmberCraft"], &[]);
    let look = |s| lookup(&fixtures(), Some("zorbuim"), None, s);
    assert!(look(Some(&s)).is_ok());
    let hidden = look(None).unwrap_err();
    assert!(!hidden.to_lowercase().contains("zorbium"), "{hidden}");
}

#[test]
fn more_of_the_words_beat_more_of_one_word() {
    let (_game, templates) = with_texts("UICodex.en", |codex| {
        codex
            .replace(
                "Milling it is work.",
                "Quartz quartz quartz quartz quartz quartz.",
            )
            .replace("Habits form slowly.", "Quartz needs velvet.")
    });
    let answer = lookup(&templates, Some("quartz velvet"), None, None).unwrap();
    assert_eq!(found(&answer), ["Habits", "Grain (Work)"]);
}

#[test]
fn a_file_without_readable_texts_is_an_error() {
    for name in TEXT_FILES {
        let utf_16 = |text: String| text.chars().flat_map(|c| [c, '\0']).collect();
        for change in [&|_| String::new(), &utf_16 as &dyn Fn(String) -> String] {
            let (_game, templates) = with_texts(name, change);
            let error = lookup(&templates, Some("stores"), None, None).unwrap_err();
            assert!(error.contains(name), "{error}");
        }
    }
}

#[test]
fn a_shown_entry_without_a_title_is_an_error_that_does_not_name_it() {
    let long = "x".repeat(MAX_TITLE_CHARS + 1);
    for title in ["", &long] {
        let (_game, templates) = with_texts("UICodex.en", |codex| {
            codex.replace(".Title=Lamps", &format!(".Title={title}"))
        });
        let error = lookup(&templates, Some("stores"), None, None).unwrap_err();
        assert!(error.contains("UICodex.en"), "{error}");
        assert!(!error.to_lowercase().contains("lamp"), "{error}");
    }
    // Nothing is said about a hidden one.
    let (_game, templates) = with_texts("UICodex.en", |codex| codex.replace(".Title=Ember", ".T="));
    assert!(lookup(&templates, Some("stores"), None, None).is_ok());
}

#[test]
fn the_list_of_topics_has_a_limit() {
    let topics: Vec<Topic> = (0..500)
        .map(|n| Topic::new(&format!("{n:0>100}"), TOOLTIP, String::new()))
        .collect();
    let list = list(&topics);
    let listed = list["topics"]["tooltips"].as_array().unwrap().len();
    assert_eq!(listed, MAX_LIST_CHARS / 100);
    assert_eq!(list["topics_not_listed"], 500 - listed);
}

#[test]
fn the_primer_needs_no_game_file() {
    let (_game, templates) = copy();
    fs::remove_file(templates.join(CODEX_FILE)).unwrap();
    let answer = lookup(&templates, None, None, None).unwrap();
    assert_eq!(answer["primer"], PRIMER);
    let error = answer["topics_error"].as_str().unwrap();
    assert!(error.contains(CODEX_FILE), "{error}");
}

#[test]
fn a_tooltip_says_when_it_applies_and_its_references_are_resolved() {
    let (_game, templates) = with_texts("UIHabs.en", |_| {
        "UI.Habs.UnpoweredHelp=- <LOC,UI.GeneralControls.GrainDetail>".to_string()
    });
    let answer = lookup(&templates, Some("unpowered hab modules"), None, None).unwrap();
    let text = answer["text"].as_str().unwrap();
    assert!(
        text.starts_with("If a module is shut down: Grain feeds people."),
        "{text}"
    );
}

/// Questions in a player's words, also misspelt, with topics that answer each.
const QUESTIONS: [(&str, &[&str]); 20] = [
    ("how do i reduce unrest in a country", &["Unrest"]),
    (
        "how much delta v to reach mars",
        &["Cruise Delta-V", "Delta-V"],
    ),
    ("How does armor work in combat?", &["Armor"]),
    ("why is my hab losing power", &["Unpowered hab modules"]),
    ("how is boost produced", &["Boost (Resources)"]),
    (
        "how do I win research race and choose next tech",
        &["Who chooses the next tech"],
    ),
    ("bombard a region from orbit", &["Orbital Bombardment"]),
    ("what does the economy priority do", &["Economy"]),
    ("how do I start a war", &["Terrestrial Warfare"]),
    ("sell orgs", &["Orgs"]),
    ("how many navies can a nation have", &["Build Navy"]),
    (
        "what does purge do",
        &[
            "Crackdown, defense and abandonment of control points",
            "Control Points",
        ],
    ),
    (
        "misison control",
        &[
            "Mission Control (Resources)",
            "Mission Control (National Priorities)",
        ],
    ),
    ("federaton", &["Federations"]),
    (
        "crackdwon",
        &["Crackdown, defense and abandonment of control points"],
    ),
    ("GDP", &["GDP and per capita GDP", "Nation Stats"]),
    ("how many armies can a nation have", &["Build Army"]),
    ("point defense", &["Defending Habs", "Guns"]),
    ("how are mission odds calculated", &["Missions"]),
    (
        "what happens if I exceed my control point limit",
        &["Control Points"],
    ),
];

#[test]
#[ignore = "needs the installed game's files: run `just check-game`"]
fn real_files_answer_questions_in_a_players_words() {
    let start = snapshot(&[], &[]);
    let mut wrong = Vec::new();
    for (question, helpful) in QUESTIONS {
        let answer = lookup(
            &crate::real_game::templates(),
            Some(question),
            None,
            Some(&start),
        )
        .unwrap();
        let titles = match answer["title"].as_str() {
            Some(title) => vec![title],
            None => found(&answer),
        };
        println!("{question}: {titles:?} {}", answer["unknown_words_read_as"]);
        if !titles.iter().take(2).any(|title| helpful.contains(title)) {
            wrong.push(question);
        }
    }
    assert!(
        wrong.is_empty(),
        "no helpful topic in the first two: {wrong:?}"
    );

    let first = |question: &str| -> (String, String) {
        let answer = lookup(
            &crate::real_game::templates(),
            Some(question),
            None,
            Some(&start),
        )
        .unwrap();
        let best = &answer["results"][0];
        let part = |name: &str| best[name].as_str().unwrap().to_string();
        (part("title"), part("extract"))
    };
    let (title, extract) = first("how are mission odds calculated");
    assert_eq!(title, "Missions");
    assert!(extract.contains("50 percent"), "{extract}");
    let (title, extract) = first("what happens if I exceed my control point limit");
    assert_eq!(title, "Control Points");
    assert!(extract.contains("cost influence per month"), "{extract}");
}

#[test]
fn each_text_of_advice_is_given_whole_and_without_the_game() {
    // The most characters of each.
    for (topic, most) in [("strategy", 7450), ("decisions", 9700), ("coaching", 5000)] {
        for query in [topic.to_string(), format!(" {} ", topic.to_uppercase())] {
            let answer = lookup(Path::new("nowhere"), Some(&query), None, None).unwrap();
            assert_eq!(answer["title"], topic);
            let text = answer["text"].as_str().unwrap();
            let length = text.chars().count();
            assert!(
                length <= most && text.starts_with("# "),
                "{topic}: {length}"
            );
            let how = answer["how_to_read"].as_str().unwrap();
            assert!(how.contains("[R] were checked") && how.contains("judgement"));
        }
        let error = lookup(Path::new("nowhere"), Some(topic), Some("2"), None).unwrap_err();
        assert!(error.contains("no parts"), "{error}");
    }
}

#[test]
fn the_primer_says_when_to_read_each_text_of_advice() {
    for templates in [fixtures(), PathBuf::from("nowhere")] {
        let list = lookup(&templates, None, None, None).unwrap();
        let topics = list["strategy_topics"].as_array().unwrap();
        let named: Vec<&str> = topics.iter().filter_map(|t| t["topic"].as_str()).collect();
        assert_eq!(named, ["strategy", "decisions", "coaching"]);
        assert!(
            topics
                .iter()
                .all(|t| !t["read_when"].as_str().unwrap().contains('\n'))
        );
    }
}

#[test]
fn a_question_about_trade_finds_how_prices_are_made() {
    let queries = [
        "trade",
        "Trading",
        "price",
        "prices",
        "sell",
        "buy",
        "org value",
    ];
    for query in queries {
        let text = text_of(query);
        assert!(
            text.contains("Administration") && text.contains("40%"),
            "{query}: {text}"
        );
    }
    for query in ["Contact mission", "resource price", "what an org is worth"] {
        let answer = ask(query);
        assert!(found(&answer).contains(&TRADE_TOPIC), "{query}: {answer}");
    }
    let list = lookup(&fixtures(), None, None, None).unwrap();
    assert_eq!(list["topics"]["by_this_server"], json!([TRADE_TOPIC]));
}

/// What the texts write as code: tools, topics, arguments and fields.
#[test]
fn the_advice_names_only_what_exists() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut known = String::new();
    let mut folders = vec![root.join("src"), root.join("../contract")];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            if path.is_dir() {
                folders.push(path);
            } else if name != "tests.rs"
                && (name.ends_with(".rs") || name.ends_with(".schema.json"))
            {
                known.push_str(&fs::read_to_string(path).unwrap());
            }
        }
    }
    let mut unknown = Vec::new();
    let advice = advice::ADVICE
        .iter()
        .map(|advice| (advice.topic, advice.text));
    for (topic, text) in advice.chain([(TRADE_TOPIC, TRADE)]) {
        for code in text.split('`').skip(1).step_by(2) {
            if !known.contains(&format!("\"{code}\"")) {
                unknown.push(format!("{topic}: {code}"));
            }
        }
    }
    assert!(unknown.is_empty(), "{unknown:?}");
}

/// Set `ADVISOR_TEST_SNAPSHOT` to a copy of a real snapshot: none is in the repository.
#[test]
#[ignore = "needs the installed game's files: run `just check-game`"]
fn the_advice_names_no_hidden_project_and_nobody_of_a_campaign() {
    let Some(path) = std::env::var_os("ADVISOR_TEST_SNAPSHOT") else {
        println!("not checked: ADVISOR_TEST_SNAPSHOT is not set");
        return;
    };
    let snapshot: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let research = &snapshot["research"];
    let lists = [
        "visible_projects",
        "available_projects",
        "completed_projects",
    ];
    let shown = lists.map(|list| research[list].as_array().unwrap());
    let is_shown = |name: &str| shown.iter().any(|list| list.contains(&json!(name)));

    let folder = crate::real_game::templates();
    let file = fs::read(folder.join("../Localization/en/TIProjectTemplate.en")).unwrap();
    let file = String::from_utf8_lossy(&file).to_string();
    let titles: HashMap<&str, String> = text_lines(&file).collect();
    let mut names: Vec<String> = Vec::new();
    for project in records(&folder.join("TIProjectTemplate.json")).unwrap() {
        let name = text(&project, "dataName");
        if !is_shown(name) {
            let title = titles.get(format!("TIProjectTemplate.displayName.{name}").as_str());
            names.extend(title.map(|title| plain(title)));
            names.extend([name, text(&project, "friendlyName")].map(str::to_string));
        }
    }
    let projects = names.len();
    for section in ["councilors", "habs", "fleets", "orgs"] {
        let things = snapshot[section].as_array().into_iter().flatten();
        names.extend(things.filter_map(|thing| thing["name"].as_str().map(str::to_string)));
    }
    println!(
        "{projects} names of projects, {} others",
        names.len() - projects
    );
    assert!(projects > 100 && names.len() > projects);

    let words = |text: &str| {
        let words: Vec<String> = split(&fold(text)).map(str::to_string).collect();
        format!(" {} ", words.join(" "))
    };
    let mut found = BTreeSet::new();
    for advice in &advice::ADVICE {
        let text = words(advice.text);
        // "Unknown" stands for a councilor that is not identified.
        for name in names.iter().filter(|name| *name != "Unknown") {
            let name = words(name);
            if !name.trim().is_empty() && text.contains(&name) {
                found.insert(format!("{}:{name}", advice.topic));
            }
        }
    }
    assert!(found.is_empty(), "{found:?}");
}

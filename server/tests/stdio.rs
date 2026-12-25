//! Drives the real binary over stdio, against a temporary data folder and game
//! folder.

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{Value, json};
use tempfile::TempDir;

const SNAPSHOT: &str = include_str!("../../contract/samples/snapshot.json");
const ODDS: &str = include_str!("../../contract/samples/odds.json");
const SCREEN: &str = include_str!("../../contract/samples/screen.json");

/// Far longer than any reply takes, so that only a hang reaches it.
const PATIENCE: Duration = Duration::from_secs(10);

/// The twenty-five tools, with arguments that the samples and fixtures answer.
fn every_tool() -> [(&'static str, Value); 25] {
    [
        ("briefing", json!({})),
        ("campaign_summary", json!({})),
        ("get_nation", json!({"nation": "South Korea"})),
        ("nation_value", json!({})),
        ("nation_potential", json!({"goal": "boost"})),
        ("get_research", json!({})),
        ("get_councilors", json!({})),
        ("search_log", json!({})),
        ("get_habs", json!({})),
        ("get_space_bodies", json!({})),
        ("get_resources", json!({})),
        (
            "evaluate_mission",
            json!({"councilor": "Amara Okafor", "mission": "GainInfluence"}),
        ),
        (
            "plan_missions",
            json!({"wanted": [{"mission": "GainInfluence"}], "keep": {"Influence": 330}}),
        ),
        (
            "check_plan",
            json!({"missions": [{"councilor": "Amara Okafor", "mission": "Advise", "target": "South Korea"}]}),
        ),
        (
            "lookup_template",
            json!({"type": "tech", "name": "OpenSky"}),
        ),
        ("research_path", json!({"target": "LanternTheory"})),
        ("next_techs", json!({})),
        ("lookup_rules", json!({"query": "Stores"})),
        (
            "forecast_resources",
            json!({"costs": {"Influence": 400}, "count": 2, "months": 6}),
        ),
        ("query", json!({"table": "nations"})),
        ("get_open_screen", json!({})),
        ("changes", json!({})),
        ("notes", json!({})),
        ("rivals", json!({})),
        ("trade_value", json!({"faction": "The Initiative"})),
    ]
}

/// A temporary folder holding the data folder and the game folder.
struct Folders(TempDir);

impl Folders {
    /// The samples, and the fixture templates laid out as in the game.
    fn new() -> Self {
        let folders = Self(tempfile::tempdir().expect("a temporary folder"));
        fs::create_dir(folders.data()).expect("the data folder");
        folders.write("snapshot.dat", SNAPSHOT);
        folders.write("odds.dat", ODDS);
        folders.write("screen.dat", SCREEN);
        let assets = folders.game().join("TerraInvicta_Data/StreamingAssets");
        let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        for folder in ["Templates", "Localization/en"] {
            let to = assets.join(folder);
            fs::create_dir_all(&to).expect("a game folder");
            for file in fs::read_dir(fixtures.join(folder)).expect("the fixtures") {
                let file = file.expect("a fixture");
                fs::copy(file.path(), to.join(file.file_name())).expect("a copied fixture");
            }
        }
        folders
    }

    fn data(&self) -> PathBuf {
        self.0.path().join("data")
    }

    fn state(&self) -> PathBuf {
        self.0.path().join("state")
    }

    fn game(&self) -> PathBuf {
        self.0.path().join("game")
    }

    /// Replaces a data file the way the mod does: by renaming over it.
    fn write(&self, name: &str, contents: &str) {
        let new = self.data().join("new.tmp");
        fs::write(&new, contents).expect("a written file");
        fs::rename(new, self.data().join(name)).expect("a renamed file");
    }

    /// Writes the snapshot sample with `change` applied to it.
    fn change_snapshot(&self, change: impl FnOnce(&mut Value)) {
        let mut snapshot: Value = serde_json::from_str(SNAPSHOT).expect("the sample is JSON");
        change(&mut snapshot);
        self.write("snapshot.dat", &snapshot.to_string());
    }

    /// Writes the odds sample with `change` applied to it.
    fn change_odds(&self, change: impl FnOnce(&mut Value)) {
        let mut odds: Value = serde_json::from_str(ODDS).expect("the sample is JSON");
        change(&mut odds);
        self.write("odds.dat", &odds.to_string());
    }

    /// Sets a data file's modification time into the past.
    fn age(&self, name: &str, seconds: u64) {
        File::options()
            .write(true)
            .open(self.data().join(name))
            .and_then(|f| f.set_modified(SystemTime::now() - Duration::from_secs(seconds)))
            .expect("an older file");
    }

    /// Sets a data file's modification time into the future.
    fn postdate(&self, name: &str, seconds: u64) {
        File::options()
            .write(true)
            .open(self.data().join(name))
            .and_then(|f| f.set_modified(SystemTime::now() + Duration::from_secs(seconds)))
            .expect("a newer file");
    }

    fn remove(&self, name: &str) {
        fs::remove_file(self.data().join(name)).expect("a removed file");
    }
}

/// A running server.
struct Server {
    child: Child,
    stdin: Option<ChildStdin>,
    /// The lines of its stdout.
    lines: Receiver<String>,
    /// Every line received so far.
    seen: Vec<String>,
    last_id: u64,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn command() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_terra-invicta-advisor"));
    command
        // No test may ever find the real history.
        .env("HOME", "/nonexistent")
        .env_remove("XDG_DATA_HOME")
        // The same on Windows, with the game and the mod's files.
        .env_remove("LOCALAPPDATA")
        // Without it, Windows itself is asked. No folder can be made inside a file.
        .env(
            "USERPROFILE",
            concat!(env!("CARGO_BIN_EXE_terra-invicta-advisor"), "/nonexistent"),
        )
        .env_remove("ProgramFiles")
        .env_remove("ProgramFiles(x86)")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn wait(child: &mut Child) -> ExitStatus {
    let deadline = Instant::now() + PATIENCE;
    loop {
        if let Some(status) = child.try_wait().expect("the child's status") {
            return status;
        }
        assert!(Instant::now() < deadline, "the server did not exit");
        thread::sleep(Duration::from_millis(10));
    }
}

impl Server {
    fn spawn(folders: &Folders) -> Self {
        let mut command = command();
        command
            .arg("--data-dir")
            .arg(folders.data())
            .arg("--game-dir")
            .arg(folders.game())
            .arg("--state-dir")
            .arg(folders.state());
        Self::run(command)
    }

    fn run(mut command: Command) -> Self {
        let mut child = command
            .stderr(Stdio::inherit())
            .spawn()
            .expect("the server starts");
        let stdout = child.stdout.take().expect("a piped stdout");
        let (sender, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let line = line.expect("stdout is UTF-8");
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            stdin: child.stdin.take(),
            child,
            lines,
            seen: Vec::new(),
            last_id: 0,
        }
    }

    /// A server that has been through the MCP handshake.
    fn start(folders: &Folders) -> Self {
        let mut server = Self::spawn(folders);
        server.initialize();
        server
    }

    fn initialize(&mut self) -> Value {
        let result = self.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "0"},
            }),
        );
        self.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        result
    }

    fn send(&mut self, message: &Value) {
        let stdin = self.stdin.as_mut().expect("stdin is open");
        writeln!(stdin, "{message}").expect("the server reads stdin");
    }

    /// The `result` of one request.
    fn request(&mut self, method: &str, params: Value) -> Value {
        self.last_id += 1;
        let id = self.last_id;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        let line = self
            .lines
            .recv_timeout(PATIENCE)
            .unwrap_or_else(|e| panic!("no reply to {method}: {e}"));
        self.seen.push(line.clone());
        let mut reply: Value = serde_json::from_str(&line).expect("a JSON reply");
        assert_eq!(reply["id"], id, "a reply to something else: {reply}");
        assert!(reply.get("result").is_some(), "a protocol error: {reply}");
        reply["result"].take()
    }

    /// Whether a tool call failed, and the text it returned.
    fn call(&mut self, tool: &str, arguments: Value) -> (bool, String) {
        let result = self.request("tools/call", json!({"name": tool, "arguments": arguments}));
        let text = result["content"][0]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("{tool} returned no text: {result}"))
            .to_string();
        let failed = result["isError"] == true;
        if !failed {
            let structured: Value = serde_json::from_str(&text).expect("the text is JSON");
            assert_eq!(result["structuredContent"], structured, "{tool}");
        }
        (failed, text)
    }

    fn answer(&mut self, tool: &str, arguments: Value) -> Value {
        let (failed, text) = self.call(tool, arguments);
        assert!(!failed, "{tool} failed: {text}");
        serde_json::from_str(&text).expect("a JSON answer")
    }

    fn error(&mut self, tool: &str, arguments: Value) -> String {
        let (failed, text) = self.call(tool, arguments);
        assert!(failed, "{tool} did not fail: {text}");
        text
    }

    /// Closes stdin and waits for the server to exit, collecting the rest of
    /// its stdout.
    fn close(&mut self) -> ExitStatus {
        drop(self.stdin.take());
        let status = wait(&mut self.child);
        loop {
            match self.lines.recv_timeout(PATIENCE) {
                Ok(line) => self.seen.push(line),
                Err(RecvTimeoutError::Disconnected) => return status,
                Err(RecvTimeoutError::Timeout) => panic!("stdout was not closed"),
            }
        }
    }
}

const ABOUT_ME_OR_THE_RULES: [&str; 9] = [
    "nation_value",
    "nation_potential",
    "get_research",
    "evaluate_mission",
    "plan_missions",
    "check_plan",
    "lookup_template",
    "next_techs",
    "forecast_resources",
];

#[test]
fn lists_exactly_twenty_five_tools() {
    let folders = Folders::new();
    let mut server = Server::start(&folders);

    let result = server.request("tools/list", json!({}));
    let tools = result["tools"].as_array().expect("a list of tools");

    let mut names: Vec<&str> = tools.iter().filter_map(|t| t["name"].as_str()).collect();
    names.sort_unstable();
    let mut expected = every_tool().map(|(name, _)| name);
    expected.sort_unstable();
    assert_eq!(names, expected);
    for tool in tools {
        let name = &tool["name"];
        let reads_only = name != "notes";
        assert_eq!(tool["annotations"]["readOnlyHint"], reads_only, "{name}");
        let description = tool["description"].as_str().expect("a description");
        // The instructions say it for all. Here, where a gap would read as "there is none".
        assert!(
            ABOUT_ME_OR_THE_RULES.contains(&name.as_str().expect("a name"))
                || description.contains("your faction can see"),
            "{name} does not say its data is limited: {description}"
        );
        let schema = &tool["inputSchema"];
        assert_eq!(schema["type"], "object", "{name}");
        for (argument, property) in schema["properties"].as_object().expect("properties") {
            assert!(
                property["description"].is_string(),
                "{name}.{argument} has no description"
            );
        }
    }
    // A client sends the whole list to the model with every request.
    let length = json!(tools).to_string().chars().count();
    assert!(length <= 30_000, "{length}");
    let tool = |name: &str| {
        let found = tools.iter().find(|t| t["name"] == name);
        found.expect("a listed tool")
    };
    let odds = tool("evaluate_mission")["description"].as_str();
    for part in [
        "precomputed",
        "odds_age_seconds",
        "only rewritten during the mission phase",
        "odds_errors",
        "never evaluated",
        "affordable when the odds were computed",
        "usually because the sweep ran out of evaluations",
        "or because the game changed or a value could not be read",
    ] {
        assert!(odds.is_some_and(|d| d.contains(part)), "{part}: {odds:?}");
    }
    for (name, parts) in [
        (
            "campaign_summary",
            &["`threat_lights` is 0 to 5", "5 the highest"][..],
        ),
        ("get_nation", &["higher `sustainability` is better"]),
        (
            "get_research",
            &[
                "`visible_projects` includes locked",
                "`left_out`",
                "`include`",
            ],
        ),
        ("get_councilors", &["`traits`", "`unknown`", "partial list"]),
        (
            "get_habs",
            &["null `location`", "not in `unknown`", "in transit"],
        ),
        (
            "get_resources",
            &["where the game shows them", "`monthly_income_not_ready`"],
        ),
        (
            "evaluate_mission",
            &[
                "best 10",
                "`targets_ranked`",
                "`target`",
                "A negative target id is valid only until the next odds are written",
                "never matches one from `get_councilors`",
            ],
        ),
        (
            "plan_missions",
            &[
                "weight x chance",
                "no opinion",
                "`may_be_missing`",
                "`replaces`",
                "only rewritten during the mission phase",
            ],
        ),
        ("evaluate_mission", &["`extra_influence_lost_a_month`"]),
        ("campaign_summary", &["`control_point_budget`"]),
        ("get_resources", &["`control_point_budget`"]),
        (
            "get_nation",
            &[
                "`control_point_cost`",
                "so it drifts back",
                "only where you hold a control point",
                "it does not mean that you cannot invest",
            ],
        ),
        ("next_techs", &["`cut` says there was no room"]),
        (
            "lookup_template",
            &[
                "base costs",
                "`get_research`",
                "Go by the text",
                "often says nothing of gain or risk",
            ],
        ),
    ] {
        let description = tool(name)["description"].as_str().expect("a description");
        for part in parts {
            assert!(
                description.contains(part),
                "{name} lacks {part:?}: {description}"
            );
        }
    }
    let lookup = tool("lookup_template")["description"].as_str();
    for part in [
        "Some fields are left out",
        "list of modifiers may be incomplete",
        "costs and income may also be incomplete",
        "matched in English",
    ] {
        assert!(
            lookup.is_some_and(|d| d.contains(part)),
            "{part}: {lookup:?}"
        );
    }
    assert_eq!(
        tool("lookup_template")["inputSchema"]["properties"]["type"]["enum"],
        json!(["tech", "project", "hab_module", "mission", "trait"])
    );
    assert_eq!(
        tool("evaluate_mission")["inputSchema"]["required"],
        Value::Null
    );
}

/// The schemas do not say it, to keep the list short.
#[test]
fn every_tool_refuses_an_argument_that_it_does_not_have() {
    let folders = Folders::new();
    let mut server = Server::start(&folders);
    for (tool, mut arguments) in every_tool() {
        arguments["surprise"] = json!(1);
        let error = server.error(tool, arguments);
        assert!(error.contains("surprise"), "{tool}: {error}");
    }
}

#[test]
fn the_server_tells_the_advisor_how_far_to_trust_it() {
    let folders = Folders::new();
    let mut server = Server::spawn(&folders);

    let result = server.initialize();

    let instructions = result["instructions"].as_str().expect("instructions");
    for part in [
        "Only `notes` writes, in the server's own folder",
        "your faction can see",
        "unknown",
        "stale",
        "errors",
        "odds_errors",
        "no value here",
        "hidden from you",
        "not ready yet",
        "not covered",
        "failed to read",
        "not listed means none",
        "`left_out`",
        "`mod_warning`",
        "ALL proposed actions into one `check_plan`: it adds them to the missions already assigned (newest in `get_open_screen`)",
        "`evaluate_mission` counts only its own mission",
        "what is not known",
        "call `lookup_rules` without a query",
        "over your memory",
        "what to do now: `get_open_screen`",
        "A chat or phase starts: `briefing`, its `continuity` first",
        "unless a fact has changed: see `look_again_if`",
        "say first what was decided, which fact changed, why the new advice is better",
        "No strategy: say so, propose one from the goals and `search_log`",
        "record in `notes` what the player agreed to",
        "Another faction: `rivals`",
        "with `strategy` and `decisions`, once per chat",
        "two to four missions, with one reason each",
        "ruled out only when asked",
    ] {
        // Older clients cut the rest.
        let place = instructions.find(part);
        assert!(
            place.is_some_and(|place| place < 2000),
            "no {part:?} at the start of {instructions}"
        );
    }
    assert!(instructions.chars().count() <= 3950, "clients cut the end");
    // Data that a tool has must not be called missing, and each of these answers a common question.
    assert!(!instructions.contains("No tool"), "{instructions}");
    assert!(!instructions.contains("not exported"), "{instructions}");
    for tool in [
        "search_log",
        "plan_missions",
        "query",
        "research_path",
        "lookup_template",
        "get_space_bodies",
        "get_nation",
        "get_research",
        "next_techs",
        "changes",
        "rivals",
        "notes",
        "campaign_summary",
        "race",
        // A table of `query`.
        "research",
    ] {
        assert!(
            instructions.contains(&format!("`{tool}`")),
            "{tool}: {instructions}"
        );
    }
    assert!(instructions.contains("paused and keeps its progress"));
    assert_eq!(result["serverInfo"]["name"], "terra-invicta-advisor");
}

#[test]
fn every_tool_answers() {
    let folders = Folders::new();
    let mut server = Server::start(&folders);

    for (tool, arguments) in every_tool() {
        let answer = server.answer(tool, arguments);
        assert_eq!(answer["game_date"], "2027-03-15", "{tool}");
        assert_eq!(answer["stale"], false, "{tool}");
        assert!(answer["snapshot_age_seconds"].is_u64(), "{tool}: {answer}");
        assert_eq!(answer["errors"], json!([]), "{tool}");
        assert!(answer["data"].is_object(), "{tool}: {answer}");
    }
}

/// The file also lacks what later versions of the mod added.
#[test]
fn an_older_mod_is_said_once_in_each_answer() {
    let folders = Folders::new();
    folders.change_snapshot(|s| {
        s["mod_version"] = json!("0.0.1");
        for list in ["mission_log", "events", "orgs", "space_bodies"] {
            s.as_object_mut().expect("a snapshot").remove(list);
        }
        for faction in s["factions"].as_array_mut().expect("a list") {
            let faction = faction.as_object_mut().expect("a faction");
            faction.retain(|field, _| !field.starts_with("control_point_"));
        }
        for nation in s["nations"].as_array_mut().expect("a list") {
            let nation = nation.as_object_mut().expect("a nation");
            nation.remove("control_point_cost");
            nation.remove("investment_points_month");
        }
        for tech in s["research"]["techs"].as_array_mut().expect("a list") {
            let tech = tech.as_object_mut().expect("a tech");
            tech.retain(|field, _| field != "contributions" && !field.starts_with("my_"));
        }
        let research = s["research"].as_object_mut().expect("research");
        research.remove("project_slots");
        // It wrote no paused projects.
        let mine = research["my_projects"].as_array_mut().expect("a list");
        mine.truncate(1);
        for field in ["paused", "completed", "slot_number"] {
            mine[0].as_object_mut().expect("a project").remove(field);
        }
    });
    let mut server = Server::start(&folders);
    let older = |text: &str| text.matches("older than this server").count();
    for (tool, arguments) in every_tool() {
        if tool == "get_space_bodies" {
            assert_eq!(older(&server.error(tool, arguments)), 1);
            continue;
        }
        let answer = server.answer(tool, arguments);
        let warning = answer["mod_warning"].as_str().expect("a warning");
        assert!(warning.contains("update it and restart the game"), "{tool}");
        let text = answer.to_string();
        assert_eq!(older(&text), 1, "{tool}: {text}");
        assert_eq!(text.matches("mod is older").count(), 1, "{tool}: {text}");
    }
    let nation = server.answer("get_nation", json!({"nation": "South Korea"}));
    let fields = &nation["data"]["not_known"]["fields"];
    assert_eq!(fields, &json!(["investment_points_month"]));
    let research = server.answer("get_research", json!({}));
    assert!(research["data"]["not_known"]["fields"].is_array());
}

#[test]
fn a_current_or_unreadable_mod_version_is_no_warning_and_no_error() {
    let folders = Folders::new();
    let mut server = Server::start(&folders);
    for version in ["999.0.0", "nightly", ""] {
        folders.change_snapshot(|s| s["mod_version"] = json!(version));
        let answer = server.answer("campaign_summary", json!({}));
        assert_eq!(answer.get("mod_warning"), None, "{version}");
        assert_eq!(answer["errors"], json!([]), "{version}");
    }
}

#[test]
fn arguments_reach_the_tools() {
    let folders = Folders::new();
    folders.change_snapshot(|s| {
        s["research"]["visible_projects"]
            .as_array_mut()
            .expect("a list")
            .push(json!("Project_Kite"));
    });
    let mut server = Server::start(&folders);

    let nation = server.answer("get_nation", json!({"nation": "5002"}));
    assert_eq!(nation["data"]["nation"]["id"], 5002);
    for tool in ["get_councilors", "get_habs"] {
        let answer = server.answer(tool, json!({"faction": "Humanity First"}));
        assert_eq!(answer["data"]["faction"]["id"], 4002, "{tool}");
    }
    let research = server.answer("get_research", json!({"include": "visible_projects"}));
    assert!(research["data"]["visible_projects"].is_array());
    let parts = json!({"include": ["missions", "orgs"]});
    let councilors = server.answer("get_councilors", parts);
    assert!(councilors["data"]["mine"][0]["missions"].is_array());
    assert!(councilors["data"]["my_orgs"]["market"].is_array());
    let odds = server.answer(
        "evaluate_mission",
        json!({"councilor": "6001", "mission": "GainInfluence", "target": "North Korea"}),
    );
    assert_eq!(odds["data"]["target"]["id"], 5003);
    // 330 of the 340 Influence kept leaves too little for the spend of 16.
    let (_, arguments) = every_tool()
        .into_iter()
        .find(|(name, _)| *name == "plan_missions")
        .expect("listed");
    let plan = server.answer("plan_missions", arguments);
    let row = &plan["data"]["plan"]["missions"][0];
    assert_eq!(
        (&row["target"]["id"], &row["spend"]),
        (&json!(5001), &json!(0.0))
    );
    assert_eq!(row["chance"], 0.63);
    assert!(plan["data"]["odds_age_seconds"].is_u64(), "{plan}");
    for (kind, name) in [
        ("project", "Project_Kite"),
        ("hab_module", "Shed"),
        ("mission", "Advise"),
    ] {
        let record = server.answer("lookup_template", json!({"type": kind, "name": name}));
        assert_eq!(record["data"]["dataName"], name, "{kind}");
    }
}

/// The two tools must not differ in what they say of a hidden project.
#[test]
fn a_hidden_target_gets_the_answer_of_lookup_template() {
    let folders = Folders::new();
    let mut server = Server::start(&folders);

    for name in ["Project_HushedBeacon", "The Quiet Light", "No Such Thing"] {
        let path = server.error("research_path", json!({"target": name}));
        let lookup = server.error("lookup_template", json!({"type": "project", "name": name}));
        assert_eq!(path, lookup);
    }
}

#[test]
fn research_per_month_reaches_the_path() {
    let folders = Folders::new();
    let mut server = Server::start(&folders);

    let answer = server.answer(
        "research_path",
        json!({"target": "Lantern Theory", "research_per_month": "60"}),
    );

    assert_eq!(answer["data"]["total"]["points_left"], 600.0, "{answer}");
    assert_eq!(
        answer["data"]["total"]["months_if_all_your_research_went_into_it"],
        10.0
    );
}

#[test]
fn bad_arguments_are_tool_errors_that_say_what_is_wrong() {
    let folders = Folders::new();
    let mut server = Server::start(&folders);

    for (tool, arguments, part) in [
        ("get_nation", json!({}), "needs `nation`"),
        (
            "get_nation",
            json!({"nation": 5002}),
            "`nation` must be a string",
        ),
        (
            "get_habs",
            json!({"factions": "Humanity First"}),
            "no `factions`",
        ),
        (
            "lookup_template",
            json!({"type": "org", "name": "x"}),
            "hab_module",
        ),
        ("get_orgs", json!({}), "no tool named"),
        (
            "get_councilors",
            json!({"include": ["orgs", "everything"]}),
            "augmentations, missions, orgs",
        ),
        ("get_councilors", json!({"include": 3}), "3 is not one"),
        ("plan_missions", json!({}), "missing field `wanted`"),
        (
            "plan_missions",
            json!({"wanted": [{"mission": "Sleepwalks"}]}),
            "No mission matches",
        ),
        ("query", json!({"table": "orgs"}), "`table` must be one of"),
    ] {
        let error = server.error(tool, arguments);
        assert!(error.contains(part), "no {part:?} in: {error}");
    }
}

#[test]
fn failed_reads_are_reported_with_every_answer() {
    let folders = Folders::new();
    folders.change_odds(|o| o["errors"] = json!(["Purge: read failed"]));
    folders.change_snapshot(|s| s["errors"] = json!(["nations: read failed"]));
    let mut server = Server::start(&folders);

    for (tool, arguments) in every_tool() {
        let answer = server.answer(tool, arguments);
        assert_eq!(answer["errors"], json!(["nations: read failed"]), "{tool}");
        assert_eq!(answer["data"].get("errors"), None, "{tool} repeats them");
        let from_odds = ["evaluate_mission", "plan_missions"].contains(&tool);
        let sweep = from_odds.then(|| json!(["Purge: read failed"]));
        assert_eq!(answer["data"].get("odds_errors"), sweep.as_ref(), "{tool}");
    }
    // A refusal can be caused by the failed read, and so must not read as
    // "there is none".
    for (tool, arguments) in [
        ("get_nation", json!({"nation": "Atlantis"})),
        (
            "lookup_template",
            json!({"type": "project", "name": "Project_Kite"}),
        ),
    ] {
        let error = server.error(tool, arguments);
        assert!(error.contains("nations: read failed"), "{tool}: {error}");
    }
}

#[test]
fn stale_snapshot_is_flagged_but_answered() {
    let folders = Folders::new();
    folders.age("snapshot.dat", 100);
    let mut server = Server::start(&folders);

    for (tool, arguments) in every_tool() {
        let answer = server.answer(tool, arguments);
        assert_eq!(answer["stale"], true, "{tool}");
        assert!(
            answer["snapshot_age_seconds"].as_u64() >= Some(100),
            "{tool}"
        );
        assert!(answer["data"].is_object(), "{tool}: {answer}");
    }
}

#[test]
fn a_snapshot_from_the_future_is_stale_because_the_clocks_disagree() {
    let folders = Folders::new();
    folders.postdate("snapshot.dat", 600);
    let mut server = Server::start(&folders);

    for (tool, arguments) in every_tool() {
        let answer = server.answer(tool, arguments);
        assert_eq!(answer["stale"], true, "{tool}");
        let warning = answer["clock_warning"].as_str();
        assert!(
            warning.is_some_and(|w| w.contains("clocks")),
            "{tool}: {answer}"
        );
    }
    let error = server.error("get_nation", json!({"nation": "Atlantis"}));
    assert!(error.contains("clocks"), "{error}");
    assert!(!error.contains("0 seconds old"), "{error}");
}

#[test]
fn odds_from_the_future_say_that_the_clocks_disagree() {
    let folders = Folders::new();
    folders.postdate("odds.dat", 600);
    let mut server = Server::start(&folders);

    let answer = server.answer(
        "evaluate_mission",
        json!({"councilor": "6001", "mission": "GainInfluence"}),
    );
    let warning = answer["data"]["odds_clock_warning"].as_str();
    assert!(warning.is_some_and(|w| w.contains("clocks")), "{answer}");
    assert_eq!(answer.get("clock_warning"), None, "the snapshot is current");

    let error = server.error(
        "evaluate_mission",
        json!({"councilor": "6001", "mission": "Nonesuch"}),
    );
    assert!(error.contains("clocks"), "{error}");
    assert!(!error.contains("seconds ago"), "{error}");
}

#[test]
fn a_refusal_from_a_stale_snapshot_says_how_old_it_is() {
    let folders = Folders::new();
    folders.change_snapshot(|s| s["errors"] = json!(["nations: read failed"]));
    let mut server = Server::start(&folders);
    let refused = [
        ("get_nation", json!({"nation": "Atlantis"})),
        (
            "lookup_template",
            json!({"type": "tech", "name": "Nonesuch"}),
        ),
    ];
    for (tool, arguments) in refused.clone() {
        let error = server.error(tool, arguments);
        assert!(!error.contains("stale"), "{tool}: fresh data: {error}");
    }

    folders.age("snapshot.dat", 100);

    for (tool, arguments) in refused {
        let error = server.error(tool, arguments);
        for part in [
            "stale",
            " seconds old",
            "2027-03-15",
            "nations: read failed",
        ] {
            assert!(error.contains(part), "{tool}: no {part:?} in: {error}");
        }
        let age = error
            .split(" seconds old")
            .next()
            .and_then(|before| before.rsplit(' ').next())
            .and_then(|age| age.parse::<u64>().ok());
        assert!(age >= Some(100), "{tool}: {error}");
    }
}

#[test]
fn missing_snapshot_is_a_tool_error() {
    let folders = Folders::new();
    folders.remove("snapshot.dat");
    let mut server = Server::start(&folders);

    for (tool, arguments) in every_tool() {
        if tool.starts_with("lookup_") {
            continue;
        }
        let error = server.error(tool, arguments);
        for part in ["snapshot.dat", "Start the game"] {
            assert!(error.contains(part), "{tool}: no {part:?} in: {error}");
        }
    }
}

#[test]
fn techs_and_missions_are_looked_up_without_a_usable_snapshot() {
    let folders = Folders::new();
    folders.remove("snapshot.dat");
    let mut server = Server::start(&folders);

    for (snapshot, reason) in [(None, "does not exist"), (Some("{}"), "format_version")] {
        if let Some(contents) = snapshot {
            folders.write("snapshot.dat", contents);
        }
        for (kind, name) in [("tech", "OpenSky"), ("mission", "Advise")] {
            let answer = server.answer("lookup_template", json!({"type": kind, "name": name}));
            assert_eq!(answer["data"]["dataName"], name);
            let note = answer["note"].as_str().expect("a note");
            assert!(note.contains(reason), "no {reason:?} in: {note}");
            assert_eq!(answer.get("stale"), None, "there is no snapshot to date");
        }
        for (kind, name) in [("project", "Project_Kite"), ("hab_module", "Shed")] {
            let error = server.error("lookup_template", json!({"type": kind, "name": name}));
            assert!(error.contains(reason), "no {reason:?} in: {error}");
        }
        let error = server.error(
            "lookup_template",
            json!({"type": "tech", "name": "Nonesuch"}),
        );
        assert!(error.contains(reason), "no {reason:?} in: {error}");
    }
}

#[test]
fn rules_are_looked_up_and_say_what_research_hides() {
    let folders = Folders::new();
    let mut server = Server::start(&folders);

    let list = server.answer("lookup_rules", json!({}));
    assert!(list["data"]["primer"].is_string(), "{list}");
    assert!(!list.to_string().contains("Ember"), "{list}");
    let hidden = server.error("lookup_rules", json!({"query": "Ember"}));
    let made_up = server.error("lookup_rules", json!({"query": "Qqqq"}));
    assert_eq!(hidden.replace("Ember", "?"), made_up.replace("Qqqq", "?"));

    let decisions = server.answer("lookup_rules", json!({"query": "decisions"}));
    assert_eq!(decisions["data"]["title"], "decisions");

    folders.change_snapshot(|s| s["research"]["finished_techs"] = json!(["EmberCraft"]));
    let ember = server.answer("lookup_rules", json!({"query": "Ember"}));
    assert_eq!(ember["data"]["title"], "Ember");

    folders.remove("snapshot.dat");
    let stores = server.answer("lookup_rules", json!({"query": "Stores", "part": "1"}));
    assert_eq!(stores["data"]["title"], "Stores");
    let note = stores["note"].as_str().expect("a note");
    assert!(
        note.contains("left out") && note.contains("snapshot.dat"),
        "{note}"
    );
    let error = server.error("lookup_rules", json!({"query": "Ember"}));
    assert!(error.contains("No campaign data was used"), "{error}");
}

#[test]
fn missing_odds_say_when_they_are_written() {
    let folders = Folders::new();
    folders.remove("odds.dat");
    let mut server = Server::start(&folders);

    let error = server.error(
        "evaluate_mission",
        json!({"councilor": "6001", "mission": "Advise"}),
    );

    for part in ["odds.dat", "during the mission phase", "campaign is loaded"] {
        assert!(error.contains(part), "no {part:?} in: {error}");
    }
}

#[test]
fn old_odds_are_dated_but_not_called_stale() {
    let folders = Folders::new();
    folders.change_odds(|o| o["game_date"] = json!("2027-03-01"));
    folders.age("odds.dat", 5000);
    let mut server = Server::start(&folders);

    let answer = server.answer(
        "evaluate_mission",
        json!({"councilor": "6001", "mission": "GainInfluence"}),
    );
    assert!(
        answer["data"]["odds_age_seconds"].as_u64() >= Some(5000),
        "{answer}"
    );
    assert_eq!(answer["stale"], false, "staleness is the snapshot's alone");

    for (councilor, mission, target) in [
        ("6001", "Nonesuch", None),
        ("6001", "GainInfluence", Some("Atlantis")),
    ] {
        let error = server.error(
            "evaluate_mission",
            json!({"councilor": councilor, "mission": mission, "target": target}),
        );
        for part in ["odds are dated 2027-03-01", " seconds ago"] {
            assert!(error.contains(part), "no {part:?} in: {error}");
        }
        let age = error
            .split(" seconds ago")
            .next()
            .and_then(|before| before.rsplit(' ').next())
            .and_then(|age| age.parse::<u64>().ok());
        assert!(age >= Some(5000), "{error}");
        assert!(!error.contains("stale"), "{error}");
    }
}

#[test]
fn errors_logged_by_the_mcp_library_reach_stderr() {
    let folders = Folders::new();
    let mut child = command()
        .arg("--data-dir")
        .arg(folders.data())
        .arg("--game-dir")
        .arg(folders.game())
        .spawn()
        .expect("the server starts");
    let mut stdin = child.stdin.take().expect("a piped stdin");
    let mut stdout = BufReader::new(child.stdout.take().expect("a piped stdout"));
    writeln!(
        stdin,
        "{}",
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "test", "version": "0"},
        }})
    )
    .expect("the server reads stdin");
    let mut reply = String::new();
    stdout.read_line(&mut reply).expect("a reply");
    // With nobody reading stdout, the next reply cannot be written. Another test that starts a
    // server at this moment can hold a copy of the pipe until its `exec`, so ask again.
    drop(stdout);
    let (found, logged) = mpsc::channel();
    let stderr = child.stderr.take().expect("a piped stderr");
    thread::spawn(move || {
        let lines = BufReader::new(stderr).lines().map_while(Result::ok);
        for line in lines.filter(|line| line.contains("ERROR")) {
            let _ = found.send(line);
        }
    });
    // The server may be gone after the first one.
    let _ = writeln!(
        stdin,
        "{}",
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"})
    );
    let has_logged = (0..50).any(|id| {
        let list = json!({"jsonrpc": "2.0", "id": id + 2, "method": "tools/list"});
        let _ = writeln!(stdin, "{list}");
        logged.recv_timeout(Duration::from_millis(200)).is_ok()
    });
    drop(stdin);
    wait(&mut child);
    assert!(has_logged, "nothing was logged");
}

#[test]
fn file_replaced_between_calls_is_picked_up() {
    let folders = Folders::new();
    let mut server = Server::start(&folders);
    let before = server.answer("campaign_summary", json!({}));

    folders.change_snapshot(|s| s["game_date"] = json!("2027-04-01"));
    let after = server.answer("campaign_summary", json!({}));

    assert_eq!(before["game_date"], "2027-03-15");
    assert_eq!(after["game_date"], "2027-04-01");
}

#[test]
fn stdout_is_only_json_rpc() {
    let folders = Folders::new();
    let mut server = Server::start(&folders);
    server.request("tools/list", json!({}));
    for (tool, arguments) in every_tool() {
        server.call(tool, arguments);
    }
    folders.write("snapshot.dat", "not JSON");
    server.call("campaign_summary", json!({}));
    // Not a request at all.
    server.send(&json!("noise"));

    let status = server.close();

    assert!(status.success(), "{status}");
    assert!(!server.seen.is_empty());
    for line in &server.seen {
        let message: Value = serde_json::from_str(line).expect("a line of JSON");
        assert_eq!(message["jsonrpc"], "2.0", "{line}");
    }
}

#[test]
fn closing_stdin_before_the_handshake_exits_cleanly() {
    let folders = Folders::new();
    let mut server = Server::spawn(&folders);

    let status = server.close();

    assert!(status.success(), "{status}");
    assert_eq!(server.seen, Vec::<String>::new());
}

#[test]
fn bad_command_line_prints_usage_to_stderr_and_fails() {
    for arguments in [
        &[][..],
        &["--data-dir", "d"],
        &["--game-dir", "g"],
        &["--data-dir", "d", "--game-dir"],
        &["--verbose"],
        &["--data-dir", "d", "--game-dir", "g", "--verbose"],
        &["--data-dir", "d", "--data-dir", "e", "--game-dir", "g"],
    ] {
        // These are right on Windows, and would find a game that is installed there.
        let is_short = [&[][..], &["--data-dir", "d"], &["--game-dir", "g"]].contains(&arguments);
        if cfg!(windows) && is_short {
            continue;
        }
        let (status, stdout, stderr) = run_to_the_end(arguments);
        assert_eq!(status.code(), Some(2), "{arguments:?}");
        assert_eq!(stdout, "", "{arguments:?}");
        assert!(stderr.contains("Usage:"), "{arguments:?}: {stderr}");
    }
}

/// Somebody at a terminal asked for it: this is no MCP session.
#[test]
fn help_is_printed_to_stdout() {
    for flag in ["--help", "-h"] {
        let (status, stdout, stderr) = run_to_the_end(&[flag]);
        assert!(status.success(), "{status}");
        assert!(stdout.starts_with("Usage:"), "{stdout}");
        assert_eq!(stderr, "");
    }
}

/// How it exits, and what it wrote to stdout and stderr.
fn run_to_the_end(arguments: &[&str]) -> (ExitStatus, String, String) {
    let mut child = command()
        .args(arguments)
        .spawn()
        .expect("the server starts");
    let status = wait(&mut child);
    let (mut stdout, mut stderr) = (String::new(), String::new());
    let pipe = child.stdout.as_mut().expect("a piped stdout");
    pipe.read_to_string(&mut stdout).expect("readable");
    let pipe = child.stderr.as_mut().expect("a piped stderr");
    pipe.read_to_string(&mut stderr).expect("readable");
    (status, stdout, stderr)
}

/// Without a command line, as the usual install on Windows needs none, and with no more variables
/// than the MCP SDK for TypeScript passes on (`DEFAULT_INHERITED_ENV_VARS` in its `stdio.ts`).
#[cfg(windows)]
#[test]
fn the_usual_places_are_used_on_windows() {
    let folders = Folders::new();
    let root = folders.0.path();
    let data = root.join("AppData/LocalLow/Pavonis Interactive/TerraInvicta");
    fs::create_dir_all(&data).unwrap();
    fs::rename(folders.data(), data.join("TerraInvictaAdvisor")).unwrap();
    let common = root.join("Program Files (x86)/Steam/steamapps/common");
    fs::create_dir_all(&common).unwrap();
    fs::rename(folders.game(), common.join("Terra Invicta")).unwrap();
    let mut command = command();
    command.env_clear();
    for name in [
        "APPDATA",
        "HOMEDRIVE",
        "HOMEPATH",
        "PATH",
        "PROCESSOR_ARCHITECTURE",
        "SYSTEMDRIVE",
        "SYSTEMROOT",
        "TEMP",
        "USERNAME",
    ] {
        command.envs(std::env::var_os(name).map(|value| (name, value)));
    }
    command
        .env("USERPROFILE", root)
        .env("LOCALAPPDATA", root)
        .env("PROGRAMFILES", root.join("Program Files"));
    let mut server = Server::run(command);
    server.initialize();
    server.answer("campaign_summary", json!({}));
    server.answer(
        "lookup_template",
        json!({"type": "tech", "name": "OpenSky"}),
    );
    assert!(root.join("terra-invicta-advisor/campaign-1").exists());
}

/// Over the real process: the record of one call is there for the next server.
#[test]
fn changes_since_an_earlier_run_are_told() {
    let folders = Folders::new();
    let mut server = Server::start(&folders);
    let first = server.answer("changes", json!({}))["data"].clone();
    assert_eq!(first["changes"], "None that were asked for.");
    drop(server);
    folders.change_snapshot(|s| {
        s["game_date"] = json!("2027-03-20");
        s["habs"][1]["name"] = json!("Peary Base");
        s["habs"][1]["id"] = json!(7050);
    });
    let mut server = Server::start(&folders);
    let data = server.answer("changes", json!({"kinds": ["space"]}))["data"].clone();
    assert_eq!(data["from"], "2027-03-15", "{data}");
    assert!(data["space"].to_string().contains("Peary Base"), "{data}");
}

#[test]
fn a_state_folder_that_cannot_be_used_stops_no_tool() {
    let folders = Folders::new();
    fs::write(folders.state(), "a file, not a folder").expect("a file");
    let mut server = Server::start(&folders);
    for (name, arguments) in every_tool() {
        if name == "notes" {
            let error = server.error(name, arguments);
            assert!(error.contains("The notes cannot be reached"), "{error}");
        } else {
            server.answer(name, arguments);
        }
    }
    let data = server.answer("changes", json!({}))["data"].clone();
    assert!(
        data["why"]
            .as_str()
            .is_some_and(|w| w.contains("No history is kept")),
        "{data}"
    );
}

#[test]
fn the_summary_says_that_the_notes_cannot_be_reached() {
    let folders = Folders::new();
    folders.change_snapshot(|s| s["errors"] = json!(["the list of known habs could not be read"]));
    let mut server = Server::start(&folders);
    let summary = server.answer("campaign_summary", json!({}));
    let line = &summary["data"]["continuity"]["notes_not_known"];
    assert!(line.to_string().contains("cannot be reached"), "{line}");
}

/// What the player looks at is for the moment only.
#[test]
fn the_open_screen_is_never_stored() {
    let folders = Folders::new();
    let mut screen: Value = serde_json::from_str(SCREEN).expect("JSON");
    screen["dialogs"] = json!([]);
    screen["chosen"] = json!([{"kind": "hab", "id": 1, "name": "MARKED SELECTION", "data_name": null, "nation": null}]);
    folders.write("screen.dat", &screen.to_string());
    let mut server = Server::start(&folders);
    let open = server.answer("get_open_screen", json!({}));
    assert!(open.to_string().contains("MARKED SELECTION"), "{open}");
    for (tool, arguments) in every_tool() {
        server.call(tool, arguments);
    }
    server.answer(
        "notes",
        json!({"action": "add", "kind": "goal", "text": "A goal"}),
    );
    let campaign = folders.state().join("campaign-1");
    for file in ["history.jsonl", "log.jsonl", "notes.json"] {
        let text = fs::read_to_string(campaign.join(file)).expect("a file of the history");
        assert!(
            !text.is_empty() && !text.contains("MARKED SELECTION"),
            "{file}"
        );
    }
}

#[test]
fn an_open_goal_is_in_the_summary() {
    let folders = Folders::new();
    let mut server = Server::start(&folders);
    let before = server.answer("campaign_summary", json!({}));
    let none = &before["data"]["continuity"]["strategy"];
    assert!(none.to_string().contains("None is recorded"), "{none}");
    let goal = json!({"action": "add", "kind": "goal", "text": "Found a base on Luna"});
    server.answer("notes", goal);
    let after = server.answer("campaign_summary", json!({}));
    let told = &after["data"]["continuity"];
    assert_eq!(told["goals"], json!(["1: Found a base on Luna"]));
    assert!(told["how"].to_string().contains("not facts"), "{told}");
}

const TALLINN: &str = "Unknown (Tallinn, Estonia)";
const OSLO: &str = "Unknown (Oslo, Norway)";

impl Folders {
    /// Odds of one councilor for Investigate Councilor on these targets.
    fn unidentified(&self, targets: &[(i64, &str)]) {
        self.change_odds(|odds| {
            let mut entry = odds["entries"][0].clone();
            entry["mission"] = json!("InvestigateCouncilor");
            entry["mission_name"] = json!("Investigate Councilor");
            entry["certain"] = json!(false);
            entry["resource"] = json!("Operations");
            entry["chances"] = json!([{"spend": 0.0, "chance": 0.7}]);
            let entries = targets.iter().map(|(id, name)| {
                let mut entry = entry.clone();
                entry["target"] = json!({ "id": id, "name": name });
                entry
            });
            odds["entries"] = entries.collect();
        });
    }
}

/// What each tool that takes a target says of `target`. A refusal can be an error of the tool or a
/// text in its answer.
fn asked_everywhere(server: &mut Server, target: &str) -> Vec<(&'static str, String)> {
    let mission = "Investigate Councilor";
    [
        (
            "evaluate_mission",
            json!({"mission": mission, "target": target}),
        ),
        (
            "evaluate_mission",
            json!({"mission": mission, "target": target, "councilor": "Amara"}),
        ),
        (
            "check_plan",
            json!({"missions": [{"councilor": "Amara", "mission": mission, "target": target}]}),
        ),
        (
            "plan_missions",
            json!({"wanted": [{"mission": mission, "target": target}]}),
        ),
        ("briefing", json!({"targets": [target]})),
    ]
    .into_iter()
    .map(|(tool, arguments)| {
        let says = server.call(tool, arguments).1;
        // Its other parts name targets too.
        let says = if tool == "briefing" {
            let answer: Value = serde_json::from_str(&says).expect("JSON");
            answer["data"]["targets"].to_string()
        } else {
            says
        };
        (tool, says)
    })
    .collect()
}

const REFUSED: &str = "end with the next odds";

fn number_of(server: &mut Server, name: &str) -> String {
    let answer = server.answer(
        "evaluate_mission",
        json!({"mission": "Investigate Councilor", "target": name}),
    );
    answer["data"]["target"]["id"].to_string()
}

#[test]
fn the_number_of_an_unidentified_target_ends_with_the_odds_that_it_came_from() {
    let folders = Folders::new();
    folders.unidentified(&[(-1010, TALLINN), (-1011, OSLO)]);
    let mut server = Server::start(&folders);
    // By the name, which only one has, and with its number while the odds are the same.
    let number = number_of(&mut server, TALLINN);
    for target in [TALLINN, number.as_str()] {
        for (tool, says) in asked_everywhere(&mut server, target) {
            assert!(
                says.contains("Tallinn") && !says.contains(REFUSED),
                "{tool}: {says}"
            );
        }
    }
    // A number of the file itself was never given out.
    for (tool, says) in asked_everywhere(&mut server, "-1010") {
        assert!(says.contains(REFUSED), "{tool}: {says}");
    }
    // The next sweep numbers them anew, and in another order.
    folders.unidentified(&[(-1010, OSLO), (-1011, TALLINN)]);
    let now = number_of(&mut server, OSLO);
    for (tool, says) in asked_everywhere(&mut server, &number) {
        assert!(says.contains(REFUSED), "{tool}: {says}");
        assert!(says.contains(&format!("{OSLO}: {now}")), "{tool}: {says}");
    }
    drop(server);
    let mut server = Server::start(&folders);
    for (tool, says) in asked_everywhere(&mut server, &now) {
        assert!(says.contains(REFUSED), "{tool}: {says}");
    }
}

#[test]
fn two_unidentified_ones_at_a_place_are_refused_by_name_with_their_numbers() {
    let folders = Folders::new();
    folders.unidentified(&[(-1010, OSLO), (-1011, OSLO)]);
    let mut server = Server::start(&folders);
    for (tool, says) in asked_everywhere(&mut server, OSLO) {
        let numbers = says.matches("(id -").count();
        assert_eq!(numbers, 2, "{tool}: {says}");
    }
}

#[test]
fn a_number_of_get_councilors_as_a_target_leads_to_the_right_one_only_if_it_is_certain() {
    let folders = Folders::new();
    let place = |s: &Value| s["councilors"][2]["location"].as_str().unwrap().to_string();
    let sample: Value = serde_json::from_str(SNAPSHOT).unwrap();
    let there = format!("Unknown ({}, Somewhere)", place(&sample));
    folders.unidentified(&[(-1010, &there), (-1011, OSLO)]);
    let mut server = Server::start(&folders);
    let number = number_of(&mut server, &there);
    for (tool, says) in asked_everywhere(&mut server, "-1") {
        assert!(
            says.contains("a number of `get_councilors`"),
            "{tool}: {says}"
        );
        assert!(
            says.contains(&format!("The one there now is target {number}.")),
            "{tool}: {says}"
        );
    }
    folders.unidentified(&[(-1010, &there), (-1011, &there)]);
    for (tool, says) in asked_everywhere(&mut server, "-1") {
        assert!(
            says.contains("a number of `get_councilors`"),
            "{tool}: {says}"
        );
        assert!(!says.contains("target -"), "{tool}: {says}");
    }
}

#[test]
fn short_names_find_the_nation_and_never_the_middle_of_another_word() {
    let folders = Folders::new();
    folders.change_snapshot(|s| {
        s["nations"][0]["name"] = json!("United States of America");
        let member = json!({"id": s["nations"][1]["id"], "name": s["nations"][1]["name"]});
        s["federations"] = json!([{"id": 9, "name": "European Union", "leader": member,
            "members": [member], "leader_can_veto": false}]);
    });
    folders.unidentified(&[
        (5001, "United States of America"),
        (7001, "Lusaka, Zambia"),
        (7002, "Zeus Instruments"),
    ]);
    let mut server = Server::start(&folders);
    for target in ["USA", "US", "united states"] {
        for (tool, says) in asked_everywhere(&mut server, target) {
            assert!(
                says.contains("United States of America"),
                "{tool} {target}: {says}"
            );
            assert!(!says.contains("Lusaka"), "{tool} {target}: {says}");
        }
    }
    for (tool, says) in asked_everywhere(&mut server, "EU") {
        assert!(
            says.contains("European Union is a federation"),
            "{tool}: {says}"
        );
        assert!(
            says.contains("South Korea") && !says.contains("Zeus"),
            "{tool}: {says}"
        );
    }
}

#[test]
fn a_part_of_two_nations_names_both_where_neither_is_a_target() {
    let folders = Folders::new();
    folders.unidentified(&[(7001, "Georgia"), (7002, "Jordan")]);
    let mut server = Server::start(&folders);
    for (tool, says) in asked_everywhere(&mut server, "Korea") {
        assert!(
            says.contains("North Korea") && says.contains("South Korea"),
            "{tool}: {says}"
        );
        assert!(!says.contains("Georgia"), "{tool}: {says}");
        if tool != "briefing" {
            assert!(says.contains("neither is a valid target"), "{tool}: {says}");
        }
    }
}

#[test]
fn tools_for_a_nation_know_short_names_and_federations() {
    let folders = Folders::new();
    folders.change_snapshot(|s| {
        s["nations"][0]["name"] = json!("United States of America");
        s["federations"][0]["name"] = json!("European Union");
    });
    let mut server = Server::start(&folders);
    for tool in ["get_nation", "nation_value"] {
        let (_, says) = server.call(tool, json!({"nation": "USA"}));
        assert!(
            says.contains("\"name\":\"United States of America\""),
            "{tool}: {says}"
        );
        let (_, says) = server.call(tool, json!({"nation": "EU"}));
        assert!(
            says.contains("European Union is a federation, not a nation"),
            "{tool}: {says}"
        );
        assert!(says.contains("South Korea"), "{tool}: {says}");
    }
}

use std::fs;

use serde_json::{Value, json};
use tempfile::TempDir;

use super::*;

const SNAPSHOT: &str = include_str!("../../../contract/samples/snapshot.json");

/// A campaign in a temporary folder, and the state folder beside it.
pub(crate) struct World {
    dir: TempDir,
    pub snapshot: Value,
    writes: u64,
}

impl World {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("data")).unwrap();
        let mut snapshot: Value = serde_json::from_str(SNAPSHOT).unwrap();
        snapshot["mission_phase_active"] = json!(false);
        // Each test says itself which campaign and session it is.
        for field in ["campaign_id", "session_start_date"] {
            snapshot.as_object_mut().unwrap().remove(field);
        }
        // As before the game has worked it out.
        snapshot["factions"][2]["monthly_income"] = Value::Null;
        snapshot["factions"][2]["unknown"] = json!(["monthly_income"]);
        Self {
            dir,
            snapshot,
            writes: 0,
        }
    }

    pub fn store(&self) -> Store {
        Store {
            data_dir: self.dir.path().join("data"),
        }
    }

    pub fn root(&self) -> PathBuf {
        self.dir.path().join("state")
    }

    pub fn history(&self) -> History {
        History::new(Some(&self.root()), &[self.dir.path().join("data")])
    }

    /// Another server, which has seen the present files.
    pub fn history_that_saw(&self) -> History {
        let history = self.history();
        history.observe(&self.store());
        history
    }

    /// Writes the snapshot of `date` and lets `history` see it.
    pub fn on(&mut self, history: &History, date: &str) {
        self.snapshot["game_date"] = json!(date);
        self.snapshot["pass_start_date"] = json!(date);
        self.write();
        history.observe(&self.store());
    }

    pub fn write(&mut self) {
        let path = self.store().data_dir.join("snapshot.dat");
        fs::write(&path, self.snapshot.to_string()).unwrap();
        // Two writes can fall in one tick of the clock.
        self.writes += 1;
        let time =
            std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000 + self.writes);
        fs::File::options()
            .write(true)
            .open(path)
            .and_then(|file| file.set_modified(time))
            .unwrap();
    }

    /// Another file of the mod.
    pub fn put(&mut self, name: &str, contents: &Value) {
        let path = self.store().data_dir.join(name);
        fs::write(&path, contents.to_string()).unwrap();
        self.writes += 1;
        let time =
            std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000 + self.writes);
        let file = fs::File::options().write(true).open(path).unwrap();
        file.set_modified(time).unwrap();
    }

    pub fn load_a_save(&mut self, session: &str) {
        self.snapshot["session"] = json!(session);
    }

    pub fn typed(&self) -> Snapshot {
        self.store().snapshot().unwrap().value
    }

    /// Makes the file as an older server, which did not keep this section, would have.
    pub fn forget_section(&self, section: &str) {
        let lines = self.text(1);
        let lines = lines.lines().map(|line| {
            let mut line: Value = serde_json::from_str(line).unwrap();
            if let Some(content) = line["content"].as_object_mut() {
                content.remove(section);
            }
            format!("{line}\n")
        });
        fs::write(self.file(1), lines.collect::<String>()).unwrap();
    }

    fn file(&self, campaign: u32) -> PathBuf {
        self.root()
            .join(format!("campaign-{campaign}/history.jsonl"))
    }

    fn text(&self, campaign: u32) -> String {
        fs::read_to_string(self.file(campaign)).unwrap()
    }
}

/// The dates of the records in use, with an `s` for those of stocks.
fn dates(history: &History, world: &World) -> Vec<String> {
    let mut dates = Vec::new();
    history.read(&world.typed(), |past, _| {
        past.unwrap()
            .walk(|record| {
                let stocks = matches!(record.content, Content::Stocks(_));
                dates.push(format!("{}{}", record.date, if stocks { "s" } else { "" }));
            })
            .unwrap();
    });
    dates
}

fn problem(history: &History, world: &World) -> Option<String> {
    history.read(&world.typed(), |_, problem| problem)
}

#[test]
fn stocks_are_kept_daily_and_the_rest_by_phase_and_week() {
    let mut world = World::new();
    let history = world.history();
    for date in ["2027-01-01", "2027-01-01", "2027-01-02", "2027-01-08"] {
        world.on(&history, date);
    }
    world.snapshot["mission_phase_active"] = json!(true);
    world.on(&history, "2027-01-09");
    world.on(&history, "2027-01-10");
    world.snapshot["mission_phase_active"] = json!(false);
    world.on(&history, "2027-01-10");
    assert_eq!(
        dates(&history, &world),
        [
            "2027-01-01",
            "2027-01-01s",
            "2027-01-02s",
            "2027-01-08",
            "2027-01-08s",
            "2027-01-09",
            "2027-01-09s",
            "2027-01-10s",
            "2027-01-10",
        ]
    );
    assert_eq!(problem(&history, &world), None);
}

#[test]
fn a_change_is_only_what_differs_and_the_state_is_whole_again() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-01-01");
    world.snapshot["nations"][1]["control_points"][0]["faction"] =
        json!({"id": 4002, "name": "Humanity First"});
    world.snapshot["habs"].as_array_mut().unwrap().remove(0);
    world.on(&history, "2027-01-08");
    let text = world.text(1);
    let change = text
        .lines()
        .find(|line| line.contains("\"change\""))
        .unwrap();
    assert!(!change.contains("North Korea\",\"nuclear"), "{change}");
    assert!(change.contains("\"7001\":null"), "{change}");

    let mut last = State::new();
    history.read(&world.typed(), |past, _| {
        let past = past.unwrap();
        past.walk(|record| {
            if let Content::State { state, .. } = record.content {
                last = state.clone();
            }
        })
        .unwrap();
    });
    assert_eq!(
        last,
        record::state(&serde_json::to_value(world.typed()).unwrap())
    );
}

/// A damaged file costs at most a month.
#[test]
fn a_full_record_comes_once_a_month() {
    let mut world = World::new();
    let history = world.history();
    for week in 0..6 {
        let date = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap() + chrono::Days::new(week * 7);
        world.on(&history, &date.to_string());
    }
    assert_eq!(world.text(1).matches("\"full\"").count(), 2);
}

/// Their numbers are new in each file, and a count or place would tell of them too.
#[test]
fn an_unidentified_councilor_is_never_kept() {
    let mut world = World::new();
    let councilors = world.snapshot["councilors"].as_array().unwrap().clone();
    let is_hidden = |c: &&Value| c["id"].as_i64().unwrap() < 0;
    let mut hidden = councilors
        .iter()
        .find(is_hidden)
        .expect("one in the sample")
        .clone();
    hidden["location"] = json!("Reykjavik");
    world.snapshot["councilors"]
        .as_array_mut()
        .unwrap()
        .push(hidden);
    let history = world.history();
    world.on(&history, "2027-01-01");
    let text = world.text(1);
    assert!(
        !text.contains("Reykjavik") && !text.contains("Unknown"),
        "{text}"
    );
    assert!(text.contains("Viktor Hale"));
    // The same text without any of them.
    let with = record::state(&world.snapshot);
    world.snapshot["councilors"]
        .as_array_mut()
        .unwrap()
        .retain(|c| c["id"].as_i64().unwrap() > 0);
    assert_eq!(with, record::state(&world.snapshot));
}

#[test]
fn a_fleet_without_a_name_is_not_kept() {
    let mut world = World::new();
    world.snapshot["fleets"][1]["name"] = json!("Unknown");
    world.snapshot["fleets"][1]["unknown"] = json!(["name", "destination", "arrival"]);
    let state = record::state(&world.snapshot);
    assert_eq!(state["fleets"].as_object().unwrap().len(), 1);
}

#[test]
fn what_is_hidden_is_marked_and_has_no_value() {
    let world = World::new();
    let state = record::state(&world.snapshot);
    let hale = &state["councilors"]["6002"];
    assert_eq!(hale["hidden"], json!(["current_mission"]));
    assert_eq!(hale.get("current_mission"), None);
    let stocks = record::stocks(&world.snapshot);
    assert_eq!(stocks["Humanity First"], json!({}), "hidden, and not 0");
    assert_eq!(stocks.get("The Aliens"), None);
}

#[test]
fn an_older_save_sets_the_records_of_its_future_aside() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-01-01");
    world.on(&history, "2027-01-08");
    world.snapshot["habs"][1]["name"] = json!("Base of the future");
    world.on(&history, "2027-01-20");

    world.load_a_save("second");
    world.snapshot["habs"][1]["name"] = json!("Shackleton Base");
    world.on(&history, "2027-01-10");
    let used = [
        "2027-01-01",
        "2027-01-01s",
        "2027-01-08",
        "2027-01-08s",
        "2027-01-10",
        "2027-01-10s",
    ];
    assert_eq!(dates(&history, &world), used);
    // Also for a server that starts later.
    let later = world.history();
    later.observe(&world.store());
    assert_eq!(dates(&later, &world), used);
    assert_eq!(
        world.root().read_dir().unwrap().count(),
        2,
        "the lock and one campaign"
    );
}

/// It can be from later on that day.
#[test]
fn after_a_load_the_records_of_the_same_day_are_replaced() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-01-01");
    world.snapshot["habs"][1]["name"] = json!("Evening Base");
    world.snapshot["mission_phase_active"] = json!(true);
    world.on(&history, "2027-01-01");
    world.load_a_save("second");
    world.snapshot["habs"][1]["name"] = json!("Morning Base");
    world.on(&history, "2027-01-01");
    let mut names = Vec::new();
    history.read(&world.typed(), |past, _| {
        past.unwrap()
            .walk(|record| {
                if let Content::State { state, .. } = record.content {
                    names.push(state["habs"]["7002"]["name"].clone());
                }
            })
            .unwrap();
    });
    assert_eq!(names, ["Morning Base"]);
}

/// Nobody saw the load, and the date is later than the last record.
#[test]
fn a_tech_that_is_no_longer_finished_gives_a_future_away() {
    let mut world = World::new();
    world.snapshot["campaign_id"] = json!("abc");
    let now = |world: &World| Now::of(&world.snapshot).unwrap();
    let folder = Folder::open(&world.root(), &[]).unwrap();
    let campaign = folder.add_campaign().unwrap();
    let mut journal = Journal::open(&folder, campaign).unwrap();
    let mut record = |world: &mut World, date: &str| {
        world.snapshot["game_date"] = json!(date);
        let due = journal.due(&folder, &now(world)).unwrap();
        journal.append(&folder, &due).unwrap();
    };
    record(&mut world, "2027-01-01");
    record(&mut world, "2027-01-08");
    let before = world.snapshot["research"]["finished_techs"].clone();
    world.snapshot["research"]["finished_techs"] = json!(["MissionToSpace", "OpenSky"]);
    record(&mut world, "2027-01-15");

    world.load_a_save("second");
    world.snapshot["research"]["finished_techs"] = before;
    world.snapshot["game_date"] = json!("2027-01-20");
    let from = journal.abandoned_from(&folder, &now(&world)).unwrap();
    assert_eq!(from, NaiveDate::from_ymd_opt(2027, 1, 9));
}

#[test]
fn another_campaign_gets_its_own_history_and_each_is_found_again() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-01-01");
    let first = world.snapshot.clone();
    world.load_a_save("other");
    world.snapshot["councilors"][0]["id"] = json!(6900);
    world.snapshot["councilors"][0]["name"] = json!("Somebody Else");
    world.on(&history, "2027-01-05");
    assert_eq!(dates(&history, &world), ["2027-01-05", "2027-01-05s"]);

    world.snapshot = first;
    world.load_a_save("first again");
    world.on(&history, "2027-01-03");
    assert_eq!(
        dates(&history, &world),
        ["2027-01-01", "2027-01-01s", "2027-01-03", "2027-01-03s"]
    );
}

/// Without the server's files: only what the journal knows of a session decides.
#[test]
fn an_id_decides_whatever_else_differs() {
    let mut world = World::new();
    let now = |world: &World| Now::of(&world.snapshot).unwrap();
    let folder = Folder::open(&world.root(), &[]).unwrap();
    let mut inner = Inner {
        folder: Ok(folder.clone()),
        journal: None,
        seen: None,
        book: None,
        told: None,
        compared: None,
        book_problem: None,
        window: None,
        table: Watch::default(),
        table_problem: None,
        orgs: None,
        orgs_of: None,
        orgs_problem: None,
        screen_seen: None,
        on_screen: None,
        moment: None,
        problem: None,
        notes_until: None,
        notes_in: None,
        stopped: false,
        panics: false,
    };
    let mut keep = |world: &World| {
        let now = now(world);
        if !inner.find(&folder, &now).unwrap() {
            let campaign = folder.add_campaign().unwrap();
            let mut journal = Journal::open(&folder, campaign).unwrap();
            let line = Journal::campaign_line(now.campaign_id.as_deref(), 0);
            let mut lines = vec![line];
            lines.extend(journal.due(&folder, &now).unwrap());
            journal.append(&folder, &lines).unwrap();
            inner.journal = Some(journal);
        }
        inner.journal.as_ref().unwrap().campaign
    };
    world.snapshot["campaign_id"] = json!("../../a");
    let first = keep(&world);
    world.load_a_save("2");
    world.snapshot["campaign_id"] = json!("b");
    let second = keep(&world);
    assert_ne!(first, second, "the same state, but another id");
    world.load_a_save("3");
    world.snapshot["campaign_id"] = json!("../../a");
    world.snapshot["councilors"][0]["name"] = json!("Somebody Else");
    assert_eq!(keep(&world), first);
    let names: Vec<_> = fs::read_dir(world.root())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names.len(), 2, "no name comes from a file: {names:?}");
}

#[test]
fn half_a_line_and_a_damaged_line_cost_only_themselves() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-01-01");
    world.on(&history, "2027-01-08");
    let whole = world.text(1);
    // As a server leaves it that is killed while it writes.
    fs::write(world.file(1), &whole[..whole.len() - 40]).unwrap();
    let history = world.history();
    world.on(&history, "2027-01-15");
    assert_eq!(
        dates(&history, &world),
        [
            "2027-01-01",
            "2027-01-01s",
            "2027-01-08",
            "2027-01-15",
            "2027-01-15s"
        ]
    );
    assert_eq!(
        world.text(1).matches("\"full\"").count(),
        2,
        "one to start again from"
    );

    let damaged = world.text(1).replacen("\"change\"", "\"chan", 1);
    fs::write(world.file(1), damaged).unwrap();
    let history = world.history();
    world.on(&history, "2027-01-16");
    assert_eq!(
        dates(&history, &world)[2..],
        ["2027-01-15", "2027-01-15s", "2027-01-16s"]
    );
    history.read(&world.typed(), |past, _| {
        assert_eq!(past.unwrap().damaged(), 2)
    });
}

/// Without its line, the future would count again.
#[test]
fn a_damaged_rewind_still_sets_the_future_aside() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-01-01");
    world.on(&history, "2027-01-20");
    world.load_a_save("second");
    world.on(&history, "2027-01-10");
    fs::write(world.file(1), world.text(1).replace("\"rewind\"", "\"rew")).unwrap();
    let history = world.history();
    history.observe(&world.store());
    assert_eq!(
        dates(&history, &world),
        ["2027-01-01", "2027-01-01s", "2027-01-10s", "2027-01-10"]
    );
}

#[test]
fn two_servers_write_each_record_once() {
    let mut world = World::new();
    let histories: Vec<History> = (0..4).map(|_| world.history()).collect();
    for date in ["2027-01-01", "2027-01-08", "2027-01-15"] {
        world.snapshot["game_date"] = json!(date);
        world.write();
        let store = world.store();
        thread::scope(|scope| {
            for history in &histories {
                scope.spawn(|| history.observe(&store));
            }
        });
    }
    let text = world.text(1);
    assert_eq!(text.matches("\"stocks\"").count(), 3, "{text}");
    assert_eq!(text.lines().count(), 7);
    for line in text.lines() {
        serde_json::from_str::<Value>(line).expect("a whole line");
    }
}

#[test]
fn a_lock_that_stays_taken_is_a_problem_and_not_a_wait_for_ever() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-01-01");
    let lock = Folder::open(&world.root(), &[]).unwrap().lock().unwrap();
    world.on(&history, "2027-01-08");
    let said = problem(&history, &world).expect("a problem");
    assert!(said.contains("another server"), "{said}");
    assert_eq!(
        dates(&history, &world),
        ["2027-01-01", "2027-01-01s"],
        "still there"
    );
    drop(lock);
    history.observe(&world.store());
    assert_eq!(problem(&history, &world), None);
    assert_eq!(dates(&history, &world).len(), 4);
}

#[test]
fn a_folder_in_the_games_or_the_mods_folder_is_refused() {
    let mut world = World::new();
    let data = world.store().data_dir;
    for inside in [
        data.clone(),
        data.join("state/deep"),
        data.join("../data/x"),
    ] {
        let history = History::new(Some(&inside), std::slice::from_ref(&data));
        world.on(&history, "2027-01-01");
        let said = problem(&history, &world).expect("a problem");
        assert!(said.contains("never writes"), "{said}");
    }
    assert_eq!(fs::read_dir(&data).unwrap().count(), 1, "only the snapshot");
}

#[test]
fn no_folder_is_a_problem_that_is_said() {
    let mut world = World::new();
    let history = History::new(None, &[]);
    world.on(&history, "2027-01-01");
    let said = problem(&history, &world).expect("a problem");
    assert!(said.contains("--state-dir"), "{said}");
}

#[cfg(unix)]
mod links {
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::*;

    /// Nothing in the folder can lead a write out of it.
    #[test]
    fn no_link_is_followed() {
        for name in ["history.jsonl", "notes.json", "lock", "campaign-1"] {
            for hard in [false, true] {
                let mut world = World::new();
                let history = world.history();
                world.on(&history, "2027-01-01");
                let is_folder = name == "campaign-1";
                if hard && is_folder {
                    continue;
                }
                let outside = world.dir.path().join("outside");
                let inside = match name {
                    "lock" | "campaign-1" => world.root().join(name),
                    _ => world.root().join("campaign-1").join(name),
                };
                if is_folder {
                    fs::rename(&inside, &outside).unwrap();
                } else {
                    fs::write(&outside, "").unwrap();
                    let _ = fs::remove_file(&inside);
                }
                let before = contents(&outside);
                if hard {
                    fs::hard_link(&outside, &inside).unwrap();
                } else {
                    symlink(&outside, &inside).unwrap();
                }
                let history = world.history();
                world.on(&history, "2027-01-08");
                let _ = history.change_notes(&world.typed(), |_| Ok(()));
                assert_eq!(contents(&outside), before, "{name}, hard: {hard}");
            }
        }
    }

    fn contents(path: &Path) -> Vec<u8> {
        if path.is_dir() {
            return fs::read(path.join("history.jsonl")).unwrap();
        }
        fs::read(path).unwrap()
    }

    #[test]
    fn only_the_user_can_read_it() {
        let mut world = World::new();
        let history = world.history();
        world.on(&history, "2027-01-01");
        for path in [world.root(), world.root().join("campaign-1"), world.file(1)] {
            let mode = fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0, "{}", path.display());
        }
    }
}

#[test]
fn a_folder_that_cannot_be_written_is_said_and_can_still_be_read() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-01-01");
    world.on(&history, "2027-01-20");
    let file = world.file(1);
    let writable = fs::metadata(&file).unwrap().permissions();
    let mut read_only = writable.clone();
    read_only.set_readonly(true);
    fs::set_permissions(&file, read_only).unwrap();
    if fs::File::options().append(true).open(&file).is_ok() {
        return; // Root can write everything.
    }
    world.load_a_save("second");
    world.on(&history, "2027-01-10");
    let said = problem(&history, &world).expect("a problem");
    assert!(said.contains("No history is kept now"), "{said}");
    let used = dates(&history, &world);
    assert_eq!(used, ["2027-01-01", "2027-01-01s"], "and not the future");

    fs::set_permissions(&file, writable).unwrap();
    history.observe(&world.store());
    assert_eq!(problem(&history, &world), None);
    assert!(world.text(1).contains("\"rewind\""));
    assert_eq!(dates(&history, &world).len(), 4);
}

/// On Windows, where links need no rights if they are junctions, and other programs, such as a
/// virus scanner, can keep a file from being touched for a moment.
#[cfg(windows)]
mod on_windows {
    use std::os::windows::fs::{OpenOptionsExt, symlink_file};
    use std::process::Command;

    use super::*;

    #[test]
    fn no_link_is_followed() {
        let mut world = World::new();
        let history = world.history();
        world.on(&history, "2027-01-01");
        let inside = world.root().join("campaign-1");
        let outside = world.dir.path().join("outside");
        fs::rename(&inside, &outside).unwrap();
        let made = Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([&inside, &outside])
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
        let before = fs::read(outside.join("history.jsonl")).unwrap();
        let history = world.history();
        world.on(&history, "2027-01-08");
        assert_eq!(fs::read(outside.join("history.jsonl")).unwrap(), before);

        let file = world.dir.path().join("a file");
        fs::write(&file, "").unwrap();
        for name in ["lock", "campaign-2/history.jsonl", "campaign-2/notes.json"] {
            let inside = world.root().join(name);
            let _ = fs::remove_file(&inside);
            // Only with developer mode or as an administrator.
            if symlink_file(&file, &inside).is_err() {
                eprintln!("links to files not tested: they need developer mode");
                return;
            }
            let history = world.history();
            world.on(&history, "2027-01-15");
            let _ = history.change_notes(&world.typed(), |_| Ok(()));
            assert_eq!(fs::read(&file).unwrap(), b"", "{name}");
        }
    }

    #[test]
    fn a_file_that_another_program_holds_for_a_moment_is_waited_for() {
        let world = World::new();
        let folder = Folder::open(&world.root(), &[]).unwrap();
        let campaign = folder.add_campaign().unwrap();
        let path = folder.path(campaign).join(folder::NOTES);
        for round in 0..2 {
            folder.replace(campaign, folder::NOTES, b"old").unwrap();
            let alone = fs::File::options()
                .read(true)
                .share_mode(0)
                .open(&path)
                .unwrap();
            let holder = thread::spawn(move || {
                thread::sleep(Duration::from_millis(100));
                drop(alone);
            });
            if round == 0 {
                folder.replace(campaign, folder::NOTES, b"new").unwrap();
            } else {
                folder.append(campaign, folder::NOTES, b"er").unwrap();
            }
            holder.join().unwrap();
        }
        assert_eq!(fs::read(&path).unwrap(), b"older");
    }

    #[test]
    fn a_path_is_told_as_the_player_writes_it() {
        let world = World::new();
        let folder = Folder::open(&world.root(), &[]).unwrap();
        let path = folder.path(folder.add_campaign().unwrap());
        assert!(
            !path.display().to_string().contains('?'),
            "{}",
            path.display()
        );
    }

    #[test]
    fn letters_do_not_keep_a_folder_apart_from_the_mods() {
        let dir = tempfile::tempdir().unwrap();
        let (data, other) = (dir.path().join("Data"), dir.path().join("dATA"));
        // Before the mod has made its folder, and after it.
        assert!(Folder::open(&other.join("state"), std::slice::from_ref(&data)).is_err());
        assert!(!data.exists());
        fs::create_dir(&data).unwrap();
        assert!(Folder::open(&other.join("state"), &[data]).is_err());
    }
}

/// What is left after a write that failed in the middle, as on a full disk.
#[test]
fn half_a_line_is_cut_off_again() {
    let world = World::new();
    let folder = Folder::open(&world.root(), &[]).unwrap();
    let campaign = folder.add_campaign().unwrap();
    folder.append(campaign, folder::LOG, b"one\ntw").unwrap();
    let path = folder.path(campaign).join(folder::LOG);
    folder::cut(&path, 4).unwrap();
    assert_eq!(fs::read(path).unwrap(), b"one\n");
}

#[test]
fn the_same_snapshot_is_not_looked_at_twice() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-01-01");
    let modified = |world: &World| fs::metadata(world.file(1)).unwrap().modified().unwrap();
    let before = modified(&world);
    fs::remove_file(world.root().join("lock")).unwrap();
    history.observe(&world.store());
    assert!(
        !world.root().join("lock").exists(),
        "it took the lock for nothing"
    );
    assert_eq!(modified(&world), before);
}

#[test]
fn a_line_of_the_log_is_kept_once_and_two_equal_events_twice() {
    let mut world = World::new();
    let event = world.snapshot["events"][0].clone();
    world.snapshot["events"]
        .as_array_mut()
        .unwrap()
        .push(event.clone());
    let history = world.history();
    world.on(&history, "2027-03-01");
    world.on(&history, "2027-03-08");
    let text = event["text"].to_string();
    assert_eq!(world.text(1).matches(&text).count(), 2);
    assert!(
        !world.text(1).contains("It is vulnerable"),
        "the long report is not kept"
    );
}

/// Else the thread that watches would end, and nobody would hear of it.
#[test]
fn a_panic_over_the_screen_is_said_and_does_not_end_the_watch() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-01-01");
    history.lock().panics = true;
    assert_eq!(history.look_at_the_screen(&world.store()), (false, false));
    let said = problem(&history, &world).expect("a problem");
    assert!(said.contains("This is a bug"), "{said}");

    history.lock().panics = false;
    world.on(&history, "2027-01-08");
    assert_eq!(problem(&history, &world), None);
}

#[test]
fn after_stop_nothing_is_written() {
    let mut world = World::new();
    let history = world.history();
    history.stop();
    world.on(&history, "2027-01-01");
    assert!(!world.root().join("campaign-1").exists());
}

/// The date goes back only when a save is loaded, and that is a new session. Anything else is
/// a file that must not cost the history.
#[test]
fn an_earlier_date_in_the_same_session_is_ignored() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-01-08");
    let before = world.text(1);
    world.on(&history, "2027-01-01");
    assert_eq!(world.text(1), before);
}

/// As a full disk leaves it: the folder was made, and nothing could be written.
#[test]
fn a_folder_without_records_is_used_again() {
    for left in [
        None,
        Some(""),
        Some("{\"type\":\"campaign\",\"format\":1,\"campaign_id\":null}\n"),
    ] {
        let mut world = World::new();
        fs::create_dir_all(world.root().join("campaign-1")).unwrap();
        if let Some(left) = left {
            fs::write(world.file(1), left).unwrap();
        }
        let history = world.history();
        world.on(&history, "2027-01-01");
        assert!(world.text(1).contains("\"full\""), "{left:?}");
        assert!(!world.root().join("campaign-2").exists(), "{left:?}");
    }
}

/// Read as "none", it would look like another campaign.
#[test]
fn finished_techs_that_could_not_be_read_decide_nothing() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-01-01");
    let before = world.text(1);
    let techs = world.snapshot["research"]["finished_techs"].clone();
    world.load_a_save("second");
    world.snapshot["research"]["finished_techs"] = json!([]);
    world.snapshot["errors"] = json!(["the list of finished techs could not be read"]);
    world.on(&history, "2027-01-05");
    assert_eq!(world.text(1), before);
    assert!(!world.root().join("campaign-2").exists());
    let said = problem(&history, &world).expect("a problem");
    assert!(said.contains("finished techs"), "{said}");
    world.snapshot["research"]["finished_techs"] = techs;
    world.snapshot["errors"] = json!([]);
    world.on(&history, "2027-01-06");
    assert_eq!(dates(&history, &world).len(), 4);
}

#[test]
fn two_campaigns_without_councilors_are_not_taken_for_one() {
    let mut world = World::new();
    let history = world.history();
    let councilors = world.snapshot["councilors"].as_array_mut().unwrap();
    councilors.retain(|c| c["is_mine"] != true);
    world.on(&history, "2027-01-01");
    world.load_a_save("second");
    world.on(&history, "2027-01-05");
    assert_eq!(dates(&history, &world), ["2027-01-05", "2027-01-05s"]);
}

#[test]
fn a_history_that_cannot_be_read_is_said_and_not_replaced() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-01-01");
    // Longer than any that a server writes.
    let file = fs::File::options().write(true).open(world.file(1)).unwrap();
    file.set_len(65 << 20).unwrap();
    let history = world.history();
    world.on(&history, "2027-01-08");
    let said = problem(&history, &world).expect("a problem");
    assert!(said.contains("campaign-1"), "{said}");
    assert!(!world.root().join("campaign-2").exists());
}

#[test]
fn a_new_history_beside_an_old_one_is_said() {
    let mut world = World::new();
    let history = world.history();
    let said = |history: &History, world: &World| {
        history.read(&world.typed(), |past, _| past.unwrap().about_the_start())
    };
    world.on(&history, "2027-01-01");
    assert_eq!(said(&history, &world), None);
    world.load_a_save("other");
    world.snapshot["councilors"][0]["id"] = json!(6900);
    world.snapshot["councilors"][0]["name"] = json!("Somebody Else");
    world.on(&history, "2027-01-05");
    let note = said(&history, &world).expect("a note");
    assert!(
        note.contains("2027-01-05") && note.contains("older"),
        "{note}"
    );
}

/// Letters do not decide: on a Windows drive `DATA` and `data` are one folder.
#[cfg(target_os = "linux")]
#[test]
fn a_folder_is_known_by_more_than_its_name() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    fs::create_dir(&data).unwrap();
    assert!(folder::is_inside(&data.join("a/b"), &data));
    // The same folder under another name, as `/proc` gives it.
    let handle = fs::File::open(&data).unwrap();
    let other = PathBuf::from(format!(
        "/proc/self/fd/{}",
        std::os::fd::AsRawFd::as_raw_fd(&handle)
    ));
    assert!(folder::is_inside(&other.join("a/b"), &data));
    assert!(!folder::is_inside(dir.path(), &data));
}

/// Without the server's files, like `an_id_decides_whatever_else_differs`.
#[test]
fn with_the_date_of_the_load_everything_after_it_is_set_aside() {
    let mut world = World::new();
    let now = |world: &World| Now::of(&world.snapshot).unwrap();
    let folder = Folder::open(&world.root(), &[]).unwrap();
    let mut journal = Journal::open(&folder, folder.add_campaign().unwrap()).unwrap();
    for date in ["2027-01-01", "2027-01-10", "2027-01-20"] {
        world.snapshot["game_date"] = json!(date);
        let due = journal.due(&folder, &now(&world)).unwrap();
        journal.append(&folder, &due).unwrap();
    }
    world.load_a_save("second");
    world.snapshot["game_date"] = json!("2027-02-05");
    let from = |world: &World| journal.abandoned_from(&folder, &now(world)).unwrap();
    assert_eq!(from(&world), None);
    world.snapshot["session_start_date"] = json!("2027-01-10");
    assert_eq!(from(&world), NaiveDate::from_ymd_opt(2027, 1, 11));
    // And a session in between that nobody saw.
    world.snapshot["session_start_date"] = json!("2027-01-30");
    world.snapshot["research"]["techs"][0]["progress"] = json!(1.0);
    assert_eq!(from(&world), NaiveDate::from_ymd_opt(2027, 1, 1));
}

/// Perhaps they are from after the save, and perhaps not. Nobody is told what they hold.
#[test]
fn records_of_the_day_of_a_load_stay_and_are_left_out() {
    let mut world = World::new();
    let history = world.history();
    let first = world.snapshot["session"].as_str().unwrap().to_string();
    world.on(&history, "2027-01-01");
    world.on(&history, "2027-01-08");
    world.load_a_save("second");
    world.on(&history, "2027-01-08");
    assert!(!world.text(1).contains("\"rewind\""), "nothing is certain");
    let used = ["2027-01-01", "2027-01-01s", "2027-01-08", "2027-01-08s"];
    for history in [history, world.history()] {
        history.observe(&world.store());
        assert_eq!(
            dates(&history, &world),
            used,
            "the last two are of the second session"
        );
        let note = history.read(&world.typed(), |past, _| {
            past.unwrap()
                .about_loads("2027-01-01".parse().unwrap(), &first)
        });
        assert!(
            note.expect("a note")
                .contains("Records made on 2027-01-08 before the load")
        );
    }
}

#[test]
fn a_history_of_which_nothing_can_be_read_is_not_replaced_either() {
    for left in [
        &b"\0\0\0\0\n\0\0\n"[..],
        b"{\"type\":\"state\"}\n",
        b"\xff\xfe\n",
    ] {
        let mut world = World::new();
        fs::create_dir_all(world.root().join("campaign-1")).unwrap();
        fs::write(world.file(1), left).unwrap();
        let history = world.history();
        world.on(&history, "2027-01-08");
        let said = problem(&history, &world).expect("a problem");
        assert!(
            said.contains("campaign-1") && said.contains("damaged"),
            "{said}"
        );
        assert!(!world.root().join("campaign-2").exists());
        assert_eq!(fs::read(world.file(1)).unwrap(), left);
    }
    // Not even one whole line, but there are notes.
    let mut world = World::new();
    fs::create_dir_all(world.root().join("campaign-1")).unwrap();
    fs::write(world.file(1), [0; 50]).unwrap();
    fs::write(world.root().join("campaign-1/notes.json"), "{}").unwrap();
    let history = world.history();
    world.on(&history, "2027-01-08");
    assert!(problem(&history, &world).unwrap().contains("damaged"));
    assert!(!world.root().join("campaign-2").exists());
}

/// The short warning needs the date of every load since the record that is compared.
#[test]
fn the_warning_is_short_when_every_load_is_known() {
    let mut world = World::new();
    let folder = Folder::open(&world.root(), &[]).unwrap();
    let mut journal = Journal::open(&folder, folder.add_campaign().unwrap()).unwrap();
    for (session, start, date) in [
        ("a", None, "2027-01-01"),
        ("b", Some("2027-01-05"), "2027-01-10"),
        ("c", None, "2027-01-20"),
        ("d", Some("2027-01-20"), "2027-01-30"),
    ] {
        world.load_a_save(session);
        world.snapshot["game_date"] = json!(date);
        world.snapshot["session_start_date"] = json!(start);
        let now = Now::of(&world.snapshot).unwrap();
        let mut lines = match session {
            "a" => vec![],
            _ => vec![Journal::load_line(&now)],
        };
        lines.extend(journal.due(&folder, &now).unwrap());
        journal.append(&folder, &lines).unwrap();
        let known = |session: &str| journal.loads_since(session);
        match session {
            "a" => assert_eq!(known("a"), None),
            "b" => assert_eq!((known("a"), known("b")), (Some(true), None)),
            "c" => assert_eq!((known("a"), known("b")), (Some(false), Some(false))),
            _ => assert_eq!((known("b"), known("c")), (Some(false), Some(true))),
        }
    }
    let past = |session: &str| {
        let past = Past {
            folder: &folder,
            journal: &journal,
        };
        past.about_loads("2027-01-01".parse().unwrap(), session)
            .unwrap()
    };
    assert!(
        past("c").len() < 130 && past("b").len() > 130,
        "{}",
        past("c")
    );
}

/// Otherwise a list that failed would be taken for an empty one.
#[test]
fn the_lists_have_the_names_that_the_mod_gives_them() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/Game");
    let mut named = Vec::new();
    for file in fs::read_dir(source).unwrap() {
        let text = fs::read_to_string(file.unwrap().path()).unwrap_or_default();
        for call in ["Reads.List(\"", "DataNames(\""] {
            let calls = text.split(call).skip(1);
            named.extend(calls.map(|rest| rest.split('"').next().unwrap().to_string()));
        }
    }
    // Nothing in the history is made of these.
    let others = [
        "the list of your councilors",
        "the missions of one of your councilors",
        "the player's projects",
        "the national priorities of a nation",
        "the list of available projects",
        "the list of completed projects",
        "the list of projects in the tech tree",
    ];
    for name in &named {
        let is_known = record::LISTS
            .iter()
            .any(|(words, _, _)| name.contains(words));
        assert!(
            is_known || others.contains(&name.as_str()),
            "a new list: {name}"
        );
    }
    for (words, _, _) in record::LISTS {
        assert!(
            named.iter().any(|name| name.contains(words)),
            "{words} is not in src/Game"
        );
    }
}

fn with_id(world: &mut World, id: &str) {
    world.snapshot["campaign_id"] = json!(id);
}

/// The mod was updated in the middle of a campaign.
#[test]
fn a_history_without_an_id_is_taken_over_when_the_id_arrives() {
    let mut world = World::new();
    let history = world.history();
    world.on(&history, "2027-01-01");
    world.load_a_save("second");
    with_id(&mut world, "a");
    world.on(&history, "2027-01-05");
    assert!(!world.root().join("campaign-2").exists());
    // From now on the id alone decides.
    world.load_a_save("third");
    world.snapshot["councilors"][0]["name"] = json!("Another Name");
    world.on(&history, "2027-01-08");
    assert!(!world.root().join("campaign-2").exists());
    world.load_a_save("fourth");
    with_id(&mut world, "b");
    world.on(&history, "2027-01-09");
    assert!(world.root().join("campaign-2").exists());
}

#[test]
fn a_history_without_an_id_is_not_taken_over_if_it_does_not_fit() {
    let without_a_tech = |world: &mut World| {
        let techs = world.snapshot["research"]["finished_techs"]
            .as_array_mut()
            .unwrap();
        techs.pop().expect("a finished tech");
    };
    for (date, change) in [
        ("2027-02-05", &without_a_tech as &dyn Fn(&mut World)),
        // Nothing can be compared with a save from before the first record.
        ("2027-01-05", &|_| {}),
    ] {
        let mut world = World::new();
        let history = world.history();
        world.on(&history, "2027-02-01");
        let before = world.text(1);
        world.load_a_save("second");
        with_id(&mut world, "a");
        change(&mut world);
        world.on(&history, date);
        assert_eq!(world.text(1), before, "{date}");
        assert!(world.root().join("campaign-2").exists(), "{date}");
    }
}

#[test]
fn opinion_is_kept_in_whole_percent_and_only_where_it_is_shown() {
    let mut world = World::new();
    world.snapshot["nations"][1]["public_opinion"] =
        json!({"Humanity First": 0.29, "Undecided": 0.71});
    world.snapshot["nations"][2]["unknown"] = json!(["public_opinion"]);
    let state = record::state(&world.snapshot);
    let key = |i: usize| world.snapshot["nations"][i]["id"].to_string();
    assert_eq!(
        state["opinions"][key(1)],
        json!({"Humanity First": 29, "Undecided": 71})
    );
    assert_eq!(state["opinions"].get(key(2)), None);
}

/// 174 nations, each with a new opinion every week, for a year.
#[test]
fn a_year_of_moving_opinion_is_far_below_the_limit() {
    let mut world = World::new();
    let history = world.history();
    let nation = world.snapshot["nations"][1].clone();
    let nations: Vec<Value> = (0..174)
        .map(|i| {
            let mut nation = nation.clone();
            nation["id"] = json!(5000 + i);
            nation
        })
        .collect();
    world.snapshot["nations"] = json!(nations);
    let factions = [
        "The Servants",
        "The Protectorate",
        "The Academy",
        "The Initiative",
        "Project Exodus",
        "The Resistance",
        "Humanity First",
        "Undecided",
    ];
    for week in 0..8_u64 {
        for (i, nation) in world.snapshot["nations"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .enumerate()
        {
            let of = |j: usize| json!(((i + j + week as usize) % 100) as f64 / 100.0);
            nation["public_opinion"] = factions
                .iter()
                .enumerate()
                .map(|(j, f)| ((*f).to_string(), of(j)))
                .collect();
        }
        let date = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap() + chrono::Days::new(week * 7);
        world.on(&history, &date.to_string());
    }
    let a_week = world.text(1).len() as u64 / 8;
    assert!(
        a_week * 52 * 8 < journal::MOST_BYTES,
        "{a_week} bytes a week"
    );
}

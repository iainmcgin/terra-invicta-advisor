//! `get_open_screen`: what the player has open in the game, from `screen.dat`.

use serde_json::{Value, json};

use crate::contract::{OfferedItem, Screen, Shown, Snapshot, TradeOffers, TradeSide};
use crate::mod_version;
use crate::store::{DATED_IN_THE_FUTURE, Loaded, StoreError};

pub(crate) const DESCRIPTION: &str = "What the player is looking at now: screen, selection, open messages, speed, and in the \
    mission phase the mission being assigned, those already assigned and who has none. `trade`: the table of an open trade window. `choice`: an event that waits for the player, with its options and tooltips. Newer than the other tools, also while the game is paused. On the map: `own_panel`, the player's own thing that is selected, and `detail_panel`, another. Elsewhere: `chosen`. The nations screen has no selected nation: ask which one the \
    player means. Only what your faction can see; \"Unknown\" is something that it cannot \
    identify.";

/// The age from which the screen is old. The mod writes it every second, except while the game
/// plans the missions of the other factions or does not run.
const OLD_AFTER_SECONDS: u64 = 10;

pub(crate) fn open_screen(
    s: &Snapshot,
    screen: Result<Loaded<Screen>, StoreError>,
) -> Result<Value, String> {
    let screen = match screen {
        Ok(screen) => screen,
        Err(StoreError::Missing { .. }) => {
            return Ok(json!({ "open_screen": match mod_version::why_missing(s) {
                None => "Not known. Ask the player what is open.",
                Some(_) => "Not known: the mod has not written it yet. Ask again in a few seconds.",
            }}));
        }
        Err(error) => return Err(error.to_string()),
    };
    if screen.value.session != s.session {
        return Ok(json!({ "open_screen":
            "Not known: the file is from another load of a campaign. Ask again in a few seconds." }));
    }

    let mut answer = in_short(&screen.value);
    let age = screen.age_seconds;
    answer["written_seconds_ago"] = json!(age);
    if screen.clocks_disagree {
        answer["warning"] = json!(format!("This is {DATED_IN_THE_FUTURE}"));
    } else if age > OLD_AFTER_SECONDS {
        answer["warning"] = json!(
            "This may no longer be what is open. The mod waits while the other factions plan \
             their missions, and does not write while the game is closed or stands still."
        );
    }
    Ok(answer)
}

/// An option without a tooltip must not look like one without a price.
const CHOICE: &str = "The game's own words for the event that waits for an answer. An option without `detail` \
    has no tooltip. What a tooltip hides is not known.";

const TRADE: &str = "What lies on the table now: nothing is agreed yet. `can_accept`: the other faction agrees \
    to this.";

/// Returns the screen without what only the server needs, and without the parts of a selection that
/// it does not have.
fn in_short(screen: &Screen) -> Value {
    let mut answer = json!({
        "game_date": screen.game_date.to_string(),
        "paused": screen.paused,
        "waiting_for_answer": screen.waiting_for_answer,
        "screen": screen.screen,
        "own_panel": screen.own_panel.as_ref().map(shown),
        "detail_panel": screen.detail_panel.as_ref().map(shown),
        "chosen": screen.chosen.iter().map(shown).collect::<Vec<_>>(),
        "dialogs": screen.dialogs.iter().map(|d| given(json!(d))).collect::<Vec<_>>(),
    });
    for (field, value) in [
        ("speed", json!(screen.speed)),
        ("tab", json!(screen.tab)),
        ("mission_phase", json!(screen.mission_phase)),
    ] {
        if !value.is_null() {
            answer[field] = value;
        }
    }
    if let Some(choice) = &screen.choice {
        let options = choice.options.iter().map(|option| given(json!(option)));
        answer["choice"] = json!({
            "text": choice.text,
            "options": options.collect::<Vec<_>>(),
            "note": CHOICE,
        });
    }
    if let Some(trade) = &screen.trade {
        let deal = given(json!(trade.deal));
        let mut on_the_table = given(json!(trade));
        for side in ["give", "get"] {
            let items = deal[side].as_array().into_iter().flatten().cloned();
            on_the_table["deal"][side] = items.map(given).collect();
        }
        on_the_table["note"] = json!(TRADE);
        if let Some(offers) = &trade.offers {
            on_the_table["offers"] = in_the_lists(offers);
        }
        answer["trade"] = on_the_table;
    }
    if !screen.errors.is_empty() {
        answer["screen_errors"] = json!(screen.errors);
    }
    if screen.mission_phase.is_some() {
        let mission = |m: &crate::contract::AssignedMission| {
            let mut mission = given(json!(m));
            if let Some(target) = &m.target {
                mission["target"] = shown(target);
            }
            mission
        };
        answer["mission_being_assigned"] =
            json!(screen.mission_being_assigned.as_ref().map(mission));
        answer["assigned_missions"] = screen.assigned_missions.iter().map(mission).collect();
        answer["without_mission"] = json!(screen.without_mission);
    }
    answer
}

/// Returns the two lists beside the table in short. There can be a hundred orgs, which
/// `trade_value` weighs.
fn in_the_lists(offers: &TradeOffers) -> Value {
    const MOST: usize = 10;
    let names = |items: &[OfferedItem]| {
        let mut names: Vec<String> = items.iter().map(|item| item.name.clone()).collect();
        if names.len() > MOST {
            let more = names.len() - MOST;
            names.truncate(MOST);
            names.push(format!("and {more} more"));
        }
        names
    };
    let side = |side: &TradeSide| {
        let is_partial = side.unknown.iter().any(|field| field == "orgs");
        let least = if is_partial { "at least " } else { "" };
        json!({
            "orgs": format!("{least}{}", side.orgs.len()),
            "habs": names(&side.habs),
            "projects": names(&side.projects),
        })
    };
    json!({
        "theirs": side(&offers.theirs),
        "yours": side(&offers.mine),
        "treaties": names(&offers.treaties),
        "note": "What can be put on the table. For their orgs, and which of yours buys each: `trade_value` with \
                 `find` \"orgs\" and their `faction`.",
    })
}

fn shown(thing: &Shown) -> Value {
    given(json!(thing))
}

/// Returns a record without its fields that are null.
fn given(mut record: Value) -> Value {
    if let Some(fields) = record.as_object_mut() {
        fields.retain(|_, value| !value.is_null());
    }
    record
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn sample() -> (Snapshot, Screen) {
        let snapshot = include_str!("../../contract/samples/snapshot.json");
        let screen = include_str!("../../contract/samples/screen.json");
        (
            serde_json::from_str(snapshot).expect("a snapshot"),
            serde_json::from_str(screen).expect("a screen"),
        )
    }

    fn loaded(value: Screen, age_seconds: u64) -> Result<Loaded<Screen>, StoreError> {
        Ok(Loaded {
            value,
            age_seconds,
            clocks_disagree: false,
        })
    }

    #[test]
    fn an_open_trade_shows_both_sides_and_what_they_say() {
        let (_, mut screen) = sample();
        let trade = &in_short(&screen)["trade"];
        assert_eq!(
            trade["deal"]["give"],
            json!([{"kind": "resource", "name": "Influence", "amount": 5.0}])
        );
        assert_eq!(trade["deal"]["treaty"], "Truce");
        assert_eq!(trade["answer"], "That is a fair offer.");
        assert!(
            trade["note"]
                .as_str()
                .unwrap()
                .contains("nothing is agreed")
        );
        screen.trade = None;
        assert_eq!(in_short(&screen).get("trade"), None);
    }

    #[test]
    fn the_lists_of_a_trade_are_short_however_many_orgs_there_are() {
        let (_, mut screen) = sample();
        let offers = screen.trade.as_mut().unwrap().offers.as_mut().unwrap();
        offers.theirs.orgs = vec![offers.theirs.orgs[0].clone(); 100];
        offers.theirs.projects = vec![offers.theirs.projects[0].clone(); 60];
        let trade = &in_short(&screen)["trade"];
        assert_eq!(trade["offers"]["theirs"]["orgs"], "100");
        assert_eq!(trade["offers"]["theirs"]["habs"], json!(["Example Base"]));
        assert_eq!(trade["offers"]["theirs"]["projects"][10], "and 50 more");
        assert_eq!(trade["offers"]["treaties"], json!(["Truce"]));
        assert!(trade.to_string().contains("`trade_value`"));
        assert!(trade.to_string().len() < 2000, "{trade}");
        // Of an older mod.
        screen.trade.as_mut().unwrap().offers = None;
        assert_eq!(in_short(&screen)["trade"].get("offers"), None);
    }

    #[test]
    fn a_choice_that_waits_has_its_options_with_their_tooltips() {
        let (s, screen) = sample();
        let answer = open_screen(&s, loaded(screen, 1)).expect("an answer");
        let choice = &answer["choice"];
        assert!(choice["text"].as_str().unwrap().contains("on strike"));
        let options = choice["options"].as_array().expect("a list");
        assert_eq!(options.len(), 3);
        assert_eq!(options[1]["available"], false);
        assert!(
            options[0]["detail"]
                .as_str()
                .unwrap()
                .contains("10 Operations")
        );
        assert_eq!(options[2].get("detail"), None);
        let (_, mut screen) = sample();
        screen.choice = None;
        let answer = open_screen(&s, loaded(screen, 1)).expect("an answer");
        assert_eq!(answer.get("choice"), None);
    }

    #[test]
    fn it_says_what_is_open_and_how_old_that_is() {
        let (s, screen) = sample();
        let answer = open_screen(&s, loaded(screen, 1)).expect("an answer");
        assert_eq!(answer["screen"], "map");
        assert_eq!(answer["tab"], "nation_priorities");
        assert_eq!(answer["written_seconds_ago"], 1);
        assert_eq!(
            answer["own_panel"],
            json!({"kind": "councilor", "id": 6001, "name": "Amara Okafor"})
        );
        assert_eq!(answer["detail_panel"]["nation"]["name"], "North Korea");
        assert_eq!(answer["mission_being_assigned"]["spend"], 8.0);
        assert_eq!(
            answer["mission_being_assigned"]["target"],
            json!({"kind": "nation", "id": 5003, "name": "North Korea"})
        );
        // No speed while paused.
        for absent in ["speed", "session", "warning", "screen_errors"] {
            assert_eq!(answer.get(absent), None, "{absent}");
        }
    }

    #[test]
    fn a_screen_without_tabs_says_only_what_is_chosen_in_it() {
        let (s, mut screen) = sample();
        screen.screen = Some("habs".to_string());
        screen.tab = None;
        screen.own_panel = None;
        screen.detail_panel = None;
        screen.chosen = vec![Shown {
            kind: "hab_module".to_string(),
            id: None,
            name: "Solar Collector".to_string(),
            data_name: Some("SolarCollector".to_string()),
            nation: None,
        }];
        let answer = open_screen(&s, loaded(screen, 1)).expect("an answer");
        assert_eq!(answer.get("tab"), None);
        assert_eq!(answer["detail_panel"], Value::Null);
        assert_eq!(
            answer["chosen"],
            json!([{"kind": "hab_module", "name": "Solar Collector", "data_name": "SolarCollector"}])
        );
    }

    #[test]
    fn the_description_says_that_it_is_the_newest_also_while_paused() {
        let newest = "Newer than the other tools, also while the game is paused";
        assert!(DESCRIPTION.contains(newest));
    }

    #[test]
    fn the_description_says_that_the_nations_screen_selects_nothing() {
        assert!(DESCRIPTION.contains("nations screen has no selected nation: ask which"));
    }

    #[test]
    fn missions_are_left_out_when_no_phase_is_open() {
        let (s, mut screen) = sample();
        screen.mission_phase = None;
        screen.assigned_missions.clear();
        screen.without_mission.clear();
        screen.mission_being_assigned = None;
        let answer = open_screen(&s, loaded(screen, 1)).expect("an answer");
        assert_eq!(answer.get("assigned_missions"), None);
        assert_eq!(answer.get("without_mission"), None);
    }

    #[test]
    fn an_old_file_is_not_called_what_is_open_now() {
        let (s, screen) = sample();
        let answer = open_screen(&s, loaded(screen, 60)).expect("an answer");
        assert!(
            answer["warning"]
                .as_str()
                .expect("a warning")
                .contains("may no longer")
        );
    }

    #[test]
    fn a_file_of_another_load_is_not_shown() {
        let (s, mut screen) = sample();
        screen.session = "another".to_string();
        let answer = open_screen(&s, loaded(screen, 1))
            .expect("an answer")
            .to_string();
        assert!(answer.contains("Not known"), "{answer}");
        assert!(!answer.contains("Amara"), "{answer}");
    }

    #[test]
    fn a_mod_that_writes_no_such_file_gives_not_known() {
        let (mut s, _) = sample();
        let missing = || {
            Err(StoreError::Missing {
                path: PathBuf::from("screen.dat"),
            })
        };
        s.mod_version = mod_version::OLD.to_string();
        let old = open_screen(&s, missing()).expect("an answer");
        assert_eq!(
            old["open_screen"],
            "Not known. Ask the player what is open."
        );
        s.mod_version = mod_version::CURRENT.to_string();
        let new = open_screen(&s, missing()).expect("an answer").to_string();
        assert!(new.contains("not written it yet"), "{new}");
    }
}

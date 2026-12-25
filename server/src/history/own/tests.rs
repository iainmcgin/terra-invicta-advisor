use serde_json::{Value, json};

use super::*;
use crate::history::History;
use crate::history::tests::World;

fn seen(history: &History, world: &World) -> Vec<String> {
    let chronicle = history.chronicle(&world.store(), &world.typed());
    chronicle
        .seen
        .iter()
        .flat_map(|seen| seen.changes.clone())
        .collect()
}

fn korea(world: &mut World) -> &mut Value {
    let nations = world.snapshot["nations"].as_array_mut().unwrap();
    nations
        .iter_mut()
        .find(|n| n["name"] == "South Korea")
        .unwrap()
}

#[test]
fn what_the_player_set_is_told_when_it_differs_the_next_day() {
    let mut world = World::new();
    let me = world.snapshot["player_faction"].clone();
    let point = &mut korea(&mut world)["control_points"][0];
    point["faction"] = me;
    point["executive"] = json!(true);
    point["priorities"] = json!({"Economy": 1.0, "Knowledge": 2.0});
    korea(&mut world)["wars"] = json!([]);
    world.snapshot["councilors"][0]["orgs"] = json!(["Old Org", "Kept Org"]);
    let history = world.history();
    world.on(&history, "2027-03-01");
    world.on(&history, "2027-03-02");
    assert_eq!(seen(&history, &world), Vec::<String>::new());

    let mut before = world.snapshot.clone();
    before["session"] = json!("second");
    let nation = korea(&mut world);
    nation["control_points"][0]["priorities"] = json!({"Economy": 3.0, "Welfare": 1.0});
    nation["wars"] = json!([{"id": 5004, "name": "Sudan"}]);
    world.snapshot["councilors"][0]["orgs"] = json!(["Kept Org", "New Org"]);
    world.on(&history, "2027-03-03");
    let kind = korea(&mut world)["control_points"][0]["type"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        seen(&history, &world),
        [
            format!(
                "Priorities of South Korea ({kind}): Economy 3 (was 1), Welfare 1 (was 0), Knowledge 0 (was 2)."
            ),
            "Orgs of Amara Okafor: new New Org; gone Old Org.".to_string(),
            "South Korea, wars: new Sudan.".to_string(),
        ]
    );
    // Told once, also by the next server.
    let next = world.history();
    world.on(&next, "2027-03-04");
    assert_eq!(seen(&next, &world).len(), 3);
    // A save from before it: it did not happen.
    world.load_a_save("second");
    world.snapshot = before;
    world.on(&next, "2027-03-02");
    assert_eq!(seen(&next, &world), Vec::<String>::new());
}

/// Such a list is empty in the file, and would look like something that the player gave up.
#[test]
fn nothing_is_compared_while_a_part_could_not_be_read() {
    let mut world = World::new();
    world.snapshot["councilors"][0]["orgs"] = json!(["Old Org"]);
    let history = world.history();
    world.on(&history, "2027-03-01");
    world.snapshot["councilors"][0]["orgs"] = json!([]);
    world.snapshot["errors"] = json!(["org 7 left out: an error"]);
    world.on(&history, "2027-03-02");
    world.snapshot["councilors"][0]["orgs"] = json!(["Old Org"]);
    world.snapshot["errors"] = json!([]);
    world.on(&history, "2027-03-03");
    assert_eq!(seen(&history, &world), Vec::<String>::new());
}

/// Only what is the player's own.
#[test]
fn nothing_of_a_rival_is_in_it() {
    let mut world = World::new();
    world.write();
    let s = world.typed();
    let standing = serde_json::to_string(&Standing::of(&s)).unwrap();
    for other in s.councilors.iter().filter(|c| !c.is_mine) {
        assert!(!standing.contains(&other.name), "{standing}");
    }
}

/// The line of the abandoned session no longer counts, so the change must be told anew.
#[test]
fn a_change_that_a_save_of_the_same_day_has_is_told_once() {
    let mut world = World::new();
    world.snapshot["councilors"][0]["orgs"] = json!(["Old Org"]);
    let history = world.history();
    world.on(&history, "2027-03-01");
    world.snapshot["councilors"][0]["orgs"] = json!(["Old Org", "New Org"]);
    world.on(&history, "2027-03-03");
    let once = ["Orgs of Amara Okafor: new New Org."];
    assert_eq!(seen(&history, &world), once);
    world.load_a_save("second");
    world.on(&history, "2027-03-03");
    world.on(&history, "2027-03-05");
    assert_eq!(seen(&history, &world), once);
}

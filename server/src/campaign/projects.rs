//! Global research and the player's projects.

use serde_json::{Map, Value, json};

use super::remove;
use crate::contract::{Project, Research, Snapshot};
use crate::tech_race;

/// The most paused projects that the summary names.
const PAUSED_NAMED: usize = 5;

/// Lists of names that `get_research` only counts, unless `include` names them.
pub(crate) const NAME_LISTS: [&str; 3] =
    ["visible_projects", "completed_projects", "finished_techs"];

/// Global research and the player's projects.
pub(crate) fn get_research(s: &Snapshot, include: &[&str]) -> Value {
    let mut research = json!(s.research);
    research["my_projects"] = my_projects(s).into();
    let mut left_out = Map::new();
    for name in NAME_LISTS {
        if !include.contains(&name) {
            let count = research[name].as_array().map(Vec::len);
            left_out.insert(name.to_string(), json!(count));
            remove(&mut research, &[name]);
        }
    }
    if !left_out.is_empty() {
        research["left_out"] = left_out.into();
        research["left_out_note"] = json!(
            "Only counted: name one in `include` for the list. For the state of one project: \
             `lookup_template`."
        );
    }
    tech_race::add_to(research, s)
}

/// Returns `my_projects` in the slots, without what `slots_in_short` or another field says.
pub(super) fn projects_in_short(s: &Snapshot) -> Vec<Value> {
    let mut projects = my_projects(s);
    projects.retain(|project| project["paused"] != true);
    for project in &mut projects {
        remove(project, &["paused", "slot_number"]);
    }
    projects
}

/// Returns the paused projects with their progress in one line, because they can be many. `None` if
/// there are none, or the mod did not write them.
pub(super) fn paused_in_short(s: &Snapshot) -> Option<String> {
    let projects = s.research.my_projects.iter();
    let paused: Vec<_> = projects.filter(|p| p.paused == Some(true)).collect();
    let named = paused.iter().take(PAUSED_NAMED);
    let mut texts: Vec<String> = named
        .map(|p| format!("{} ({:.0} of {:.0})", p.name, p.progress, p.cost))
        .collect();
    if paused.len() > PAUSED_NAMED {
        texts.push(format!("{} more", paused.len() - PAUSED_NAMED));
    }
    (!texts.is_empty()).then(|| texts.join("; "))
}

/// Returns which project slots are in use, free or closed. `None` if the mod did not write it.
pub(super) fn slots_in_short(s: &Snapshot) -> Option<String> {
    let slots = s.research.project_slots.as_ref()?.iter();
    let texts = slots.map(|slot| {
        let state = match (slot.open, slot.needs_pick) {
            (false, _) => format!("closed, needs {}", slot.opened_by),
            (true, Some(true)) => "needs a pick".to_string(),
            (true, _) => "in use".to_string(),
        };
        format!("{} {state}", slot.slot_number)
    });
    Some(texts.collect::<Vec<_>>().join("; "))
}

/// Returns the projects in the player's slots and the paused ones, each with whether it is finished
/// and whether it gets research.
pub(super) fn my_projects(s: &Snapshot) -> Vec<Value> {
    let with_state = |project: &Project| {
        let Completion { finished, slot } = completion(&s.research, project);
        let mut record = json!(project);
        remove(&mut record, &["completed"]); // `finished` says it.
        record["finished"] = json!(finished);
        if project.paused == Some(true) {
            record["gets_research"] = json!(false);
        } else if let (Some(false), Some(false), Some(weight)) =
            (project.paused, finished, project.my_weight)
        {
            record["gets_research"] = json!(weight > 0.0);
        }
        if finished.is_none() {
            record["unknown"] = json!(["finished"]);
        }
        if let Some(slot) = slot {
            record["slot"] = json!(slot);
        }
        record
    };
    s.research.my_projects.iter().map(with_state).collect()
}

/// How far a project is, as an answer tells it.
struct Completion {
    /// Whether it is finished. `None` if that is not known.
    finished: Option<bool>,
    /// What its slot waits for.
    slot: Option<&'static str>,
}

/// Returns whether a project is finished, and what its slot waits for.
///
/// `TIFactionState.DistributeResearchToSlots` completes a project once it has its
/// points. `OnProjectComplete` then marks the slot, adds the project to the completed
/// ones and takes it off the available ones, unless it is repeatable. The project and
/// its points stay in the slot until the player picks one there: `NewProjectRequired`,
/// `SetProjectInSlot`. The mark is `completed`, which an older mod does not write.
fn completion(research: &Research, project: &Project) -> Completion {
    let with = |finished, slot| Completion { finished, slot };
    if let Some(marked) = project.completed {
        let waits = "This slot waits for you to pick a project.";
        return with(Some(marked), marked.then_some(waits));
    }
    let is_completed = research.completed_projects.contains(&project.data_name);
    let is_repeatable = is_completed && research.available_projects.contains(&project.data_name);
    let has_points = project.progress >= project.cost;
    if is_repeatable {
        // `TIProjectTemplate.GetResearchCost` is the base cost times one more than the times it
        // was finished, so the run before cost at least half of what the next one does.
        if project.progress < project.cost / 2.0 {
            return with(Some(false), None);
        }
        let slot = "It is repeatable and was finished before. The cost shown rises as \
                    soon as a run is finished, so this can be a finished run, with \
                    the slot waiting for a pick, or the next run. Ask the player.";
        return with(None, Some(slot));
    }
    match (is_completed, has_points) {
        (true, true) => {
            let slot = "This slot waits for you to pick a project, if it is still open. The slot \
                        that an org gives and the one that a hab gives close when you lose what \
                        opened them.";
            with(Some(true), Some(slot))
        }
        (true, false) => {
            // `OnProjectComplete` without a slot, as for a narrative event.
            let slot = "It was completed without all its points. Whether the slot waits for a \
                        pick is not known.";
            with(Some(true), Some(slot))
        }
        (false, true) => {
            let slot = "It has all its points but is not listed as completed. The game \
                        completes it when it next adds research, or the list is not complete.";
            with(None, Some(slot))
        }
        (false, false) => with(Some(false), None),
    }
}

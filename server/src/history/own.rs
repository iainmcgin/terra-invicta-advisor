//! What the snapshot shows of the player's own hand: the missions of a phase, and what they
//! have set and hold.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::contract::{AssignedMission, Nation, Odds, OrgPlace, Ref, Snapshot};
use crate::control_points::is_mine;
use crate::names::same_target;

/// A mission as it stood when its phase ended.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Mission {
    pub councilor: String,
    pub mission: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// The faction of the target of a Contact mission, as it was then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub faction: Option<String>,
    /// What it cost, or `None` if the screen was not seen with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spend: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource: Option<String>,
    /// The chance at that spend, from 0 to 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chance: Option<f64>,
    /// Whether the player could still change the spend after it was seen.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub last_seen: bool,
}

impl Mission {
    fn is_like(&self, other: &Self) -> bool {
        let target = match (&self.target, &other.target) {
            (Some(a), Some(b)) => same_target(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        self.councilor == other.councilor && self.mission == other.mission && target
    }
}

/// Returns the missions that the screen lists, with the chance of each in the odds of that phase.
pub(super) fn on_screen(
    assigned: &[AssignedMission],
    confirmed: bool,
    odds: Option<&Odds>,
) -> Vec<Mission> {
    let mission = |m: &AssignedMission| {
        let target = m.target.as_ref().map(|target| target.name.clone());
        let is_it = |name: &str| target.as_deref().is_some_and(|t| same_target(t, name));
        let entries = odds.iter().flat_map(|odds| &odds.entries);
        let entries: Vec<_> = entries
            .filter(|e| e.councilor.id == m.councilor.id && e.mission == m.mission)
            .filter(|e| is_it(&e.target.name))
            .collect();
        // Two unidentified councilors in one place have the same name.
        let chance = match (entries.as_slice(), m.spend) {
            ([entry], Some(spend)) if !entry.certain => {
                let mut chances = entry.chances.iter();
                chances.find(|c| (c.spend - spend).abs() < 1e-6)
            }
            _ => None,
        };
        Mission {
            councilor: m.councilor.name.clone(),
            mission: m.mission_name.clone(),
            target,
            faction: None,
            spend: m.spend,
            resource: m.resource.clone(),
            chance: chance.map(|c| c.chance),
            // What always succeeds has one price.
            last_seen: m.spend.is_some() && !confirmed && !entries.iter().any(|e| e.certain),
        }
    };
    assigned.iter().map(mission).collect()
}

/// Returns the missions after a phase.
///
/// `before` is what was seen while the phase was open. Only it has a mission that is over already,
/// and what each cost. `sure` is set if `before` is of this phase, and not of a future that was
/// given up.
pub(super) fn missions(s: &Snapshot, before: &[Mission], sure: bool) -> Vec<Mission> {
    let mine = s.councilors.iter().filter(|c| c.is_mine);
    let mission = |c: &crate::contract::Councilor| {
        let planned = || before.iter().filter(|m| m.councilor == c.name);
        let Some(mission) = &c.current_mission else {
            return planned().next().filter(|_| sure).cloned();
        };
        let now = Mission {
            councilor: c.name.clone(),
            mission: mission.clone(),
            target: c.mission_target.clone(),
            faction: None,
            spend: None,
            resource: None,
            chance: None,
            last_seen: false,
        };
        let known = planned().find(|m| m.is_like(&now)).cloned();
        Some(known.unwrap_or(now))
    };
    let mut missions: Vec<Mission> = mine.filter_map(mission).collect();
    for mission in &mut missions {
        if mission.mission == CONTACT && mission.faction.is_none() {
            let target = mission.target.as_deref();
            mission.faction = target.and_then(|target| faction_of(s, target));
        }
    }
    missions
}

pub(crate) const CONTACT: &str = "Contact";

/// Returns the faction of another faction's councilor, if the name fits just one and the player
/// knows it.
pub(crate) fn faction_of(s: &Snapshot, councilor: &str) -> Option<String> {
    let mut named = s.councilors.iter().filter(|c| c.name == councilor);
    let one = named.next().filter(|c| !c.is_mine)?;
    let faction = one.faction.as_ref()?.name.clone();
    named.next().is_none().then_some(faction)
}

/// What the player holds and has set. Compared with another moment, it shows what was done.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Standing {
    /// The priorities, by control point of the player.
    priorities: BTreeMap<String, BTreeMap<String, f64>>,
    /// The orgs, by councilor, and those in the pool.
    orgs: BTreeMap<String, Vec<String>>,
    /// The projects, by open slot.
    projects: BTreeMap<String, String>,
    /// The allies, wars, rivals and federation, by nation whose executive point is the player's.
    policies: BTreeMap<String, BTreeMap<String, Vec<String>>>,
}

const POOL: &str = "the pool";
const NOTHING: &str = "nothing";

impl Standing {
    /// Reads them from a snapshot. `None` if a part could not be read, because that would look like
    /// a change.
    pub fn of(s: &Snapshot) -> Option<Self> {
        if !s.errors.is_empty() {
            return None;
        }
        let mut standing = Self::default();
        for nation in &s.nations {
            for (i, point) in nation.control_points.iter().enumerate() {
                let Some(priorities) = point.priorities.as_ref().filter(|_| is_mine(s, point))
                else {
                    continue;
                };
                let mut name = format!("{} ({})", nation.name, point.type_);
                if standing.priorities.contains_key(&name) {
                    name = format!("{name} {i}");
                }
                let set = priorities.iter().filter(|(_, weight)| **weight != 0.0);
                let set = set.map(|(name, weight)| (name.clone(), *weight));
                standing.priorities.insert(name, set.collect());
            }
            let mut points = nation.control_points.iter();
            if points.any(|point| is_mine(s, point) && point.executive) {
                let policies = policies(nation);
                standing.policies.insert(nation.name.clone(), policies);
            }
        }
        for councilor in s.councilors.iter().filter(|c| c.is_mine) {
            if let Some(mut orgs) = councilor.orgs.clone() {
                orgs.sort();
                standing.orgs.insert(councilor.name.clone(), orgs);
            }
        }
        if let Some(orgs) = &s.orgs {
            let pool = orgs.iter().filter(|org| org.place == OrgPlace::Pool);
            let mut pool: Vec<_> = pool.map(|org| org.name.clone()).collect();
            pool.sort();
            standing.orgs.insert(POOL.to_string(), pool);
        }
        for slot in s.research.project_slots.iter().flatten().filter(|p| p.open) {
            let id = slot.project.as_deref();
            let name = id.map_or(NOTHING, |id| {
                let known = s.research.my_projects.iter().find(|p| p.data_name == id);
                known.map_or(id, |p| p.name.as_str())
            });
            let slot = format!("project slot {}", slot.slot_number);
            standing.projects.insert(slot, name.to_string());
        }
        Some(standing)
    }

    /// Returns what differs from `before`, where both have a value. A point, councilor or slot that
    /// came or went does not count as a change of what is set there.
    pub fn since(&self, before: &Self) -> Vec<String> {
        let mut lines = Vec::new();
        for (point, now, then) in both(&self.priorities, &before.priorities) {
            let names = now
                .keys()
                .chain(then.keys().filter(|n| !now.contains_key(*n)));
            let weight =
                |of: &BTreeMap<String, f64>, name: &String| of.get(name).copied().unwrap_or(0.0);
            let moved = names.filter(|name| weight(now, name) != weight(then, name));
            let moved = moved.map(|n| format!("{n} {} (was {})", weight(now, n), weight(then, n)));
            let moved: Vec<_> = moved.collect();
            if !moved.is_empty() {
                lines.push(format!("Priorities of {point}: {}.", moved.join(", ")));
            }
        }
        for (who, now, then) in both(&self.orgs, &before.orgs) {
            lines.extend(lists(&format!("Orgs of {who}"), now, then));
        }
        for (slot, now, then) in both(&self.projects, &before.projects) {
            if now != then {
                lines.push(format!("In {slot}: {now} (was {then})."));
            }
        }
        for (nation, now, then) in both(&self.policies, &before.policies) {
            for (what, now, then) in both(now, then) {
                lines.extend(lists(&format!("{nation}, {what}"), now, then));
            }
        }
        lines
    }
}

/// Returns what the executive of a nation decides.
fn policies(nation: &Nation) -> BTreeMap<String, Vec<String>> {
    let names = |list: &[Ref]| -> Vec<String> {
        let mut names: Vec<_> = list.iter().map(|n| n.name.clone()).collect();
        names.sort();
        names
    };
    let federation = nation.federation.iter().map(|f| f.name.clone());
    let policies = [
        ("allies", names(&nation.allies)),
        ("wars", names(&nation.wars)),
        ("rivals", names(&nation.rivals)),
        ("federation", federation.collect()),
    ];
    let policies = policies.into_iter();
    policies
        .map(|(name, list)| (name.to_string(), list))
        .collect()
}

fn both<'a, T>(
    now: &'a BTreeMap<String, T>,
    then: &'a BTreeMap<String, T>,
) -> impl Iterator<Item = (&'a String, &'a T, &'a T)> {
    now.iter()
        .filter_map(|(name, now)| Some((name, now, then.get(name)?)))
}

fn lists(what: &str, now: &[String], then: &[String]) -> Option<String> {
    let not_in = |a: &[String], b: &[String]| -> Vec<String> {
        a.iter().filter(|x| !b.contains(x)).cloned().collect()
    };
    let parts = [("new", not_in(now, then)), ("gone", not_in(then, now))];
    let parts = parts.iter().filter(|(_, names)| !names.is_empty());
    let parts: Vec<_> = parts
        .map(|(label, names)| format!("{label} {}", names.join(", ")))
        .collect();
    (!parts.is_empty()).then(|| format!("{what}: {}.", parts.join("; ")))
}

#[cfg(test)]
mod tests;

//! `plan_missions`: the set of missions with the highest score for all the player's councilors
//! at once, from the odds file and the stock of resources.

mod left_out;
mod model;
mod report;
mod request;
mod solve;
mod stock;
#[cfg(test)]
mod tests;
mod want;

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::contract::{Councilor, Entry, Odds, Ref, Snapshot};
use crate::names::{fold, same_target};
use crate::no_odds;
use crate::odds::DIFFERENT_SESSION;
use request::parse;
pub(crate) use request::{NameOrId, Wanted, schema};
pub(crate) use stock::known_stock;
use stock::{Stock, prices};
use want::known_missions;
pub(crate) use want::{UNKNOWN_ID, Want, resolve_want};

/// One of the player's councilors.
#[derive(Clone, Copy)]
pub(crate) struct Member<'a> {
    pub record: &'a Councilor,
    /// The mission already assigned in this mission phase.
    pub current: Option<&'a str>,
}

/// The player's councilors.
pub(crate) fn team(s: &Snapshot) -> Vec<Member<'_>> {
    s.councilors
        .iter()
        .filter(|c| c.is_mine)
        .map(|record| Member {
            record,
            // Outside the phase it is under way: it cannot be changed, returns
            // nothing, and is over when the next missions are assigned.
            current: record
                .current_mission
                .as_deref()
                .filter(|_| s.mission_phase_active),
        })
        .collect()
}

impl Member<'_> {
    pub fn name(&self) -> &str {
        &self.record.name
    }

    /// Whether this mission on this target is what they are assigned to now.
    pub fn already_has(&self, entry: &Entry) -> bool {
        let target = self.record.mission_target.as_deref();
        self.current == Some(&entry.mission_name)
            && target.is_some_and(|t| same_target(t, &entry.target.name))
    }

    pub fn has(&self, mission_name: &str) -> bool {
        let missions = self.record.missions.as_deref().unwrap_or_default();
        missions.iter().any(|m| fold(m) == fold(mission_name))
    }
}

/// A mission that is already assigned.
pub(crate) struct Assigned {
    /// `None` if the game does not show a mission with this name.
    pub data_name: Option<String>,
    pub name: String,
    pub target: Ref,
}

/// `lookup_mission` finds a mission that no councilor has, if the game shows it.
pub fn plan_missions(
    s: &Snapshot,
    o: &Odds,
    arguments: &Map<String, Value>,
    lookup_mission: &dyn Fn(&str) -> Result<Value, String>,
) -> Result<Value, String> {
    let request = parse(arguments)?;
    if o.session != s.session {
        return Err(DIFFERENT_SESSION.to_string());
    }
    let team = team(s);
    if team.is_empty() {
        return Err("None of the councilors in the snapshot is yours.".to_string());
    }
    let stock = Stock::new(s, &request)?;
    let prices = prices(&stock, &request)?;
    let min_chance = request.min_chance.unwrap_or(0.0);
    let wants = request.wanted.iter();
    let wants = wants.map(|wanted| resolve_want(s, o, &team, wanted, lookup_mission));
    let wants = wants.collect::<Result<Vec<_>, _>>()?;

    let assigned = team
        .iter()
        .map(|member| assigned_mission(s, o, &team, member, lookup_mission))
        .collect();

    let planner = Planner {
        s,
        o,
        lookup: lookup_mission,
        team,
        stock,
        prices,
        min_chance,
        wants,
        assigned,
    };
    let model = planner.model()?;
    Ok(planner.answer(&model))
}

/// The snapshot has only the names of an assigned mission and its target.
pub(crate) fn assigned_mission(
    s: &Snapshot,
    o: &Odds,
    team: &[Member],
    member: &Member,
    lookup: &dyn Fn(&str) -> Result<Value, String>,
) -> Option<Assigned> {
    let name = member.record.current_mission.as_deref()?;
    let known = known_missions(o, team);
    let data_name = match known.into_iter().find(|(_, known)| known == name) {
        Some((data_name, _)) => Some(data_name),
        None => lookup(name)
            .ok()
            .and_then(|record| record["dataName"].as_str().map(str::to_string)),
    };
    let target = member
        .record
        .mission_target
        .as_deref()
        .unwrap_or("a target that is not known");
    let same = |other: &str| same_target(other, target);
    let mut entries = o.entries.iter();
    let in_odds = entries.find(|e| e.mission_name == name && same(&e.target.name));
    let id = in_odds.map(|e| e.target.id).or_else(|| {
        let nation = s.nations.iter().find(|n| same(&n.name));
        nation.map(|n| n.id)
    });
    Some(Assigned {
        data_name,
        name: name.to_string(),
        target: Ref {
            // Nothing has this id, so its cost is then not known.
            id: id.unwrap_or(UNKNOWN_ID),
            name: target.to_string(),
        },
    })
}

struct Planner<'a> {
    s: &'a Snapshot,
    o: &'a Odds,
    lookup: no_odds::Lookup<'a>,
    team: Vec<Member<'a>>,
    stock: Stock,
    /// Chance per unit, by resource. Any other has no price.
    prices: BTreeMap<String, f64>,
    min_chance: f64,
    wants: Vec<Want>,
    /// By place in `team`. Outside the mission phase these are under way.
    assigned: Vec<Option<Assigned>>,
}

/// What reassigning a councilor returns.
///
/// `AssignCouncilorToMission.Execute` (0x2fb154) takes the cost from the stock at
/// once. When the councilor already has a mission and the mission phase is open, it
/// first returns `TIMissionState.resources`, what that mission took. So the stock in
/// the snapshot is already reduced by every assigned mission.
///
/// The source is the disassembly, and one measurement between two real files agrees: the stock of
/// Influence fell by 38 more than the income and the earlier missions explain. Missions
/// for 40 had been assigned just before the second file.
pub(crate) enum Refund<'a> {
    Known(Option<(&'a str, f64)>),
    /// The snapshot does not have the spend of a mission with a slider. The
    /// resource, if that is known.
    Unknown(Option<&'a str>),
}

/// What the odds say that reassigning `member` returns.
pub(crate) fn refund<'a>(o: &'a Odds, member: &Member<'a>) -> Refund<'a> {
    let Some(current) = member.current else {
        return Refund::Known(None);
    };
    let mut entries = o.entries.iter();
    let of_current =
        entries.find(|e| e.councilor.id == member.record.id && e.mission_name == current);
    match of_current {
        None => Refund::Unknown(None),
        Some(e) => match &e.resource {
            None => Refund::Known(None),
            // A fixed cost, the same for every target.
            Some(r) if e.certain => Refund::Known(e.chances.first().map(|c| (r.as_str(), c.spend))),
            Some(r) => Refund::Unknown(Some(r)),
        },
    }
}

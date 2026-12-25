//! Finds the mission, councilor and target that a wanted entry names, or why nobody can do it.

use std::collections::BTreeMap;

use super::{Member, NameOrId, Wanted};
use crate::contract::{Odds, Ref, Snapshot};
use crate::names::{Match, fold};
use crate::no_odds;
use crate::odds::{NOT_EVALUATED, WHY_NO_ODDS, explain_no_site, find_councilor};
use crate::target;

/// A wanted entry, once its names are resolved.
pub(crate) struct Want {
    /// `dataName`
    pub mission: String,
    pub mission_name: String,
    pub target: Option<Ref>,
    pub councilor: Option<Ref>,
    pub weight: f64,
    /// Why no councilor can do it, whatever the rest of the plan.
    pub impossible: Option<String>,
}

/// Stands for the id of a target that is not known. The odds have no such id.
pub(crate) const UNKNOWN_ID: i64 = 0;

impl Want {
    /// Whether both ask for the same in all respects.
    pub(super) fn is_same(&self, other: &Self) -> bool {
        let id = |r: &Option<Ref>| r.as_ref().map(|r| r.id);
        self.mission == other.mission
            && id(&self.target) == id(&other.target)
            && id(&self.councilor) == id(&other.councilor)
            && self.weight == other.weight
    }
}

/// The names of missions that the odds file or a councilor's own list holds.
pub(super) fn known_missions(o: &Odds, team: &[Member]) -> BTreeMap<String, String> {
    let ours = |id: i64| team.iter().any(|m| m.record.id == id);
    let mut known = BTreeMap::new();
    for e in o.entries.iter().filter(|e| ours(e.councilor.id)) {
        if !known.contains_key(&e.mission) {
            known.insert(e.mission.clone(), e.mission_name.clone());
        }
    }
    for n in o.not_computed.iter().filter(|n| ours(n.councilor.id)) {
        known.insert(n.mission.clone(), n.mission_name.clone());
    }
    for m in o.skipped_missions.iter().filter(|m| ours(m.councilor.id)) {
        known.insert(m.mission.clone(), m.mission_name.clone());
    }
    known
}

/// The dataName and name of the mission `query` names. An exact name comes first,
/// also that of a mission nobody has: "Orbit" must not find Deorbit.
fn resolve_mission(
    o: &Odds,
    team: &[Member],
    query: &str,
    lookup: no_odds::Lookup,
) -> Result<(String, String), String> {
    let known = known_missions(o, team);
    let wanted = fold(query.trim());
    let exact = known
        .iter()
        .find(|(data_name, _)| fold(data_name) == wanted);
    let named: Vec<_> = known
        .iter()
        .filter(|(_, name)| fold(name) == wanted)
        .collect();
    if let Some((data_name, name)) = exact.or(match named[..] {
        [one] => Some(one),
        _ => None,
    }) {
        return Ok((data_name.clone(), name.clone()));
    }
    let not_found = if named.is_empty() {
        match lookup(query) {
            Ok(record) => {
                let text = |field: &str| record[field].as_str().unwrap_or(query).to_string();
                return Ok((text("dataName"), text("display_name")));
            }
            Err(error) => error,
        }
    } else {
        String::new()
    };
    mission_by_part(known, team, query).map_err(|error| match error {
        NoPart::Several(names) => format!(
            "Several missions match \"{query}\": {names}. Ask again with one of these names."
        ),
        NoPart::None(names) => {
            format!("No mission matches \"{query}\". {not_found} Your councilors have: {names}.")
        }
    })
}

/// The names of the missions to choose from, if a part of a name does not find one.
enum NoPart {
    None(String),
    Several(String),
}

/// The only mission with `query` in its name or dataName, of `known` and the councilors' lists.
fn mission_by_part(
    known: BTreeMap<String, String>,
    team: &[Member],
    query: &str,
) -> Result<(String, String), NoPart> {
    // A mission can be in a councilor's list without any odds, and the list has
    // no dataName. The name then stands in for it.
    let mut all = known;
    for name in team.iter().flat_map(|m| m.record.missions.iter().flatten()) {
        if all.values().all(|n| n != name) {
            all.insert(name.clone(), name.clone());
        }
    }
    let wanted = fold(query.trim());
    let part: Vec<_> = all
        .iter()
        .filter(|(data_name, name)| {
            !wanted.is_empty()
                && (fold(name).contains(&wanted) || fold(data_name).contains(&wanted))
        })
        .collect();
    match part[..] {
        [(data_name, name)] => Ok((data_name.clone(), name.clone())),
        [] => {
            let names: Vec<&str> = all.values().map(String::as_str).collect();
            Err(NoPart::None(names.join(", ")))
        }
        _ => {
            let names = part.iter().map(|(data_name, name)| {
                if data_name == name {
                    name.to_string()
                } else {
                    format!("{name} ({data_name})")
                }
            });
            Err(NoPart::Several(names.collect::<Vec<_>>().join(", ")))
        }
    }
}

/// `Err` if a name does not fit exactly one thing. A mission that nobody can do is not an error:
/// see `Want::impossible`.
pub(crate) fn resolve_want(
    s: &Snapshot,
    o: &Odds,
    team: &[Member],
    wanted: &Wanted,
    lookup: no_odds::Lookup,
) -> Result<Want, String> {
    let (mission, mission_name) = resolve_mission(o, team, &wanted.mission, lookup)?;
    let councilor = match &wanted.councilor {
        Some(query) => Some(find_councilor(s, &query.text())?),
        None => None,
    };
    let mut want = Want {
        mission,
        mission_name,
        target: None,
        councilor,
        weight: wanted.weight.unwrap_or(1.0),
        impossible: None,
    };
    let candidates: Vec<&Member> = team
        .iter()
        .filter(|m| want.councilor.as_ref().is_none_or(|c| c.id == m.record.id))
        .collect();
    let query = wanted.target.as_ref().map(NameOrId::text);
    let mut close_names = Vec::new();
    if let Some(query) = &query {
        let (target, close) = resolve_target(s, o, &want, query)?;
        close_names = close;
        want.target = Some(target);
    }

    let usable = o.entries.iter().any(|e| {
        e.mission == want.mission
            && is_one_of(&candidates, e.councilor.id)
            && want.target.as_ref().is_none_or(|t| t.id == e.target.id)
    });
    if usable {
        return Ok(want);
    }
    let coverage = Coverage::new(o, &want.mission, &candidates);
    let mut reason = why_impossible(s, o, &candidates, &want, &coverage, lookup);
    let unknown_target = query.filter(|_| want.target.as_ref().is_some_and(|t| t.id == UNKNOWN_ID));
    let nations = unknown_target
        .filter(|_| coverage.has_odds)
        .and_then(|query| target::only_part_of(s, &query, !coverage.may_lack));
    if let Some(nations) = nations {
        reason.push_str(&format!(" {nations}"));
    } else if !close_names.is_empty() {
        reason.push_str(&format!(" Close names: {}.", close_names.join(", ")));
    }
    want.impossible = Some(explain_no_site(s, o, &want.mission_name, reason));
    Ok(want)
}

fn is_one_of(candidates: &[&Member], id: i64) -> bool {
    candidates.iter().any(|m| m.record.id == id)
}

/// The target of `want.mission` that `query` names. If there is none, one with `UNKNOWN_ID`, and
/// the names like it.
fn resolve_target(
    s: &Snapshot,
    o: &Odds,
    want: &Want,
    query: &str,
) -> Result<(Ref, Vec<String>), String> {
    // Those of every councilor, so that a target which only another can take is recognized.
    let entries = o.entries.iter().filter(|e| e.mission == want.mission);
    let targets: BTreeMap<i64, &Ref> = entries.map(|e| (e.target.id, &e.target)).collect();
    let targets: Vec<&Ref> = targets.into_values().collect();
    match target::find(s, o, &targets, query, |t| t.id, |t| &t.name)? {
        Match::One(target) => Ok(((*target).clone(), Vec::new())),
        Match::Many(found) => Err(format!(
            "Several targets of {} match \"{query}\": {}. Ask again with the full name \
             or the id.",
            want.mission_name,
            found.join(", ")
        )),
        Match::None(close) => {
            // Only for the answer to repeat.
            let target = Ref {
                id: UNKNOWN_ID,
                name: query.to_string(),
            };
            Ok((target, close))
        }
    }
}

/// What the odds file has on one mission for some councilors.
struct Coverage {
    has_odds: bool,
    not_computed: bool,
    skipped: bool,
    /// Whether odds that exist in the game can be missing.
    may_lack: bool,
}

impl Coverage {
    fn new(o: &Odds, mission: &str, candidates: &[&Member]) -> Self {
        let is_for_them =
            |of: &str, councilor: &Ref| of == mission && is_one_of(candidates, councilor.id);
        let mut entries = o.entries.iter();
        let mut not_computed = o.not_computed.iter();
        let mut skipped = o.skipped_missions.iter();
        let not_computed = not_computed.any(|n| is_for_them(&n.mission, &n.councilor));
        Self {
            has_odds: entries.any(|e| is_for_them(&e.mission, &e.councilor)),
            not_computed,
            skipped: skipped.any(|m| is_for_them(&m.mission, &m.councilor)),
            may_lack: not_computed || !o.errors.is_empty(),
        }
    }
}

/// Why all `candidates` are unable to do the mission on the target.
fn why_impossible(
    s: &Snapshot,
    o: &Odds,
    candidates: &[&Member],
    want: &Want,
    coverage: &Coverage,
    lookup: no_odds::Lookup,
) -> String {
    let mut reason = if coverage.skipped {
        NOT_EVALUATED.to_string()
    } else if coverage.has_odds && coverage.may_lack {
        format!("No odds for this target. They may not have been computed, {WHY_NO_ODDS}")
    } else if coverage.has_odds {
        let councilor = want.councilor.as_ref();
        let who = councilor.map_or("any of your councilors", |c| &c.name);
        format!("Not a valid target for {who}, as of {}.", o.game_date)
    } else if coverage.not_computed {
        format!("No odds are available for this mission, {WHY_NO_ODDS}")
    } else if candidates.iter().any(|m| m.has(&want.mission_name)) {
        why_each(s, o, candidates, want, lookup)
    } else if candidates.iter().all(|m| m.record.missions.is_some()) {
        match &want.councilor {
            Some(councilor) => format!("{} does not have this mission.", councilor.name),
            None => "None of your councilors has this mission.".to_string(),
        }
    } else {
        "There are no odds for it, and it is not known who has this mission.".to_string()
    };
    if coverage.has_odds || coverage.not_computed {
        let inert: Vec<&str> = candidates
            .iter()
            .filter(|m| m.has(&want.mission_name) && no_odds::has_none(o, m.record.id))
            .map(|m| m.name())
            .collect();
        if !inert.is_empty() {
            reason.push_str(&format!(" {}", may_be_unable(&inert)));
        }
    }
    reason
}

/// Why nobody of `candidates` who has the mission has odds for it, each reason once.
fn why_each(
    s: &Snapshot,
    o: &Odds,
    candidates: &[&Member],
    want: &Want,
    lookup: no_odds::Lookup,
) -> String {
    let mut reasons: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for member in candidates.iter().filter(|m| m.has(&want.mission_name)) {
        let mission = (want.mission.as_str(), want.mission_name.as_str());
        let why = no_odds::why(s, o, member.record, mission, lookup);
        reasons.entry(why).or_default().push(member.name());
    }
    let same = reasons.len() == 1
        && reasons
            .values()
            .all(|names| names.len() == candidates.len());
    let texts = reasons.into_iter().map(|(why, names)| match same {
        true => why,
        false => format!("{}: {why}", names.join(", ")),
    });
    texts.collect::<Vec<_>>().join(" ")
}

/// The mod asks `GetPossibleMissionList`, whose list is empty for a detained councilor.
pub(super) fn may_be_unable(names: &[&str]) -> String {
    format!(
        "There are no odds for any mission by {}, who may be detained or unable to act.",
        names.join(", ")
    )
}

//! The part of `briefing` about targets that the caller names: for each, the missions that the
//! player's councilors can do against it, with those who do them best.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::{CONTESTED, LEAST_CHANCE, best_step, place, price};
use crate::contract::{Entry, Nation, Odds, Ref, Snapshot};
use crate::control_points;
use crate::missions::Member;
use crate::names::{Match, find, fold};
use crate::rounding::round2;
use crate::steps;
use crate::target;

/// The most names that a call can give.
pub(super) const MOST: usize = 5;
/// Councilors named for each mission.
const BEST: usize = 2;

/// Always successful ones without a gain at a nation or a person.
/// `NOTE` names them.
const LEFT_OUT: [&str; 6] = [
    "GoToGround",
    "Protect",
    "DetectCouncilActivity",
    "Orbit",
    "Deorbit",
    "Transfer",
];

pub(super) const NOTE: &str = "A mission that is not in the row of a target is not possible there now for any \
    of your councilors, or has no odds. Only these are never listed, possible or not: Surveil \
    Location, Go To Ground, Protect Target and the orbit missions.";

/// What was found for one name.
pub(super) struct Row {
    target: String,
    /// `Err`: why nothing can be said.
    missions: Result<Vec<String>, String>,
    low: Vec<String>,
    /// With the least that each costs.
    cannot_pay: Vec<String>,
    numbers: Option<(f64, Option<f64>)>,
}

impl Row {
    /// With at most `most` missions.
    pub fn shown(&self, most: usize) -> Value {
        let mut row = json!({ "target": self.target });
        match &self.missions {
            Err(why) => row["missions"] = json!(why),
            Ok(lines) => {
                if !lines.is_empty() {
                    row["missions"] = json!(&lines[..lines.len().min(most)]);
                }
                if lines.len() > most {
                    row["more_missions"] = json!(lines.len() - most);
                }
            }
        }
        if !self.low.is_empty() {
            row["below_30_percent"] = json!(self.low.join(", "));
        }
        if !self.cannot_pay.is_empty() {
            row["cannot_pay"] = json!(self.cannot_pay.join(", "));
        }
        if let Some((capacity, lost)) = self.numbers {
            row["capacity_for_one_point"] = json!(round2(capacity));
            row[control_points::EXTRA] =
                lost.map_or(json!("not known"), |lost| json!(round2(lost)));
        }
        row
    }
}

/// A target that a name can mean.
enum Named<'a> {
    Nation(&'a Nation),
    Other(Ref),
}

fn named<'a>(s: &'a Snapshot, o: Option<&Odds>, name: &str) -> Result<Named<'a>, String> {
    let name = &target::meant(s, o, name)?;
    let nations = find(&s.nations, name, |n| n.id, |n| &n.name);
    if let Match::One(nation) = nations
        && fold(&nation.name) == fold(name.trim())
    {
        return Ok(Named::Nation(nation));
    }
    let (mut targets, mut places) = (BTreeMap::new(), BTreeMap::new());
    for entry in o.iter().flat_map(|o| &o.entries) {
        // A point or region of a nation is found under its nation, if that is what was named.
        match place(s, entry).or_else(|| region_of(s, entry)) {
            None => targets.insert(entry.target.id, &entry.target),
            Some(_) => places.insert(entry.target.id, &entry.target),
        };
    }
    let targets: Vec<&Ref> = targets.into_values().collect();
    let places: Vec<&Ref> = places.into_values().collect();
    let problem = |found: Vec<String>| {
        format!(
            "Several match: {}. Give the full name or the id.",
            found.join(", ")
        )
    };
    match (nations, find(&targets, name, |t| t.id, |t| &t.name)) {
        (Match::One(nation), Match::None(_)) => Ok(Named::Nation(nation)),
        (Match::None(_), Match::One(target)) => Ok(Named::Other((*target).clone())),
        (Match::One(nation), Match::One(target)) => Err(problem(vec![
            format!("{} (id {})", nation.name, nation.id),
            format!("{} (id {})", target.name, target.id),
        ])),
        (Match::Many(found), _) | (_, Match::Many(found)) => Err(problem(found)),
        (Match::None(mut close), Match::None(others)) => {
            match find(&places, name, |t| t.id, |t| &t.name) {
                Match::One(target) => return Ok(Named::Other((*target).clone())),
                Match::Many(found) => return Err(problem(found)),
                Match::None(_) => {}
            }
            close.extend(others);
            close.truncate(5);
            Err(match close.is_empty() {
                true => "No target has this name.".to_string(),
                false => format!("No target has this name. Close: {}.", close.join(", ")),
            })
        }
    }
}

/// The nation of a region, which the odds write as "Berlin, Germany".
fn region_of<'a>(s: &'a Snapshot, entry: &Entry) -> Option<&'a Nation> {
    // An unidentified councilor has the place in brackets: "Unknown (Berlin, Germany)".
    let (_, nation) = entry.target.name.rsplit_once(", ")?;
    s.nations.iter().find(|n| n.name == nation)
}

pub(super) fn rows(
    s: &Snapshot,
    o: Option<&Odds>,
    team: &[Member],
    stocks: &[BTreeMap<String, f64>],
    names: &[String],
) -> Vec<Row> {
    let row = |name: &String| {
        let mut row = Row {
            target: name.trim().to_string(),
            missions: Ok(Vec::new()),
            low: Vec::new(),
            cannot_pay: Vec::new(),
            numbers: None,
        };
        let of_target = |entry: &Entry, named: &Named| match named {
            Named::Other(target) => entry.target.id == target.id,
            Named::Nation(nation) => [place(s, entry), region_of(s, entry)]
                .iter()
                .flatten()
                .any(|n| n.id == nation.id),
        };
        let named = match named(s, o, name) {
            Ok(named) => named,
            Err(why) => {
                row.missions = Err(why);
                return row;
            }
        };
        row.target = match &named {
            Named::Nation(nation) => nation.name.clone(),
            Named::Other(target) => target.name.clone(),
        };
        if let Named::Nation(nation) = &named
            && let Some(cost) = nation.control_point_cost
            && nation
                .control_points
                .iter()
                .any(|p| !control_points::is_mine(s, p))
        {
            row.numbers = Some((cost, control_points::extra_influence(s, cost)));
        }
        let Some(o) = o else {
            row.missions = Err("No odds: see `not_known`.".to_string());
            return row;
        };
        // By mission: each councilor's best target there, with the spend that the rule chooses.
        let mut missions: BTreeMap<&str, Vec<Possible>> = BTreeMap::new();
        let mut too_dear: BTreeMap<&str, (&Entry, f64)> = BTreeMap::new();
        let entries = o
            .entries
            .iter()
            .filter(|e| !LEFT_OUT.contains(&e.mission.as_str()) && of_target(e, &named));
        for entry in entries {
            let Some(who) = team.iter().position(|m| m.record.id == entry.councilor.id) else {
                continue;
            };
            let Some((chance, spend)) = best_step(&stocks[who], entry) else {
                let least = steps::payable(entry).map(|c| c.spend).reduce(f64::min);
                if let Some(least) = least {
                    let known = too_dear.entry(&entry.mission).or_insert((entry, least));
                    if least < known.1 {
                        *known = (entry, least);
                    }
                }
                continue;
            };
            let options = missions.entry(&entry.mission).or_default();
            let new = Possible {
                chance,
                spend,
                entry,
            };
            match options
                .iter_mut()
                .find(|x| x.entry.councilor.id == entry.councilor.id)
            {
                Some(old) if new.is_better_than(old) => *old = new,
                Some(_) => {}
                None => options.push(new),
            }
        }
        too_dear.retain(|mission, _| !missions.contains_key(mission));
        row.cannot_pay = too_dear
            .values()
            .map(|(entry, least)| format!("{} (from {})", entry.mission_name, price(entry, *least)))
            .collect();
        let mut lines = Vec::new();
        for (mission, mut options) in missions {
            options.sort_by(|a, b| {
                b.chance
                    .total_cmp(&a.chance)
                    .then(a.spend.total_cmp(&b.spend))
            });
            let order = CONTESTED.iter().position(|name| *name == mission);
            let best = &options[0];
            if best.chance < LEAST_CHANCE {
                let text = format!("{} {}", best.entry.mission_name, percent(best.chance));
                row.low.push(text);
            } else {
                lines.push((
                    order.unwrap_or(CONTESTED.len()),
                    line(&options, &row.target),
                ));
            }
        }
        lines.sort();
        row.missions = match lines.is_empty() && row.low.is_empty() && row.cannot_pay.is_empty() {
            true => Err(format!(
                "No odds of any councilor against it, as of {}. `evaluate_mission` with this \
                 target says why.",
                o.game_date
            )),
            false => Ok(lines.into_iter().map(|(_, line)| line).collect()),
        };
        row
    };
    names.iter().map(row).collect()
}

/// What one councilor can do against a target.
struct Possible<'a> {
    chance: f64,
    spend: f64,
    entry: &'a Entry,
}

impl Possible<'_> {
    fn is_better_than(&self, other: &Self) -> bool {
        self.chance > other.chance || self.chance == other.chance && self.spend < other.spend
    }
}

fn percent(chance: f64) -> String {
    format!("{:.0}%", chance * 100.0)
}

/// A mission with those who do it best. Where they would do it at another place in the nation,
/// each has the place.
fn line(options: &[Possible], target: &str) -> String {
    let at = |x: &Possible| {
        let name = &x.entry.target.name;
        let point = name
            .strip_prefix(target)
            .and_then(|rest| rest.strip_prefix(" ("));
        let point = point.and_then(|rest| rest.strip_suffix(')'));
        let region = name
            .strip_suffix(target)
            .and_then(|rest| rest.strip_suffix(", "));
        point
            .or(region)
            .map_or(String::new(), |place| format!(" ({place})"))
    };
    let first = &options[0];
    let shown = &options[..options.len().min(BEST)];
    let same = shown.iter().all(|x| at(x) == at(first));
    let who: Vec<String> = shown
        .iter()
        .map(|x| {
            let place = if same { String::new() } else { at(x) };
            let price = price(x.entry, x.spend);
            let chance = match x.entry.certain {
                true => "always".to_string(),
                false => percent(x.chance),
            };
            format!("{} {chance} for {price}{place}", x.entry.councilor.name)
        })
        .collect();
    let place = if same { at(first) } else { String::new() };
    format!("{}{place}: {}", first.entry.mission_name, who.join(", "))
}

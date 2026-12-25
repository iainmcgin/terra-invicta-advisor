//! What another faction's orgs give, who was seen to have them and when, and which org of the
//! player would buy each.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use super::LIKELY;
use super::cases::Outcome;
use super::deal::{Deal, facts, resource, shown};
use super::market::Market;
use super::model::{OrgFacts, least_part, their_part};
use crate::contract::{Faction, Org, OrgPlace, Snapshot};
use crate::history::orgs::{SeenIn, Sighting, Sightings};
use crate::mod_version;
use crate::names::{fold, is_part_of};
use crate::rounding::round1;
use crate::trade_window::{COUNT, RESOURCES, Window, is_shown};

/// The most orgs in one answer to `find`, and in the overview of one faction.
const MOST_FOUND: usize = 8;
const FEW: usize = 5;
/// The most orgs of the player that are named for each of theirs.
const MOST_PARTNERS: usize = 3;
const MOST_NAMES: usize = 10;
const ATTRIBUTES: [&str; 7] = [
    "Persuasion",
    "Investigation",
    "Espionage",
    "Command",
    "Administration",
    "Science",
    "Security",
];
/// The fields that `EvaluateOrgForTrade` counts. Without one of them the price would be too low.
const COUNTED: [&str; 6] = [
    "monthly_income",
    "attributes",
    "missions",
    "research_bonuses",
    "priority_bonuses",
    "mining_bonus",
];
const NOT_NONE: &str = "Only what was seen: that an org is missing here does not mean that they have none. \
    A trade window (Contact mission) shows all that can be traded.";

/// An org of theirs in a deal.
#[derive(Clone)]
pub(super) struct TheirOrg<'a> {
    pub name: String,
    pub seen: Option<&'a Sighting>,
}

impl TheirOrg<'_> {
    /// Returns what the org gives, or `None` if that is not known, or only in part.
    pub fn facts(&self) -> Option<OrgFacts> {
        let seen = self.seen.filter(|seen| is_whole(&seen.org));
        seen.map(|seen| facts(&seen.org))
    }

    pub fn why_not_known(&self) -> String {
        match self.seen {
            None => format!("{} has not been seen with them", self.name),
            Some(_) => format!("a part of what {} gives is hidden", self.name),
        }
    }
}

fn is_whole(org: &Org) -> bool {
    let is_counted = |field: &String| COUNTED.iter().any(|counted| field.starts_with(counted));
    !org.unknown.iter().any(is_counted)
}

/// An org with what each side counts for it in each case.
struct Counted<'a> {
    org: &'a Org,
    theirs: Vec<f64>,
    yours: Vec<f64>,
}

/// Writes what an org gives, such as "Administration 3, 2 Influence a month, mission Hostile
/// Takeover".
fn gives(s: &Snapshot, org: &Org) -> String {
    let percent = |x: f64| format!("{:+}%", round1(100.0 * x));
    let attributes = org.attributes.iter().flatten();
    let mut parts: Vec<String> = attributes
        .map(|(name, x)| format!("{name} {}", round1(*x)))
        .collect();
    let incomes = org.monthly_income.iter().flatten();
    for (name, x) in incomes.filter(|(name, _)| resource(name).is_none_or(|r| is_shown(s, r))) {
        let x = round1(*x);
        parts.push(match name.as_str() {
            "MissionControl" => format!("{x} mission control"),
            "Projects" => format!("{x} project slot"),
            _ => format!("{x} {name} a month"),
        });
    }
    let missions = org.missions.iter().flatten();
    parts.extend(missions.map(|name| format!("mission {name}")));
    let priorities = org.priority_bonuses.iter().flatten();
    parts.extend(priorities.map(|(name, x)| format!("{name} priority {}", percent(*x))));
    let research = org.research_bonuses.iter().flatten();
    parts.extend(research.map(|(name, x)| format!("{name} research {}", percent(*x))));
    let mining = org.mining_bonus.filter(|x| *x != 0.0);
    parts.extend(mining.map(|x| format!("mining {}", percent(x))));
    parts.extend(org.project.as_ref().map(|name| format!("project {name}")));
    if !is_whole(org) {
        parts.push("and more that is hidden".to_string());
    }
    match parts.is_empty() {
        true => "nothing that counts".to_string(),
        false => parts.join(", "),
    }
}

fn day(s: &Snapshot, date: chrono::NaiveDate) -> String {
    match (s.game_date - date).num_days() {
        ..=0 => "today".to_string(),
        1 => format!("{date}, 1 day ago"),
        days => format!("{date}, {days} days ago"),
    }
}

/// Says where and when the org was seen last.
pub(super) fn seen_text(s: &Snapshot, seen: &Sighting, window: Option<&Window>) -> String {
    if window.is_some_and(|window| window.lists(seen.org.id) == Some(true)) {
        return "in the window now".to_string();
    }
    let holder = seen.org.councilor.as_ref();
    let holder = holder.map_or(String::new(), |c| format!(", with {}", c.name));
    let place = seen.seen_in.text();
    let mut text = format!("last seen {}, {place}{holder}", day(s, seen.date));
    if let Some((date, by)) = seen.missed {
        text += &match by {
            SeenIn::TradeWindow => format!(
                ". Not on offer in the trade window of {date}: it can be gone, or cannot be traded"
            ),
            SeenIn::CouncilorPanel | SeenIn::TakeoverTargets | SeenIn::Pool => {
                format!(". Its councilor no longer had it on {date}, but they still can")
            }
        };
    }
    if seen.in_doubt {
        text += ". That was on the day of a load, so perhaps not in this game";
    }
    text
}

/// Says what was seen of the orgs of one faction, so that a reader does not take a gap for "none".
fn coverage(s: &Snapshot, faction: &Faction, seen: &Sightings) -> String {
    let known = seen.of(faction.id).count();
    let mut text = match seen.last_window(faction.id) {
        Some(date) => format!(
            "orgs: {known}. The last trade window, {}, had all that could be traded then",
            day(s, date)
        ),
        None if known > 0 => format!("orgs: {known}, not all: no trade window was seen"),
        None if seen.problem.is_some() => {
            "not known: what was seen could not all be read or kept".to_string()
        }
        None => "nothing: no trade window, and no org elsewhere".to_string(),
    };
    let names: Vec<&str> = seen.names_of(faction.id).map(|(name, _)| name).collect();
    if !names.is_empty() {
        let more = names.len().saturating_sub(MOST_NAMES);
        text += &format!(
            ". By name only, so what they give is not known: {}",
            names[..names.len() - more].join(", ")
        );
        if more > 0 {
            text += &format!(" and {more} more");
        }
    }
    text
}

/// Says what an older mod does not write, or what could not be kept.
fn missing(s: &Snapshot, seen: &Sightings) -> Option<String> {
    let of_mod = s
        .other_orgs
        .is_none()
        .then(|| match mod_version::warning(s) {
            Some(_) => {
                "The installed mod is older than this server and does not write which orgs others \
                    have. Ask the player."
                    .to_string()
            }
            None => mod_version::section_not_known(s),
        });
    let parts: Vec<String> = of_mod.into_iter().chain(seen.problem.clone()).collect();
    (!parts.is_empty()).then(|| parts.join(" "))
}

impl<'a> Market<'a> {
    fn counted(&self, org: &'a Org) -> Counted<'a> {
        let facts = facts(org);
        let cases = self.cases.iter();
        Counted {
            org,
            theirs: cases.clone().map(|case| case.them.org(&facts)).collect(),
            yours: cases.map(|case| case.player.org(&facts)).collect(),
        }
    }

    /// Returns the orgs that the player could give.
    fn to_give(&self) -> Vec<Counted<'a>> {
        let window = self.window.as_ref();
        let is_refused = |org: &Org| window.and_then(|w| w.lists_own(org.id)) == Some(false);
        let all = self.s.orgs.iter().flatten();
        all.filter(|org| org.place != OrgPlace::Market && is_whole(org) && !is_refused(org))
            .map(|org| self.counted(org))
            .collect()
    }

    /// Judges one org against one: whether they would take it, in a word, and whether the player
    /// loses by the game's count. `None` if they would not take it.
    fn swap(
        &self,
        mine: &Counted<'a>,
        theirs: &Counted<'a>,
        seen: &'a Sighting,
    ) -> Option<(&'static str, bool)> {
        const NOTHING: [f64; COUNT] = [0.0; COUNT];
        let outcome = |i: usize| {
            let case = &self.cases[i];
            let (come, go) = (mine.theirs[i], theirs.theirs[i]);
            let them = case.them.score(&NOTHING, come, go, case.their_distrust);
            let (come, go) = (theirs.yours[i], mine.yours[i]);
            let players = case.player.score(&NOTHING, come, go, case.players_distrust);
            Outcome {
                theirs: them,
                players,
                part: their_part(them, players),
                least: least_part(case.their_distrust),
            }
        };
        let middle = outcome(0);
        let word = if self.part_of_cases(|i, _| outcome(i).accepts()) >= LIKELY {
            "likely"
        } else if middle.accepts() {
            "middle"
        } else {
            return None;
        };
        let deal = Deal {
            orgs: vec![mine.org],
            their_orgs: vec![TheirOrg {
                name: seen.org.name.clone(),
                seen: Some(seen),
            }],
            ..Deal::default()
        };
        let is_open = self.barriers(&deal).is_empty();
        is_open.then_some((word, middle.players <= 0.0))
    }

    /// Returns the player's orgs for which they would give this one, the cheapest to the player
    /// first.
    fn partners(&self, to_give: &[Counted<'a>], theirs: &Counted<'a>, seen: &'a Sighting) -> Value {
        let mut found: Vec<(bool, bool, f64, String)> = to_give
            .iter()
            .filter_map(|mine| {
                let (word, loses) = self.swap(mine, theirs, seen)?;
                let keep = self.is_one_to_keep(mine.org);
                let mut text = format!("{} ({word}", mine.org.name);
                if loses {
                    text += "; you lose by the game's count";
                }
                if keep {
                    text += "; better keep it";
                }
                Some((keep, loses, mine.yours[0], text + ")"))
            })
            .collect();
        found.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)).then(a.2.total_cmp(&b.2)));
        found.truncate(MOST_PARTNERS);
        match found.is_empty() {
            true => json!("none of your orgs alone"),
            false => found.into_iter().map(|(.., text)| text).collect(),
        }
    }

    /// Returns the orgs that buy one org of theirs, for a deal that is only that org.
    pub fn orgs_for(&self, seen: &'a Sighting) -> Value {
        self.partners(&self.to_give(), &self.counted(&seen.org), seen)
    }

    /// Returns their orgs that can be counted, and that the open window does not leave out.
    fn on_offer(&self) -> Vec<(&'a Sighting, Counted<'a>)> {
        let window = self.window.as_ref();
        let seen = self.seen.of(self.them.id);
        seen.filter(|seen| is_whole(&seen.org))
            .filter(|seen| window.and_then(|w| w.lists(seen.org.id)) != Some(false))
            .map(|seen| (seen, self.counted(&seen.org)))
            .collect()
    }

    /// Returns which of their orgs an org of the player gets, the best for the player first.
    fn got_for(&self, mine: &Counted<'a>, theirs: &[(&'a Sighting, Counted<'a>)]) -> Vec<String> {
        let mut found: Vec<(f64, String)> = theirs
            .iter()
            .filter_map(|(seen, theirs)| {
                let (word, loses) = self.swap(mine, theirs, seen)?;
                let text = || format!("{} ({word})", seen.org.name);
                (!loses).then(|| (theirs.yours[0], text()))
            })
            .collect();
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        found.truncate(MOST_PARTNERS);
        found.into_iter().map(|(_, text)| text).collect()
    }

    /// Returns the orgs of theirs that one org of the player buys, for a deal that is only that
    /// org.
    pub fn theirs_for(&self, mine: &'a Org) -> Vec<String> {
        self.got_for(&self.counted(mine), &self.on_offer())
    }

    /// Returns, for the overview, the orgs of theirs that serve the player most, and what the
    /// player's own get.
    pub fn their_orgs(&self) -> Value {
        let mut theirs = self.on_offer();
        // By the game's count for the player, which is mostly Administration.
        theirs.sort_by(|a, b| b.1.yours[0].total_cmp(&a.1.yours[0]));
        let mut to_give = self.to_give();
        let best = theirs.iter().take(FEW);
        let best: Vec<Value> = best
            .map(|(seen, counted)| self.row(&to_give, counted, seen))
            .collect();
        to_give.retain(|mine| !self.is_one_to_keep(mine.org));
        to_give.sort_by(|a, b| a.yours[0].total_cmp(&b.yours[0]));
        let yours_get = to_give.iter().filter_map(|mine| {
            let gets = self.got_for(mine, &theirs);
            (!gets.is_empty()).then(|| format!("{}: {}", mine.org.name, gets.join(", ")))
        });
        let mut answer = json!({
            "seen": coverage(self.s, self.them, self.seen),
            "best_for_you": best,
            "yours_get": yours_get.take(FEW).collect::<Vec<_>>(),
        });
        if theirs.len() > FEW {
            let more = theirs.len() - FEW;
            answer["more"] = json!(format!("{more}: call with `find` and this `faction`."));
        }
        if let Some(missing) = missing(self.s, self.seen) {
            answer["missing"] = json!(missing);
        }
        answer
    }

    fn row(&self, to_give: &[Counted<'a>], counted: &Counted<'a>, seen: &'a Sighting) -> Value {
        json!({
            "org": seen.org.name,
            "gives": gives(self.s, &seen.org),
            "seen": seen_text(self.s, seen, self.window.as_ref()),
            "to_them": round1(counted.theirs[0]),
            "to_you": round1(counted.yours[0]),
            "they_would_take": self.partners(to_give, counted, seen),
        })
    }
}

/// What `find` asks for.
enum Wanted {
    All,
    Attribute(&'static str),
    /// A resource in `monthly_income`.
    Income(&'static str),
    Mining,
    Capacity,
    /// A mission, a bonus, a project, or the name of an org.
    Named(String),
}

impl Wanted {
    fn of(s: &Snapshot, text: &str) -> Self {
        let word: String = fold(text).chars().filter(|c| c.is_alphabetic()).collect();
        let is_it = |name: &&&str| name.to_lowercase() == word;
        if let Some(name) = ATTRIBUTES.iter().find(is_it) {
            return Self::Attribute(name);
        }
        if let Some(r) = resource(text).filter(|r| is_shown(s, *r)) {
            return Self::Income(RESOURCES[r]);
        }
        match word.as_str() {
            "all" | "org" | "orgs" => Self::All,
            "missioncontrol" => Self::Income("MissionControl"),
            "research" => Self::Income("Research"),
            "projects" | "projectslot" | "projectslots" => Self::Income("Projects"),
            "mining" => Self::Mining,
            "capacity" | "controlpointcapacity" => Self::Capacity,
            _ => Self::Named(text.trim().to_string()),
        }
    }

    /// Returns how much of it the org has, or 0 if the org does not fit.
    fn amount(&self, org: &Org) -> f64 {
        let of = |map: &Option<BTreeMap<String, f64>>, name: &str| {
            let value = map.as_ref().and_then(|map| map.get(name));
            value.copied().unwrap_or(0.0)
        };
        match self {
            Self::All => 1.0,
            Self::Attribute(name) => of(&org.attributes, name),
            Self::Income(name) => of(&org.monthly_income, name),
            Self::Mining => org.mining_bonus.unwrap_or(0.0),
            Self::Capacity => crate::orgs::capacity(org),
            Self::Named(text) => {
                let fits = |name: &String| is_part_of(name, text);
                let missions = org.missions.iter().flatten();
                if missions.chain(&org.project).any(fits) || fits(&org.name) {
                    return 1.0;
                }
                let priorities = org.priority_bonuses.iter().flatten();
                let bonuses = priorities.chain(org.research_bonuses.iter().flatten());
                let bonuses = bonuses.filter(|(name, _)| fits(name)).map(|(_, x)| *x);
                bonuses.fold(0.0, f64::max)
            }
        }
    }
}

/// Answers `find`: who has an org with it, and which of the player's would buy it.
pub(super) fn find_orgs<'a>(
    s: &'a Snapshot,
    text: &str,
    only: Option<&'a Faction>,
    seen: &'a Sightings,
    market: impl Fn(&'a Faction) -> Result<Market<'a>, String>,
) -> Result<Value, String> {
    let wanted = Wanted::of(s, text);
    let is_rival = |f: &&Faction| !f.is_alien && f.id != s.player_faction.id;
    let is_asked = |f: &&Faction| only.is_none_or(|only| only.id == f.id);
    let rivals = s.factions.iter().filter(is_rival).filter(is_asked);
    let mut found = Vec::new();
    let mut was_seen = Map::new();
    for faction in rivals {
        was_seen.insert(faction.name.clone(), json!(coverage(s, faction, seen)));
        let fits = seen.of(faction.id).filter(|k| wanted.amount(&k.org) > 0.0);
        let fits: Vec<&Sighting> = fits.collect();
        if fits.is_empty() {
            continue;
        }
        let market = market(faction);
        let to_give = market.as_ref().map(Market::to_give).unwrap_or_default();
        for known in fits {
            let mut row = match &market {
                Ok(market) if is_whole(&known.org) => {
                    market.row(&to_give, &market.counted(&known.org), known)
                }
                _ => json!({
                    "org": known.org.name,
                    "gives": gives(s, &known.org),
                    "seen": seen_text(s, known, None),
                    "they_would_take": match &market {
                        Ok(_) => "not known: a part of what it gives is hidden".to_string(),
                        Err(why) => format!("not known: {why}"),
                    },
                }),
            };
            row["faction"] = json!(faction.name);
            let worth = row["to_you"].as_f64().unwrap_or(0.0);
            found.push((wanted.amount(&known.org), worth, row));
        }
    }
    if found.is_empty() && matches!(wanted, Wanted::Named(_)) {
        return Err(format!(
            "No org that was seen with them is named \"{text}\" or has such a mission, bonus or project, which \
             does not mean that they have none. `find` also takes {}, {}, Research, MissionControl, Projects, \
             mining, capacity, orgs (all).",
            ATTRIBUTES.join(", "),
            shown(s).join(", "),
        ));
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.total_cmp(&a.1)));
    let more = found.len().saturating_sub(MOST_FOUND);
    found.truncate(MOST_FOUND);
    let rows: Vec<Value> = found.into_iter().map(|(.., row)| row).collect();
    let mut note = NOT_NONE.to_string();
    if let Some(missing) = missing(s, seen) {
        note = format!("{note} {missing}");
    }
    let mut answer = json!({ "found": rows, "what_was_seen": was_seen, "note": note });
    if more > 0 {
        answer["more"] = json!(format!(
            "{more}: name a `faction`, or ask for something narrower."
        ));
    }
    Ok(answer)
}

//! The `rivals` tool: what each rival has, is short of and has done, with what that can mean.
//!
//! Facts of the snapshot and the history, arithmetic on them, and a fixed table of signs. Each
//! sign has its strength and its other meaning, so that a guess is not taken for a fact. What a
//! rival will do is left to the reader. The game's code that decides for the computer players
//! is not used here, only in `trade_value`.

use std::collections::BTreeMap;

use chrono::{Days, NaiveDate};
use rmcp::model::JsonObject;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::campaign::find_faction;
use crate::changes::{owner, section, text};
use crate::contract::{Faction, Snapshot};
use crate::history::{Past, record};
use crate::query::rounded;
use crate::rounding::{round1, round2};
use crate::space_bodies::is_free;
use signs::{About, MissionControl, Sign};
use watched::Watched;

mod signs;
mod watched;

pub(crate) const DESCRIPTION: &str = "Each rival faction: stocks, Boost a month, mission control, when it could pay for another \
    base (its survey is hidden, its projects often), habs, control points, what it is \
    `short_of`, and `signs` of what it is doing. A sign has the `fact`, what it often `means`, \
    its `strength` (medium: look for a second, weak: never alone), and what else it could be in \
    `or`: say both. Keep what you expect of it as a prediction in `notes`. `openings` are its \
    undefended control points in nations where you hold one, not odds: use `evaluate_mission`. \
    `mission_control_returning`: when its disabled points recover. Only what your faction \
    can see.";

/// The length of the whole answer without its wrapper, in characters of JSON.
const LENGTH: usize = 5700;

/// The most signs of one rival, and also the most openings.
const MOST_LINES: usize = 30;

/// How far back signs are looked for, in days. An older one is little evidence for the present.
const WINDOW_DAYS: u64 = 90;

/// `FoundHabOperation.ActorCanPerformOperation` asks for as much free mission control as the
/// core uses, and the crewed cores of tier 1 use 2.
const CREWED_CORE: f64 = 2.0;

/// What Defend Interests costs (`TIMissionTemplate.json`).
const DEFEND_INTERESTS: f64 = 20.0;

const DAYS_PER_MONTH: f64 = 365.242_187_5 / 12.0;

/// The most months for which a date is given. A later one is only a direction.
const MOST_MONTHS: f64 = 24.0;

const ABOUT: [&str; 3] = ["space", "earth", "all"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Question {
    faction: Option<String>,
    about: Option<String>,
    price: Option<f64>,
}

pub(crate) fn schema() -> JsonObject {
    let schema = json!({
        "type": "object",
        "properties": {
            "faction": {
                "type": "string",
                "description": "One rival, for all that is known of it.",
            },
            "about": {
                "type": "string",
                "enum": ABOUT,
                "description": "`all` if left out.",
            },
            "price": {
                "type": "number",
                "exclusiveMinimum": 0,
                "description": "Boost for a base. Default: what that rival paid, else another, else your price now.",
            },
        },
        "required": [],
        "additionalProperties": false,
    });
    schema.as_object().cloned().unwrap_or_default()
}

/// A price for a base in Boost, and where it is from.
#[derive(Clone)]
struct Price {
    boost: f64,
    basis: String,
}

pub(crate) fn rivals(
    s: &Snapshot,
    given: &JsonObject,
    past: Result<Past, String>,
    problem: Option<String>,
) -> Result<Value, String> {
    let question = parse(given)?;
    let about = question.about.as_deref().unwrap_or("all");
    let one = question.faction.as_deref();
    let one = one.map(|name| rival_named(s, name)).transpose()?;
    let snapshot = serde_json::to_value(s).map_err(|error| error.to_string())?;
    let now = record::state(&snapshot);
    let stocks = record::stocks(&snapshot);
    let from = s.game_date.checked_sub_days(Days::new(WINDOW_DAYS));
    let from = from.unwrap_or(s.game_date);
    let mut notes = Vec::new();
    let watched = match past {
        Ok(past) => {
            notes.extend(past.about_the_start());
            Watched::of(&past, from, s.game_date, &now, &stocks)?
        }
        Err(why) => {
            notes.push(format!("Only from the present: {why}"));
            Watched::default()
        }
    };
    notes.extend(problem.filter(|problem| !notes.iter().any(|note| note.contains(problem))));

    let factions = s.factions.iter();
    let rivals = factions.filter(|f| !f.is_alien && f.id != s.player_faction.id);
    let rivals: Vec<Rival> = rivals
        .map(|faction| Rival::new(s, faction, &now, &stocks, &watched, question.price))
        .collect();
    let shown: Vec<&Rival> = rivals
        .iter()
        .filter(|rival| one.is_none_or(|one| one.id == rival.faction.id))
        .collect();
    notes.extend(watched.about_loads.clone());
    notes.push("Openings are not odds: use `evaluate_mission`.".to_string());
    if about != "earth" {
        notes.push(about_projects(&shown));
    }

    let mut answer = json!({ "notes": notes });
    if let Some(from) = watched.from {
        answer["history_from"] = json!(from);
    }
    if one.is_none() {
        if about != "earth" {
            answer["space_race"] = space_race(s, &now, &rivals);
        }
        // In each record they would take the room of a sign.
        if let Some(from) = watched.compared_from.filter(|_| about != "space") {
            answer["gained_and_lost_since"] = json!(from);
        }
    }
    put_rivals(&mut answer, &shown, about, one.is_some());
    Ok(answer)
}

fn rival_named<'a>(s: &'a Snapshot, name: &str) -> Result<&'a Faction, String> {
    let faction = find_faction(s, name)?;
    let instead = if faction.is_alien {
        "`get_habs` with it as `faction`, or `changes`"
    } else if faction.id == s.player_faction.id {
        "`get_resources`"
    } else {
        return Ok(faction);
    };
    Err(format!(
        "{} is not a rival here. Use {instead}.",
        faction.name
    ))
}

fn about_projects(shown: &[&Rival]) -> String {
    let known = shown.iter();
    let known = known.filter(|rival| rival.faction.completed_projects.is_some());
    let known: Vec<&str> = known.map(|rival| rival.name()).collect();
    match known.is_empty() {
        true => "Projects and surveys of rivals are hidden, and a base needs both.".to_string(),
        false => format!(
            "Known projects: {} (`rivals` in `include` of `get_resources`). Others are hidden, \
             surveys always, and a base needs both.",
            known.join(", ")
        ),
    }
}

/// Gives each rival one sign and one opening more, in turn, while there is room.
fn put_rivals(answer: &mut Value, shown: &[&Rival], about: &str, alone: bool) {
    let mut most = vec![0; shown.len()];
    let show = |most: &[usize]| -> Value {
        let each = shown.iter().zip(most);
        each.map(|(rival, most)| rival.show(about, *most, alone))
            .collect()
    };
    answer["rivals"] = show(&most);
    let mut is_full = vec![false; shown.len()];
    while is_full.contains(&false) {
        for i in 0..shown.len() {
            if is_full[i] {
                continue;
            }
            most[i] += 1;
            let before = answer["rivals"].take();
            answer["rivals"] = show(&most);
            if answer.to_string().chars().count() > LENGTH {
                most[i] -= 1;
                answer["rivals"] = before;
                is_full[i] = true;
            } else if most[i] >= MOST_LINES {
                is_full[i] = true;
            }
        }
    }
}

fn parse(given: &JsonObject) -> Result<Question, String> {
    // Some clients send null for what they leave out.
    let given: JsonObject = given
        .iter()
        .filter(|(_, value)| !value.is_null())
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    let question: Question = serde_json::from_value(given.into())
        .map_err(|error| format!("{error}. `rivals` takes `faction`, `about` and `price`."))?;
    if let Some(about) = question
        .about
        .as_deref()
        .filter(|about| !ABOUT.contains(about))
    {
        return Err(format!(
            "`about` cannot be \"{about}\". It can be {}.",
            ABOUT.join(", ")
        ));
    }
    if question.price.is_some_and(|price| price <= 0.0) {
        return Err("`price` must be more than 0 Boost.".to_string());
    }
    Ok(question)
}

/// Returns the bodies on which a human base is known, and who could pay for the next one.
fn space_race(s: &Snapshot, now: &record::State, rivals: &[Rival]) -> Value {
    let humans: Vec<&str> = rivals.iter().map(|rival| rival.name()).collect();
    let me = section(now, "me").get("name").and_then(Value::as_str);
    let is_human = |owner: &str| humans.contains(&owner) || Some(owner) == me;
    // Bases of the aliens, and those whose owner is not known, are left out.
    let mut bases: BTreeMap<&str, usize> = BTreeMap::new();
    for site in section(now, "sites").values() {
        if is_human(text(site, "owner")) {
            *bases.entry(text(site, "body")).or_default() += 1;
        }
    }
    let listed = s.space_bodies.as_deref().unwrap_or_default();
    if listed.is_empty() {
        // An older mod does not list the sites. The place of a base is "site, body, ...".
        for hab in section(now, "habs").values() {
            if text(hab, "type") == "Base" && is_human(text(hab, "faction")) {
                let mut place = text(hab, "location").split(", ");
                *bases.entry(place.nth(1).unwrap_or("not told")).or_default() += 1;
            }
        }
    }
    let count = |(body, taken): (&str, usize)| {
        let known = listed.iter().find(|known| known.name == body);
        let count = known.map_or(json!(taken), |known| {
            let free: Option<Vec<bool>> = known.sites.iter().map(is_free).collect();
            let free = free.map(|sites| sites.iter().filter(|free| **free).count());
            let free = free.map_or(String::new(), |free| format!(", {free} free"));
            json!(format!("{taken} of {} sites{free}", known.sites.len()))
        });
        (body.to_string(), count)
    };
    let bases: Map<String, Value> = bases.into_iter().map(count).collect();
    let within = |months: f64| -> Vec<&str> {
        let can = rivals.iter().filter(|rival| {
            rival.has_mission_control() && rival.months_to_base().is_some_and(|m| m <= months)
        });
        can.map(|rival| rival.name()).collect()
    };
    let now = within(0.0);
    let later: Vec<&str> = within(2.0)
        .into_iter()
        .filter(|name| !now.contains(name))
        .collect();
    json!({
        "known_human_bases": bases,
        "have_the_boost_and_mission_control_now": now,
        "will_within_2_months": later,
        "note": "Sites that are neither free nor known hold a base of the aliens, or one that you know nothing about. Where \
            no number of free sites is given, it is not known.",
    })
}

struct Rival<'a> {
    faction: &'a Faction,
    now: &'a record::State,
    stocks: &'a Value,
    watched: &'a Watched,
    boost_month: Option<(f64, String)>,
    price: Option<Price>,
    earth: Earth,
    mission_control: Option<MissionControl>,
    signs: Vec<Sign>,
}

/// What a faction holds on Earth.
#[derive(Default)]
struct Earth {
    points: usize,
    disabled: usize,
    defended: usize,
    executives: usize,
    /// The mission control of its disabled points. `None` if the order of the points in a nation is
    /// not the one that the game's rule needs.
    returning: Option<i64>,
    openings: Vec<String>,
}

impl<'a> Rival<'a> {
    fn new(
        s: &'a Snapshot,
        faction: &'a Faction,
        now: &'a record::State,
        stocks: &'a record::State,
        watched: &'a Watched,
        price: Option<f64>,
    ) -> Self {
        static NONE: Value = Value::Null;
        let name = faction.name.as_str();
        let stocks = stocks.get(name).unwrap_or(&NONE);
        let is_unknown = |field: &str| faction.unknown.iter().any(|unknown| unknown == field);
        let income = faction
            .monthly_income
            .as_ref()
            .and_then(|income| income.get("Boost"));
        let income =
            income.filter(|_| !is_unknown("monthly_income") && !is_unknown("monthly_income.Boost"));
        let boost_month = match income {
            Some(income) => Some((*income, "its income now".to_string())),
            None => watched.boost_month(name, s.game_date),
        };
        let earth = Earth::of(name, &s.player_faction.name, now);
        let used = stocks["mission_control_used"].as_f64();
        let capacity = stocks["mission_control_capacity"].as_f64();
        let mission_control = used
            .zip(capacity)
            .map(|(used, capacity)| MissionControl { used, capacity });
        let mut rival = Self {
            faction,
            now,
            stocks,
            watched,
            boost_month,
            price: price_for(s, name, watched, price),
            earth,
            mission_control,
            signs: Vec::new(),
        };
        rival.signs = signs::of(s, &rival);
        rival
    }

    fn name(&self) -> &'a str {
        &self.faction.name
    }

    /// Returns what the game shows of its present incomes, without those of 0. They are not ready
    /// after a load.
    fn income(&self) -> Map<String, Value> {
        let is_unknown = |field: &str| self.faction.unknown.iter().any(|f| f == field);
        let income = self.faction.monthly_income.iter().flatten();
        income
            .filter(|(name, value)| {
                **value != 0.0
                    && !is_unknown("monthly_income")
                    && !is_unknown(&format!("monthly_income.{name}"))
            })
            .map(|(name, value)| (name.clone(), json!(value)))
            .collect()
    }

    fn boost(&self) -> Option<f64> {
        self.stocks["Boost"].as_f64()
    }

    fn has_mission_control(&self) -> bool {
        self.mission_control
            .as_ref()
            .is_some_and(|mc| mc.free() >= CREWED_CORE)
    }

    /// Returns the months until it can pay for a base: 0 if it has the Boost already. `None` if
    /// that is not known, or never.
    fn months_to_base(&self) -> Option<f64> {
        let missing = self.price.as_ref()?.boost - self.boost()?;
        if missing <= 0.0 {
            return Some(0.0);
        }
        let (income, _) = self.boost_month.as_ref()?;
        (*income > 0.0).then(|| missing / income)
    }

    fn next_base(&self) -> Value {
        let boost = match (&self.price, self.boost()) {
            (None, _) => "not known: no price is known".to_string(),
            (_, None) => "not known: its Boost is hidden".to_string(),
            (Some(_), Some(_)) => match self.months_to_base() {
                Some(0.0) => "has it".to_string(),
                Some(months) if months <= MOST_MONTHS => {
                    format!("in about {} months", rounded((months * 10.0).ceil() / 10.0))
                }
                Some(_) => "in more than two years".to_string(),
                None if self.boost_month.is_none() => {
                    "not yet, and its income is not known".to_string()
                }
                None => "not with its income now".to_string(),
            },
        };
        let mission_control = match &self.mission_control {
            None => "not known".to_string(),
            Some(mc) if mc.free() >= CREWED_CORE => "has it".to_string(),
            Some(mc) => format!("needs {CREWED_CORE}, has {}", mc.free().max(0.0)),
        };
        let mut next = json!({ "boost": boost, "mission_control": mission_control });
        if let Some(price) = &self.price {
            next["price"] = json!(format!("{} Boost, {}", tenths(price.boost), price.basis));
        }
        next
    }

    fn short_of(&self) -> Vec<String> {
        let mut short = Vec::new();
        if let (Some(boost), Some(price)) = (self.boost(), &self.price)
            && boost < price.boost
        {
            short.push("Boost for a base".to_string());
        }
        if self.mission_control.is_some() && !self.has_mission_control() {
            short.push("mission control for a crewed hab".to_string());
        }
        if self.stocks["Influence"]
            .as_f64()
            .is_some_and(|n| n < DEFEND_INTERESTS)
        {
            short.push(format!(
                "Influence for Defend Interests ({DEFEND_INTERESTS})"
            ));
        }
        if self.stocks["Money"].as_f64().is_some_and(|n| n <= 0.0) {
            short.push("Money".to_string());
        }
        short
    }

    /// Returns the rival for an answer. `most` limits the signs and the openings. `alone` is for an
    /// answer about this rival only.
    fn show(&self, about: &str, most: usize, alone: bool) -> Value {
        let (in_space, on_earth) = (about != "earth", about != "space");
        let mut shown = json!({ "faction": self.name() });
        self.put_stocks(&mut shown);
        if alone {
            let income = self.income();
            if !income.is_empty() {
                shown["income_per_month"] = income.into();
            }
        }
        // An older mod does not write them.
        if self.faction.unknown.iter().any(|name| name == "treaties") {
            shown["treaties_with_you"] = json!("not known");
        } else if let Some(treaties) = &self.faction.treaties {
            shown["treaties_with_you"] = json!(treaties);
        }
        if in_space {
            self.put_space(&mut shown, alone);
        }
        if on_earth {
            self.put_earth(&mut shown, most, alone);
        }
        shown["short_of"] = json!(self.short_of());
        let signs = self.signs.iter().filter(|sign| match sign.about {
            About::Space => in_space,
            About::Earth => on_earth,
            About::Both => true,
        });
        let signs: Vec<Value> = signs.map(Sign::show).collect();
        shown["signs"] = json!(signs[..signs.len().min(most)]);
        if signs.len() > most {
            shown["more_signs"] = json!(signs.len() - most);
        }
        shown
    }

    fn put_stocks(&self, shown: &mut Value) {
        if self.stocks.as_object().is_none_or(Map::is_empty) {
            shown["stocks"] = json!("not visible now");
            if let Some((date, last)) = self.watched.last_stocks(self.name()) {
                shown["stocks_last_seen"] = json!({ "date": date, "stocks": last });
            }
            return;
        }
        let mut stocks = Map::new();
        for resource in record::RESOURCES {
            // Six zeros for each rival add nothing to the sign that no mine is running.
            let of_space = !["Money", "Influence", "Operations", "Boost"].contains(&resource);
            let value = self.stocks[resource].as_f64();
            if let Some(value) = value.filter(|value| !of_space || *value != 0.0) {
                stocks.insert(resource.to_string(), tenths(value));
            }
        }
        shown["stocks"] = stocks.into();
    }

    fn put_space(&self, shown: &mut Value, alone: bool) {
        shown["boost_per_month"] = match &self.boost_month {
            Some((value, basis)) => {
                let value = rounded(round2(*value));
                json!({ "value": value, "basis": basis })
            }
            None => json!("not known"),
        };
        shown["mission_control"] = match &self.mission_control {
            Some(mc) => json!(format!("{} of {} in use", mc.used, mc.capacity)),
            None => json!("not visible now"),
        };
        if self.earth.returning != Some(0) {
            shown["mission_control_returning"] = json!(self.earth.returning);
        }
        shown["next_base"] = self.next_base();
        let habs = self.habs(alone);
        let most = if alone { MOST_LINES } else { 4 };
        shown["habs"] = json!(habs[..habs.len().min(most)]);
        if habs.len() > most {
            shown["more_habs"] = json!(habs.len() - most);
        }
    }

    fn put_earth(&self, shown: &mut Value, most: usize, alone: bool) {
        let mut earth = json!({
            "points": self.earth.points,
            "disabled": self.earth.disabled,
            "defended": self.earth.defended,
            "executives": self.earth.executives,
        });
        if let Some(from) = self.watched.compared_from {
            let (gained, lost) = self.watched.gained_and_lost(self.name());
            if alone {
                earth["since"] = json!(from);
            }
            earth["gained"] = json!(gained);
            earth["lost"] = json!(lost);
        }
        shown["earth"] = earth;
        let openings = &self.earth.openings;
        if !openings.is_empty() {
            shown["openings"] = json!(openings[..openings.len().min(most)]);
            if openings.len() > most {
                shown["more_openings"] = json!(openings.len() - most);
            }
        }
    }

    /// Returns the habs in lines. With `in_full`, what they build is named.
    fn habs(&self, in_full: bool) -> Vec<String> {
        let habs = section(self.now, "habs").values();
        let habs = habs.filter(|hab| text(hab, "faction") == self.name());
        habs.map(|hab| {
            let place = match text(hab, "location") {
                "" => String::new(),
                place => format!(", {}", place.strip_suffix(", Earth").unwrap_or(place)),
            };
            let building = hab["under_construction"].as_array();
            let building = match building.map_or(&[][..], Vec::as_slice) {
                [] => String::new(),
                all if in_full => {
                    let all: Vec<String> = all.iter().map(record::building).collect();
                    format!(", building {}", all.join(", "))
                }
                all => format!(", {} being built", all.len()),
            };
            let modules = match &hab["modules"] {
                Value::Array(modules) => match modules.len() {
                    1 => format!(" (1 module{building})"),
                    count => format!(" ({count} modules{building})"),
                },
                _ => String::new(),
            };
            format!("{}{place}{modules}", text(hab, "name"))
        })
        .collect()
    }
}

impl Earth {
    fn of(name: &str, me: &str, now: &record::State) -> Self {
        let mut earth = Self {
            returning: Some(0),
            ..Self::default()
        };
        let mut openings = Vec::new();
        for nation in section(now, "nations").values() {
            let points = nation["points"].as_array().map_or(&[][..], Vec::as_slice);
            let mine = points.iter().filter(|point| owner(point) == me).count();
            let my_executive = points
                .iter()
                .any(|p| owner(p) == me && p["executive"] == true);
            for (i, point) in points.iter().enumerate().filter(|(_, p)| owner(p) == name) {
                let disabled = point["benefits_disabled"] == true;
                let defended = point["defended"] == true;
                earth.points += 1;
                earth.disabled += usize::from(disabled);
                earth.defended += usize::from(defended);
                earth.executives += usize::from(point["executive"] == true);
                if disabled {
                    let share = mission_control_of(nation, points, i);
                    earth.returning = earth.returning.zip(share).map(|(sum, share)| sum + share);
                }
                if mine > 0 && !defended {
                    let state = if disabled {
                        "disabled, not defended"
                    } else {
                        "not defended"
                    };
                    let hold = if my_executive {
                        "the executive".to_string()
                    } else {
                        format!("{mine} of {}", points.len())
                    };
                    let (nation, kind) = (text(nation, "name"), text(point, "type"));
                    let opening = format!("{nation}, {kind}: {state}, and you hold {hold} there");
                    openings.push((!disabled, !my_executive, opening));
                }
            }
        }
        openings.sort();
        earth.openings = openings
            .into_iter()
            .map(|(_, _, opening)| opening)
            .collect();
        earth
    }
}

/// Returns the mission control that point `i` of a nation gives.
///
/// Each has a whole share, and the last ones have one more until the rest is given out
/// (`TINationState.GetMissionControlFromControlPoint`). The executive is the last
/// (`TIControlPoint.get_executive`): if it is not here, the list has another order.
fn mission_control_of(nation: &Value, points: &[Value], i: usize) -> Option<i64> {
    let total = nation["mission_control"].as_i64()?;
    let count = i64::try_from(points.len()).ok()?;
    if total == 0 {
        return Some(0);
    }
    if points.last()?["executive"] != true {
        return None;
    }
    let is_last = i64::try_from(i).ok()? >= count - total % count;
    Some(total / count + i64::from(is_last))
}

/// Returns what a base would cost this rival.
fn price_for(s: &Snapshot, name: &str, watched: &Watched, given: Option<f64>) -> Option<Price> {
    if let Some(boost) = given {
        let basis = "as you asked".to_string();
        return Some(Price { boost, basis });
    }
    if let Some((date, boost)) = watched.last_paid(|faction| faction == name) {
        let basis = format!("about what it paid by {date}");
        return Some(Price { boost, basis });
    }
    if let Some((date, boost)) = watched.last_paid(|_| true) {
        let basis = format!("about what another rival paid by {date}");
        return Some(Price { boost, basis });
    }
    let snapshot = serde_json::to_value(&s.space_bodies).ok()?;
    let bodies = snapshot.as_array().into_iter().flatten();
    let prices = bodies.flat_map(|body| {
        let launches = body["launches"].as_array().into_iter().flatten();
        let outposts = launches.filter(|launch| launch["kind"] == "outpost");
        outposts
            .filter_map(|launch| Some((launch["cost"]["Boost"].as_f64()?, body["name"].clone())))
    });
    let (boost, body) = prices.min_by(|(a, _), (b, _)| a.total_cmp(b))?;
    let body = body.as_str().unwrap_or("a body");
    let basis = format!("your own price at {body}: with worse rockets it is higher");
    Some(Price { boost, basis })
}

/// Rounds a stock of a rival to tenths, which is all that the game's screens show.
fn tenths(number: f64) -> Value {
    json!(rounded(round1(number)))
}

fn on(date: NaiveDate) -> String {
    format!("by {date}")
}

#[cfg(test)]
mod tests;

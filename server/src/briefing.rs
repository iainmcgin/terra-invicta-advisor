//! `briefing`: what an advisor needs at the start of a planning phase, in one short answer.
//!
//! Each part can be missing without the others: the history, the odds, the notes. The answer
//! then says so. It does not rank the options by worth, and includes the rule that chose them.

mod named;
mod targets;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Days, NaiveDate};
use rmcp::model::JsonObject;
use serde_json::{Map, Value, json};

use crate::campaign::player;
use crate::continuity::Plan;
use crate::contract::{Entry, Hab, Nation, Odds, OrgPlace, Snapshot};
use crate::control_points::{self, is_mine};
use crate::events;
use crate::missions::{Member, Refund, known_stock, refund, team};
use crate::odds::date_warning;
use crate::rounding::round2;
use crate::steps;

pub(crate) const DESCRIPTION: &str = "One call at the start of a planning phase. `continuity` first: strategy, open decisions and \
    goals, and how the missions of the last phase ended. Then what changed since, what ends in 35 \
    days, limits, stocks, your habs, empty slots, XP, and up to four possible missions for each councilor: examples, not advice. For each name in \
    `targets`: the missions against it and who does them best. Read `not_known` first. Only what your faction can see.";

/// Characters of JSON for the data. With what is around it, an answer stays under 8,000.
const LENGTH: usize = 7600;

/// Two mission phases and a few days.
const SOON: Days = Days::new(35);
/// Without a history, the game's own logs of this time stand for it.
const RECENT: Days = Days::new(14);
/// `decisions` asks for this much before a mission is worth its cost.
const GOOD_CHANCE: f64 = 0.6;
/// Below this, Inspire is worth a turn, as `decisions.md` says: at 8, a strong rival with the
/// nearest views turns a councilor in half of the attempts.
const LOW_LOYALTY: f64 = 8.0;
/// Below it, not even XP is worth the turn, says `decisions`.
const LEAST_CHANCE: f64 = 0.3;

const RULE: &str = "Examples, not advice: one target for each mission, at least 30%. In a nation where you \
    hold a point if there is one, then the best chance; at the lowest spend for 60% that you can pay, or else the best chance. \
    A target goes to the councilor with the best chance. At most two that always succeed. First, what a note names for them. `evaluate_mission` has the rest.";

/// In the order of the rule. What each does is in `decisions.md`.
const CONTESTED: [&str; 7] = [
    "GainInfluence",
    "Purge",
    "Crackdown",
    "Propaganda",
    "Stabilize",
    "Inspire",
    "InvestigateCouncilor",
];
/// The last only for a councilor who has none of the others.
const CERTAIN: [&str; 4] = [
    "DefendInterests",
    "InvestigateAlienActivity",
    "Advise",
    "DetectCouncilActivity",
];

pub(crate) fn schema() -> JsonObject {
    let schema = json!({
        "type": "object",
        "properties": {
            "targets": {
                "type": "array",
                "items": { "type": "string" },
                "maxItems": targets::MOST,
                "description": "Targets to have the best missions against, such as [\"Russia\"].",
            },
        },
        "required": [],
        "additionalProperties": false,
    });
    schema.as_object().cloned().unwrap_or_default()
}

/// What the answer is made from. Each is the reason if it is missing.
pub(crate) struct Sources<'a> {
    pub odds: Result<&'a Odds, String>,
    /// The answer of `changes`.
    pub changes: Result<Value, String>,
    pub continuity: Value,
    /// Names that the caller asks about: see `parse`.
    pub targets: Vec<String>,
    /// The strategy and the decisions that the player agreed to.
    pub plans: &'a [Plan],
}

/// The names in `targets`. One text stands for a list of one.
pub(crate) fn parse(given: &JsonObject) -> Result<Vec<String>, String> {
    if let Some(name) = given.keys().find(|name| *name != "targets") {
        return Err(format!("`briefing` takes only `targets`, not `{name}`."));
    }
    let list = match given.get("targets") {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(list)) => list.clone(),
        Some(one) => vec![one.clone()],
    };
    let name = |value: &Value| match value {
        Value::String(name) if !name.trim().is_empty() => Some(name.clone()),
        Value::Number(id) => Some(id.to_string()),
        _ => None,
    };
    let names: Option<Vec<String>> = list.iter().map(name).collect();
    match names {
        Some(names) if names.len() <= targets::MOST => Ok(names),
        _ => Err(format!(
            "`targets` must be a list of up to {} names, such as [\"Russia\"].",
            targets::MOST
        )),
    }
}

pub(crate) fn briefing(s: &Snapshot, sources: &Sources) -> Value {
    let mut not_known = Vec::new();
    let odds = match &sources.odds {
        Ok(odds) if odds.session == s.session => Some(*odds),
        Ok(_) => {
            not_known.push(
                "Options of the councilors: the odds are from another load of a campaign. They are \
                 written again in the mission phase."
                    .to_string(),
            );
            None
        }
        Err(why) => {
            not_known.push(format!("Options of the councilors: {why}"));
            None
        }
    };
    if let Some(odds) = odds {
        not_known.extend(date_warning(s, odds));
        if !odds.complete || !odds.errors.is_empty() {
            not_known.push(
                "Some chances: the odds are not complete, so a better target can be missing."
                    .to_string(),
            );
        }
    }
    let changed = since_the_last_phase(s, &sources.changes, &mut not_known);
    let soon = ends_soon(s);
    let largest = defence_of_the_largest(s);
    let no_defence = no_defence(s);
    let empty = empty(s);
    let habs = your_habs(s);
    let team = team(s);
    let stocks_of_each = stocks_with_refunds(s, odds, &team);
    let targets = targets::rows(s, odds, &team, &stocks_of_each, &sources.targets);
    let options = match odds {
        Some(odds) => {
            let mut options = options(s, odds, &team, &stocks_of_each);
            add_named(s, odds, &team, &stocks_of_each, sources.plans, &mut options);
            options
        }
        None => team.iter().map(|_| Vec::new()).collect(),
    };
    if let Some(odds) = odds {
        not_known.extend(crate::odds::no_alien_site(s, odds));
    }

    let mut answer = Value::Null;
    // Shorter and shorter until it fits: the parts that another tool has in full.
    for (lines, dates, most) in [
        (2400, 16, 4),
        (1500, 12, 4),
        (1000, 8, 3),
        (600, 5, 2),
        (300, 3, 1),
    ] {
        let mut left_out = Vec::new();
        let mut data = Map::new();
        let mut put = |name: &str, value: Value| {
            let empty = match &value {
                Value::Array(list) => list.is_empty(),
                Value::Object(fields) => fields.is_empty(),
                other => other.is_null(),
            };
            if !empty {
                data.insert(name.to_string(), value);
            }
        };
        put("not_known", json!(not_known));
        if !s.mission_phase_active {
            put(
                "phase",
                json!(
                    "No mission phase is open. Missions can be assigned when the next one starts."
                ),
            );
        }
        put("limits", limits(s));
        put("stocks", stocks(s));
        put("since_the_last_phase", changed.shown(lines, &mut left_out));
        put(
            "ends_soon",
            json!(
                first(&soon, dates, "ends_soon", &mut left_out)
                    .iter()
                    .chain(&largest)
                    .collect::<Vec<_>>()
            ),
        );
        put(
            "your_habs",
            match habs.is_empty() {
                true => json!("None."),
                false => json!(first(&habs, dates, "your_habs", &mut left_out)),
            },
        );
        put(
            "your_points_without_defence",
            json!(first(
                &no_defence,
                dates,
                "your_points_without_defence",
                &mut left_out
            )),
        );
        put(
            "not_used",
            json!(first(&empty, dates, "not_used", &mut left_out)),
        );
        put("continuity", sources.continuity.clone());
        let councilors: Vec<Value> = team
            .iter()
            .zip(&options)
            .map(|(member, options)| {
                let mut row = Map::new();
                row.insert("name".into(), json!(member.name()));
                row.insert("mission_now".into(), json!(mission_now(s, member)));
                let shown = pick(options, most);
                if odds.is_some() {
                    row.insert(
                        "options".into(),
                        match shown.is_empty() {
                            true => json!("None by the rule. See `evaluate_mission`."),
                            false => json!(shown.iter().map(|o| &o.text).collect::<Vec<_>>()),
                        },
                    );
                }
                Value::Object(row)
            })
            .collect();
        let targets = targets.iter().map(|row| row.shown(2 * most));
        put("targets", targets.collect());
        if !sources.targets.is_empty() && odds.is_some() {
            put("targets_note", json!(targets::NOTE));
        }
        put("councilors", json!(councilors));
        if odds.is_some() {
            put("how_options_are_chosen", json!(RULE));
        }
        if most < 4 {
            left_out.push(format!("options: at most {most} for each councilor"));
        }
        put("left_out", json!(left_out));
        answer = Value::Object(data);
        if answer.to_string().chars().count() <= LENGTH {
            break;
        }
    }
    answer
}

/// The first `most`, and a line in `left_out` on the others.
fn first<'a>(
    all: &'a [String],
    most: usize,
    name: &str,
    left_out: &mut Vec<String>,
) -> &'a [String] {
    if all.len() > most {
        left_out.push(format!("{name}: {} more", all.len() - most));
    }
    &all[..all.len().min(most)]
}

fn limits(s: &Snapshot) -> Value {
    let me = player(s);
    let mut limits = json!({ "control_points": control_points::budget(s) });
    let used = me.and_then(|f| f.mission_control_used);
    limits["mission_control"] = match used.zip(me.and_then(|f| f.mission_control_capacity)) {
        Some((used, capacity)) => {
            json!({"use": used, "capacity": capacity, "free": capacity - used})
        }
        None => json!("not known"),
    };
    limits
}

/// Stock and income of what the player has or gets.
fn stocks(s: &Snapshot) -> Value {
    let me = player(s);
    let income = me
        .and_then(|f| f.monthly_income.clone())
        .unwrap_or_default();
    let mut stocks = Map::new();
    for (name, stock) in known_stock(s) {
        let a_month = income.get(&name).copied();
        if stock != 0.0 || a_month.is_some_and(|x| x != 0.0) {
            stocks.insert(
                name,
                json!({
                    "stock": round2(stock),
                    "a_month": a_month.map_or(json!("not known"), |x| json!(round2(x))),
                }),
            );
        }
    }
    Value::Object(stocks)
}

/// What changed, as groups of lines in the order of importance.
struct Changed {
    from: String,
    groups: Vec<(String, Vec<String>)>,
    /// The tool that has the rest.
    more: &'static str,
}

impl Changed {
    fn shown(&self, mut room: usize, left_out: &mut Vec<String>) -> Value {
        let mut answer = Map::new();
        answer.insert("from".into(), json!(self.from));
        let mut cut = 0;
        for (group, lines) in &self.groups {
            let mut shown = Vec::new();
            for line in lines {
                let length = line.chars().count() + 3;
                if length > room {
                    // What follows is less important, but can be shorter.
                    cut += 1;
                    continue;
                }
                room -= length;
                shown.push(line);
            }
            if !shown.is_empty() {
                answer.insert(group.clone(), json!(shown));
                if group == "game_log" {
                    answer.insert("game_log_more".into(), json!(events::REPORTS));
                }
            }
        }
        if self.groups.iter().all(|(_, lines)| lines.is_empty()) {
            answer.insert("changes".into(), json!("None known."));
        }
        if cut > 0 {
            left_out.push(format!("changes: {cut} more, see {}", self.more));
        }
        Value::Object(answer)
    }
}

const GROUPS: [&str; 13] = [
    "you_lost",
    "you_gained",
    "newly_disabled",
    "space",
    "executives",
    "wars_and_nations",
    "research",
    "game_log",
    "points",
    "opinion",
    "aliens",
    "councilors",
    "stocks",
];

/// From the history, or from the game's own logs if it does not go back a week.
fn since_the_last_phase(
    s: &Snapshot,
    changes: &Result<Value, String>,
    not_known: &mut Vec<String>,
) -> Changed {
    let why = match changes {
        Err(why) => why.clone(),
        Ok(answer) => {
            let from = answer["from"]
                .as_str()
                .and_then(|x| x.parse::<NaiveDate>().ok());
            match from {
                Some(from) if from + Days::new(7) <= s.game_date => {
                    let lines = |group: &str| {
                        let lines = answer[group].as_array().into_iter().flatten();
                        let lines = lines.filter_map(Value::as_str).map(str::to_string);
                        lines.collect::<Vec<_>>()
                    };
                    if let Some(gaps) = answer["gaps"].as_array() {
                        not_known.push(format!(
                            "Changes in {} time(s) without a record: `changes` lists them.",
                            gaps.len()
                        ));
                    }
                    return Changed {
                        from: from.to_string(),
                        groups: GROUPS.map(|g| (g.to_string(), lines(g))).into(),
                        more: "`changes`",
                    };
                }
                Some(from) => format!("The history that this server keeps starts on {from}."),
                None => answer["why"]
                    .as_str()
                    .unwrap_or("There is no history of this campaign yet.")
                    .to_string(),
            }
        }
    };
    not_known.push(format!(
        "Changes, except what the game's own log says of the last 14 days. {why}"
    ));
    let from = s.game_date - RECENT;
    let mut lines: Vec<(NaiveDate, String)> = Vec::new();
    let done = s.events.iter().flatten().map(|e| (e.date, &e.text));
    let missions = s.mission_log.iter().flatten().map(|e| (e.date, &e.text));
    let mut told = BTreeSet::new();
    for (date, text) in done.chain(missions) {
        if date >= from && !events::says_nothing(text) && told.insert(text) {
            lines.push((date, text.clone()));
        }
    }
    lines.sort_by_key(|(date, _)| std::cmp::Reverse(*date));
    let lines = lines.into_iter().map(|(_, text)| text).collect();
    Changed {
        from: from.to_string(),
        groups: vec![("game_log".to_string(), lines)],
        more: "`search_log`",
    }
}

/// Dates within `SOON`, the next first.
fn ends_soon(s: &Snapshot) -> Vec<String> {
    let mut dates: BTreeSet<(NaiveDate, String)> = BTreeSet::new();
    let last = s.game_date + SOON;
    let mut add = |date: Option<NaiveDate>, text: String| {
        if let Some(date) = date.filter(|date| *date >= s.game_date && *date <= last) {
            dates.insert((date, text));
        }
    };
    for nation in held(s) {
        for point in &nation.control_points {
            let name = format!("{} ({})", nation.name, spaced(&point.type_));
            match &point.faction {
                Some(_) if is_mine(s, point) => {
                    add(point.defended_until, format!("your defence of {name} ends"));
                    add(
                        point.disabled_until,
                        format!("your point {name} works again"),
                    );
                }
                Some(owner) => {
                    let owner = &owner.name;
                    add(
                        point.defended_until,
                        format!("the defence of {name}, held by {owner}, ends"),
                    );
                    add(
                        point.disabled_until,
                        format!("the crackdown on {name}, held by {owner}, ends"),
                    );
                }
                None => {}
            }
        }
    }
    let me = s.player_faction.id;
    for hab in &s.habs {
        if hab.faction.as_ref().is_some_and(|f| f.id == me) {
            for work in hab.under_construction.iter().flatten() {
                add(
                    work.completion,
                    format!("{} in {} is built", work.module, hab.name),
                );
            }
        }
    }
    let aliens = |id: i64| s.factions.iter().any(|f| f.id == id && f.is_alien);
    for fleet in &s.fleets {
        let Some(owner) = &fleet.faction else {
            continue;
        };
        if owner.id == me || aliens(owner.id) {
            let whose = if owner.id == me { "your" } else { "alien" };
            let to = fleet.destination.as_deref().unwrap_or("a place not known");
            add(
                fleet.arrival,
                format!("{whose} fleet {} arrives: {to}", fleet.name),
            );
        }
    }
    for body in s.space_bodies.iter().flatten() {
        add(
            body.survey_due,
            format!("your survey of {} is done", body.name),
        );
    }
    let faction = s.factions.iter().find(|f| f.id == me);
    let research = faction.and_then(|f| f.monthly_income.as_ref()?.get("Research").copied());
    for project in &s.research.my_projects {
        let (Some(research), Some(share)) = (research, project.my_share) else {
            continue;
        };
        let pace = research * share;
        if pace > 0.0 && project.progress < project.cost && !project.paused.unwrap_or(false) {
            let days = (project.cost - project.progress) / pace * 30.4;
            if days < 400.0 {
                add(
                    s.game_date.checked_add_days(Days::new(days.ceil() as u64)),
                    format!("project {} is done, at the present pace", project.name),
                );
            }
        }
    }
    let line = |(date, text): (NaiveDate, String)| format!("{date}: {text}");
    let mut lines: Vec<String> = dates.into_iter().map(line).collect();
    for tech in &s.research.techs {
        // How fast the others research is not known, so there is no date.
        if tech.cost > 0.0 && tech.progress / tech.cost >= 0.9 {
            let leader = tech.leader.as_ref().map_or("nobody", |leader| &leader.name);
            lines.push(format!(
                "date not known: tech {} has {:.0} of {:.0} points; the leader, {leader}, picks \
                 the next one",
                tech.name, tech.progress, tech.cost
            ));
        }
    }
    lines
}

/// When the first defended point of the player falls open in each of their largest nations, also if
/// that is months away.
fn defence_of_the_largest(s: &Snapshot) -> Option<String> {
    let mut nations: Vec<&Nation> = held(s).collect();
    nations.sort_by(|a, b| b.gdp.total_cmp(&a.gdp).then(a.name.cmp(&b.name)));
    let parts: Vec<String> = nations
        .iter()
        .take(3)
        .map(|nation| {
            let points = nation.control_points.iter();
            let defended = points.filter(|p| is_mine(s, p) && p.defended);
            let ends: Vec<Option<NaiveDate>> = defended.map(|p| p.defended_until).collect();
            let when = match (ends.is_empty(), ends.iter().flatten().min()) {
                (true, _) => "no point defended".to_string(),
                (_, Some(date)) => date.to_string(),
                (_, None) => "date not known".to_string(),
            };
            format!("{} {when}", nation.name)
        })
        .collect();
    (!parts.is_empty()).then(|| {
        format!(
            "your largest nations: defence ends in {} (the first point of each)",
            parts.join(", ")
        )
    })
}

/// Where each hab of the player is, and what is being built there.
fn your_habs(s: &Snapshot) -> Vec<String> {
    let me = s.player_faction.id;
    let mine = s
        .habs
        .iter()
        .filter(|h| h.faction.as_ref().is_some_and(|f| f.id == me));
    let line = |hab: &Hab| {
        let place = &hab.location;
        let mut line = format!(
            "{} ({}): {place}",
            hab.name,
            hab.type_.to_string().to_lowercase()
        );
        let work = hab.under_construction.iter().flatten().map(|work| {
            let date = work
                .completion
                .map_or("date not known".to_string(), |d| d.to_string());
            format!("{}, {date}", work.module)
        });
        let work: Vec<String> = work.collect();
        if !work.is_empty() {
            line.push_str(&format!("; being built: {}", work.join("; ")));
        }
        line
    };
    mine.map(line).collect()
}

/// The nations where the player holds a point.
fn held(s: &Snapshot) -> impl Iterator<Item = &Nation> {
    let mine = |n: &&Nation| n.control_points.iter().any(|p| is_mine(s, p));
    s.nations.iter().filter(mine)
}

fn no_defence(s: &Snapshot) -> Vec<String> {
    let mut points = Vec::new();
    for nation in held(s) {
        let open: Vec<String> = nation
            .control_points
            .iter()
            .filter(|p| is_mine(s, p) && !p.defended)
            .map(|p| match p.benefits_disabled {
                true => format!("{} (disabled)", spaced(&p.type_)),
                false => spaced(&p.type_),
            })
            .collect();
        if !open.is_empty() {
            points.push(format!("{}: {}", nation.name, open.join(", ")));
        }
    }
    points
}

/// Slots, councilors, XP and orgs that wait for a decision.
fn empty(s: &Snapshot) -> Vec<String> {
    let mut lines = Vec::new();
    for slot in s.research.project_slots.iter().flatten() {
        if slot.needs_pick == Some(true) {
            lines.push(format!("project slot {} needs a project", slot.slot_number));
        }
    }
    if s.mission_phase_active {
        let idle = team(s);
        let idle: Vec<&str> = idle
            .iter()
            .filter(|m| m.current.is_none())
            .map(Member::name)
            .collect();
        if !idle.is_empty() {
            lines.push(format!("no mission yet: {}", idle.join(", ")));
        }
    }
    for councilor in s.councilors.iter().filter(|c| c.is_mine) {
        let Some(xp) = councilor.xp.filter(|xp| *xp > 0) else {
            continue;
        };
        let offers = councilor.augmentations.iter().flatten();
        let now = offers.filter(|offer| offer.affordable).count();
        if now > 0 {
            lines.push(format!(
                "{}: {xp} XP, enough for {now} offer(s) in `get_councilors`",
                councilor.name
            ));
        }
    }
    for org in s.orgs.iter().flatten() {
        let able: Vec<&str> = org
            .can_take
            .iter()
            .flatten()
            .map(|c| c.name.as_str())
            .collect();
        if org.place == OrgPlace::Pool && !able.is_empty() {
            lines.push(format!(
                "org {} is with nobody; can take it: {}",
                org.name,
                able.join(", ")
            ));
        }
    }
    lines
}

fn mission_now(s: &Snapshot, member: &Member) -> String {
    let Some(mission) = &member.record.current_mission else {
        return "none".to_string();
    };
    let target = member.record.mission_target.as_deref();
    let target = target.map_or(String::new(), |target| format!(": {target}"));
    let state = if s.mission_phase_active {
        "assigned"
    } else {
        "under way"
    };
    format!("{mission}{target} ({state})")
}

/// One possible mission.
struct Shown {
    contested: bool,
    /// The strategy or a decision names it for this councilor, so it is always shown.
    named: bool,
    /// As the game shows it.
    text: String,
}

/// Up to `most`, half of them contested, and more of one kind if the other has fewer.
fn pick(options: &[Shown], most: usize) -> Vec<&Shown> {
    let (named, others): (Vec<_>, Vec<_>) = options.iter().partition(|o| o.named);
    let most = most.saturating_sub(named.len());
    let (contested, certain): (Vec<_>, Vec<_>) = others.into_iter().partition(|o| o.contested);
    let half = most.div_ceil(2);
    let of_contested = half.max(most.saturating_sub(certain.len()));
    let of_contested = of_contested.min(contested.len());
    let mut shown = named;
    shown.extend(contested.into_iter().take(of_contested));
    shown.extend(certain.into_iter().take(most - of_contested));
    shown
}

/// What each of `team` can pay with: the stock, and what their present mission would return.
fn stocks_with_refunds(
    s: &Snapshot,
    o: Option<&Odds>,
    team: &[Member],
) -> Vec<BTreeMap<String, f64>> {
    let of = |member: &Member| {
        let mut stock = known_stock(s);
        if let Some(Refund::Known(Some((resource, amount)))) = o.map(|o| refund(o, member)) {
            *stock.entry(resource.to_string()).or_default() += amount;
        }
        stock
    };
    team.iter().map(of).collect()
}

fn payable(stock: &BTreeMap<String, f64>, entry: &Entry, spend: f64) -> bool {
    let can = |r: &String| stock.get(r).is_some_and(|x| *x >= spend);
    spend == 0.0 || entry.resource.as_ref().is_none_or(can)
}

/// Chance and spend: the lowest spend for a good chance that `stock` can pay, or else that with
/// the best chance.
fn best_step(stock: &BTreeMap<String, f64>, entry: &Entry) -> Option<(f64, f64)> {
    let steps = steps::payable(entry);
    let steps: Vec<_> = steps.filter(|c| payable(stock, entry, c.spend)).collect();
    let cheap = steps.iter().filter(|c| c.chance >= GOOD_CHANCE);
    let cheap = cheap.min_by(|a, b| a.spend.total_cmp(&b.spend));
    let highest = steps.iter().max_by(|a, b| {
        let chance = a.chance.total_cmp(&b.chance);
        chance.then(b.spend.total_cmp(&a.spend))
    });
    cheap.or(highest).map(|step| (step.chance, step.spend))
}

/// All that the rule allows for each of `team`, one for each mission.
fn options(
    s: &Snapshot,
    o: &Odds,
    team: &[Member],
    stocks: &[BTreeMap<String, f64>],
) -> Vec<Vec<Shown>> {
    let of = |who: usize, mission: &'static str| {
        let id = team[who].record.id;
        let entries = o.entries.iter();
        entries.filter(move |e| e.councilor.id == id && e.mission == mission)
    };
    // What another councilor is already assigned to, only while the phase is open: `Member::current`.
    let assigned = |who: usize, entry: &Entry| {
        let others = team.iter().enumerate().filter(|(other, _)| *other != who);
        others.into_iter().any(|(_, m)| m.already_has(entry))
    };
    let mut shown: Vec<Vec<Shown>> = team.iter().map(|_| Vec::new()).collect();
    for mission in CONTESTED {
        let mut candidates = Vec::new();
        for (who, stock) in stocks.iter().enumerate() {
            for entry in of(who, mission) {
                let Some(rank) = rank(s, mission, entry) else {
                    continue;
                };
                if let Some((chance, spend)) = best_step(stock, entry)
                    && chance >= LEAST_CHANCE
                {
                    candidates.push((rank, chance, spend, who, entry));
                }
            }
        }
        candidates.sort_by(|a, b| {
            let order = a.0.cmp(&b.0).then(b.1.total_cmp(&a.1));
            order
                .then(a.2.total_cmp(&b.2))
                .then(a.4.target.name.cmp(&b.4.target.name))
        });
        // The best goes first, and the others get another target while there is one.
        let (mut served, mut taken) = (BTreeSet::new(), BTreeSet::new());
        for again in [false, true] {
            for (_, chance, spend, who, entry) in &candidates {
                let given = taken.contains(&entry.target.id) || assigned(*who, entry);
                if served.contains(who) || (!again && given) {
                    continue;
                }
                served.insert(*who);
                taken.insert(entry.target.id);
                let text = format!(
                    "{}: {}, {:.0}% for {}{}",
                    entry.mission_name,
                    entry.target.name,
                    chance * 100.0,
                    price(entry, *spend),
                    control_points::in_words(s, mission, &entry.target)
                );
                shown[*who].push(Shown {
                    contested: true,
                    named: false,
                    text,
                });
            }
        }
    }
    let mut offered = BTreeSet::new();
    for (who, shown) in shown.iter_mut().enumerate() {
        for mission in CERTAIN {
            let watch = mission == "DetectCouncilActivity";
            let choice = of(who, mission)
                .filter(|e| {
                    // The region is the player's choice.
                    let given = offered.contains(&(mission, e.target.id)) || assigned(who, e);
                    watch || !given
                })
                .filter(|e| {
                    e.chances
                        .first()
                        .is_none_or(|c| payable(&stocks[who], e, c.spend))
                })
                .filter_map(|e| Some((worth(s, mission, e)?, e)))
                .max_by(|(a, e), (b, f)| a.total_cmp(b).then(f.target.name.cmp(&e.target.name)));
            let Some((_, entry)) = choice else {
                continue;
            };
            if watch && shown.iter().any(|o| !o.contested) {
                continue;
            }
            offered.insert((mission, entry.target.id));
            let target = match watch {
                true => "a region that you choose",
                false => &entry.target.name,
            };
            let spend = entry.chances.first().map_or(0.0, |c| c.spend);
            shown.push(Shown {
                contested: false,
                named: false,
                text: format!(
                    "{}: {target}, always succeeds, {}",
                    entry.mission_name,
                    price(entry, spend)
                ),
            });
        }
    }
    shown
}

/// Puts what the plans name for each councilor before the other options, in place of the same
/// mission there.
fn add_named(
    s: &Snapshot,
    o: &Odds,
    team: &[Member],
    stocks: &[BTreeMap<String, f64>],
    plans: &[Plan],
    options: &mut [Vec<Shown>],
) {
    for (who, shown) in options.iter_mut().enumerate() {
        let record = team[who].record;
        let entries = || o.entries.iter().filter(|e| e.councilor.id == record.id);
        let mut missions: BTreeSet<&str> = entries().map(|e| e.mission_name.as_str()).collect();
        missions.extend(record.missions.iter().flatten().map(String::as_str));
        let missions: Vec<&str> = missions.into_iter().collect();
        let mut found = Vec::new();
        for named in named::of(plans, team, who, &missions) {
            let own = |e: &Entry| team.iter().any(|m| m.record.id == e.target.id);
            let candidates = entries()
                .filter(|e| e.mission_name == named.mission)
                .filter(|e| e.mission != "InvestigateCouncilor" || !own(e));
            let best = candidates.filter_map(|e| {
                let (chance, spend) = best_step(&stocks[who], e)?;
                let nation = place(s, e).map(|n| n.name.as_str());
                let faction = s.councilors.iter().find(|c| c.id == e.target.id);
                let faction = faction.and_then(|c| Some(c.faction.as_ref()?.name.as_str()));
                let names: Vec<&str> = [Some(e.target.name.as_str()), nation, faction]
                    .into_iter()
                    .flatten()
                    .collect();
                Some((named.is_about(&names), chance, spend, e))
            });
            let best = best.max_by(|a, b| {
                let order = a.0.cmp(&b.0).then(a.1.total_cmp(&b.1));
                order
                    .then(b.2.total_cmp(&a.2))
                    .then(b.3.target.name.cmp(&a.3.target.name))
            });
            let what = match best {
                Some((_, chance, spend, e)) => format!(
                    "{}, {} {}{}",
                    e.target.name,
                    match e.certain {
                        true => "always succeeds,".to_string(),
                        false => format!("{:.0}% for", chance * 100.0),
                    },
                    price(e, spend),
                    control_points::in_words(s, &e.mission, &e.target)
                ),
                None => "no odds that you can pay now".to_string(),
            };
            shown.retain(|other| !other.text.starts_with(&format!("{}: ", named.mission)));
            found.push(Shown {
                contested: true,
                named: true,
                text: format!("{}: {what} (named in note {})", named.mission, named.note),
            });
        }
        shown.splice(0..0, found);
    }
}

fn price(entry: &Entry, spend: f64) -> String {
    match &entry.resource {
        Some(resource) if spend > 0.0 => format!("{} {resource}", round2(spend)),
        _ => "free".to_string(),
    }
}

/// The nation that a target is or is in. A control point is "Norway (Mass Media)".
fn place<'a>(s: &'a Snapshot, entry: &Entry) -> Option<&'a Nation> {
    let target = &entry.target;
    let by_id = s.nations.iter().find(|n| n.id == target.id);
    by_id.or_else(|| {
        let (name, _) = target.name.rsplit_once(" (")?;
        s.nations.iter().find(|n| n.name == name)
    })
}

/// Which targets of a contested mission go first, the lowest. `None`: not shown.
fn rank(s: &Snapshot, mission: &str, entry: &Entry) -> Option<u8> {
    if mission == "Inspire" {
        let target = s.councilors.iter().find(|c| c.id == entry.target.id)?;
        let loyalty = target.attributes.as_ref()?.get("ApparentLoyalty")?;
        return (target.is_mine && *loyalty < LOW_LOYALTY).then_some(0);
    }
    if mission == "InvestigateCouncilor" {
        let own = s.councilors.iter();
        let own = own.filter(|c| c.is_mine).any(|c| c.id == entry.target.id);
        return (!own).then_some(0);
    }
    let nation = place(s, entry)?;
    let mine = nation.control_points.iter().any(|p| is_mine(s, p));
    let free = nation.control_points.iter().any(|p| p.faction.is_none());
    match mission {
        "Stabilize" => (mine && nation.unrest > 2.0).then_some(0),
        "Propaganda" => match (mine, free) {
            (true, true) => Some(0),
            (false, true) => Some(1),
            (true, false) => Some(2),
            (false, false) => None,
        },
        _ => Some(u8::from(!mine)),
    }
}

/// Which target of an always successful mission is shown, the highest. `None`: none.
fn worth(s: &Snapshot, mission: &str, entry: &Entry) -> Option<f64> {
    let nation = || place(s, entry).filter(|n| n.control_points.iter().any(|p| is_mine(s, p)));
    match mission {
        "DefendInterests" => {
            let next = s.game_date + Days::new(16);
            let open = nation()?.control_points.iter().filter(|p| {
                is_mine(s, p) && (!p.defended || p.defended_until.is_some_and(|date| date <= next))
            });
            Some(open.count() as f64).filter(|count| *count > 0.0)
        }
        "Advise" => nation()?.investment_points_month,
        _ => Some(0.0),
    }
}

/// `SecurityApparatus` as the screen writes it.
fn spaced(name: &str) -> String {
    let mut text = String::new();
    for c in name.chars() {
        if c.is_uppercase() && !text.is_empty() {
            text.push(' ');
        }
        text.push(c);
    }
    text
}

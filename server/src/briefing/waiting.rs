//! What ends soon, what is being built, and what waits for a decision of the player.

use std::collections::BTreeSet;

use chrono::{Days, NaiveDate};

use crate::campaign::player;
use crate::contract::{Hab, Nation, OrgPlace, Project, Snapshot};
use crate::control_points::is_mine;
use crate::missions::{Member, team};

/// Two mission phases and a few days.
const SOON: Days = Days::new(35);
const DAYS_PER_MONTH: f64 = 30.4;

/// A text for what happens on a day, if the day is known.
type Dated = (Option<NaiveDate>, String);

/// Returns what has a date within `SOON`, the next first, and then the global techs that are almost
/// done.
pub(super) fn ends_soon(s: &Snapshot) -> Vec<String> {
    let last = s.game_date + SOON;
    let all = [defences_and_crackdowns(s), in_space(s), projects(s)].into_iter();
    let dates: BTreeSet<(NaiveDate, String)> = all
        .flatten()
        .filter_map(|(date, text)| Some((date?, text)))
        .filter(|(date, _)| (s.game_date..=last).contains(date))
        .collect();
    let dates = dates.iter().map(|(date, text)| format!("{date}: {text}"));
    dates.chain(techs_almost_done(s)).collect()
}

/// Returns the ends of defences and crackdowns, in the nations where the player holds a point.
fn defences_and_crackdowns(s: &Snapshot) -> Vec<Dated> {
    let mut dates = Vec::new();
    for nation in held(s) {
        for point in &nation.control_points {
            let name = format!("{} ({})", nation.name, spaced(&point.type_));
            let (defence, crackdown) = match &point.faction {
                Some(_) if is_mine(s, point) => (
                    format!("your defence of {name} ends"),
                    format!("your point {name} works again"),
                ),
                Some(owner) => (
                    format!("the defence of {name}, held by {}, ends", owner.name),
                    format!("the crackdown on {name}, held by {}, ends", owner.name),
                ),
                None => continue,
            };
            dates.push((point.defended_until, defence));
            dates.push((point.disabled_until, crackdown));
        }
    }
    dates
}

/// Returns the dates of the player's modules and surveys, and of the fleets of the player and the
/// aliens.
fn in_space(s: &Snapshot) -> Vec<Dated> {
    let me = s.player_faction.id;
    let mut dates = Vec::new();
    for hab in &s.habs {
        if hab.faction.as_ref().is_some_and(|f| f.id == me) {
            let work = hab.under_construction.iter().flatten();
            dates.extend(work.map(|work| {
                let text = format!("{} in {} is built", work.module, hab.name);
                (work.completion, text)
            }));
        }
    }
    let aliens = |id: i64| s.factions.iter().any(|f| f.id == id && f.is_alien);
    for fleet in &s.fleets {
        let whose = match &fleet.faction {
            Some(owner) if owner.id == me => "your",
            Some(owner) if aliens(owner.id) => "alien",
            _ => continue,
        };
        let to = fleet.destination.as_deref().unwrap_or("a place not known");
        let text = format!("{whose} fleet {} arrives: {to}", fleet.name);
        dates.push((fleet.arrival, text));
    }
    for body in s.space_bodies.iter().flatten() {
        let text = format!("your survey of {} is done", body.name);
        dates.push((body.survey_due, text));
    }
    dates
}

/// Returns when the player's projects are done if nothing changes.
fn projects(s: &Snapshot) -> Vec<Dated> {
    let income = player(s).and_then(|me| me.monthly_income.as_ref());
    let Some(research) = income.and_then(|income| income.get("Research")) else {
        return Vec::new();
    };
    let done = |project: &Project| {
        let a_month = research * project.my_share?;
        let left = project.cost - project.progress;
        if a_month <= 0.0 || left <= 0.0 || project.paused == Some(true) {
            return None;
        }
        let days = left / a_month * DAYS_PER_MONTH;
        // Far beyond `SOON`, and small enough to add to a date.
        if days >= 400.0 {
            return None;
        }
        let date = s.game_date.checked_add_days(Days::new(days.ceil() as u64));
        let text = format!("project {} is done, at the present pace", project.name);
        Some((date, text))
    };
    s.research.my_projects.iter().filter_map(done).collect()
}

/// Returns the global techs that are almost done. They have no date, because the speed of the other
/// factions is not known.
fn techs_almost_done(s: &Snapshot) -> impl Iterator<Item = String> {
    let techs = s.research.techs.iter();
    let almost_done = techs.filter(|t| t.cost > 0.0 && t.progress / t.cost >= 0.9);
    almost_done.map(|tech| {
        let leader = tech.leader.as_ref().map_or("nobody", |leader| &leader.name);
        format!(
            "date not known: tech {} has {:.0} of {:.0} points; the leader, {leader}, picks the next one",
            tech.name, tech.progress, tech.cost
        )
    })
}

/// Returns when the defence of the player's first point ends in each of their largest nations, also
/// if that is months away.
pub(super) fn defence_of_the_largest(s: &Snapshot) -> Option<String> {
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

/// Returns where each hab of the player is, and what is being built there.
pub(super) fn your_habs(s: &Snapshot) -> Vec<String> {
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

/// Returns the nations where the player holds a point.
fn held(s: &Snapshot) -> impl Iterator<Item = &Nation> {
    let mine = |n: &&Nation| n.control_points.iter().any(|p| is_mine(s, p));
    s.nations.iter().filter(mine)
}

pub(super) fn no_defence(s: &Snapshot) -> Vec<String> {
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

/// Returns the slots, councilors, XP and orgs that wait for a decision.
pub(super) fn empty(s: &Snapshot) -> Vec<String> {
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

/// Splits a name such as `SecurityApparatus` into words, as the screen writes it.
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

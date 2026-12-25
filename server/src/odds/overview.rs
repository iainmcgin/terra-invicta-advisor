//! `evaluate_mission` with only a councilor, or only a mission: a line for each mission or target.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::{RANKED, about_the_odds, find_councilor, resolve_want, with_errors};
use crate::contract::{Entry, Odds, Snapshot};
use crate::control_points;
use crate::missions::{Member, Wanted, known_stock, team};
use crate::no_odds::Lookup;
use crate::steps;

/// Targets for each contested mission of a councilor.
const TARGETS: usize = 2;

const BEST: &str = "The best chance that you can pay now, at the lowest spend for it, and the chance \
    without one. By the chance alone: not advice.";

/// The best chance that the stock can pay, at the lowest spend for it.
struct Best<'a> {
    entry: &'a Entry,
    chance: f64,
    spend: f64,
}

fn best<'a>(stock: &BTreeMap<String, f64>, entry: &'a Entry) -> Option<Best<'a>> {
    let can_pay = |spend: f64| {
        let resource = entry.resource.as_ref();
        spend == 0.0 || resource.is_none_or(|r| stock.get(r).is_some_and(|x| *x >= spend))
    };
    let steps = steps::payable(entry).filter(|c| can_pay(c.spend));
    let best = steps.max_by(|a, b| {
        let chance = a.chance.total_cmp(&b.chance);
        chance.then(b.spend.total_cmp(&a.spend))
    })?;
    Some(Best {
        entry,
        chance: best.chance,
        spend: best.spend,
    })
}

impl Best<'_> {
    /// "35% free, 62% for 20 Influence".
    fn text(&self) -> String {
        let resource = self.entry.resource.as_deref().unwrap_or_default();
        let percent = |chance: f64| format!("{:.0}%", chance * 100.0);
        if self.spend == 0.0 {
            return format!("{} free", percent(self.chance));
        }
        let paid = format!(
            "{} for {} {resource}",
            percent(self.chance),
            crate::query::rounded(self.spend)
        );
        let mut free = self.entry.chances.iter().filter(|c| c.spend == 0.0);
        match free.next() {
            Some(free) => format!("{} free, {paid}", percent(free.chance)),
            None => paid,
        }
    }
}

/// The name, and for one that is not identified the number to ask with.
fn target(entry: &Entry) -> String {
    match entry.target.id {
        id if id < 0 => format!("{} (target {id})", entry.target.name),
        _ => entry.target.name.clone(),
    }
}

/// The highest chance first, the player's own councilors last.
fn sort(s: &Snapshot, all: &mut [Best]) {
    let own = |b: &Best| {
        let mut mine = s.councilors.iter().filter(|c| c.is_mine);
        mine.any(|c| c.id == b.entry.target.id)
    };
    all.sort_by(|a, b| {
        let order = own(a).cmp(&own(b)).then(b.chance.total_cmp(&a.chance));
        order
            .then(a.spend.total_cmp(&b.spend))
            .then_with(|| a.entry.target.name.cmp(&b.entry.target.name))
    });
}

fn price(entry: &Entry) -> String {
    let spend = entry.chances.first().map_or(0.0, |c| c.spend);
    match &entry.resource {
        Some(resource) if spend > 0.0 => {
            format!("{} {resource}", crate::query::rounded(spend))
        }
        _ => "free".to_string(),
    }
}

/// The missions of one councilor.
pub(super) fn of_councilor(s: &Snapshot, o: &Odds, councilor: &str) -> Result<Value, String> {
    let councilor = find_councilor(s, councilor)?;
    let stock = known_stock(s);
    let mut missions: BTreeMap<&str, Vec<&Entry>> = BTreeMap::new();
    for entry in o.entries.iter().filter(|e| e.councilor.id == councilor.id) {
        missions.entry(&entry.mission_name).or_default().push(entry);
    }
    let (mut contested, mut certain, mut cannot_pay) = (Vec::new(), Vec::new(), Vec::new());
    let mut gains = false;
    for (name, entries) in missions {
        if entries[0].certain {
            certain.push(format!(
                "{name}: {}, {} target(s)",
                price(entries[0]),
                entries.len()
            ));
            continue;
        }
        let mut all: Vec<Best> = entries.iter().filter_map(|e| best(&stock, e)).collect();
        sort(s, &mut all);
        let shown = all.iter().take(TARGETS).map(|b| {
            let mission = &b.entry.mission;
            gains |= control_points::gains_a_point(mission);
            let points = control_points::in_words(s, mission, &b.entry.target);
            format!("{}, {}{points}", target(b.entry), b.text())
        });
        let shown: Vec<String> = shown.collect();
        match shown.first() {
            None => cannot_pay.push(name),
            Some(_) => {
                let highest = all.first().map_or(0.0, |b| b.chance);
                contested.push((highest, format!("{name}: {}", shown.join("; "))));
            }
        }
    }
    contested.sort_by(|a, b| b.0.total_cmp(&a.0));
    let contested: Vec<String> = contested.into_iter().map(|(_, line)| line).collect();
    let mut answer = json!({
        "councilor": councilor,
        "missions": contested,
        "always_succeed": certain,
        "how": BEST,
        "more": "With `mission` too: its best 10 targets. With `mission` and `target`: every spend.",
    });
    about_the_odds(&mut answer, s, o);
    if !cannot_pay.is_empty() {
        answer["cannot_pay_now"] = json!(cannot_pay);
    }
    let missing = o
        .not_computed
        .iter()
        .filter(|n| n.councilor.id == councilor.id);
    let missing: std::collections::BTreeSet<&str> =
        missing.map(|n| n.mission_name.as_str()).collect();
    if !missing.is_empty() {
        answer["not_all_targets"] = json!(missing);
    }
    if gains {
        answer["control_point_budget"] = control_points::budget(s);
    }
    Ok(answer)
}

/// The best targets of one mission, over all councilors who have it.
pub(super) fn of_mission(
    s: &Snapshot,
    o: &Odds,
    mission: &str,
    lookup: Lookup,
) -> Result<Value, String> {
    let team = team(s);
    let wanted = Wanted {
        mission: mission.to_string(),
        target: None,
        councilor: None,
        weight: None,
    };
    let want = resolve_want(s, o, &team, &wanted, lookup)
        .map_err(|message| super::explain_no_site(s, o, mission, message))?;
    if let Some(why) = want.impossible {
        return Err(with_errors(o, format!("{}: {why}", want.mission_name)));
    }
    let mine = |e: &&Entry| team.iter().any(|m| m.record.id == e.councilor.id);
    let entries = o.entries.iter().filter(|e| e.mission == want.mission);
    let entries: Vec<&Entry> = entries.filter(mine).collect();
    let mut answer = json!({ "mission": want.mission, "mission_name": want.mission_name });
    about_the_odds(&mut answer, s, o);
    let first = *entries
        .first()
        .ok_or_else(|| with_errors(o, format!("There are no odds for {}.", want.mission_name)))?;
    let mut targets: BTreeMap<i64, Vec<&Entry>> = BTreeMap::new();
    for entry in &entries {
        targets.entry(entry.target.id).or_default().push(entry);
    }
    if first.certain {
        let who: std::collections::BTreeSet<&str> =
            entries.iter().map(|e| e.councilor.name.as_str()).collect();
        answer["certain"] = json!(true);
        answer["price"] = json!(price(first));
        answer["councilors"] = json!(who);
        let all = targets.values().map(|e| &e[0].target).collect();
        super::certain_targets(s, all, &mut answer, |target| json!(target));
        return Ok(answer);
    }
    let stock = known_stock(s);
    let mut all: Vec<Best> = Vec::new();
    for entries in targets.values() {
        let mut of_one: Vec<Best> = entries.iter().filter_map(|e| best(&stock, e)).collect();
        sort(s, &mut of_one);
        all.extend(of_one.into_iter().next());
    }
    sort(s, &mut all);
    let line = |b: &Best| {
        let points = control_points::in_words(s, &want.mission, &b.entry.target);
        let who = &b.entry.councilor.name;
        format!("{}: {who}, {}{points}", target(b.entry), b.text())
    };
    answer["targets_ranked"] = json!(all.len());
    answer["targets"] = all.iter().take(RANKED).map(line).collect();
    answer["how"] = json!(BEST);
    answer["more"] = json!("With `target` too: all councilors against it, at every spend.");
    if o.not_computed.iter().any(|n| n.mission == want.mission) || !o.errors.is_empty() {
        answer["ranking_complete"] = json!(false);
    }
    if control_points::gains_a_point(&want.mission) {
        answer["control_point_budget"] = control_points::budget(s);
    }
    if let Some(note) = control_points::note(&want.mission) {
        answer["control_point_note"] = json!(note);
    }
    Ok(answer)
}

/// The refusal when nothing is named, with what can be.
pub(super) fn choices(s: &Snapshot, o: &Odds) -> String {
    let team = team(s);
    let names: Vec<&str> = team.iter().map(Member::name).collect();
    let missions: std::collections::BTreeSet<&str> =
        o.entries.iter().map(|e| e.mission_name.as_str()).collect();
    let missions: Vec<&str> = missions.into_iter().collect();
    format!(
        "Name a `councilor` or a `mission`, or both; `target` goes with a `mission`. For the best \
         missions against a target, use `briefing` with `targets`; for the best set for all your \
         councilors, `plan_missions`. Councilors: {}. Missions with odds: {}.",
        names.join(", "),
        missions.join(", ")
    )
}

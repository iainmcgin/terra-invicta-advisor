//! `nation_value`: what the player really gets from a nation, and what more would bring.

#[cfg(test)]
pub(crate) mod tests;

use std::collections::BTreeMap;

use rmcp::model::JsonObject;
use serde_json::{Map, Value, json};

use crate::campaign::player;
use crate::contract::{Nation, Snapshot};
use crate::control_points::{self, is_mine};
use crate::mod_version;
use crate::priorities::{FROM_A_NEW_PROGRAM, Priorities};
use crate::rounding::{round2, round4};
use crate::shares::{self, Holding, Pooled, Sharing, after_sharing, made, of_amount, of_one_more};
use crate::target;

pub(crate) const DESCRIPTION: &str = "What the player really gets from a nation: `you_receive_month` is after its federation has \
    shared Boost and Money. `one_more_point`: what ONE more control point there would bring, also where the player \
    holds none, and the Influence a month that it would cost. \
    `one_more_brings_you`: how much of one more Boost, Money or mission control made there \
    reaches the player. `one_completion`: its investment points, and what the player then gets.";

/// With more nations, the rest is only named.
const MOST: usize = 12;

const ABOUT: &str = "Not counted: bonuses of the faction itself (techs, orgs, councilors, habs); in \
    `one_more_point` also the 5% of a financial or knowledge sector that the player does not hold, and the price of \
    taking the point. `influence_saved_month_without_it` and `extra_influence_lost_a_month` are for that nation or point \
    alone: do not add them up. The second comes on top of today's loss. Investment points: at the default cost.";

pub(crate) fn schema() -> JsonObject {
    let schema = json!({
        "type": "object",
        "properties": {
            "nation": {
                "type": "string",
                "description": "Its name or id. Left out: all where the player holds a point.",
            },
        },
        "required": [],
        "additionalProperties": false,
    });
    schema.as_object().cloned().unwrap_or_default()
}

/// `given` without the nulls that some clients send, or an error if there is an argument
/// that `known` lacks.
pub(crate) fn arguments<'a>(
    tool: &str,
    given: &'a JsonObject,
    known: &[&str],
) -> Result<BTreeMap<&'a str, &'a Value>, String> {
    let given: BTreeMap<&str, &Value> = given
        .iter()
        .filter(|(_, value)| !value.is_null())
        .map(|(name, value)| (name.as_str(), value))
        .collect();
    match given.keys().find(|name| !known.contains(name)) {
        Some(name) => Err(format!(
            "`{tool}` takes no `{name}`. It takes {}.",
            known.join(", ")
        )),
        None => Ok(given),
    }
}

/// The nation that `given` names, by name or id.
pub(crate) fn named<'a>(s: &'a Snapshot, given: &Value) -> Result<&'a Nation, String> {
    let query = match given {
        Value::String(name) => name.clone(),
        other => other.to_string(),
    };
    target::resolve_nation(s, &query)
}

/// `priorities` is the reason if the game's files cannot be read.
pub(crate) fn nation_value(
    s: &Snapshot,
    given: &JsonObject,
    priorities: &Result<Priorities, String>,
) -> Result<Value, String> {
    let given = arguments("nation_value", given, &["nation"])?;
    if let Some(nation) = given.get("nation") {
        let nation = named(s, nation)?;
        let answer = json!({ "nation": row(s, nation, priorities) });
        return Ok(finish(s, answer, &[nation], priorities));
    }
    let mut held: Vec<&Nation> = s.nations.iter().filter(|n| mine(s, n) > 0).collect();
    if held.is_empty() {
        return Ok(json!({"nations": "The player holds no control point. Pass `nation`."}));
    }
    let used = |n: &Nation| n.control_point_cost.unwrap_or(0.0) * mine(s, n) as f64;
    held.sort_by(|a, b| used(b).total_cmp(&used(a)).then(a.name.cmp(&b.name)));
    let shown = held.iter().take(MOST).map(|n| row(s, n, priorities));
    let mut answer = json!({
        "sorted_by": "capacity_use, the largest first",
        "nations": shown.collect::<Vec<_>>(),
        "all_together": all_together(s, &held),
    });
    if held.len() > MOST {
        let rest: Vec<&str> = held[MOST..].iter().map(|n| n.name.as_str()).collect();
        answer["left_out"] = json!(format!("Pass `nation` for: {}.", rest.join(", ")));
    }
    say_federations_once(&mut answer);
    Ok(finish(s, answer, &held, priorities))
}

/// Moves what the members of a federation share out of their rows, if all have the same.
fn say_federations_once(answer: &mut Value) {
    let mut found: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for row in answer["nations"].as_array().into_iter().flatten() {
        if let Some(name) = row["shared_with"]["federation"].as_str() {
            let all = found.entry(name.to_string()).or_default();
            all.push(row["shared_with"].clone());
        }
    }
    found.retain(|_, all| all.iter().all(|one| *one == all[0]));
    for row in answer["nations"].as_array_mut().into_iter().flatten() {
        let name = row["shared_with"]["federation"].as_str();
        if let Some(name) = name.filter(|name| found.contains_key(*name)) {
            row["shared_with"] = json!(name);
        }
    }
    let once = found.into_iter().map(|(name, all)| {
        let mut one = all[0].clone();
        crate::campaign::remove(&mut one, &["federation"]);
        (name, one)
    });
    let once: Map<String, Value> = once.collect();
    if !once.is_empty() {
        answer["federations"] = once.into();
    }
}

fn finish(
    s: &Snapshot,
    mut answer: Value,
    nations: &[&Nation],
    priorities: &Result<Priorities, String>,
) -> Value {
    let mut not_known = Vec::new();
    if let Some(note) = sharing_not_known(s, nations) {
        not_known.push(format!(
            "{note} `before_sharing_month` is only what the player would get if they do not: do \
             not give it to the player as income."
        ));
    }
    match priorities {
        Ok(priorities) => not_known.extend(priorities.boost_problem(nations)),
        Err(why) => not_known.push(format!("What a completed priority costs and gives: {why}")),
    }
    if !not_known.is_empty() {
        answer["not_known"] = json!(not_known);
    }
    answer["about"] = json!(ABOUT);
    answer
}

/// A line if it is not known for some of `nations` whether they are in a federation.
pub(crate) fn sharing_not_known(s: &Snapshot, nations: &[&Nation]) -> Option<String> {
    let unclear = |n: &&Nation| matches!(shares::sharing(s, n), Sharing::NotKnown);
    nations.iter().any(unclear).then(|| {
        let why = mod_version::why_missing(s).filter(|_| s.federations.is_none());
        let why = why.map(|why| format!(" {why}")).unwrap_or_default();
        format!(
            "Not known: whether these nations share Boost and Money in a federation, which \
             changes what the player gets.{why}"
        )
    })
}

pub(crate) fn mine(s: &Snapshot, nation: &Nation) -> usize {
    let points = nation.control_points.iter();
    points.filter(|p| is_mine(s, p)).count()
}

fn row(s: &Snapshot, nation: &Nation, priorities: &Result<Priorities, String>) -> Value {
    let points = nation.control_points.len();
    let held = mine(s, nation);
    let disabled = nation.control_points.iter();
    let disabled = disabled
        .filter(|p| is_mine(s, p) && p.benefits_disabled)
        .count();
    let mut row = Map::new();
    row.insert("name".into(), json!(nation.name));
    row.insert(
        "your_points".into(),
        json!(match disabled {
            0 => format!("{held} of {points}"),
            _ => format!("{held} of {points}, {disabled} disabled: no income from it now"),
        }),
    );
    let cost = nation.control_point_cost;
    let used = cost.map(|cost| cost * (held - disabled) as f64);
    row.insert("capacity_use".into(), or_not_known(used));
    if let Some(saved) = used.and_then(|used| influence_saved(s, used))
        && saved > 0.0
    {
        let saved = json!(round2(saved));
        row.insert("influence_saved_month_without_it".into(), saved);
    }

    let (control, next_control) = shares::mission_control(s, nation);
    let (receive, before) = received_now_and_before_sharing(s, nation, control);
    row.insert("you_receive_month".into(), Value::Object(receive));
    if !before.is_empty() {
        row.insert("before_sharing_month".into(), Value::Object(before));
    }

    if let Some(point) = one_more_point(s, nation) {
        row.insert("one_more_point".into(), point);
    }

    let more = |kind| of_one_more(s, nation, kind, Holding::AsNow);
    let sum = |parts: &BTreeMap<String, f64>| parts.values().sum::<f64>();
    let through = more(Pooled::Boost);
    let boost = through.as_ref().map(sum);
    let money = more(Pooled::Funding).as_ref().map(sum);
    let brings = one_more_brings(nation, priorities, boost, money, next_control);
    row.insert("one_more_brings_you".into(), brings);
    if let Sharing::Federation { name, members } = shares::sharing(s, nation) {
        let through = through.unwrap_or_default();
        let through: BTreeMap<_, _> = through.iter().map(|(n, x)| (n, round2(*x))).collect();
        row.insert(
            "shared_with".into(),
            json!({
                "federation": name,
                "members": members.len(),
                "boost_reaches_you_through": through,
            }),
        );
        if !follows_the_rule(nation, &members) {
            row.insert(
                "sharing_note".into(),
                json!(
                    "The exported amount after sharing differs from the known rule, so \
                     `one_more_brings_you` may be wrong."
                ),
            );
        }
    }
    if let Ok(priorities) = priorities {
        let buys = one_completion(nation, priorities, boost, money, next_control);
        if !buys.is_empty() {
            row.insert("one_completion".into(), Value::Object(buys));
        }
    }
    Value::Object(row)
}

/// What the player gets from the nation a month, and what is not known because of a federation as
/// it would be without the sharing.
fn received_now_and_before_sharing(
    s: &Snapshot,
    nation: &Nation,
    mission_control: i64,
) -> (Map<String, Value>, Map<String, Value>) {
    let (mut receive, mut before) = (Map::new(), Map::new());
    for (name, kind) in [("Boost", Pooled::Boost), ("Money", Pooled::Funding)] {
        let yours = |made| of_amount(s, nation, kind, Holding::AsNow, made);
        let amount = after_sharing(s, nation, kind).map(yours);
        receive.insert(name.into(), or_not_known(amount));
        if amount.is_none()
            && let Some(own) = made(nation, kind)
        {
            before.insert(name.into(), json!(round2(yours(own))));
        }
    }
    let research = shares::research(s, nation, Holding::AsNow);
    receive.insert("Research".into(), or_not_known(research));
    receive.insert("mission_control".into(), json!(mission_control));
    (receive, before)
}

/// What reaches the player of one more Boost, Money and mission control made there. Boost and
/// Mission Control are closed to a nation without a space program.
fn one_more_brings(
    nation: &Nation,
    priorities: &Result<Priorities, String>,
    boost: Option<f64>,
    money: Option<f64>,
    next_control: bool,
) -> Value {
    let mut brings = json!({
        "Boost": or_not_known(boost),
        "Money": or_not_known(money),
        "mission_control": u8::from(next_control),
    });
    if nation.space_program != Some(true) {
        let points = priorities.as_ref().ok();
        let points = points.and_then(|p| p.cost("Found Space Program"));
        let points = points.map_or("not known how many".to_string(), |points| {
            points.to_string()
        });
        let found = format!("Found Space Program ({points} investment points)");
        brings["needs_first"] = json!(match nation.space_program {
            Some(_) => format!("{found}: no Boost and no mission control can be built before it."),
            None => format!(
                "Not known: whether the nation has a space program. Without one, {found} comes \
                 before Boost and mission control."
            ),
        });
        let when = match nation.space_program {
            Some(_) => "only after a space program",
            None => "if it has a space program: not known",
        };
        if let Some(boost) = boost {
            brings["Boost"] = json!(format!("{}, {when}", round2(boost)));
        }
        brings["mission_control"] = json!(format!("{}, {when}", u8::from(next_control)));
    }
    brings
}

/// What one more control point there brings and costs. `None`: the player holds them all.
fn one_more_point(s: &Snapshot, nation: &Nation) -> Option<Value> {
    let (least, most) = shares::mission_control_from_one_point(s, nation)?;
    let (lost, later) = influence_of_one_point(s, nation);
    let income = influence_income(s);
    let mut point = json!({
        "adds_month": {
            "Boost": shares::from_one_point(s, nation, Pooled::Boost)
                .map_or(json!("not known"), |boost| json!(round4(boost))),
            "Money": or_not_known(shares::from_one_point(s, nation, Pooled::Funding)),
            "Research": or_not_known(shares::research_from_one_point(s, nation)),
        },
        "adds_mission_control": match least == most {
            true => json!(least),
            false => json!(format!(
                "{least} to {most}: what cannot be divided evenly goes to the executive first, then to \
                 the points listed just before it"
            )),
        },
        "capacity_use": or_not_known(nation.control_point_cost),
        "extra_influence_lost_a_month": or_not_known(lost),
        "influence_income_month_now": or_not_known(income),
        "influence_income_month_after": or_not_known(income.zip(lost).map(|(x, lost)| x - lost)),
    });
    if let Some(later) = later {
        point["once_your_disabled_points_recover"] = json!({
            "extra_influence_lost_a_month": or_not_known(later.map(|later| later.point)),
            "influence_income_month_after": or_not_known(
                income.zip(later).map(|(x, later)| x - later.with_recovery)
            ),
        });
    }
    Some(point)
}

/// What one more control point costs when the player's disabled points use capacity again.
#[derive(Clone, Copy)]
pub(crate) struct Later {
    /// Influence a month for the point alone.
    pub point: f64,
    /// With what the recovery itself costs, more than now.
    with_recovery: f64,
}

/// Influence a month that one more control point there costs, more than now, and what it costs
/// later. The outer `None` there: no point of the player is disabled. The inner: not known.
pub(crate) fn influence_of_one_point(
    s: &Snapshot,
    nation: &Nation,
) -> (Option<f64>, Option<Option<Later>>) {
    let me = player(s);
    let used = me.and_then(|f| f.control_point_use);
    let capacity = me.and_then(|f| f.control_point_capacity);
    let known = used.zip(capacity).zip(nation.control_point_cost);
    let now = known.map(|((used, capacity), more)| {
        let cost = |used| control_points::influence_a_month(used, capacity);
        cost(used + more) - cost(used)
    });
    let disabled = control_points::use_of_disabled(s);
    if disabled == Some(0.0) {
        return (now, None);
    }
    let later = known.zip(disabled);
    let later = later.map(|(((used, capacity), more), disabled)| {
        let cost = |used| control_points::influence_a_month(used, capacity);
        let after = cost(used + disabled + more);
        Later {
            point: after - cost(used + disabled),
            with_recovery: after - cost(used),
        }
    });
    (now, Some(later))
}

/// With what use above capacity costs already taken off.
pub(crate) fn influence_income(s: &Snapshot) -> Option<f64> {
    let me = player(s)?;
    me.monthly_income.as_ref()?.get("Influence").copied()
}

/// What one completed priority gives the player, only where all of it is known.
fn one_completion(
    nation: &Nation,
    priorities: &Priorities,
    boost: Option<f64>,
    money: Option<f64>,
    next_control: bool,
) -> Map<String, Value> {
    let mut buys = Map::new();
    let program = nation.space_program == Some(true);
    let gain = priorities.boost_gain(nation).filter(|_| program);
    if let (Some(gain), Some(part), Some(points)) = (gain, boost, priorities.cost("Boost")) {
        let (high, low) = (round4(gain.high * part), round4(gain.low * part));
        let mut line = json!({"investment_points": points, "you_get_boost_month": high});
        if low < high {
            line["or_in_its_worst_region"] = json!(low);
        }
        buys.insert("Boost".into(), line);
    }
    if let (Some(false), Some(points)) =
        (nation.space_program, priorities.cost("Found Space Program"))
    {
        let mut line = json!({
            "investment_points": points,
            "note": "Needed before Boost and Mission Control, which are closed until then.",
        });
        if let Some(part) = boost {
            line["you_get_boost_month"] = json!(round4(FROM_A_NEW_PROGRAM * part));
        }
        buys.insert("Found Space Program".into(), line);
    }
    let funding = (
        money,
        priorities.cost("Funding"),
        made(nation, Pooled::Funding),
    );
    if let (Some(part), Some(points), Some(now)) = funding {
        let left = (crate::priorities::funding_limit_month(nation) - now).max(0.0);
        let gain = priorities.funding_gain(nation).min(left);
        let line = match gain > 0.0 {
            true => json!({
                "investment_points": points,
                "you_get_money_month": round4(gain * part),
            }),
            false => json!("The nation is at its limit."),
        };
        buys.insert("Funding".into(), line);
    }
    if let (true, Some(points)) = (program, priorities.cost("Mission Control")) {
        let line = json!({
            "investment_points": points,
            "you_get": u8::from(next_control),
            "note": "Only while a region has room for one.",
        });
        buys.insert("Mission Control".into(), line);
    }
    buys
}

/// Whether the exported amounts agree with the pool by cubes, within 2%.
fn follows_the_rule(nation: &Nation, members: &[&Nation]) -> bool {
    type Amount = fn(&Nation) -> Option<f64>;
    let cube = |n: &Nation| (n.control_points.len() as f64).powi(3);
    let all: f64 = members.iter().map(|n| cube(n)).sum();
    let kinds: [(Amount, Option<f64>); 2] = [
        (|n| made(n, Pooled::Boost), nation.boost_month_shared),
        (|n| made(n, Pooled::Funding), nation.funding_month_shared),
    ];
    kinds.iter().all(|(of, shared)| {
        let pool = members.iter().map(|n| of(n)).sum::<Option<f64>>();
        let Some((pool, shared)) = pool.zip(*shared) else {
            return true;
        };
        let expected = pool * cube(nation) / all;
        (expected - shared).abs() <= 0.02 * expected.max(0.05)
    })
}

/// The Influence that the player would pay less without this use of capacity.
fn influence_saved(s: &Snapshot, used: f64) -> Option<f64> {
    let me = player(s)?;
    let (all, capacity) = (me.control_point_use?, me.control_point_capacity?);
    let cost = |used| control_points::influence_a_month(used, capacity);
    Some(cost(all) - cost(all - used))
}

/// The sums, only of what is known for every nation.
fn all_together(s: &Snapshot, held: &[&Nation]) -> Value {
    let sum = |of: &dyn Fn(&Nation) -> Option<f64>| {
        let sum = held.iter().map(|n| of(n)).sum::<Option<f64>>();
        or_not_known(sum)
    };
    let pooled = |kind| {
        move |n: &Nation| {
            Some(of_amount(
                s,
                n,
                kind,
                Holding::AsNow,
                after_sharing(s, n, kind)?,
            ))
        }
    };
    let control = held.iter().map(|n| shares::mission_control(s, n).0);
    json!({
        "Boost": sum(&pooled(Pooled::Boost)),
        "Money": sum(&pooled(Pooled::Funding)),
        "Research": sum(&|n| shares::research(s, n, Holding::AsNow)),
        "mission_control": control.sum::<i64>(),
    })
}

pub(crate) fn or_not_known(value: Option<f64>) -> Value {
    value.map_or_else(|| json!("not known"), |value| json!(round2(value)))
}

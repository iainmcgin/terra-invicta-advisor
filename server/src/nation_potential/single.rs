//! The answer for one nation.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use super::plan::{Each, Plan, plan, received_a_month};
use super::table::Candidate;
use super::{AT_ONCE, Aim, Capacity, Goal, at_once_shown, basics, result, taking};
use crate::contract::{Nation, Snapshot};
use crate::control_points::is_mine;
use crate::nation_value::{mine, or_not_known, sharing_not_known};
use crate::priorities::{Priorities, funding_limit_month, progress, research_by_rule};
use crate::rounding::{round2, round4};
use crate::shares::Holding;

/// `not_known` gets what the answer has to say about missing values.
pub(super) fn one(
    s: &Snapshot,
    nation: &Nation,
    goal: Goal,
    aim: Aim,
    rules: &Priorities,
    not_known: &mut Vec<String>,
) -> Value {
    let all = Holding::AllOf(nation.id);
    let mut row = basics(s, nation, goal);
    let taking = taking(s, nation);
    if taking.capacity == Capacity::Above && !taking.for_now {
        row.insert(
            "capacity_warning".into(),
            json!(
                "The player has no free capacity for all its points: see \
                 `extra_influence_lost_a_month` against `influence_income_month`. Points above capacity \
                 also make rivals' Purge and Crackdown easier."
            ),
        );
    }
    let receives = |holding| received_a_month(s, nation, goal, holding);
    if goal != Goal::Military {
        row.insert(
            "you_receive_month".into(),
            json!({
                "now": or_not_known(receives(Holding::AsNow)),
                "with_all_points_and_no_investment": or_not_known(receives(all)),
            }),
        );
    }
    let plan = match plan(s, nation, goal, all, rules) {
        Ok(plan) => plan,
        Err(what) => {
            not_known.push(format!("The time: this server does not know {what}."));
            not_known.extend(sharing_not_known(s, &[nation]));
            return Value::Object(row);
        }
    };
    row.extend(about_plan(s, nation, goal, aim, &plan, rules, not_known));
    Value::Object(row)
}

/// What the plan needs and gives, step by step, and other ways to the same end.
fn about_plan(
    s: &Snapshot,
    nation: &Nation,
    goal: Goal,
    aim: Aim,
    plan: &Plan,
    rules: &Priorities,
    not_known: &mut Vec<String>,
) -> Map<String, Value> {
    let mut row = Map::new();
    if goal != Goal::Military {
        row.insert(AT_ONCE.into(), at_once_shown(plan));
        if plan.at_once.is_none() {
            not_known.push(
                "What taking the points gives at once: counted as nothing, so it can be quicker."
                    .to_string(),
            );
        }
    }
    if let Some((name, points)) = plan.first {
        row.insert(
            "first".into(),
            json!({
                "priority": name,
                "investment_points": round2(points),
                "months": or_not_known(months(points, plan)),
                "adds_for_you": round4(plan.first_gives),
            }),
        );
    }
    not_known.extend(not_gathered(nation, goal, plan));
    let each = each_completion(nation, goal, plan, rules);
    row.insert("each_completion".into(), Value::Object(each));
    if let Each::Same { at_most, .. } = plan.each
        && at_most.is_finite()
    {
        let limit = json!(round2(funding_limit_month(nation)));
        row.insert("money_month_limit_of_the_nation".into(), limit);
        let now = json!(round2(nation.funding_month));
        row.insert("money_month_it_makes_now".into(), now);
        let most = json!(round2(at_most));
        row.insert("most_that_investment_can_add_for_you".into(), most);
    }
    match goal {
        Goal::Research => {
            let ways = other_ways(
                nation,
                received_a_month(s, nation, goal, Holding::AllOf(nation.id)).unwrap_or(0.0),
            );
            row.insert("other_ways_add_for_you".into(), ways);
        }
        Goal::Military => {
            if let Some(navy) = one_more_navy(nation, plan, rules) {
                row.insert("one_more_navy".into(), navy);
            }
        }
        Goal::Boost | Goal::Money => {}
    }
    row.extend(result(plan, aim));
    let needed = match aim {
        Aim::Target(target) => plan.points_for(target, false),
        Aim::Months(months) => Some(plan.points_a_month * months),
    };
    if let Some(needed) = needed.filter(|points| *points > 0.0) {
        let direct = direct_investment(nation, goal, plan, needed);
        row.insert("the_same_by_direct_investment".into(), direct);
    }
    row
}

fn months(points: f64, plan: &Plan) -> Option<f64> {
    (plan.points_a_month > 0.0).then_some(points / plan.points_a_month)
}

/// Says which investment points already gathered are not known.
fn not_gathered(nation: &Nation, goal: Goal, plan: &Plan) -> Vec<String> {
    let mut notes = Vec::new();
    if goal == Goal::Boost && plan.first.is_some() && nation.priority_progress.is_some() {
        notes.push(
            "Investment points already gathered for Boost: the game does not show them \
             without a space program. They would make it quicker."
                .to_string(),
        );
    }
    if nation.priority_progress.is_none() {
        let first = plan.first.map(|(name, _)| format!(" and {name}"));
        notes.push(format!(
            "Investment points already gathered for {}{}: counted as none, so it can be quicker.",
            goal.priority(),
            first.unwrap_or_default()
        ));
    }
    notes
}

fn each_completion(
    nation: &Nation,
    goal: Goal,
    plan: &Plan,
    rules: &Priorities,
) -> Map<String, Value> {
    let mut each = Map::new();
    each.insert("priority".into(), json!(goal.priority()));
    each.insert("investment_points".into(), json!(plan.cost));
    if nation.priority_progress.is_none() {
        each.insert("already_gathered".into(), json!("not known"));
    } else if let Some(gathered) = plan.gathered.filter(|points| *points > 0.0) {
        each.insert("already_gathered".into(), json!(round2(gathered)));
    }
    match &plan.each {
        Each::Same { gives, worst, .. } => {
            each.insert("adds_for_you".into(), json!(round4(*gives)));
            if let Some(worst) = worst {
                each.insert("adds_in_its_worst_region".into(), json!(round4(*worst)));
            }
        }
        Each::Rising(sums) => {
            let first = sums.first().copied().unwrap_or(0.0);
            each.insert("the_first_adds_for_you".into(), json!(round4(first)));
        }
    }
    if goal == Goal::Boost && rules.boost_gain(nation).is_some_and(|gain| gain.worked_out) {
        each.insert(
            "source".into(),
            json!(
                "Worked out by this server from the latitude of its regions: the game shows it \
                   only with a space program."
            ),
        );
    }
    each
}

/// What a better cohesion or unrest adds to research, of which the player receives `now`.
fn other_ways(nation: &Nation, now: f64) -> Value {
    let by_rule = |cohesion, unrest| research_by_rule(nation, nation.education, cohesion, unrest);
    let base = by_rule(nation.cohesion, nation.unrest);
    let more = |rule: f64| json!(round2(now * (rule / base - 1.0)));
    json!({
        "cohesion_at_5": more(by_rule(5.0, nation.unrest)),
        "unrest_at_0": more(by_rule(nation.cohesion, 0.0)),
    })
}

fn one_more_navy(nation: &Nation, plan: &Plan, rules: &Priorities) -> Option<Value> {
    let (now, most) = nation.navies.zip(nation.navies_max)?;
    let cost = rules.cost("Build Navy").filter(|_| now < most)?;
    let left = (cost - progress(nation, "Build Navy").unwrap_or(0.0)).max(0.0);
    Some(json!({
        "investment_points": round2(left),
        "months": or_not_known(months(left, plan)),
        "note": "Needs an army without a navy.",
    }))
}

/// The price of `points` at the price of today, and how long the yearly limit makes it take.
fn direct_investment(nation: &Nation, goal: Goal, plan: &Plan, points: f64) -> Value {
    let Some(prices) = &nation.direct_investment else {
        return json!(
            "The price is not known: the mod shows it only where the player holds a control point."
        );
    };
    let (first, start) = plan.first.unwrap_or(("", 0.0));
    let start = start.min(points).ceil();
    let rest = (points - start).max(0.0).ceil();
    let price_of = |priority: &str, points: f64| {
        let one = prices.iter().find(|p| p.priority == priority)?;
        let all = one.cost.iter().map(|(what, x)| (what.clone(), x * points));
        Some(all.collect::<BTreeMap<String, f64>>())
    };
    let shown = |price: &BTreeMap<String, f64>| {
        let price = price.iter().map(|(what, x)| (what.clone(), round2(*x)));
        price.collect::<BTreeMap<_, _>>()
    };
    let closed = |priority: &str| {
        json!(format!(
            "{priority} is not open to direct investment there now."
        ))
    };
    let mut price = BTreeMap::new();
    let mut row = json!({ "investment_points": start + rest });
    if start > 0.0 {
        let Some(of_first) = price_of(first, start) else {
            return closed(first);
        };
        row["first"] = json!({
            "priority": first,
            "investment_points": start,
            "price_at_todays_prices": shown(&of_first),
        });
        price = of_first;
    }
    match price_of(goal.priority(), rest) {
        _ if rest == 0.0 => row["price_at_todays_prices"] = json!(shown(&price)),
        Some(more) => {
            for (what, amount) in more {
                *price.entry(what).or_default() += amount;
            }
            row["price_at_todays_prices"] = json!(shown(&price));
        }
        // The game gives no price for a priority that is not open yet.
        None if start > 0.0 => {
            row["then"] = json!(format!(
                "{rest} for {}, which has no price yet: it opens after {first}.",
                goal.priority()
            ));
        }
        None => return closed(goal.priority()),
    }
    row["note"] = json!(
        "Counts for the nation whoever holds the points, but the player receives only the share of \
         the points held."
    );
    let points = start + rest;
    if let Some(limit) = nation.direct_investment_limit {
        row["points_a_year_at_most_for_all_factions"] = json!(limit);
        if limit > 0 {
            row["years_by_that_limit"] = json!((points / limit as f64).ceil());
        }
    }
    if let Some(left) = nation.direct_investment_left {
        row["points_left_this_year"] = json!(left);
    }
    row
}

/// The best nation that the player holds, with only the points held now.
pub(super) fn best_held(s: &Snapshot, goal: Goal, aim: Aim, rules: &Priorities) -> Value {
    let held = s.nations.iter().filter(|n| mine(s, n) > 0);
    // Only the holder of the executive commands an army.
    let commands = |n: &&Nation| {
        goal != Goal::Military
            || n.control_points
                .iter()
                .any(|p| p.executive && is_mine(s, p))
    };
    let (mut unclear, mut known) = (Vec::new(), Vec::new());
    for nation in held.filter(commands) {
        match plan(s, nation, goal, Holding::AsNow, rules) {
            Ok(plan) => known.push((nation, plan)),
            Err(_) => unclear.push(nation.name.as_str()),
        }
    }
    if known.is_empty() && !unclear.is_empty() {
        return json!("not known");
    }
    let known = known
        .into_iter()
        .filter(|(_, plan)| plan.points_a_month > 0.0);
    let mut plans: Vec<Candidate> = known
        .filter_map(|(nation, plan)| Candidate::new(nation, plan, aim))
        .collect();
    plans.sort_by(|a, b| {
        a.order
            .total_cmp(&b.order)
            .then(a.nation.name.cmp(&b.nation.name))
    });
    let Some(best) = plans.first() else {
        let mut none = "None of the nations that the player holds can do it.".to_string();
        if !unclear.is_empty() {
            none = format!("{none} Not known for: {}.", unclear.join(", "));
        }
        return json!(none);
    };
    let mut row = Map::new();
    row.insert("name".into(), json!(best.nation.name));
    let points = best.nation.control_points.len();
    let your = format!("{} of {points}", mine(s, best.nation));
    row.insert("your_points".into(), json!(your));
    let month = json!(round2(best.plan.points_a_month));
    row.insert("investment_points_month_of_your_points".into(), month);
    row.extend(result(&best.plan, aim));
    if best.nation.priority_progress.is_none() {
        row.insert("already_gathered".into(), json!("not known"));
    }
    if !unclear.is_empty() {
        row.insert("not_known_for".into(), json!(unclear));
    }
    Value::Object(row)
}

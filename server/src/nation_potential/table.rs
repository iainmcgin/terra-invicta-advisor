//! The answer that compares nations.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use super::plan::{Plan, plan};
use super::{AT_ONCE, Aim, Capacity, Goal, LONGEST, at_once_shown, basics, result, taking};
use crate::contract::{Nation, Snapshot};
use crate::control_points;
use crate::nation_value::{influence_of_one_point, mine, or_not_known, sharing_not_known};
use crate::priorities::Priorities;
use crate::rounding::{round2, round4};
use crate::shares::{self, Holding, Pooled};

/// Rows with the quickest nations in each group, and with others.
pub(super) const ROWS: usize = 6;

const OTHERS: usize = 5;

/// Nations where one more point brings the most.
const ONE_POINT: usize = 6;

/// To be named for its small use of capacity, a nation must be this quick.
const SOON: f64 = 60.0;

pub(super) struct Candidate<'a> {
    pub nation: &'a Nation,
    pub plan: Plan,
    /// The least is the best: months to the target, or less than zero for what is gained.
    pub order: f64,
}

impl<'a> Candidate<'a> {
    pub fn new(nation: &'a Nation, plan: Plan, aim: Aim) -> Option<Self> {
        let order = match aim {
            Aim::Target(target) => plan.months_for(target, false)?,
            Aim::Months(months) => -plan.after(months, false),
        };
        Some(Self {
            nation,
            plan,
            order,
        })
    }
}

/// The nations where ONE more control point brings the most now.
fn from_one_point(s: &Snapshot, goal: Goal) -> Option<Value> {
    let adds = |n: &Nation| match goal {
        Goal::Boost => shares::from_one_point(s, n, Pooled::Boost),
        Goal::Money => shares::from_one_point(s, n, Pooled::Funding),
        Goal::Research => shares::research_from_one_point(s, n),
        Goal::Military => None,
    };
    let open = s
        .nations
        .iter()
        .filter(|n| mine(s, n) < n.control_points.len());
    let mut list: Vec<(f64, &Nation)> = open
        .filter_map(|n| Some((adds(n)?, n)))
        .filter(|(adds, _)| *adds > 0.0)
        .collect();
    list.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.name.cmp(&b.1.name)));
    let rows: Vec<Value> = list
        .iter()
        .take(ONE_POINT)
        .map(|(adds, n)| {
            let (now, later) = influence_of_one_point(s, n);
            let mut row = json!({
                "name": n.name,
                "adds_month": match goal {
                    // A point often brings only thousandths of it.
                    Goal::Boost => round4(*adds),
                    Goal::Money | Goal::Research | Goal::Military => round2(*adds),
                },
                "capacity_use": or_not_known(n.control_point_cost),
                "extra_influence_lost_a_month": or_not_known(now),
            });
            if let Some(later) = later {
                row["extra_influence_lost_a_month_once_your_disabled_points_recover"] =
                    or_not_known(later.map(|later| later.point));
            }
            row
        })
        .collect();
    (!rows.is_empty()).then(|| {
        let mut table = in_columns("adds_month, the most first", &rows);
        table["about"] = json!(
            "What ONE more control point there brings now, without investment. `nation_value` has \
             the rest."
        );
        table
    })
}

/// A table with the names of its own columns, so that no value is read under the name of another.
fn in_columns(sorted_by: &str, rows: &[Value]) -> Value {
    let columns = columns(rows);
    let rows: Vec<Value> = rows.iter().map(|row| cells(&columns, row)).collect();
    json!({ "sorted_by": sorted_by, "columns": columns, "nations": rows })
}

/// What a reader compares first.
const FIRST: [&str; 4] = ["name", "months", "adds_month", control_points::EXTRA];

/// The names of all fields in `rows`, those of `FIRST` first.
pub(super) fn columns(rows: &[Value]) -> Vec<String> {
    let fields = rows.iter().filter_map(|row| row.as_object());
    let names: BTreeSet<&String> = fields.flat_map(Map::keys).collect();
    let first = FIRST.iter().map(|name| (*name).to_string());
    let first = first.filter(|name| names.contains(name));
    let rest = names.iter().filter(|name| !FIRST.contains(&name.as_str()));
    first.chain(rest.map(|name| (*name).clone())).collect()
}

/// The values of a row in the order of `columns`. A field that it does not have is null.
pub(super) fn cells(columns: &[String], row: &Value) -> Value {
    let cell = |name: &String| match &row[name.as_str()] {
        // Such as who holds how many points.
        Value::Object(counts) => {
            let counts = counts.iter().map(|(who, count)| format!("{who} {count}"));
            json!(counts.collect::<Vec<_>>().join(", "))
        }
        value => value.clone(),
    };
    columns.iter().map(cell).collect()
}

/// The nations by what they can do.
struct Found<'a> {
    /// Those that can do it, the best first.
    able: Vec<Candidate<'a>>,
    /// Something is not known of these.
    unclear: Vec<&'a Nation>,
    /// How many need longer than `LONGEST`.
    slow: usize,
    /// How many can never do it.
    never: usize,
}

fn find<'a>(s: &'a Snapshot, goal: Goal, aim: Aim, rules: &Priorities) -> Found<'a> {
    let mut found = Found {
        able: Vec::new(),
        unclear: Vec::new(),
        slow: 0,
        never: 0,
    };
    for nation in &s.nations {
        let Ok(plan) = plan(s, nation, goal, Holding::AllOf(nation.id), rules) else {
            found.unclear.push(nation);
            continue;
        };
        match (Candidate::new(nation, plan, aim), aim) {
            // Education could still rise after that.
            (None, _) if goal == Goal::Research => found.slow += 1,
            (None, _) => found.never += 1,
            (Some(c), Aim::Target(_)) if c.order > LONGEST => found.slow += 1,
            (Some(c), Aim::Months(_)) if c.order >= 0.0 => found.never += 1,
            (Some(c), _) => found.able.push(c),
        }
    }
    // Many can give enough at once. Of these, the cheapest is the best.
    let needed = |c: &Candidate| taking(s, c.nation).needed.unwrap_or(f64::INFINITY);
    found.able.sort_by(|a, b| {
        a.order
            .total_cmp(&b.order)
            .then_with(|| needed(a).total_cmp(&needed(b)))
            .then(a.nation.name.cmp(&b.nation.name))
    });
    found
}

fn row(s: &Snapshot, goal: Goal, aim: Aim, c: &Candidate) -> Value {
    let mut row = basics(s, c.nation, goal);
    if goal != Goal::Military {
        row.insert(AT_ONCE.into(), at_once_shown(&c.plan));
    }
    if goal == Goal::Research {
        let now = shares::research(s, c.nation, Holding::AllOf(c.nation.id));
        row.insert(
            "research_month_with_all_points_now".into(),
            or_not_known(now),
        );
    }
    row.extend(result(&c.plan, aim));
    Value::Object(row)
}

/// What the other nations of a group are sorted by, in words. `other_key` is the number.
///
/// The large nations always lead the first rows. These show what the small ones can do.
fn other_order(goal: Goal, aim: Aim) -> &'static str {
    match (goal, aim) {
        (Goal::Military, _) => "armies, the most first",
        (Goal::Research, _) => {
            "research_month_with_all_points_now for each point of capacity_for_all_points, the \
             most first"
        }
        (_, Aim::Target(_)) => {
            "capacity_for_all_points, the least first, of those that need at most 60 months"
        }
        (_, Aim::Months(_)) => {
            "adds_for_you for each point of capacity_for_all_points, the most first"
        }
    }
}

/// The number for `other_order`, the least first. `None`: the nation is not listed.
fn other_key(s: &Snapshot, goal: Goal, aim: Aim, c: &Candidate) -> Option<f64> {
    let cost = c.nation.control_point_cost;
    let capacity = cost
        .map(|cost| cost * c.nation.control_points.len() as f64)
        .filter(|all| *all > 0.0);
    match (goal, aim) {
        (Goal::Military, _) => Some(-(c.nation.armies as f64)),
        (Goal::Research, _) => shares::research(s, c.nation, Holding::AllOf(c.nation.id))
            .zip(capacity)
            .map(|(now, capacity)| -now / capacity),
        (_, Aim::Target(_)) => capacity.filter(|_| c.order <= SOON),
        (_, Aim::Months(_)) => capacity.map(|capacity| c.order / capacity),
    }
}

/// The rows of the nations in one group, and how many they are.
fn group<'a>(
    s: &Snapshot,
    goal: Goal,
    aim: Aim,
    list: &[&'a Candidate<'a>],
    note: Option<&str>,
) -> (Value, usize) {
    let sorted_by = match aim {
        Aim::Target(_) => {
            "months, the fewest first; with equal months, capacity_still_needed, the least first"
        }
        Aim::Months(_) => "adds_for_you, the most first",
    };
    let (top, rest) = list.split_at(list.len().min(ROWS));
    let top: Vec<Value> = top.iter().map(|c| row(s, goal, aim, c)).collect();
    let mut group = json!({ "quickest": in_columns(sorted_by, &top) });
    if let Some(note) = note {
        group["note"] = json!(note);
    }

    let keyed = |c: &&'a Candidate<'a>| Some((other_key(s, goal, aim, c)?, *c));
    let mut others: Vec<(f64, &Candidate)> = rest.iter().filter_map(keyed).collect();
    others.sort_by(|a, b| {
        a.0.total_cmp(&b.0)
            .then(a.1.nation.name.cmp(&b.1.nation.name))
    });
    let others = others.iter().take(OTHERS);
    let others: Vec<Value> = others.map(|(_, c)| row(s, goal, aim, c)).collect();
    if !others.is_empty() {
        group["others"] = in_columns(other_order(goal, aim), &others);
    }
    (group, top.len() + others.len())
}

/// Adds the groups of nations to `answer`, by whether the player has the capacity for them.
/// Returns how many nations they show.
fn add_groups(
    s: &Snapshot,
    goal: Goal,
    aim: Aim,
    able: &[Candidate],
    answer: &mut Map<String, Value>,
) -> usize {
    let of_group = |group: Capacity| -> Vec<&Candidate> {
        let of_group = |c: &&Candidate| taking(s, c.nation).capacity == group;
        able.iter().filter(of_group).collect()
    };
    let fits = of_group(Capacity::Fits);
    let not_known = of_group(Capacity::NotKnown);
    let is_held = |c: &&Candidate| taking(s, c.nation).needed == Some(0.0);
    let any_held = fits.iter().any(is_held);
    let mut fits_note = Vec::new();
    if any_held {
        fits_note.push("Those with `capacity_still_needed` 0 are already the player's.");
    }
    // Of those whose use is not known, one could fit.
    if fits.iter().all(is_held) && not_known.is_empty() {
        fits_note.push(if any_held {
            "No other nation that is known to do it fits within the free capacity."
        } else {
            "No nation that is known to do it fits within the free capacity."
        });
    }
    let fits_note = fits_note.join(" ");
    let fits_note = Some(fits_note.as_str()).filter(|note| !note.is_empty());
    if let Some(note) = fits_note
        && fits.is_empty()
        && !able.is_empty()
    {
        answer.insert("fits_capacity".into(), json!(note));
    }
    let mut shown = 0;
    for (name, list, note) in [
        ("fits_capacity", fits, fits_note),
        (
            "needs_more_capacity",
            of_group(Capacity::Above),
            Some(
                "The player has no free capacity for all points of these: weigh \
                 `extra_influence_lost_a_month` against `influence_income_month` first.",
            ),
        ),
        (
            "capacity_not_known",
            not_known,
            Some("Not known whether the player has the capacity for them."),
        ),
    ] {
        if !list.is_empty() {
            let (group, rows) = group(s, goal, aim, &list, note);
            answer.insert(name.into(), group);
            shown += rows;
        }
    }
    shown
}

/// `not_known` gets what the answer has to say about missing values.
pub(super) fn table(
    s: &Snapshot,
    goal: Goal,
    aim: Aim,
    rules: &Priorities,
    answer: &mut Map<String, Value>,
    not_known: &mut Vec<String>,
) {
    let Found {
        able: list,
        unclear,
        slow,
        never,
    } = find(s, goal, aim, rules);
    let shown = add_groups(s, goal, aim, &list, answer);
    if list.is_empty() {
        // Of a nation that is not known, nothing can be said.
        let none = match slow + never {
            0 => "not known",
            _ if unclear.is_empty() => "None of them can do it.",
            _ => "None of those that are known can do it.",
        };
        answer.insert("nations".into(), json!(none));
    }
    if let Some(points) = from_one_point(s, goal) {
        answer.insert("one_more_point".into(), points);
    }
    let without = list.iter().filter(|c| c.plan.at_once.is_none()).count();
    if without > 0 {
        not_known.push(format!(
            "What taking the points gives at once in {without} of the nations that can do it: counted \
             as nothing, so they can be quicker."
        ));
    }
    let unread = list.iter().map(|c| c.nation);
    let unread = unread.filter(|n| n.priority_progress.is_none()).count();
    if unread > 0 {
        not_known.push(format!(
            "Investment points already gathered in {unread} of the nations that can do it: counted as \
             none, so they can be quicker."
        ));
    }
    if slow + never == 0 && list.is_empty() {
        not_known.push("What this needs or gives, for every nation.".to_string());
        if matches!(goal, Goal::Boost | Goal::Money) {
            not_known.extend(sharing_not_known(s, &unclear));
        }
        return;
    }
    let mut left_out = Vec::new();
    for (count, why) in [
        (
            list.len() - shown,
            "can do it too: pass `nation` for one of them",
        ),
        (slow, "need more than 120 months"),
        (never, "cannot do it"),
        (unclear.len(), "are left out because something is not known"),
    ] {
        if count > 0 {
            left_out.push(format!("{count} {why}"));
        }
    }
    if !left_out.is_empty() {
        let left_out = format!("Nations: {}.", left_out.join("; "));
        answer.insert("left_out".into(), json!(left_out));
    }
    if matches!(goal, Goal::Boost | Goal::Money) {
        not_known.extend(sharing_not_known(s, &unclear));
    }
}

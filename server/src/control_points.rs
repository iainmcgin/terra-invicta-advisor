//! The control point budget: what the player's control points use of their
//! capacity, and what a mission that gains one would add.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

use crate::campaign::player;
use crate::contract::{Nation, Ref, Snapshot};
use crate::mod_version;
use crate::names::fold;
use crate::rounding::round2;

/// Stands where a number is missing. A mod older than these fields omits them, and silence would
/// read as "no problem".
const NOT_KNOWN: &str = "not known: ask the player";

/// The one name for what something costs in Influence a month on top of today's loss. What is
/// lost in all is `total_influence_lost_a_month_...`.
pub(crate) const EXTRA: &str = "extra_influence_lost_a_month";

/// What a mission does to the budget beyond the numbers for each target.
/// `TIMissionEffect_Coup.ApplyEffect` passes 1 point, or 2 for a critical success,
/// but first `TINationState.GrantControlPointsToUnrestingFactions` gives others.
/// `TIMissionEffect_IncreaseUnrest.ApplyEffect` can cause a revolution or a
/// secession, and both call it too.
pub(crate) fn note(mission: &str) -> Option<&'static str> {
    match mission {
        "Coup" => Some(
            "A successful Coup gives one control point, and a critical success two. If your \
             faction caused the most unrest there, it can give more, up to every point there.",
        ),
        "Unrest" => Some(
            "This can cause a revolution or a secession, which gives control points to the \
             faction that caused the most unrest there. If that is yours, they use capacity.",
        ),
        _ => None,
    }
}

/// Capacity, use and what is free, with what the player pays above capacity.
pub(crate) fn budget(s: &Snapshot) -> Value {
    let (capacity, used) = capacity_and_use(s);
    let mut budget = json!({
        "capacity": or_not_known(capacity),
        "use": or_not_known(used),
        "free": or_not_known(capacity.zip(used).map(|(capacity, used)| capacity - used)),
    });
    if let Some(lost) = loss(used, capacity) {
        budget["total_influence_lost_a_month_already_in_income"] = lost;
    }
    if capacity.is_none()
        && used.is_none()
        && !listed_as_unknown(s)
        && let Some(why) = mod_version::why_missing(s)
    {
        budget["why_not_known"] = json!(why);
    }
    let disabled = disabled(s);
    if disabled.points > 0 {
        budget["disabled_points"] = json!(disabled.points);
        let later = used.zip(disabled.cost).map(|(used, cost)| used + cost);
        budget["use_after_disabled_points_recover"] = or_not_known(later);
        if let Some(lost) = loss(later, capacity) {
            budget["total_influence_lost_a_month_when_they_recover"] = lost;
        }
    }
    budget
}

/// Whether the file itself says that it lacks these numbers. An older mod does not.
fn listed_as_unknown(s: &Snapshot) -> bool {
    let me = player(s);
    me.is_some_and(|f| f.unknown.iter().any(|u| u.starts_with("control_point_")))
}

/// What one more control point in `nation` uses.
pub(crate) fn cost(nation: &Nation) -> Value {
    or_not_known(nation.control_point_cost)
}

/// Whether a success gives the player's faction a control point: the missions
/// whose effect calls `TINationState.ChangeControlPointOwner` for the councilor's
/// own faction.
pub(crate) fn gains_a_point(mission: &str) -> bool {
    matches!(
        mission,
        "GainInfluence" | "Purge" | "Coup" | "DominateNation"
    )
}

/// The fields that say what success of `mission` against `target` does to the
/// budget. `None` for a mission that does not gain a control point.
pub(crate) fn after_success(
    s: &Snapshot,
    mission: &str,
    target: &Ref,
) -> Option<Map<String, Value>> {
    if !gains_a_point(mission) {
        return None;
    }
    let nation = nation_of(s, mission, target);
    let cost = nation.and_then(|n| n.control_point_cost);
    let (capacity, used) = capacity_and_use(s);
    // Only a Coup can be aimed at a nation where nothing is left to gain.
    let open = nation.map_or(1, |n| {
        n.control_points.iter().filter(|p| !is_mine(s, p)).count()
    });
    let after = |points: usize| {
        used.zip(cost)
            .map(|(used, cost)| used + cost * points.min(open) as f64)
    };

    let mut fields = Map::new();
    fields.insert("control_point_cost".into(), or_not_known(cost));
    fields.insert(
        "control_point_use_after_success".into(),
        or_not_known(after(1)),
    );
    // Not known is said once, and what costs nothing has no number.
    let Some((capacity, used)) = capacity.zip(used).filter(|_| cost.is_some()) else {
        fields.insert(EXTRA.into(), json!(NOT_KNOWN));
        return Some(fields);
    };
    let lost = |used: f64| influence_a_month(used, capacity);
    // On top of what is lost without this mission.
    let extra = after(1).map_or(0.0, |after| lost(after) - lost(used));
    if extra > 0.0 {
        fields.insert(EXTRA.into(), or_not_known(Some(extra)));
    }
    // A Coup can end with every point there: see `note`.
    let points = if mission == "Coup" { open } else { 1 };
    let recover = disabled(s).cost;
    let most = after(points).zip(recover).map(|(used, more)| used + more);
    // Those points come back without this mission too.
    let extra_at_most = most
        .zip(recover)
        .map(|(most, recover)| lost(most) - lost(used + recover));
    if extra_at_most.is_none_or(|at_most| at_most > extra) {
        let at_most = extra_at_most.map_or(json!(NOT_KNOWN), |x| or_not_known(Some(x)));
        fields.insert(format!("{EXTRA}_at_most"), at_most);
        fields.insert("control_point_use_at_most".into(), or_not_known(most));
    }
    if mission == "Coup" {
        let critical = or_not_known(after(2));
        fields.insert("control_point_use_after_critical_success".into(), critical);
    }
    Some(fields)
}

/// `after_success` in short: ", uses 18.2 capacity and 3.1 extra Influence a month". Empty for a
/// mission that does not gain a point, or if the cost is not known.
pub(crate) fn in_words(s: &Snapshot, mission: &str, target: &Ref) -> String {
    let nation = nation_of(s, mission, target).filter(|_| gains_a_point(mission));
    let Some(cost) = nation.and_then(|n| n.control_point_cost) else {
        return String::new();
    };
    let lost = extra_influence(s, cost).filter(|lost| *lost > 0.0);
    let lost = lost.map(|lost| format!(" and {lost:.1} extra Influence a month"));
    format!(", uses {cost:.1} capacity{}", lost.unwrap_or_default())
}

/// How a plan stands to the capacity if all its missions succeed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Standing {
    Fits,
    /// Only on critical successes, after unrest, or when disabled points recover.
    MayExceed,
    Exceeds,
    NotKnown,
}

/// How the missions of a plan can end: an index into `Gain::points`.
#[derive(Clone, Copy)]
enum Outcome {
    Success,
    CriticalSuccess,
    /// As in `note`.
    AtMost,
}

/// The points that a plan gains in one nation.
struct Gain<'a> {
    nation: &'a Nation,
    points: [usize; 3],
}

/// The points that a plan gains.
struct Gains<'a> {
    nations: BTreeMap<i64, Gain<'a>>,
    /// Where a point is gained, but what it uses is not known.
    without_cost: BTreeSet<&'a str>,
    has_coup: bool,
}

impl<'a> Gains<'a> {
    fn new(s: &'a Snapshot, missions: &[(&str, &'a Ref)]) -> Self {
        let mut gains = Self {
            nations: BTreeMap::new(),
            without_cost: BTreeSet::new(),
            has_coup: false,
        };
        let gaining = |(mission, target): &&(&str, &Ref)| {
            gains_a_point(mission) && !already_mine(s, mission, target)
        };
        for (mission, target) in missions.iter().filter(gaining) {
            let is_coup = *mission == "Coup";
            gains.has_coup |= is_coup;
            let Some(nation) = nation_of(s, mission, target) else {
                gains.without_cost.insert(&target.name);
                continue;
            };
            if nation.control_point_cost.is_none() {
                gains.without_cost.insert(&nation.name);
                continue;
            }
            let gain = gains.nations.entry(nation.id).or_insert(Gain {
                nation,
                points: [0; 3],
            });
            let open = nation.control_points.iter().filter(|p| !is_mine(s, p));
            let open = open.count();
            let more = if is_coup { [1, 2, open] } else { [1; 3] };
            for (points, more) in gain.points.iter_mut().zip(more) {
                // Missions in one nation cannot gain more than the player lacks there.
                *points = (*points + more).min(open);
            }
        }
        gains
    }

    /// Whether what each gained point uses is known.
    fn all_known(&self) -> bool {
        self.without_cost.is_empty()
    }

    /// The capacity that the points use, of those where it is known.
    fn uses(&self, outcome: Outcome) -> f64 {
        let costs = self.nations.values().map(|gain| {
            let cost = gain.nation.control_point_cost.unwrap_or(0.0);
            cost * gain.points[outcome as usize] as f64
        });
        costs.sum()
    }
}

/// What the missions of a plan do to the budget together, if all succeed. Each
/// is a mission's dataName and its target.
///
/// The warning is for `check_plan`. Elsewhere `in_numbers` takes it away.
pub(crate) fn after_all(s: &Snapshot, missions: &[(&str, &Ref)]) -> (Standing, Map<String, Value>) {
    let gains = Gains::new(s, missions);
    let (capacity, used) = capacity_and_use(s);
    let disabled = disabled(s);
    let after = |outcome| {
        used.filter(|_| gains.all_known())
            .map(|used| used + gains.uses(outcome))
    };

    // A number that is missing is left out here and named in the warning, so that
    // a plan says it once.
    let mut fields = Map::new();
    let mut put = |field: &str, value: Option<f64>| {
        if value.is_some() {
            fields.insert(field.into(), or_not_known(value));
        }
    };
    let success = after(Outcome::Success);
    put("capacity", capacity);
    put("use_now", used);
    put("use_after_success", success);
    let with_disabled = |used: Option<f64>| used.zip(disabled.cost).map(|(used, more)| used + more);
    if disabled.points > 0 {
        put("use_after_disabled_points_recover", with_disabled(success));
    }
    if gains.has_coup || disabled.points > 0 {
        let most = with_disabled(after(Outcome::AtMost));
        put("use_at_most", most.filter(|_| most > success));
    }
    if gains.has_coup {
        let critical = after(Outcome::CriticalSuccess);
        put("use_after_critical_success", critical);
    }
    if disabled.points > 0 {
        fields.insert("disabled_points".into(), json!(disabled.points));
    }
    for outcome in ["now", "after_success", "at_most"] {
        let used = fields
            .get(&format!("use_{outcome}"))
            .and_then(Value::as_f64);
        if let Some(lost) = loss(used, capacity) {
            fields.insert(format!("total_influence_lost_a_month_{outcome}"), lost);
        }
    }
    if !fields.contains_key("total_influence_lost_a_month_at_most") {
        fields.remove("use_at_most");
    }
    if let Some(((capacity, used), after)) = capacity.zip(used).zip(success) {
        let extra = influence_a_month(after, capacity) - influence_a_month(used, capacity);
        if extra > 0.0 {
            fields.insert(EXTRA.into(), or_not_known(Some(extra)));
        }
    }

    let missing = missing_numbers(capacity, used, &gains, &disabled);
    let mut text = Vec::new();
    if !missing.is_empty() {
        text.push(format!(
            "Some numbers are {NOT_KNOWN} for {}.",
            missing.join("; ")
        ));
    }
    let standing = if let Some((capacity, used)) = capacity.zip(used) {
        let (standing, more) = standing_with_reasons(capacity, used, &gains, &disabled);
        text.extend(more);
        standing
    } else {
        let gains_nothing = gains.nations.is_empty() && gains.all_known();
        text.push(if gains_nothing {
            "No mission of this plan gains a control point by its success alone.".into()
        } else {
            DOUBT.to_string()
        });
        Standing::NotKnown
    };
    if !text.is_empty() {
        fields.insert("control_point_warning".into(), json!(text.join(" ")));
    }
    (standing, fields)
}

const DOUBT: &str = "So it is not known whether this plan fits the capacity.";

fn missing_numbers(
    capacity: Option<f64>,
    used: Option<f64>,
    gains: &Gains,
    disabled: &Disabled,
) -> Vec<String> {
    let mut missing = Vec::new();
    if capacity.is_none() {
        missing.push("the control point capacity".to_string());
    }
    if used.is_none() {
        missing.push("the control point use".to_string());
    }
    if !gains.all_known() {
        let places: Vec<&str> = gains.without_cost.iter().copied().collect();
        missing.push(format!(
            "what a control point uses in {}",
            places.join(", ")
        ));
    }
    if !disabled.without_cost.is_empty() {
        missing.push(format!(
            "what your disabled control points use when they recover in {}",
            disabled.without_cost.join(", ")
        ));
    }
    missing
}

/// How the plan stands to a capacity that is known, and what to say about it.
fn standing_with_reasons(
    capacity: f64,
    used: f64,
    gains: &Gains,
    disabled: &Disabled,
) -> (Standing, Vec<String>) {
    let all_known = gains.all_known();
    let mut outcomes = vec![("", used + gains.uses(Outcome::Success))];
    if gains.has_coup {
        outcomes.push((
            "On critical success: ",
            used + gains.uses(Outcome::CriticalSuccess),
        ));
        outcomes.push((
            "If your faction caused the most unrest where a Coup succeeds, up to: ",
            used + gains.uses(Outcome::AtMost),
        ));
    }
    let exceeds = outcomes[0].1 > capacity;
    let mut text = Vec::new();
    if !all_known && !exceeds {
        text.push(DOUBT.to_string());
    }
    let now = above_in(&outcomes, 0.0, capacity);
    let later = disabled
        .cost
        .and_then(|cost| above_in(&outcomes, cost, capacity));
    let may_exceed = now.is_some() || later.is_some() || disabled.cost.is_none();
    if let Some(now) = now {
        let but = if all_known && disabled.without_cost.is_empty() {
            ""
        } else {
            "Even without that: "
        };
        text.push(format!("{but}{now}"));
    } else if let Some(later) = later {
        text.push(if all_known {
            format!("It fits now, but not when your disabled control points recover. Then: {later}")
        } else {
            format!("Even without that, when your disabled control points recover: {later}")
        });
    } else if all_known && disabled.cost.is_none() {
        text.push("It fits now, but it may not when your disabled control points recover.".into());
    }
    let standing = match (exceeds, all_known) {
        (true, _) => Standing::Exceeds,
        (false, false) => Standing::NotKnown,
        (false, true) if may_exceed => Standing::MayExceed,
        (false, true) => Standing::Fits,
    };
    (standing, text)
}

/// Without the warning, if it only repeats the numbers. One about missing numbers stays.
pub(crate) fn in_numbers(mut fields: Map<String, Value>) -> Map<String, Value> {
    let warning = fields.get("control_point_warning").and_then(Value::as_str);
    if warning.is_some_and(|text| !text.contains(NOT_KNOWN)) {
        fields.remove("control_point_warning");
    }
    fields
}

/// The first outcome that is above capacity with `more` added, and the worst one
/// if it is worse still.
fn above_in(outcomes: &[(&str, f64)], more: f64, capacity: f64) -> Option<String> {
    let mut over = outcomes.iter().filter(|(_, used)| used + more > capacity);
    let text = |(when, used): &(&str, f64)| format!("{when}{}", above(used + more, capacity));
    let first = over.next()?;
    Some(match over.next_back() {
        Some(worst) if worst.1 > first.1 => format!("{} {}", text(first), text(worst)),
        _ => text(first),
    })
}

/// The Influence that the use above capacity costs a month.
/// `TIFactionState.GetAnnualControlPointMaintenanceCost` is the square of the excess.
pub(crate) fn influence_a_month(used: f64, capacity: f64) -> f64 {
    (used - capacity).max(0.0).powi(2) / 12.0
}

/// The Influence that using `more` capacity costs a month on top of today's loss, which is in the
/// income already. `None`: not known.
pub(crate) fn extra_influence(s: &Snapshot, more: f64) -> Option<f64> {
    let (capacity, used) = capacity_and_use(s);
    let (capacity, used) = capacity.zip(used)?;
    Some(influence_a_month(used + more, capacity) - influence_a_month(used, capacity))
}

/// `None` if nothing is lost, or it is not known.
fn loss(used: Option<f64>, capacity: Option<f64>) -> Option<Value> {
    let lost = influence_a_month(used?, capacity?);
    (lost > 0.0).then(|| or_not_known(Some(lost)))
}

fn above(used: f64, capacity: f64) -> String {
    format!(
        "Above control point capacity: use {used:.2} of {capacity:.2}. The excess costs {:.1} \
         Influence a month in all, and makes rivals' Purge and Crackdown against you easier.",
        influence_a_month(used, capacity)
    )
}

/// Whether a Purge is against a point that is the player's already, so that it cannot gain one.
/// A Purge that has succeeded stays in the snapshot for a while.
pub(crate) fn already_mine(s: &Snapshot, mission: &str, target: &Ref) -> bool {
    let kind = |name: &str| fold(name).replace(' ', "");
    let named = target.name.rsplit_once(" (");
    let named = named.and_then(|(_, rest)| rest.strip_suffix(')'));
    let (Some(nation), Some(named)) = (nation_of(s, mission, target), named) else {
        return false;
    };
    let of_kind = nation
        .control_points
        .iter()
        .filter(|p| kind(&p.type_) == kind(named) || (p.executive && kind(named) == "executive"));
    let mut of_kind = of_kind.peekable();
    mission == "Purge" && of_kind.peek().is_some() && of_kind.all(|p| is_mine(s, p))
}

/// The nation a mission's target is in. The target of a Purge is a control point, such as
/// "Vietnam (Security Apparatus)", with an id that no snapshot record has.
fn nation_of<'a>(s: &'a Snapshot, mission: &str, target: &Ref) -> Option<&'a Nation> {
    if mission != "Purge" {
        return s.nations.iter().find(|n| n.id == target.id);
    }
    let (name, _) = target.name.rsplit_once(" (")?;
    let mut named = s.nations.iter().filter(|n| n.name == name);
    let nation = named.next()?;
    named.next().is_none().then_some(nation)
}

fn capacity_and_use(s: &Snapshot) -> (Option<f64>, Option<f64>) {
    let me = player(s);
    (
        me.and_then(|f| f.control_point_capacity),
        me.and_then(|f| f.control_point_use),
    )
}

/// The player's control points that are disabled, and use capacity again when they recover.
struct Disabled<'a> {
    points: usize,
    /// What they use after they recover, if known for all of them.
    cost: Option<f64>,
    /// The nations where it is not known.
    without_cost: Vec<&'a str>,
}

/// What the player's disabled points use after they recover. `None`: not known.
pub(crate) fn use_of_disabled(s: &Snapshot) -> Option<f64> {
    disabled(s).cost
}

fn disabled(s: &Snapshot) -> Disabled<'_> {
    let mut disabled = Disabled {
        points: 0,
        cost: Some(0.0),
        without_cost: Vec::new(),
    };
    for nation in &s.nations {
        let points = nation
            .control_points
            .iter()
            .filter(|p| p.benefits_disabled && is_mine(s, p))
            .count();
        if points > 0 {
            disabled.points += points;
            if nation.control_point_cost.is_none() {
                disabled.without_cost.push(&nation.name);
            }
            disabled.cost = disabled
                .cost
                .zip(nation.control_point_cost)
                .map(|(sum, cost)| sum + cost * points as f64);
        }
    }
    disabled
}

pub(crate) fn is_mine(s: &Snapshot, point: &crate::contract::ControlPoint) -> bool {
    point
        .faction
        .as_ref()
        .is_some_and(|f| f.id == s.player_faction.id)
}

fn or_not_known(value: Option<f64>) -> Value {
    value.map_or_else(|| json!(NOT_KNOWN), |value| json!(round2(value)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = include_str!("../../contract/samples/snapshot.json");

    /// The sample, in which the player holds 2 of the 3 points of South Korea.
    fn sample() -> Value {
        serde_json::from_str(SAMPLE).expect("the sample is JSON")
    }

    fn with_budget(capacity: f64, used: f64) -> Value {
        let mut v = sample();
        v["factions"][0]["control_point_capacity"] = json!(capacity);
        v["factions"][0]["control_point_use"] = json!(used);
        v
    }

    /// As a mod writes it that does not know the new fields.
    fn old() -> Value {
        let mut v = sample();
        for faction in v["factions"].as_array_mut().expect("factions") {
            let faction = faction.as_object_mut().expect("a faction");
            faction.remove("control_point_capacity");
            faction.remove("control_point_use");
        }
        for nation in v["nations"].as_array_mut().expect("nations") {
            let nation = nation.as_object_mut().expect("a nation");
            nation.remove("control_point_cost");
        }
        v
    }

    fn snapshot(value: Value) -> Snapshot {
        serde_json::from_value(value).expect("a snapshot")
    }

    fn target(id: i64, name: &str) -> Ref {
        Ref {
            id,
            name: name.to_string(),
        }
    }

    fn effect(v: Value, mission: &str, id: i64, name: &str) -> Value {
        let fields = after_success(&snapshot(v), mission, &target(id, name));
        Value::Object(fields.expect("a mission that gains a point"))
    }

    #[test]
    fn the_budget_says_what_is_free() {
        assert_eq!(
            budget(&snapshot(sample())),
            json!({"capacity": 148.0, "use": 36.46, "free": 111.54})
        );
    }

    #[test]
    fn above_capacity_the_budget_has_a_twelfth_of_the_square_of_the_excess() {
        assert_eq!(
            budget(&snapshot(with_budget(100.0, 106.0))),
            json!({"capacity": 100.0, "use": 106.0, "free": -6.0,
                "total_influence_lost_a_month_already_in_income": 3.0})
        );
    }

    #[test]
    fn numbers_that_the_mod_could_not_read_are_not_blamed_on_its_age() {
        let mut v = sample();
        for field in ["control_point_capacity", "control_point_use"] {
            v["factions"][0][field] = Value::Null;
        }
        v["factions"][0]["unknown"] = json!(["control_point_capacity", "control_point_use"]);
        let budget = budget(&snapshot(v));
        assert_eq!(budget["capacity"], NOT_KNOWN);
        assert_eq!(budget.get("why_not_known"), None);
    }

    #[test]
    fn at_capacity_nothing_is_paid() {
        assert_eq!(
            budget(&snapshot(with_budget(100.0, 100.0))),
            json!({"capacity": 100.0, "use": 100.0, "free": 0.0})
        );
    }

    #[test]
    fn a_file_of_an_older_mod_gives_not_known_everywhere() {
        let mut v = old();
        v["nations"][1]["control_points"][0]["benefits_disabled"] = json!(true);
        v["mod_version"] = json!(mod_version::OLD);
        let budget_of = |v: &Value| budget(&snapshot(v.clone()));
        let budget = budget_of(&v);
        for field in [
            "capacity",
            "use",
            "free",
            "use_after_disabled_points_recover",
        ] {
            assert_eq!(budget[field], NOT_KNOWN, "{field}");
        }
        assert_eq!(budget.get("why_not_known"), None, "`mod_warning` says it");
        let mut unreadable = v.clone();
        unreadable["mod_version"] = json!(mod_version::UNREADABLE);
        assert!(budget_of(&unreadable)["why_not_known"].is_string());
        assert_eq!(cost(&snapshot(v.clone()).nations[0]), NOT_KNOWN);
        let effect = effect(v, "GainInfluence", 5001, "São Tomé and Príncipe");
        assert_eq!(effect["control_point_cost"], NOT_KNOWN);
        assert_eq!(effect["control_point_use_after_success"], NOT_KNOWN);
        assert_eq!(effect["extra_influence_lost_a_month"], NOT_KNOWN);
    }

    #[test]
    fn disabled_points_of_the_player_are_announced_with_their_later_use() {
        let mut v = sample();
        v["nations"][1]["control_points"][0]["benefits_disabled"] = json!(true);
        // Another faction's, which costs the player nothing.
        v["nations"][2]["control_points"][0]["benefits_disabled"] = json!(true);
        let budget = budget(&snapshot(v));
        assert_eq!(budget["disabled_points"], 1);
        assert_eq!(budget["use_after_disabled_points_recover"], 54.69);
    }

    #[test]
    fn a_point_that_fits_has_its_use_and_no_warning() {
        assert_eq!(
            effect(sample(), "GainInfluence", 5002, "South Korea"),
            json!({"control_point_cost": 18.23, "control_point_use_after_success": 54.69})
        );
    }

    #[test]
    fn a_point_that_does_not_fit_has_the_influence_it_loses() {
        let effect = effect(
            with_budget(50.0, 36.77),
            "GainInfluence",
            5002,
            "South Korea",
        );
        assert_eq!(effect["control_point_use_after_success"], 55.0);
        // 5 squared, a twelfth of it a month.
        assert_eq!(effect["extra_influence_lost_a_month"], 2.08);
        assert_eq!(effect.get("extra_influence_lost_a_month_at_most"), None);
    }

    #[test]
    fn a_point_that_fits_only_until_disabled_ones_recover_has_the_later_numbers() {
        let mut v = with_budget(60.0, 18.23);
        v["nations"][1]["control_points"][0]["benefits_disabled"] = json!(true);
        let fits = effect(v.clone(), "GainInfluence", 5002, "South Korea");
        assert_eq!(
            fits.get("extra_influence_lost_a_month_at_most"),
            None,
            "{fits}"
        );
        v["factions"][0]["control_point_capacity"] = json!(50.0);
        let later = effect(v.clone(), "GainInfluence", 5002, "South Korea");
        assert_eq!(later.get("extra_influence_lost_a_month"), None);
        assert_eq!(later["control_point_use_at_most"], 54.69);
        assert_eq!(later["extra_influence_lost_a_month_at_most"], 1.83);
        v["nations"][1]["control_point_cost"] = Value::Null;
        let doubt = effect(v, "GainInfluence", 5001, "São Tomé and Príncipe");
        assert_eq!(doubt["extra_influence_lost_a_month_at_most"], NOT_KNOWN);
    }

    #[test]
    fn a_purge_finds_the_nation_in_the_name_of_the_control_point() {
        let effect = effect(sample(), "Purge", 9901, "North Korea (Security Apparatus)");
        assert_eq!(effect["control_point_cost"], 4.57);
        assert_eq!(effect["control_point_use_after_success"], 41.03);
    }

    #[test]
    fn a_target_in_no_single_known_nation_is_not_known_rather_than_silent() {
        let mut twins = sample();
        twins["nations"][1]["name"] = json!("North Korea");
        for (v, name) in [
            (sample(), "Atlantis (Mass Media)"),
            (sample(), "Atlantis"),
            (twins, "North Korea (Mass Media)"),
        ] {
            let effect = effect(v, "Purge", 9901, name);
            assert_eq!(effect["control_point_cost"], NOT_KNOWN, "{name}");
            assert_eq!(effect["extra_influence_lost_a_month"], NOT_KNOWN);
        }
    }

    #[test]
    fn a_coup_counts_a_second_point_on_a_critical_success() {
        let mut v = with_budget(60.0, 36.46);
        v["nations"][1]["control_points"][1]["faction"] = json!(null);
        let effect = effect(v, "Coup", 5002, "South Korea");
        assert_eq!(effect["control_point_use_after_success"], 54.69);
        assert_eq!(effect["control_point_use_after_critical_success"], 72.92);
        assert_eq!(effect.get("extra_influence_lost_a_month"), None);
        assert_eq!(effect["extra_influence_lost_a_month_at_most"], 13.91);
    }

    #[test]
    fn a_coup_that_fits_warns_if_every_point_there_would_not() {
        let mut v = with_budget(205.9, 100.0);
        let rival = json!({"id": 4002, "name": "Humanity First"});
        let mut point = v["nations"][1]["control_points"][0].clone();
        point["faction"] = rival;
        v["nations"][1]["name"] = json!("China");
        v["nations"][1]["control_point_cost"] = json!(42.36);
        v["nations"][1]["control_points"] = json!(vec![point; 6]);
        let effect = effect(v, "Coup", 5002, "China");
        assert_eq!(effect["control_point_use_after_critical_success"], 184.72);
        assert_eq!(effect["control_point_use_at_most"], 354.16);
        assert_eq!(effect["extra_influence_lost_a_month_at_most"], 1831.75);
    }

    #[test]
    fn increase_unrest_has_a_note_but_no_cost_for_each_target() {
        assert!(note("Unrest").is_some_and(|note| note.contains("revolution")));
        assert!(!gains_a_point("Unrest"));
        assert_eq!(note("GainInfluence"), None);
    }

    #[test]
    fn a_coup_gains_no_more_points_than_the_player_lacks_there() {
        let effect = effect(sample(), "Coup", 5002, "South Korea");
        assert_eq!(effect["control_point_use_after_critical_success"], 54.69);
    }

    #[test]
    fn a_mission_that_gains_no_point_has_no_budget_fields() {
        for mission in ["Advise", "Crackdown", "AssumeControl"] {
            let fields = after_success(&snapshot(sample()), mission, &target(5002, "South Korea"));
            assert!(fields.is_none(), "{mission}");
        }
    }
}

//! The answer to a question about mission odds, built from the odds file.

mod overview;

use std::slice;

use serde_json::{Map, Value, json};

use crate::campaign::{player, resolve};
use crate::contract::{Entry, NotComputed, NotComputedSpendLevel, Odds, Ref, Snapshot};
use crate::control_points;
use crate::missions::{Member, NameOrId, Wanted, resolve_want, team};
use crate::names::{Match, find, fold};
use crate::no_odds::{self, Lookup};
use crate::steps;
use crate::target;
use crate::unidentified::{self, Other};

pub(crate) const DIFFERENT_SESSION: &str = "Mission odds are from a different campaign load. New odds come in a mission phase, \
     possibly the next one.";

/// Why the mod's `skipped_missions` have no odds, and where to get them.
pub(crate) const NOT_EVALUATED: &str = "The advisor does not evaluate this mission. Listing its targets \
    could draw from the game's random numbers, so the mod leaves it alone. Check it on the \
    mission screen.";

/// Why odds are usually missing. A `not_computed` row has no reason, and can
/// come from other causes too, so the text must leave the cause open.
pub(crate) const WHY_NO_ODDS: &str = "usually because the sweep ran out of evaluations, or because the game \
    changed or a value could not be read while they were computed. The mission screen shows the \
    chance.";

/// How many targets each ranking shows.
const RANKED: usize = 10;

/// The odds of one of the player's councilors succeeding at a mission: those
/// against `target`, or else those with the highest chance.
pub fn evaluate_mission(
    s: &Snapshot,
    o: &Odds,
    councilor: Option<&str>,
    mission: Option<&str>,
    target: Option<&str>,
    lookup: Lookup,
) -> Result<Value, String> {
    if o.session != s.session {
        return Err(DIFFERENT_SESSION.to_string());
    }
    match (councilor, mission, target) {
        (Some(councilor), Some(mission), _) => by_target(s, o, councilor, mission, target, lookup),
        (None, Some(mission), Some(target)) => by_councilor(s, o, mission, target, lookup),
        (None, Some(mission), None) => overview::of_mission(s, o, mission, lookup),
        (Some(councilor), None, None) => overview::of_councilor(s, o, councilor),
        (_, None, _) => Err(overview::choices(s, o)),
    }
}

/// The odds of one councilor at one mission: against `target`, or against those with the highest
/// chance.
fn by_target(
    s: &Snapshot,
    o: &Odds,
    councilor: &str,
    mission: &str,
    target: Option<&str>,
    lookup: Lookup,
) -> Result<Value, String> {
    let councilor = find_councilor(s, councilor)?;
    let Mission {
        data_name: mission,
        name: mission_name,
        coverage,
    } = find_mission(s, o, &councilor, mission, lookup)
        .map_err(|message| explain_no_site(s, o, mission, message))?;

    let mut answer = json!({
        "councilor": councilor,
        "mission": mission,
        "mission_name": mission_name,
    });
    about_the_odds(&mut answer, s, o);
    if let Some(note) = coverage.why_no_odds() {
        answer["evaluated"] = json!(false);
        answer["note"] = json!(note);
        return Ok(answer);
    }

    let entries: Vec<&Entry> = o
        .entries
        .iter()
        .filter(|e| e.councilor.id == councilor.id && e.mission == mission)
        .collect();
    // Cost and certainty belong to the mission, so any entry tells them. A
    // mission with `Coverage::Odds` has at least one.
    let Some(first) = entries.first() else {
        return Err(format!("There are no odds for {mission}."));
    };
    about_the_cost(&mut answer, first);

    let missing: Vec<&NotComputed> = o
        .not_computed
        .iter()
        .filter(|n| n.councilor.id == councilor.id && n.mission == mission)
        .collect();
    about_control_points(&mut answer, s, &mission);
    if !missing.is_empty() {
        answer["not_computed"] = missing
            .iter()
            .map(|n| {
                json!({
                    "spend_level": n.spend_level,
                    "targets_missing": n.targets_missing,
                })
            })
            .collect();
    }

    if let Some(query) = target {
        // Only a sweep that skipped something here can have missed a target.
        let may_be_uncomputed = !o.errors.is_empty() || (!o.complete && !missing.is_empty());
        let entry = find_target(
            s,
            o,
            may_be_uncomputed,
            &entries,
            &mission_name,
            &councilor.name,
            query,
        )?;
        add_target(&mut answer, entry);
        answer = with_control_points(s, o, &mission, &entry.target, answer);
    } else if first.certain {
        let targets = entries.iter().map(|e| &e.target).collect();
        certain_targets(s, targets, &mut answer, |target| {
            with_control_points(s, o, &mission, target, json!(target))
        });
    } else {
        add_rankings(s, o, &mission, &entries, &missing, &mut answer);
    }
    Ok(answer)
}

/// Adds one target, with its chances at every spend unless the mission always succeeds.
fn add_target(answer: &mut Value, entry: &Entry) {
    answer["target"] = json!(entry.target);
    if !entry.certain {
        answer["chances"] = json!(entry.chances);
        if steps::above_stock(entry).is_some() {
            answer["above_stock"] = json!(ABOVE_STOCK);
        }
    }
}

/// `row` with what success against `target` does to the control point budget, and the number of a
/// target that is not identified.
fn with_control_points(
    s: &Snapshot,
    o: &Odds,
    mission: &str,
    target: &Ref,
    mut row: Value,
) -> Value {
    let fields = control_points::after_success(s, mission, target);
    if let Some((row, fields)) = row.as_object_mut().zip(fields) {
        row.extend(fields);
    }
    unidentified(&mut row, s, o, target);
    row
}

/// Adds the targets with the highest chance: without a spend, and at the largest one.
fn add_rankings(
    s: &Snapshot,
    o: &Odds,
    mission: &str,
    entries: &[&Entry],
    missing: &[&NotComputed],
    answer: &mut Value,
) {
    // One number for each target: what a success costs, or what it can cost at most if that
    // is the first that is above capacity. A Coup has both, since it can bring many points.
    let finish = |target: &Ref, row: Value| {
        let mut row = with_control_points(s, o, mission, target, row);
        if let Some(fields) = row.as_object_mut() {
            let lost = fields.contains_key(control_points::EXTRA);
            fields.retain(|name, _| {
                !name.starts_with("control_point_use")
                    && !(lost
                        && mission != "Coup"
                        && name == "extra_influence_lost_a_month_at_most")
            });
        }
        row
    };
    // A failed read can drop a target without leaving a row.
    let complete_at = |level| o.errors.is_empty() && missing.iter().all(|n| n.spend_level != level);
    answer["zero_spend"] = ranking(
        complete_at(NotComputedSpendLevel::Zero),
        entries.iter().filter_map(|e| {
            let at_zero = e.chances.iter().find(|c| c.spend == 0.0)?;
            Some((&e.target, at_zero.spend, at_zero.chance))
        }),
        |target| is_own(s, target),
        finish,
    );
    // The largest computed spend, which in an incomplete sweep can be
    // below the maximum. Each row states it.
    answer["max_spend"] = ranking(
        complete_at(NotComputedSpendLevel::Max),
        entries.iter().filter_map(|e| {
            let at_most = steps::payable(e).next_back()?;
            Some((&e.target, at_most.spend, at_most.chance))
        }),
        |target| is_own(s, target),
        finish,
    );
    if answer["max_spend"] == answer["zero_spend"] {
        answer["max_spend"] = json!("The same as `zero_spend`.");
    }
}

/// Whether the target is one of the player's councilors.
fn is_own(s: &Snapshot, target: &Ref) -> bool {
    s.councilors.iter().any(|c| c.is_mine && c.id == target.id)
}

/// The targets of a mission that always succeeds, those in the player's nations first. One such as
/// Surveil Location has every region of the world.
fn certain_targets(
    s: &Snapshot,
    mut targets: Vec<&Ref>,
    answer: &mut Value,
    row: impl Fn(&Ref) -> Value,
) {
    let held = s.nations.iter();
    let held = held.filter(|n| {
        n.control_points
            .iter()
            .any(|p| control_points::is_mine(s, p))
    });
    let held: Vec<(i64, String)> = held.map(|n| (n.id, format!(", {}", n.name))).collect();
    let elsewhere = |target: &Ref| {
        let is_in = |(id, name): &(i64, String)| *id == target.id || target.name.ends_with(name);
        !held.iter().any(is_in)
    };
    targets.sort_by_cached_key(|t| (elsewhere(t), t.name.clone(), t.id));
    if targets.len() > RANKED {
        answer["targets_in_all"] = json!(targets.len());
        answer["left_out"] = json!(format!(
            "{} targets. Those in your nations come first. Pass `target` for any other.",
            targets.len() - RANKED
        ));
    }
    answer["targets"] = targets.into_iter().take(RANKED).map(row).collect();
}

/// So that nobody proposes a spend that cannot be paid.
const ABOVE_STOCK: &str = "The next step of the slider, which you cannot pay now.";

/// The chances of every councilor who has the mission against one target, at the same spends.
fn by_councilor(
    s: &Snapshot,
    o: &Odds,
    mission: &str,
    target: &str,
    lookup: Lookup,
) -> Result<Value, String> {
    let team = team(s);
    let wanted = Wanted {
        mission: mission.to_string(),
        target: Some(NameOrId::Name(target.to_string())),
        councilor: None,
        weight: None,
    };
    let want = resolve_want(s, o, &team, &wanted, lookup)?;
    if let Some(why) = want.impossible {
        return Err(with_errors(o, format!("{}: {why}", want.mission_name)));
    }
    let target = want.target.ok_or("Name a `target`.")?;
    let mission = (want.mission.as_str(), want.mission_name.as_str());
    let (mut found, mut without) = (Vec::new(), Map::new());
    for member in &team {
        let of_mission =
            |e: &&Entry| e.councilor.id == member.record.id && e.mission == want.mission;
        let mut entries = o.entries.iter().filter(of_mission);
        match entries.clone().find(|e| e.target.id == target.id) {
            Some(entry) => found.push((member, entry)),
            None => {
                let why = match entries.next() {
                    None => no_odds::why(s, o, member.record, mission, lookup),
                    Some(_) if o.errors.is_empty() && o.complete => {
                        "Not a valid target for this councilor.".to_string()
                    }
                    Some(_) => format!("No odds for this target, {WHY_NO_ODDS}"),
                };
                without.insert(member.name().to_string(), json!(why));
            }
        }
    }

    let mut answer = json!({
        "mission": want.mission,
        "mission_name": want.mission_name,
        "target": target,
    });
    about_the_odds(&mut answer, s, o);
    let first = found.first().ok_or("There are no odds for it.")?.1;
    about_the_cost(&mut answer, first);
    if first.certain {
        let rows = found.iter().map(|(member, _)| row_of(member));
        answer["councilors"] = rows.collect();
    } else {
        compare(found, &mut answer);
    }
    if !without.is_empty() {
        answer["without_odds"] = without.into();
    }
    about_control_points(&mut answer, s, &want.mission);
    let fields = control_points::after_success(s, &want.mission, &target);
    if let Some((answer, fields)) = answer.as_object_mut().zip(fields) {
        answer.extend(fields);
    }
    unidentified(&mut answer, s, o, &target);
    Ok(answer)
}

/// Adds the chances of several councilors at the same spends, the best councilor first.
fn compare(mut found: Vec<(&Member, &Entry)>, answer: &mut Value) {
    let mut spends: Vec<f64> = Vec::new();
    for (_, entry) in &found {
        spends.extend(steps::payable(entry).map(|c| c.spend));
    }
    spends.sort_by(f64::total_cmp);
    spends.dedup();
    let at = |entry: &Entry, spend: f64| {
        let mut chances = steps::payable(entry);
        chances.find(|c| c.spend == spend).map(|c| c.chance)
    };
    // Compared where all have a chance, the highest such spend first.
    let common: Vec<f64> = spends
        .iter()
        .rev()
        .copied()
        .filter(|spend| found.iter().all(|(_, e)| at(e, *spend).is_some()))
        .collect();
    let best = |entry: &Entry| {
        let chances = steps::payable(entry).map(|c| c.chance);
        chances.fold(0.0, f64::max)
    };
    found.sort_by(|(a, x), (b, y)| {
        let by_spend = common
            .iter()
            .map(|spend| at(y, *spend).partial_cmp(&at(x, *spend)));
        let order = by_spend.flatten().find(|order| order.is_ne());
        order
            .unwrap_or_else(|| best(y).total_cmp(&best(x)))
            .then_with(|| a.name().cmp(b.name()))
    });
    let rows = found.iter().map(|(member, entry)| {
        let mut row = row_of(member);
        let chances = spends.iter().map(|spend| at(entry, *spend));
        row["chances"] = json!(chances.collect::<Vec<_>>());
        if let Some(next) = steps::above_stock(entry) {
            row["above_stock"] = json!({ "spend": next.spend, "chance": next.chance });
        }
        row
    });
    answer["councilors"] = rows.collect();
    if found.iter().any(|(_, e)| steps::above_stock(e).is_some()) {
        answer["above_stock"] = json!(ABOVE_STOCK);
    }
    answer["spends"] = json!(spends);
    answer["sorted_by"] = json!(match common.first() {
        Some(spend) => format!("the chance at a spend of {spend}, the best first"),
        None => "the best chance at any spend".to_string(),
    });
    if spends.iter().any(|spend| !common.contains(spend)) {
        answer["null_chance"] = json!("Not in the odds at this spend, so not known.");
    }
}

/// The number of an unidentified councilor in `get_councilors`, if it is certain.
fn unidentified(row: &mut Value, s: &Snapshot, o: &Odds, target: &Ref) {
    row["target_in_get_councilors"] = match unidentified::of_target(s, o, target.id) {
        Some(Other::Same(id)) => json!(id),
        Some(Other::CannotTell) => {
            json!("cannot be told apart: others are there, or the odds are from another moment")
        }
        Some(Other::None) | None => return,
    };
}

fn row_of(member: &Member) -> Value {
    let mut row = json!({ "councilor": member.name() });
    if let Some(current) = member.current {
        row["mission_now"] = json!(current);
    }
    row
}

/// The cost of a mission, from any of its entries.
fn about_the_cost(answer: &mut Value, entry: &Entry) {
    let resource = entry.resource.as_deref();
    answer["certain"] = json!(entry.certain);
    answer["resource"] = json!(resource.unwrap_or("none: this mission is free"));
    if entry.certain {
        answer["spend"] = json!(entry.chances.first().map(|c| c.spend));
    }
}

fn about_control_points(answer: &mut Value, s: &Snapshot, mission: &str) {
    let note = control_points::note(mission);
    if control_points::gains_a_point(mission) || note.is_some() {
        answer["control_point_budget"] = control_points::budget(s);
    }
    if let Some(note) = note {
        answer["control_point_note"] = json!(note);
    }
}

/// From when the odds are, and what can be wrong with them.
fn about_the_odds(answer: &mut Value, s: &Snapshot, o: &Odds) {
    answer["odds_game_date"] = json!(o.game_date.to_string());
    if let Some(warning) = date_warning(s, o) {
        answer["date_warning"] = json!(warning);
    }
    if !o.errors.is_empty() {
        // Not `errors`: the answer as a whole has a list of that name, for the snapshot.
        answer["odds_errors"] = json!(o.errors);
    }
}

const ALIEN_ACTIVITY: &str = "InvestigateAlienActivity";

/// `message` with the reason, if `mission` is Investigate Alien Activity and the game did not
/// offer a target for it.
pub(crate) fn explain_no_site(s: &Snapshot, o: &Odds, mission: &str, message: String) -> String {
    let wanted = fold(mission).replace(' ', "");
    let about_it = wanted.len() > 10 && fold(ALIEN_ACTIVITY).contains(&wanted);
    match no_alien_site(s, o).filter(|_| about_it) {
        Some(why) => format!("{message} {why}"),
        None => message,
    }
}

/// A line that Investigate Alien Activity has no target now, if whole odds prove it. A councilor
/// must have the mission, and the game must not have offered a target for it.
pub(crate) fn no_alien_site(s: &Snapshot, o: &Odds) -> Option<String> {
    let has = |name: &str| name == "Investigate Alien Activity";
    let somebody = s
        .councilors
        .iter()
        .any(|c| c.is_mine && c.missions.iter().flatten().any(|m| has(m)));
    let listed = o.entries.iter().any(|e| e.mission == ALIEN_ACTIVITY)
        || o.not_computed.iter().any(|n| n.mission == ALIEN_ACTIVITY)
        || o.skipped_missions
            .iter()
            .any(|m| m.mission == ALIEN_ACTIVITY);
    let whole = o.complete && o.errors.is_empty() && o.session == s.session;
    // It costs 5 Operations, and what nobody could pay is not listed either.
    let me = player(s);
    let paid = me
        .and_then(|f| f.resources.as_ref()?.get("Operations").copied())
        .is_some_and(|stock| stock >= 5.0);
    (somebody && !listed && whole && paid).then(|| {
        format!(
            "Investigate Alien Activity has no target that you know of, as of {}.",
            o.game_date
        )
    })
}

pub(crate) fn date_warning(s: &Snapshot, o: &Odds) -> Option<String> {
    (o.game_date != s.game_date).then(|| {
        format!(
            "These odds are dated {} and the campaign is dated {}. They may not match the \
             current situation.",
            o.game_date, s.game_date
        )
    })
}

/// The first of the (target, spend, chance) rows by descending chance, and how many
/// there were to choose from. The `last` ones, the player's own councilors, come after all
/// others. `finish` completes each row that is shown.
fn ranking<'a>(
    complete: bool,
    rows: impl Iterator<Item = (&'a Ref, f64, f64)>,
    last: impl Fn(&Ref) -> bool,
    finish: impl Fn(&Ref, Value) -> Value,
) -> Value {
    let mut rows: Vec<_> = rows.collect();
    rows.sort_by(|(a, a_spend, a_chance), (b, b_spend, b_chance)| {
        last(a)
            .cmp(&last(b))
            .then(b_chance.total_cmp(a_chance))
            .then(a_spend.total_cmp(b_spend))
            .then_with(|| a.name.cmp(&b.name))
            .then(a.id.cmp(&b.id))
    });
    let ranked = rows.len();
    let best: Vec<Value> = rows
        .into_iter()
        .take(RANKED)
        .map(|(target, spend, chance)| {
            finish(
                target,
                json!({"target": target, "spend": spend, "chance": chance}),
            )
        })
        .collect();
    json!({"ranking_complete": complete, "targets_ranked": ranked, "targets": best})
}

/// One of the player's own councilors: the only ones with odds.
pub(crate) fn find_councilor(s: &Snapshot, query: &str) -> Result<Ref, String> {
    let mine: Vec<Ref> = s
        .councilors
        .iter()
        .filter(|c| c.is_mine)
        .map(|c| Ref {
            id: c.id,
            name: c.name.clone(),
        })
        .collect();
    let id = |c: &Ref| c.id;
    if let Match::None(_) = find(&mine, query, id, |c| &c.name) {
        let names: Vec<&str> = mine.iter().map(|c| c.name.as_str()).collect();
        return Err(format!(
            "None of your councilors matches \"{query}\". Your councilors: {}.",
            names.join(", ")
        ));
    }
    resolve(&mine, "councilor", query, id, |c| &c.name).cloned()
}

/// A mission the sweep listed for one councilor.
#[derive(Clone)]
struct Mission {
    data_name: String,
    name: String,
    coverage: Coverage,
}

/// What the odds file holds for a mission.
#[derive(Clone, Copy, PartialEq)]
enum Coverage {
    Odds,
    /// Only in `not_computed`.
    NotComputed,
    /// In `skipped_missions`: the mod never evaluates it.
    Skipped,
}

impl Coverage {
    fn why_no_odds(self) -> Option<String> {
        match self {
            Self::Odds => None,
            Self::NotComputed => Some(format!(
                "No odds are available for this mission, {WHY_NO_ODDS}"
            )),
            Self::Skipped => Some(NOT_EVALUATED.to_string()),
        }
    }
}

/// The missions that the sweep listed for a councilor, each once.
fn listed_missions(o: &Odds, councilor: &Ref) -> Vec<Mission> {
    let computed = o
        .entries
        .iter()
        .filter(|e| e.councilor.id == councilor.id)
        .map(|e| (&e.mission, &e.mission_name, Coverage::Odds));
    let not_computed = o
        .not_computed
        .iter()
        .filter(|n| n.councilor.id == councilor.id)
        .map(|n| (&n.mission, &n.mission_name, Coverage::NotComputed));
    let skipped = o
        .skipped_missions
        .iter()
        .filter(|m| m.councilor.id == councilor.id)
        .map(|m| (&m.mission, &m.mission_name, Coverage::Skipped));
    let mut missions: Vec<Mission> = Vec::new();
    for (data_name, name, coverage) in computed.chain(not_computed).chain(skipped) {
        if missions.iter().all(|m| m.data_name != *data_name) {
            missions.push(Mission {
                data_name: data_name.clone(),
                name: name.clone(),
                coverage,
            });
        }
    }
    missions
}

/// The mission `query` names, among those the sweep listed for this councilor:
/// with odds, without them or skipped.
fn find_mission(
    s: &Snapshot,
    o: &Odds,
    councilor: &Ref,
    query: &str,
    lookup: Lookup,
) -> Result<Mission, String> {
    let missions = listed_missions(o, councilor);
    let wanted = query.trim();
    let matched: Vec<&Mission> = match missions
        .iter()
        .find(|m| m.data_name.eq_ignore_ascii_case(wanted))
    {
        Some(exact) => vec![exact],
        None => {
            let by_name = matching(&missions, wanted, |m| &m.name);
            if by_name.is_empty() {
                matching(&missions, wanted, |m| &m.data_name)
            } else {
                by_name
            }
        }
    };

    let message = match matched[..] {
        [mission] => return Ok(mission.clone()),
        [] => unmatched_mission(s, o, &missions, councilor, query, lookup),
        _ => {
            let candidates: Vec<String> = matched
                .iter()
                .map(|m| {
                    let note = match m.coverage {
                        Coverage::Odds => "",
                        Coverage::NotComputed => ", no odds available",
                        Coverage::Skipped => ", not evaluated",
                    };
                    format!("{} ({}{note})", m.name, m.data_name)
                })
                .collect();
            format!(
                "Several missions match \"{query}\" for {}: {}. Ask again with the dataName in \
                 brackets.",
                councilor.name,
                candidates.join(", ")
            )
        }
    };
    Err(with_errors(o, message))
}

/// The missions whose `key` `find` accepts for `query`. Each is tried alone
/// because `find` describes several matches only as text, by an id that
/// missions do not have.
fn matching<'a>(
    missions: &'a [Mission],
    query: &str,
    key: impl Fn(&Mission) -> &str,
) -> Vec<&'a Mission> {
    // Not a number anyone would type.
    let no_id = |_: &Mission| i64::MIN;
    if let Match::One(mission) = find(missions, query, no_id, &key) {
        return vec![mission];
    }
    missions
        .iter()
        .filter(|m| matches!(find(slice::from_ref(*m), query, no_id, &key), Match::One(_)))
        .collect()
}

fn unmatched_mission(
    s: &Snapshot,
    o: &Odds,
    missions: &[Mission],
    councilor: &Ref,
    query: &str,
    lookup: Lookup,
) -> String {
    let names = |coverage| {
        let names: Vec<&str> = missions
            .iter()
            .filter(|m| m.coverage == coverage)
            .map(|m| m.name.as_str())
            .collect();
        names.join(", ")
    };
    // The mission can be one that the councilor has but the sweep left out.
    let own = s.councilors.iter().find(|c| c.id == councilor.id);
    let listed: &[String] = own.and_then(|c| c.missions.as_deref()).unwrap_or_default();
    let mut message = match (find(listed, query, |_| i64::MIN, String::as_str), own) {
        (Match::One(name), Some(own)) => {
            // The rules know the dataName; without them the name stands for it.
            let record = lookup(name).ok();
            let data_name = record.as_ref().and_then(|r| r["dataName"].as_str());
            let why = no_odds::why(s, o, own, (data_name.unwrap_or(name), name), lookup);
            format!(
                "{} has {name}, but there are no odds for it. {why}",
                councilor.name
            )
        }
        // The game has it, but not this councilor. Not said if their list is not known.
        _ if own.is_some_and(|c| c.missions.is_some())
            && let Ok(record) = lookup(query)
            && let Some(name) = record["display_name"].as_str() =>
        {
            format!("{} does not have {name}.", councilor.name)
        }
        _ => format!("No mission matches \"{query}\" for {}.", councilor.name),
    };
    let with_odds = names(Coverage::Odds);
    if with_odds.is_empty() {
        message.push_str(" No mission has odds for them.");
    } else {
        message.push_str(&format!(" Missions with odds: {with_odds}."));
    }
    for (coverage, label) in [
        (Coverage::NotComputed, "No odds available"),
        (Coverage::Skipped, "Not evaluated"),
    ] {
        let listed = names(coverage);
        if !listed.is_empty() {
            message.push_str(&format!(" {label}: {listed}."));
        }
    }
    if !o.complete || !names(Coverage::NotComputed).is_empty() {
        message.push_str(&format!(
            " Odds, or a whole mission, can be missing, {WHY_NO_ODDS}"
        ));
    }
    message
}

/// The entry for the target `query` names.
fn find_target<'a>(
    s: &Snapshot,
    o: &Odds,
    may_be_uncomputed: bool,
    entries: &[&'a Entry],
    mission_name: &str,
    councilor: &str,
    query: &str,
) -> Result<&'a Entry, String> {
    let id = |e: &&Entry| e.target.id;
    let close = match target::find(s, o, entries, query, id, |e| &e.target.name)? {
        Match::One(entry) => return Ok(entry),
        Match::Many(found) => {
            return Err(format!(
                "Several targets match \"{query}\": {}. Ask again with the full name or the id.",
                found.join(", ")
            ));
        }
        Match::None(close) => close,
    };
    let mut message = if may_be_uncomputed {
        format!(
            "There are no odds for \"{query}\" for {mission_name} by {councilor}. They may not \
             have been computed, {WHY_NO_ODDS}"
        )
    } else {
        format!(
            "\"{query}\" is not a valid target for {mission_name} by {councilor}, as of {}.",
            o.game_date
        )
    };
    match target::only_part_of(s, query, !may_be_uncomputed) {
        Some(nations) => message.push_str(&format!(" {nations}")),
        None if close.is_empty() => {}
        None => message.push_str(&format!(" Close names: {}.", close.join(", "))),
    }
    Err(with_errors(o, message))
}

/// Adds the sweep's failed reads to a refusal, because they can be its cause.
fn with_errors(o: &Odds, mut message: String) -> String {
    if !o.errors.is_empty() {
        message.push_str(&format!(" Errors in the sweep: {}.", o.errors.join("; ")));
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const SNAPSHOT: &str = include_str!("../../contract/samples/snapshot.json");
    const ODDS: &str = include_str!("../../contract/samples/odds.json");

    fn sample() -> Value {
        serde_json::from_str(ODDS).expect("the sample is JSON")
    }

    fn snapshot() -> Snapshot {
        serde_json::from_str(SNAPSHOT).expect("a snapshot")
    }

    fn ask(
        odds: &Value,
        councilor: &str,
        mission: &str,
        target: Option<&str>,
    ) -> Result<Value, String> {
        ask_of(&snapshot(), odds, councilor, mission, target)
    }

    fn ask_of(
        snapshot: &Snapshot,
        odds: &Value,
        councilor: &str,
        mission: &str,
        target: Option<&str>,
    ) -> Result<Value, String> {
        let odds = serde_json::from_value(odds.clone()).expect("an odds file");
        evaluate_mission(
            snapshot,
            &odds,
            Some(councilor),
            Some(mission),
            target,
            &rules,
        )
    }

    /// Stands for the game's rules: a slider for every mission.
    fn rules(name: &str) -> Result<Value, String> {
        let data_name = match name {
            "Public Campaign" => "Propaganda",
            "Control Nation" => "GainInfluence",
            "Purge" | "Close the Gate" => return Err("No mission matches.".to_string()),
            other => other,
        };
        let cost = json!({"resourceType": "Influence"});
        Ok(json!({"dataName": data_name, "display_name": name, "cost": cost}))
    }

    /// The sample with a second councilor of the player, who has Control Nation too.
    fn two() -> (Snapshot, Value) {
        let mut s: Value = serde_json::from_str(SNAPSHOT).expect("JSON");
        let mut second = s["councilors"][0].clone();
        second["id"] = json!(6004);
        second["name"] = json!("Bo Diallo");
        second["current_mission"] = json!("Advise");
        let list = s["councilors"].as_array_mut().expect("councilors");
        list.push(second);
        let mut odds = complete();
        let mut theirs = odds["entries"][0].clone();
        theirs["councilor"] = json!({"id": 6004, "name": "Bo Diallo"});
        theirs["chances"] = json!([
            {"spend": 0.0, "chance": 0.3}, {"spend": 16.0, "chance": 0.6}
        ]);
        odds["entries"]
            .as_array_mut()
            .expect("entries")
            .push(theirs);
        (serde_json::from_value(s).expect("a snapshot"), odds)
    }

    fn ask_all(s: &Snapshot, odds: &Value, mission: &str, target: &str) -> Result<Value, String> {
        let odds = serde_json::from_value(odds.clone()).expect("an odds file");
        evaluate_mission(s, &odds, None, Some(mission), Some(target), &rules)
    }

    #[test]
    fn without_a_councilor_all_who_have_the_mission_are_compared_at_the_same_spends() {
        let (s, odds) = two();
        let a = ask_all(&s, &odds, "Control Nation", "North Korea").expect("an answer");
        assert_eq!(a["spends"], json!([0.0, 8.0, 16.0]));
        assert_eq!(
            a["councilors"],
            json!([
                {"councilor": "Bo Diallo", "mission_now": "Advise", "chances": [0.3, null, 0.6]},
                {"councilor": "Amara Okafor", "chances": [0.12, 0.32, 0.41],
                    "above_stock": {"spend": 32.0, "chance": 0.5}},
            ])
        );
        assert_eq!(a["target"]["name"], "North Korea");
        assert_eq!(a["control_point_use_after_success"], 41.03);
        assert!(a["null_chance"].is_string(), "{a}");
        assert_eq!(a.get("without_odds"), None);
    }

    #[test]
    fn the_step_above_the_stock_is_shown_and_never_chosen() {
        let a = answer(&sample(), "Control Nation", Some("North Korea"));
        assert_eq!(a["chances"][3]["above_stock"], true);
        assert_eq!(a["above_stock"], ABOVE_STOCK);
        let a = answer(&sample(), "Control Nation", None);
        let targets = a["max_spend"]["targets"].as_array().expect("a list");
        let korea = targets.iter().find(|t| t["target"]["id"] == 5003);
        assert_eq!(korea.expect("a target")["spend"], 16.0);
        let mut old = sample();
        old["entries"][0]["chances"].as_array_mut().unwrap().pop();
        let a = answer(&old, "Control Nation", Some("North Korea"));
        assert_eq!(a.get("above_stock"), None);
    }

    #[test]
    fn those_without_odds_are_named_with_the_reason() {
        let (s, odds) = two();
        let a = ask_all(&s, &odds, "Control Nation", "Tomé").expect("an answer");
        assert_eq!(a["councilors"].as_array().map(Vec::len), Some(1));
        let why = &a["without_odds"]["Bo Diallo"];
        assert_eq!(why, "Not a valid target for this councilor.");
        let a = ask_all(&s, &odds, "Advise", "South Korea").expect("an answer");
        assert_eq!(a["councilors"], json!([{"councilor": "Amara Okafor"}]));
        assert_eq!(a["spend"], 5.0);
        let why = a["without_odds"]["Bo Diallo"].as_str().expect("a reason");
        assert_contains(why, &["No valid target"]);
        let error = ask_all(&s, &odds, "Control Nation", "Atlantis").expect_err("no target");
        assert_contains(&error, &["Not a valid target"]);
    }

    #[test]
    fn a_mission_of_the_game_that_the_councilor_lacks_is_told_as_that() {
        let error = refusal(&complete(), "Turn", None);
        assert_contains(&error, &["Amara Okafor does not have Turn."]);
    }

    #[test]
    fn a_councilor_or_a_target_must_be_named() {
        let odds = serde_json::from_value(sample()).expect("odds");
        let error = evaluate_mission(&snapshot(), &odds, None, None, Some("South Korea"), &rules);
        assert_contains(
            &error.expect_err("neither"),
            &["`target`", "`plan_missions`"],
        );
    }

    #[test]
    fn a_ranking_has_one_capacity_number_for_each_target() {
        let mut s = snapshot();
        s.factions[0].control_point_capacity = Some(40.0);
        s.nations[1].control_points[0].benefits_disabled = true;
        let all = ask_of(&s, &sample(), "Amara", "GainInfluence", None).expect("odds");
        let rows = all["max_spend"]["targets"].as_array().expect("rows");
        for row in rows {
            let fields: Vec<&String> = row.as_object().expect("a row").keys().collect();
            let lost = fields
                .iter()
                .filter(|f| f.starts_with("extra_influence_lost"))
                .count();
            assert_eq!(lost, 1, "{row}");
            assert!(
                !fields.iter().any(|f| f.starts_with("control_point_use")),
                "{row}"
            );
        }
        // It fits until the disabled point recovers.
        assert!(
            rows[0]["extra_influence_lost_a_month_at_most"].is_number(),
            "{rows:?}"
        );
    }

    #[test]
    fn two_equal_rankings_are_given_once() {
        let v = with_entries(vec![entry(5003, "North Korea", &[(0.0, 0.2)])]);
        let all = answer(&v, "Control Nation", None);
        assert_eq!(all["zero_spend"]["targets_ranked"], 1);
        assert_eq!(all["max_spend"], "The same as `zero_spend`.");
    }

    #[test]
    fn an_unidentified_target_has_its_number_in_get_councilors_or_cannot_be_told_apart() {
        let place = "Unknown (South Korea)";
        let mut v = with_entries(vec![
            entry(-1001, place, &[(0.0, 0.1)]),
            entry(5003, "North Korea", &[(0.0, 0.2)]),
        ]);
        let one = answer(&v, "Control Nation", Some("-1001"));
        assert_eq!(one["target_in_get_councilors"], -1);
        let all = answer(&v, "Control Nation", None);
        let rows = &all["zero_spend"]["targets"];
        assert_eq!(rows[1]["target_in_get_councilors"], -1, "{rows}");
        assert_eq!(rows[0].get("target_in_get_councilors"), None, "{rows}");

        let two = entry(-1002, place, &[(0.0, 0.1)]);
        v["entries"].as_array_mut().expect("entries").push(two);
        let one = answer(&v, "Control Nation", Some("-1001"));
        let text = one["target_in_get_councilors"].as_str().expect("a text");
        assert_contains(text, &["cannot be told apart"]);
    }

    #[test]
    fn rivals_come_before_the_players_own_councilors() {
        let v = with_entries(vec![
            entry(6001, "Amara Okafor", &[(0.0, 0.9)]),
            entry(6002, "A rival", &[(0.0, 0.2)]),
        ]);
        let a = answer(&v, "Control Nation", None);
        assert_eq!(names(&a["zero_spend"]), ["A rival", "Amara Okafor"]);
    }

    fn answer(odds: &Value, mission: &str, target: Option<&str>) -> Value {
        ask(odds, "Amara Okafor", mission, target).expect("an answer")
    }

    fn refusal(odds: &Value, mission: &str, target: Option<&str>) -> String {
        ask(odds, "Amara Okafor", mission, target).expect_err("no answer")
    }

    /// Whole odds without the mission prove it, and only then.
    #[test]
    fn a_question_about_alien_activity_without_a_site_is_told_why() {
        let mut s: Value = serde_json::from_str(SNAPSHOT).expect("JSON");
        let councilor = &mut s["councilors"][0];
        assert_eq!(councilor["is_mine"], true);
        councilor["missions"] = json!(["Investigate Alien Activity", "Purge"]);
        let s: Snapshot = serde_json::from_value(s).expect("a snapshot");
        let mut odds = sample();
        odds["complete"] = json!(true);
        odds["not_computed"] = json!([]);
        let ask = |odds: &Value, mission| {
            ask_of(&s, odds, "Amara Okafor", mission, None).expect_err("no answer")
        };
        for mission in ["Investigate Alien Activity", "alien activity"] {
            let error = ask(&odds, mission);
            assert!(error.contains("has no target that you know of"), "{error}");
        }
        assert!(!ask(&odds, "Assault Alien Asset").contains("has no target"));
        odds["complete"] = json!(false);
        let error = ask(&odds, "Investigate Alien Activity");
        assert!(!error.contains("has no target that you know of"), "{error}");
    }

    #[test]
    fn a_mission_that_gains_a_point_shows_its_control_point_cost_for_every_target() {
        let all = answer(&sample(), "GainInfluence", None);
        assert_eq!(all["control_point_budget"]["capacity"], 148.0);
        for ranking in ["zero_spend", "max_spend"] {
            let rows = all[ranking]["targets"].as_array().expect("a ranking");
            let costs: Vec<_> = rows.iter().map(|r| &r["control_point_cost"]).collect();
            assert_eq!(costs, [&json!(0.47), &json!(4.57)], "{ranking}");
        }
        let one = answer(&sample(), "GainInfluence", Some("North Korea"));
        assert_eq!(one["control_point_use_after_success"], 41.03);
        assert_eq!(one.get("extra_influence_lost_a_month"), None);
    }

    #[test]
    fn a_target_that_does_not_fit_the_control_point_capacity_is_marked() {
        let mut s = snapshot();
        s.factions[0].control_point_capacity = Some(40.0);
        let one = ask_of(&s, &sample(), "Amara", "GainInfluence", Some("5003")).expect("odds");
        assert!(one["extra_influence_lost_a_month"].is_number(), "{one}");
        let all = ask_of(&s, &sample(), "Amara", "GainInfluence", None).expect("odds");
        let rows = &all["max_spend"]["targets"];
        assert_eq!(rows[0].get("extra_influence_lost_a_month"), None, "{rows}");
        assert!(
            rows[1]["extra_influence_lost_a_month"].is_number(),
            "{rows}"
        );
    }

    #[test]
    fn increase_unrest_shows_the_control_point_budget_and_why() {
        let mut v = sample();
        for entry in v["entries"].as_array_mut().expect("entries") {
            if entry["mission"] == "GainInfluence" {
                entry["mission"] = json!("Unrest");
                entry["mission_name"] = json!("Increase Unrest");
            }
        }
        let unrest = answer(&v, "Unrest", None);
        assert_eq!(unrest["control_point_budget"]["capacity"], 148.0);
        assert!(unrest["control_point_note"].is_string(), "{unrest}");
        let row = &unrest["zero_spend"]["targets"][0];
        assert_eq!(row.get("control_point_cost"), None, "{row}");
    }

    #[test]
    fn a_mission_that_gains_no_point_has_no_control_point_budget() {
        let advise = answer(&sample(), "Advise", None);
        assert_eq!(advise.get("control_point_budget"), None);
    }

    fn entry(id: i64, name: &str, chances: &[(f64, f64)]) -> Value {
        let mut e = sample()["entries"][0].clone();
        e["target"] = json!({"id": id, "name": name});
        e["chances"] = chances
            .iter()
            .map(|(spend, chance)| json!({"spend": spend, "chance": chance}))
            .collect();
        e
    }

    fn with_entries(entries: Vec<Value>) -> Value {
        let mut v = sample();
        v["entries"] = Value::Array(entries);
        v
    }

    fn row(mission: &str, level: &str, councilor: i64) -> Value {
        let mut r = sample()["not_computed"][0].clone();
        r["councilor"]["id"] = json!(councilor);
        r["mission"] = json!(mission);
        r["mission_name"] = json!(mission);
        r["spend_level"] = json!(level);
        r
    }

    fn complete() -> Value {
        let mut v = sample();
        v["complete"] = json!(true);
        v["not_computed"] = json!([]);
        v
    }

    fn names(ranking: &Value) -> Vec<&str> {
        ranking["targets"]
            .as_array()
            .unwrap_or_else(|| panic!("expected targets, got {ranking}"))
            .iter()
            .map(|row| row["target"]["name"].as_str().expect("a name"))
            .collect()
    }

    /// The reason every text about missing odds gives, and where to look instead.
    fn assert_says_why(text: &str) {
        assert_contains(
            text,
            &[
                "usually because the sweep ran out of evaluations",
                "or because the game changed or a value could not be read",
                "mission screen shows the chance",
            ],
        );
        for promise in ["reached", "yet", "either"] {
            assert!(!text.contains(promise), "{promise}: {text}");
        }
    }

    fn assert_contains(text: &str, parts: &[&str]) {
        for part in parts {
            assert!(text.contains(part), "{part} is missing from: {text}");
        }
    }

    #[test]
    fn with_target_returns_all_spends() {
        for mission in ["Control Nation", "gaininfluence"] {
            let a = answer(&sample(), mission, Some("north korea"));
            assert_eq!(a["target"], json!({"id": 5003, "name": "North Korea"}));
            assert_eq!(a["chances"], sample()["entries"][0]["chances"], "{mission}");
            assert_eq!(a["resource"], "Influence");
            assert_eq!(a["mission"], "GainInfluence");
            assert_eq!(a["mission_name"], "Control Nation");
        }
    }

    #[test]
    fn a_mission_without_a_cost_is_reported_as_free() {
        let mut v = sample();
        v["entries"][0]["resource"] = Value::Null;
        let a = answer(&v, "Control Nation", Some("5003"));
        assert_eq!(a["resource"], "none: this mission is free");
    }

    #[test]
    fn without_target_returns_top_10_for_zero_and_for_max_separately() {
        // Chance at zero rises with i and chance at max falls, so the two
        // rankings are opposites.
        let entries = (1..=12)
            .map(|i| {
                let x = f64::from(i) / 100.0;
                entry(
                    i64::from(i),
                    &format!("T{i:02}"),
                    &[(0.0, x), (16.0, 1.0 - x)],
                )
            })
            .collect();
        let a = answer(&with_entries(entries), "Control Nation", None);
        let expected = |ids: &[i32]| ids.iter().map(|i| format!("T{i:02}")).collect::<Vec<_>>();
        assert_eq!(
            names(&a["zero_spend"]),
            expected(&[12, 11, 10, 9, 8, 7, 6, 5, 4, 3])
        );
        assert_eq!(
            names(&a["max_spend"]),
            expected(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10])
        );
        assert_eq!(
            a["max_spend"]["targets"][0]["target"],
            json!({"id": 1, "name": "T01"})
        );
        assert_eq!(a["max_spend"]["targets"][0]["spend"], 16.0);
        assert_eq!(a["max_spend"]["targets"][0]["chance"], 0.99);
    }

    #[test]
    fn each_ranking_says_how_many_targets_it_ranked() {
        let mut entries: Vec<_> = (1..=12)
            .map(|i| entry(i, &format!("T{i:02}"), &[(0.0, 0.5), (16.0, 0.9)]))
            .collect();
        entries.push(entry(13, "No zero spend", &[(16.0, 0.9)]));
        let a = answer(&with_entries(entries), "Control Nation", None);
        assert_eq!(a["zero_spend"]["targets_ranked"], 12);
        assert_eq!(a["max_spend"]["targets_ranked"], 13);
        assert_eq!(names(&a["max_spend"]).len(), 10);
    }

    #[test]
    fn equal_chances_are_ordered_by_spend_then_name_then_id() {
        let v = with_entries(vec![
            entry(4, "B", &[(10.0, 0.5)]),
            entry(3, "B", &[(10.0, 0.5)]),
            entry(2, "C", &[(5.0, 0.5)]),
            entry(1, "A", &[(10.0, 0.5)]),
        ]);
        let a = answer(&v, "Control Nation", None);
        let ids: Vec<_> = a["max_spend"]["targets"]
            .as_array()
            .expect("targets")
            .iter()
            .map(|r| r["target"]["id"].as_i64().expect("an id"))
            .collect();
        assert_eq!(ids, [2, 1, 3, 4]);
    }

    #[test]
    fn a_target_without_a_zero_spend_chance_is_left_out_of_that_ranking() {
        let v = with_entries(vec![
            entry(1, "A", &[(16.0, 0.9)]),
            entry(2, "B", &[(0.0, 0.1)]),
        ]);
        let a = answer(&v, "Control Nation", None);
        assert_eq!(names(&a["zero_spend"]), ["B"]);
        assert_eq!(names(&a["max_spend"]), ["A", "B"]);
        assert_eq!(a["max_spend"]["targets"][1]["spend"], 0.0);
    }

    #[test]
    fn incomplete_ranking_says_so() {
        // Only this councilor's and this mission's rows for that level count.
        for (level, mission, councilor, zero, max) in [
            ("zero", "GainInfluence", 6001, false, true),
            ("max", "GainInfluence", 6001, true, false),
            ("half", "GainInfluence", 6001, true, true),
            ("zero", "Propaganda", 6001, true, true),
            ("max", "GainInfluence", 6002, true, true),
        ] {
            let mut v = sample();
            v["not_computed"] = json!([row(mission, level, councilor)]);
            let a = answer(&v, "Control Nation", None);
            let case = format!("{level} {mission} {councilor}");
            assert_eq!(a["zero_spend"]["ranking_complete"], zero, "{case}");
            assert_eq!(a["max_spend"]["ranking_complete"], max, "{case}");
        }
    }

    #[test]
    fn no_ranking_is_complete_after_a_failed_read() {
        let mut v = complete();
        v["errors"] = json!(["GainInfluence: read failed"]);
        let a = answer(&v, "Control Nation", None);
        for ranking in ["zero_spend", "max_spend"] {
            assert_eq!(a[ranking]["ranking_complete"], false, "{ranking}");
        }
    }

    #[test]
    fn missing_levels_are_listed_with_their_target_counts() {
        for target in [None, Some("North Korea")] {
            let a = answer(&sample(), "Control Nation", target);
            assert_eq!(
                a["not_computed"],
                json!([
                    {"spend_level": "half", "targets_missing": 2},
                    {"spend_level": "quarter", "targets_missing": 2},
                ])
            );
        }
        let a = answer(&complete(), "Control Nation", None);
        assert_eq!(a.get("not_computed"), None);
    }

    #[test]
    fn missing_target_with_incomplete_sweep_says_not_computed() {
        let error = refusal(&sample(), "Control Nation", Some("South Korea"));
        assert_contains(&error, &["South Korea", "may not have been computed"]);
        assert_says_why(&error);
        assert!(!error.contains("not a valid target"), "{error}");
    }

    #[test]
    fn missing_target_with_complete_sweep_says_not_a_valid_target() {
        let error = refusal(&complete(), "Control Nation", Some("South Korea"));
        assert_contains(&error, &["South Korea", "not a valid target", "2027-03-15"]);
        assert!(!error.contains("computed"), "{error}");
    }

    #[test]
    fn targets_sharing_a_name_are_chosen_by_id() {
        let v = with_entries(vec![
            entry(-1001, "Unknown (Chad)", &[(0.0, 0.1)]),
            entry(-1002, "Unknown (Chad)", &[(0.0, 0.2)]),
        ]);
        let error = refusal(&v, "Control Nation", Some("unknown"));
        assert_contains(
            &error,
            &["Unknown (Chad) (id -1001)", "Unknown (Chad) (id -1002)"],
        );
        let a = answer(&v, "Control Nation", Some("-1002"));
        assert_eq!(a["chances"][0]["chance"], 0.2);
    }

    #[test]
    fn different_session_is_refused() {
        let mut v = sample();
        v["session"] = json!("another");
        assert_eq!(
            refusal(&v, "Control Nation", None),
            "Mission odds are from a different campaign load. New odds come in a mission phase, \
             possibly the next one."
        );
    }

    #[test]
    fn certain_mission_reports_certain() {
        for target in [None, Some("South Korea")] {
            let a = answer(&sample(), "Advise", target);
            assert_eq!(a["certain"], true);
            assert_eq!(a["spend"], 5.0);
            assert_eq!(a["resource"], "Influence");
            assert_eq!(a["odds_game_date"], "2027-03-15");
            for odds_field in ["chances", "zero_spend", "max_spend"] {
                assert_eq!(a.get(odds_field), None, "{odds_field}");
            }
        }
        let a = answer(&sample(), "Advise", None);
        assert_eq!(a["targets"], json!([{"id": 5002, "name": "South Korea"}]));
    }

    #[test]
    fn odds_date_is_reported() {
        for target in [None, Some("North Korea")] {
            let a = answer(&sample(), "Control Nation", target);
            assert_eq!(a["odds_game_date"], "2027-03-15");
            assert_eq!(a.get("date_warning"), None);
            assert_eq!(a.get("odds_errors"), None);

            // The snapshot is at 2027-03-15: one date before it, one after.
            for date in ["2027-03-01", "2027-04-01"] {
                let mut v = sample();
                v["game_date"] = json!(date);
                v["errors"] = json!(["Purge: read failed"]);
                let a = answer(&v, "Control Nation", target);
                assert_eq!(a["odds_game_date"], date);
                assert_eq!(
                    a["date_warning"],
                    format!(
                        "These odds are dated {date} and the campaign is dated 2027-03-15. \
                         They may not match the current situation."
                    )
                );
                assert_eq!(a["odds_errors"], v["errors"]);
                assert_eq!(a.get("errors"), None, "the wrapper has a list of this name");
            }
        }
    }

    #[test]
    fn a_target_is_called_invalid_only_when_it_cannot_have_been_missed() {
        let here = || row("GainInfluence", "half", 6001);
        let elsewhere = || row("Propaganda", "half", 6001);
        for (complete, rows, errors, invalid) in [
            (true, vec![], false, true),
            (true, vec![], true, false),
            (false, vec![here()], false, false),
            (false, vec![elsewhere()], false, true),
            (false, vec![], false, true),
            (false, vec![], true, false),
        ] {
            let mut v = sample();
            v["complete"] = json!(complete);
            v["not_computed"] = json!(rows);
            if errors {
                v["errors"] = json!(["GainInfluence: read failed"]);
            }
            let case = format!(
                "complete {complete}, rows {}, errors {errors}",
                v["not_computed"]
            );
            let error = refusal(&v, "Control Nation", Some("South Korea"));
            assert_eq!(
                error.contains("not a valid target"),
                invalid,
                "{case}: {error}"
            );
            assert_eq!(
                error.contains("may not have been computed"),
                !invalid,
                "{case}: {error}"
            );
        }
    }

    #[test]
    fn a_councilor_who_is_not_the_players_is_not_found() {
        let theirs = serde_json::from_str::<Value>(SNAPSHOT).expect("JSON")["councilors"][1]["id"]
            .to_string();
        for query in [theirs.as_str(), "nobody"] {
            let error = ask(&sample(), query, "Advise", None).expect_err("not mine");
            assert_contains(&error, &["None of your councilors matches", query]);
        }
    }

    /// Rows for missions of this councilor that no councilor has entries for.
    fn uncomputed(missions: &[(&str, &str)]) -> Value {
        missions
            .iter()
            .map(|(mission, name)| {
                let mut r = row(mission, "zero", 6001);
                r["mission_name"] = json!(name);
                r
            })
            .collect()
    }

    #[test]
    fn an_unmatched_mission_lists_those_with_and_without_odds_for_the_councilor() {
        let mut v = complete();
        let mut other = v["entries"][0].clone();
        other["councilor"]["id"] = json!(6009);
        other["mission"] = json!("Purge");
        other["mission_name"] = json!("Purge");
        v["entries"].as_array_mut().expect("entries").push(other);
        let error = refusal(&v, "Purge", None);
        assert_contains(
            &error,
            &["Purge", "Missions with odds: Control Nation, Advise."],
        );
        assert!(!error.contains("sweep"), "{error}");
        assert!(!error.contains("No odds available"), "{error}");

        v["complete"] = json!(false);
        v["not_computed"] = uncomputed(&[("Propaganda", "Public Campaign")]);
        let error = refusal(&v, "Purge", None);
        assert_contains(
            &error,
            &[
                "Missions with odds: Control Nation, Advise.",
                "No odds available: Public Campaign.",
            ],
        );
        assert_says_why(&error);
    }

    #[test]
    fn a_mission_with_nothing_computed_is_answered_as_having_no_odds() {
        let mut v = sample();
        v["not_computed"] = uncomputed(&[("Propaganda", "Public Campaign")]);
        for mission in ["Propaganda", "public campaign", "campaign"] {
            for target in [None, Some("North Korea")] {
                let mut a = answer(&v, mission, target);
                let note = a["note"].take();
                assert_says_why(note.as_str().expect("a note"));
                assert_eq!(
                    a,
                    json!({
                        "councilor": {"id": 6001, "name": "Amara Okafor"},
                        "mission": "Propaganda",
                        "mission_name": "Public Campaign",
                        "evaluated": false,
                        "note": null,
                        "odds_game_date": "2027-03-15",
                    }),
                    "{mission} {target:?}"
                );
            }
        }
    }

    #[test]
    fn a_mission_with_nothing_computed_still_carries_the_sweeps_errors() {
        let mut v = sample();
        v["not_computed"] = uncomputed(&[("Propaganda", "Public Campaign")]);
        v["errors"] = json!(["Propaganda: read failed"]);
        let a = answer(&v, "Public Campaign", None);
        assert_eq!(a["evaluated"], false);
        assert_eq!(a["odds_errors"], v["errors"]);
    }

    #[test]
    fn an_ambiguous_mission_lists_the_matches_with_their_data_names() {
        let mut v = sample();
        v["not_computed"] = uncomputed(&[("ControlSpaceAsset", "Control Space Asset")]);
        for query in ["control", "contr"] {
            let error = refusal(&v, query, None);
            assert_contains(
                &error,
                &[
                    "Several missions match",
                    "Control Nation (GainInfluence)",
                    "Control Space Asset (ControlSpaceAsset, no odds available)",
                ],
            );
            assert!(!error.contains("Advise"), "{error}");
        }
    }

    #[test]
    fn an_ambiguous_councilor_lists_the_matches() {
        let mut v: Value = serde_json::from_str(SNAPSHOT).expect("JSON");
        let mut second = v["councilors"][0].clone();
        second["id"] = json!(6004);
        second["name"] = json!("Amara Diallo");
        v["councilors"]
            .as_array_mut()
            .expect("councilors")
            .push(second);
        let s = serde_json::from_value(v).expect("a snapshot");
        let error = ask_of(&s, &sample(), "amara", "Advise", None).expect_err("ambiguous");
        assert_contains(
            &error,
            &[
                "Several councilors match",
                "Amara Okafor (id 6001)",
                "Amara Diallo (id 6004)",
            ],
        );
    }

    /// Skipped missions for one councilor.
    fn skipped(councilor: i64, missions: &[(&str, &str)]) -> Value {
        missions
            .iter()
            .map(|(mission, name)| {
                let mut r = sample()["skipped_missions"][0].clone();
                r["councilor"]["id"] = json!(councilor);
                r["mission"] = json!(mission);
                r["mission_name"] = json!(name);
                r
            })
            .collect()
    }

    #[test]
    fn a_skipped_mission_is_answered_as_not_evaluated() {
        for mission in ["ResistWin", "close the gate", "gate"] {
            for target in [None, Some("North Korea")] {
                assert_eq!(
                    answer(&sample(), mission, target),
                    json!({
                        "councilor": {"id": 6001, "name": "Amara Okafor"},
                        "mission": "ResistWin",
                        "mission_name": "Close the Gate",
                        "evaluated": false,
                        "note": "The advisor does not evaluate this mission. Listing its \
                                 targets could draw from the game's random numbers, so the mod \
                                 leaves it alone. Check it on the mission screen.",
                        "odds_game_date": "2027-03-15",
                    }),
                    "{mission} {target:?}"
                );
            }
        }
    }

    #[test]
    fn another_councilors_skipped_mission_is_neither_matched_nor_listed() {
        let mut v = sample();
        v["skipped_missions"] = skipped(6009, &[("ResistWin", "Close the Gate")]);
        let error = refusal(&v, "Close the Gate", None);
        assert_contains(&error, &["No mission matches"]);
        assert!(!error.contains("Not evaluated"), "{error}");
    }

    #[test]
    fn an_unmatched_mission_lists_the_skipped_ones_as_not_evaluated() {
        let error = refusal(&sample(), "Purge", None);
        assert_contains(&error, &["Not evaluated: Close the Gate."]);
        assert!(!error.contains("No odds available"), "{error}");
    }

    #[test]
    fn an_ambiguous_query_labels_a_skipped_mission() {
        let mut v = sample();
        v["skipped_missions"] = skipped(6001, &[("ResistWin", "Control the Gate")]);
        let error = refusal(&v, "control", None);
        assert_contains(
            &error,
            &[
                "Several missions match",
                "Control Nation (GainInfluence)",
                "Control the Gate (ResistWin, not evaluated)",
            ],
        );
    }

    #[test]
    fn skipped_missions_do_not_make_other_answers_less_certain() {
        let v = complete();
        assert_eq!(v["skipped_missions"].as_array().map(Vec::len), Some(1));
        let a = answer(&v, "Control Nation", None);
        assert_eq!(a["zero_spend"]["ranking_complete"], true);
        assert_eq!(a["max_spend"]["ranking_complete"], true);
        let error = refusal(&v, "Control Nation", Some("South Korea"));
        assert_contains(&error, &["not a valid target"]);
    }

    #[test]
    fn a_mission_that_has_no_row_says_why() {
        for v in [sample(), complete()] {
            let error = refusal(&v, "Purge", None);
            assert_contains(&error, &["No mission matches \"Purge\""]);
            // In the councilor's list in the snapshot, but not in the odds.
            for query in ["Public Campaign", "public"] {
                let error = refusal(&v, query, None);
                assert_contains(
                    &error,
                    &[
                        "Amara Okafor has Public Campaign, but there are no odds for it.",
                        "No valid target that you know of, as of 2027-03-15.",
                        "Missions with odds: Control Nation, Advise.",
                    ],
                );
                assert!(!error.contains("No mission matches"), "{error}");
            }
        }
    }

    #[test]
    fn the_influence_of_a_success_is_what_comes_on_top_of_today() {
        let mut s = snapshot();
        s.factions[0].control_point_capacity = Some(20.0);
        let one = ask_of(&s, &sample(), "Amara", "GainInfluence", Some("5003")).expect("odds");
        let used = s.factions[0].control_point_use.expect("the use");
        let cost = |used: f64| (used - 20.0).powi(2) / 12.0;
        let extra = cost(used + 4.57) - cost(used);
        let shown = one["extra_influence_lost_a_month"]
            .as_f64()
            .expect("a number");
        assert!((shown - extra).abs() < 0.02, "{shown} {extra}");
        let budget = &one["control_point_budget"];
        assert!(budget["total_influence_lost_a_month_already_in_income"].is_number());
    }

    /// Each would else be a refusal, and the next call only a guess.
    #[test]
    fn a_councilor_alone_has_the_best_targets_of_each_mission() {
        let odds: Odds = serde_json::from_value(with_entries(vec![
            entry(5003, "North Korea", &[(0.0, 0.2), (8.0, 0.5), (900.0, 0.9)]),
            entry(5002, "South Korea", &[(0.0, 0.4), (8.0, 0.6)]),
            entry(5001, "Chad", &[(0.0, 0.1)]),
        ]))
        .unwrap();
        let mut s = snapshot();
        s.factions[0]
            .resources
            .as_mut()
            .unwrap()
            .insert("Influence".into(), 100.0);
        let ask =
            |councilor, mission| evaluate_mission(&s, &odds, councilor, mission, None, &rules);
        let a = ask(Some("Amara"), None).expect("an answer");
        let line = "Control Nation: South Korea, 40% free, 60% for 8 Influence, uses 18.2 capacity; \
            North Korea, 20% free, 50% for 8 Influence";
        let shown = a["missions"][0].as_str().unwrap();
        assert!(shown.starts_with(line), "{a:#}");
        assert!(!a.to_string().contains("Chad"), "{a:#}");
        let a = ask(None, Some("Control Nation")).expect("an answer");
        assert_eq!(a["targets_ranked"], 3);
        let first = a["targets"][0].as_str().unwrap();
        assert!(
            first.starts_with("South Korea: Amara Okafor, 40% free, 60% for 8 Influence"),
            "{a:#}"
        );
        let error = ask(None, None).expect_err("neither");
        assert_contains(&error, &["Amara Okafor", "Control Nation"]);
    }

    /// Surveil Location has every region of the world.
    #[test]
    fn a_long_list_of_certain_targets_is_cut_with_your_nations_first() {
        let certain = |id: i64, name: String| {
            let mut entry = entry(id, &name, &[(0.0, 1.0)]);
            entry["certain"] = json!(true);
            entry
        };
        let mut entries: Vec<Value> = (0..300)
            .map(|i| certain(9000 + i, format!("Aa {i}, Chad")))
            .collect();
        entries.push(certain(9900, "Seoul, South Korea".into()));
        let a = answer(&with_entries(entries.clone()), "Control Nation", None);
        assert_eq!(a["targets"].as_array().unwrap().len(), 10);
        assert_eq!(a["targets"][0]["name"], "Seoul, South Korea");
        assert_eq!(a["targets_in_all"], 301);
        assert!(a["left_out"].as_str().unwrap().contains("`target`"));
        let odds: Odds = serde_json::from_value(with_entries(entries)).unwrap();
        let a = evaluate_mission(
            &snapshot(),
            &odds,
            None,
            Some("Control Nation"),
            None,
            &rules,
        );
        assert!(a.unwrap().to_string().len() < 2500);
    }
}

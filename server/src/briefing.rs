//! `briefing`: what an advisor needs at the start of a planning phase, in one short answer.
//!
//! Each part can be missing without the others: the history, the odds, the notes. The answer
//! then says so. It does not rank the options by worth, and includes the rule that chose them.

mod changed;
mod named;
mod options;
mod targets;
#[cfg(test)]
mod tests;
mod waiting;

use rmcp::model::JsonObject;
use serde_json::{Map, Value, json};

use crate::campaign::player;
use crate::continuity::Plan;
use crate::contract::{Odds, Snapshot};
use crate::control_points;
use crate::missions::{Member, known_stock, team};
use crate::odds::date_warning;
use crate::rounding::round2;
use changed::{Changed, since_the_last_phase};
use options::{Choices, Shown, pick};
use waiting::{defence_of_the_largest, empty, ends_soon, no_defence, your_habs};

pub(crate) const DESCRIPTION: &str = "One call at the start of a planning phase. `continuity` first: strategy, open decisions and \
    goals, and how the missions of the last phase ended. Then what changed since, what ends in 35 \
    days, limits, stocks, your habs, empty slots, XP, and up to four possible missions for each councilor: examples, not advice. For each name in \
    `targets`: the missions against it and who does them best. Read `not_known` first. Only what your faction can see.";

/// Characters of JSON for the data. With what is around it, an answer stays under 8,000.
const LENGTH: usize = 7600;

const RULE: &str = "Examples, not advice: one target for each mission, at least 30%. In a nation where you \
    hold a point if there is one, then the best chance; at the lowest spend for 60% that you can pay, or else the best chance. \
    A target goes to the councilor with the best chance. At most two that always succeed. First, what a note names for them. `evaluate_mission` has the rest.";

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
    let odds = odds_of_now(s, &sources.odds, &mut not_known);
    let changed = since_the_last_phase(s, &sources.changes, &mut not_known);
    not_known.extend(odds.and_then(|odds| crate::odds::no_alien_site(s, odds)));
    let team = team(s);
    let choices = odds.map(|odds| Choices::new(s, odds, &team));
    let choices = choices.as_ref();
    let parts = Parts {
        s,
        not_known,
        changed,
        ends_soon: ends_soon(s),
        largest: defence_of_the_largest(s),
        habs: your_habs(s),
        no_defence: no_defence(s),
        not_used: empty(s),
        continuity: &sources.continuity,
        targets: targets::rows(s, choices, &sources.targets),
        team: &team,
        options: choices.map(|choices| choices.options(sources.plans)),
    };
    let mut answer = Value::Null;
    for room in ROOMS {
        answer = parts.shown(room);
        if answer.to_string().chars().count() <= LENGTH {
            break;
        }
    }
    answer
}

/// The odds, unless they are from another load. Puts into `not_known` what they lack.
fn odds_of_now<'a>(
    s: &Snapshot,
    odds: &Result<&'a Odds, String>,
    not_known: &mut Vec<String>,
) -> Option<&'a Odds> {
    let odds = match odds {
        Ok(odds) if odds.session == s.session => *odds,
        Ok(_) => {
            not_known.push(
                "Options of the councilors: the odds are from another load of a campaign. They are \
                 written again in the mission phase."
                    .to_string(),
            );
            return None;
        }
        Err(why) => {
            not_known.push(format!("Options of the councilors: {why}"));
            return None;
        }
    };
    not_known.extend(date_warning(s, odds));
    if !odds.complete || !odds.errors.is_empty() {
        not_known.push(
            "Some chances: the odds are not complete, so a better target can be missing."
                .to_string(),
        );
    }
    Some(odds)
}

/// How much of the parts that another tool has in full.
#[derive(Clone, Copy)]
struct Room {
    /// Characters of the changes.
    changes: usize,
    /// Lines of each list.
    lines: usize,
    /// Options for each councilor, and half of the missions against each target.
    options: usize,
}

/// Shorter and shorter: the first with which the answer has at most `LENGTH` is used, or the last.
const ROOMS: [Room; 5] = [
    Room {
        changes: 2400,
        lines: 16,
        options: 4,
    },
    Room {
        changes: 1500,
        lines: 12,
        options: 4,
    },
    Room {
        changes: 1000,
        lines: 8,
        options: 3,
    },
    Room {
        changes: 600,
        lines: 5,
        options: 2,
    },
    Room {
        changes: 300,
        lines: 3,
        options: 1,
    },
];

/// Everything that the answer can have, before it is cut.
struct Parts<'a> {
    s: &'a Snapshot,
    not_known: Vec<String>,
    changed: Changed,
    ends_soon: Vec<String>,
    largest: Option<String>,
    habs: Vec<String>,
    no_defence: Vec<String>,
    not_used: Vec<String>,
    continuity: &'a Value,
    targets: Vec<targets::Row>,
    team: &'a [Member<'a>],
    /// For each of `team`. `None`: there are no odds.
    options: Option<Vec<Vec<Shown>>>,
}

impl Parts<'_> {
    /// Without the parts that are empty.
    fn shown(&self, room: Room) -> Value {
        let s = self.s;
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
        put("not_known", json!(self.not_known));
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
        let changed = self.changed.shown(room.changes, &mut left_out);
        put("since_the_last_phase", changed);
        let mut list = |name: &str, all: &[String]| -> Vec<String> {
            if all.len() > room.lines {
                left_out.push(format!("{name}: {} more", all.len() - room.lines));
            }
            all.iter().take(room.lines).cloned().collect()
        };
        let mut soon = list("ends_soon", &self.ends_soon);
        soon.extend(self.largest.clone());
        put("ends_soon", json!(soon));
        put(
            "your_habs",
            match self.habs.is_empty() {
                true => json!("None."),
                false => json!(list("your_habs", &self.habs)),
            },
        );
        for (name, all) in [
            ("your_points_without_defence", &self.no_defence),
            ("not_used", &self.not_used),
        ] {
            put(name, json!(list(name, all)));
        }
        put("continuity", self.continuity.clone());
        let targets = self.targets.iter().map(|row| row.shown(2 * room.options));
        put("targets", targets.collect());
        if !self.targets.is_empty() && self.options.is_some() {
            put("targets_note", json!(targets::NOTE));
        }
        put("councilors", self.councilors(room.options));
        if self.options.is_some() {
            put("how_options_are_chosen", json!(RULE));
        }
        if room.options < ROOMS[0].options {
            let most = room.options;
            left_out.push(format!("options: at most {most} for each councilor"));
        }
        put("left_out", json!(left_out));
        Value::Object(data)
    }

    /// The mission that each has now, and at most `most` options.
    fn councilors(&self, most: usize) -> Value {
        let row = |(who, member): (usize, &Member)| {
            let mut row = json!({
                "name": member.name(),
                "mission_now": mission_now(self.s, member),
            });
            if let Some(options) = &self.options {
                let shown = pick(&options[who], most);
                row["options"] = match shown.is_empty() {
                    true => json!("None by the rule. See `evaluate_mission`."),
                    false => shown.iter().map(|option| option.text.as_str()).collect(),
                };
            }
            row
        };
        self.team.iter().enumerate().map(row).collect()
    }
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

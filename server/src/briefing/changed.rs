//! What changed since the last phase, from the history or else from the game's own logs.

use std::collections::BTreeSet;

use chrono::{Days, NaiveDate};
use serde_json::{Map, Value, json};

use crate::contract::Snapshot;
use crate::events;

/// Without a history, the game's own logs of this time stand for it.
const RECENT: Days = Days::new(14);

/// What changed, as groups of lines in the order of importance.
pub(super) struct Changed {
    from: String,
    groups: Vec<(String, Vec<String>)>,
    /// The tool that has the rest.
    more: &'static str,
}

impl Changed {
    pub(super) fn shown(&self, mut room: usize, left_out: &mut Vec<String>) -> Value {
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

/// Returns what changed. It is from the history, or from the game's own logs if the history does
/// not go back a week.
pub(super) fn since_the_last_phase(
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

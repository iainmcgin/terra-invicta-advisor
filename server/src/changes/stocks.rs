//! What changed in the stocks of the factions, and in global research.

use serde_json::Value;

use super::lines::Lines;
use super::period::Between;
use super::{section, text};
use crate::history::{State, record};
use crate::query::rounded;

pub(super) fn stocks(lines: &mut Lines, then: &State, now: &State, between: &Between, me: &str) {
    let mut factions: Vec<&String> = now.keys().collect();
    factions.sort_by_key(|name| *name != me);
    let labels = record::RESOURCES.map(|name| (name, name));
    let mission_control = [
        ("mission_control_used", "mission control in use"),
        ("mission_control_capacity", "mission control capacity"),
    ];
    for faction in factions {
        let (old, new) = (&then[faction.as_str()], &now[faction.as_str()]);
        let mut parts = Vec::new();
        for (field, label) in labels.iter().chain(&mission_control) {
            let hidden = between
                .hidden_stocks
                .contains(&(faction.clone(), (*field).to_string()));
            match (old[*field].as_f64(), new[*field].as_f64()) {
                (Some(old), Some(new)) if !hidden => {
                    if old != new {
                        parts.push(format!("{label} {} to {}", rounded(old), rounded(new)));
                    }
                }
                (Some(_), Some(new)) => {
                    parts.push(format!("{label} visible again, {}", rounded(new)));
                }
                (None, Some(new)) => parts.push(format!("{label} now visible, {}", rounded(new))),
                (Some(old), None) => {
                    parts.push(format!("{label} not visible now, was {}", rounded(old)));
                }
                (None, None) => {}
            }
        }
        if !parts.is_empty() {
            let text = format!("{faction}: {}", parts.join(", "));
            lines.add("stocks", &[faction], text);
        }
    }
}

pub(super) fn research(lines: &mut Lines, then: &State, now: &State) {
    let finished = section(now, "finished_techs");
    let (then, now) = (section(then, "techs"), section(now, "techs"));
    let leader = |tech: &Value| match text(tech, "leader") {
        "" => "nobody leads".to_string(),
        name => format!("{name} leads"),
    };
    let points = |tech: &Value, field: &str| rounded(tech[field].as_f64().unwrap_or_default());
    for (key, new) in now {
        let name = text(new, "name");
        let cost = points(new, "cost");
        let line = match then.get(key) {
            None => format!(
                "{name}: started, {} of {cost}, {}",
                points(new, "progress"),
                leader(new)
            ),
            Some(old) if old == new => continue,
            Some(old) => {
                let led = if old["leader"] == new["leader"] {
                    leader(new)
                } else {
                    format!("{} now. Before, {}", leader(new), leader(old))
                };
                let (from, to) = (points(old, "progress"), points(new, "progress"));
                format!("{name}: {from} to {to} of {cost}, {led}")
            }
        };
        lines.add("research", &[text(new, "leader")], line);
    }
    for (key, old) in then {
        if !now.contains_key(key) {
            let how = if finished.contains_key(key) {
                "finished"
            } else {
                "not in progress any more"
            };
            let text = format!("{}: {how}. Before, {}", text(old, "name"), leader(old));
            lines.add("research", &[self::text(old, "leader")], text);
        }
    }
}

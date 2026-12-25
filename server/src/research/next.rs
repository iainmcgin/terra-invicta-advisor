//! `research_path` in reverse: what a tech or project leads to, and the global techs
//! that can be picked now.
//!
//! What can be picked is `TIGlobalResearchState.AvailableTechs`. What is hidden behind a
//! tech is never mentioned for that tech, not even that there is something: the tech tree
//! leaves it out too (`TIProjectTemplate.ShouldHide`).

use serde_json::{Map, Value, json};

use super::{Need, Node, Path, Research, Status, count, find_target};
use crate::contract::Snapshot;
use crate::effects;
use crate::rounding::round2;
use crate::templates::TemplateType::{HabModule, Tech};
use crate::templates::{Record, TemplateType, Templates, View, text};

/// Characters of JSON for the techs. With the texts, an answer stays under about 6,000.
const LENGTH: usize = 5000;
const SHORT_LENGTH: usize = 500;

/// What needs one tech or project directly.
struct Leads<'a> {
    /// Nothing else is still missing before these. With the names that could stand in for it.
    opens: Vec<(Node<'a>, Vec<&'a str>)>,
    /// These also need what is named here.
    needs_more: Vec<(Node<'a>, Vec<String>)>,
}

/// How much is written of what needs a tech and something else.
#[derive(Clone, Copy, PartialEq)]
enum Detail {
    /// Everything, with what else it needs.
    Full,
    Names,
    Count,
    /// Only the number, and no effects of what it opens.
    Short,
}

struct Writer<'a> {
    research: Research<'a>,
    records: &'a [(TemplateType, Record)],
    effects: Option<effects::Files<'a>>,
}

/// The answer to `next_techs`. The error is written for the advisor.
pub fn next_techs(
    templates: &Templates,
    s: &Snapshot,
    only: Option<&str>,
) -> Result<Value, String> {
    let records = templates.read_all()?;
    let view = View::new(&records, Some(s));
    let only = only.map(|name| find_target(&view, name)).transpose()?;
    let (files, error) = match effects::Files::read(&templates.dir) {
        Ok(files) => (Some(files), None),
        Err(error) => (None, Some(error)),
    };
    let writer = Writer {
        research: Research::new(&records, &view, s),
        records: &records,
        effects: files,
    };
    let mut answer = match only {
        Some(node) => writer.one(node),
        None => writer.all(),
    };
    if let Some(error) = error {
        answer["effects_note"] = json!(format!("The effects are left out. {error}"));
    }
    Ok(answer)
}

impl<'a> Writer<'a> {
    fn all(&self) -> Value {
        let research = &self.research;
        let techs = research.techs.iter().copied();
        let techs = techs.filter(|tech| research.status(*tech) == Status::Available);
        let mut techs: Vec<Node> = techs.collect();
        // By category, so that what a faction's bonus covers stands together.
        techs.sort_by_key(|tech| (text(tech.record, "techCategory"), tech.name()));

        let write = |detail| -> Vec<Value> {
            let all = techs.iter().map(|tech| self.write(*tech, detail));
            all.collect()
        };
        let size = |written: &Value| written.to_string().chars().count() + 1;
        let mut written = write(Detail::Names);
        if written.iter().map(size).sum::<usize>() > LENGTH {
            written = write(Detail::Count);
        }
        // Before a whole tech goes, since that always hits the last categories.
        let mut cut = Vec::new();
        if written.iter().map(size).sum::<usize>() > LENGTH {
            let with_effects = std::mem::replace(&mut written, write(Detail::Short));
            if written != with_effects {
                cut.push(
                    "There was no room for the `effects` of what these open. Pass one as `name`."
                        .to_string(),
                );
            }
        }
        let mut length = 0;
        let mut shown = Vec::new();
        let mut rest = Vec::new();
        for (tech, written) in techs.iter().zip(written) {
            let size = size(&written);
            if length + size <= LENGTH {
                length += size;
                shown.push(written);
            } else {
                rest.push(*tech);
            }
        }
        let mut answer = json!({
            "answer": format!(
                "{} can be picked now. The faction that gave the most to a finished \
                 tech picks the next one for its slot. The techs in progress are not listed: \
                 `get_research` has them, and in `race` whether you can still lead.",
                count(techs.len(), "global tech")
            ),
            "techs": shown,
        });
        if !rest.is_empty() {
            let short = self.short_lines(&rest);
            let unlisted = rest.len() - short.len();
            answer["not_shown"] = json!(short);
            cut.push(
                "There was no room for the techs in `not_shown`, only for how many things need each."
                    .to_string(),
            );
            if unlisted > 0 {
                cut.push(format!(
                    "{unlisted} more are not listed: `query` has them all, table `research`."
                ));
            }
        }
        if !cut.is_empty() {
            answer["cut"] = json!(cut.join(" "));
        }
        answer["notes"] = json!(self.notes(&techs));
        answer
    }

    /// A line for each of the first `techs`, as many as fit.
    fn short_lines(&self, techs: &[Node<'a>]) -> Vec<String> {
        let mut length = 0;
        let mut short: Vec<String> = Vec::new();
        for tech in techs {
            let cost = self.research.points(*tech).cost.map(round2);
            let cost = cost.map_or("cost unknown".to_string(), |cost| format!("{cost}"));
            let category = text(tech.record, "techCategory");
            let leads = self.leads(*tech);
            let (opens, more) = (leads.opens.len(), leads.needs_more.len());
            let line = format!(
                "{} ({category}, {cost}, opens {opens}, needed for {more} more)",
                tech.name()
            );
            length += line.chars().count() + 3;
            if length > SHORT_LENGTH {
                break;
            }
            short.push(line);
        }
        short
    }

    fn one(&self, node: Node<'a>) -> Value {
        let status = self.research.status(node);
        let name = node.name();
        let answer = match status {
            Status::Completed | Status::Closed => format!(
                "{name} is {}, so it holds nothing back any more.",
                status.name()
            ),
            _ => {
                let leads = self.leads(node);
                match (leads.opens.len(), leads.needs_more.len()) {
                    (0, 0) => format!("Nothing that the game shows waits for {name}."),
                    (0, more) => format!(
                        "Nothing that the game shows waits for {name} alone; {more} {} it and \
                         something else.",
                        if more == 1 { "needs" } else { "need" }
                    ),
                    (opens, more) => format!(
                        "{name} is all that is still missing before {} that the game shows, and \
                         {more} more need it and something else.",
                        count(opens, "step")
                    ),
                }
            }
        };
        let mut written = self.write(node, Detail::Full);
        let mut cut = None;
        if written.to_string().chars().count() > LENGTH {
            written = self.write(node, Detail::Names);
            cut = Some("There was no room for more than the names in `also_needed_for`.");
        }
        written["status"] = json!(status.name());
        if !matches!(status, Status::Completed | Status::Closed) {
            let left = self.research.points(node).left();
            written["points_left"] = json!(left.map(round2));
            if left.is_none() {
                let mut unknown = written["unknown"].as_array().cloned().unwrap_or_default();
                unknown.push(json!("points_left"));
                written["unknown"] = json!(unknown);
            }
        }
        if self.research.is_paused(node) {
            written["paused"] = json!(true);
        }
        let mut answer = json!({
            "answer": answer,
            if node.t == Tech { "tech" } else { "project" }: written,
            "notes": self.notes(&[node]),
        });
        if let Some(cut) = cut {
            answer["cut"] = json!(cut);
        }
        answer
    }

    fn leads(&self, node: Node<'a>) -> Leads<'a> {
        let research = &self.research;
        let mut leads = Leads {
            opens: Vec::new(),
            needs_more: Vec::new(),
        };
        let ids = self
            .records
            .iter()
            .map(|(_, record)| text(record, "dataName"));
        for later in ids.filter_map(|id| research.node(id)) {
            // An end-game tech needs every other one, which says nothing about this one.
            if later.flag("endGameTech") || !matches!(research.status(later), Status::Locked) {
                continue;
            }
            let (mut others, mut instead, mut found) = (Vec::new(), Vec::new(), false);
            let mut needs_hidden = false;
            for need in research.needs(later) {
                match need {
                    Need::Hidden => needs_hidden = true,
                    Need::AnyOf(options) => {
                        let names = options.iter().filter(|o| o.id() != node.id());
                        let names: Vec<&str> = names.map(|option| option.name()).collect();
                        if names.len() < options.len() {
                            found = true;
                            instead = names;
                        } else {
                            others.push(names.join(" or "));
                        }
                    }
                }
            }
            if !found {
                continue;
            }
            if needs_hidden {
                // Once, or the hidden ones could be counted.
                others.push("something not yet visible".to_string());
            }
            if others.is_empty() {
                leads.opens.push((later, instead));
            } else {
                leads.needs_more.push((later, others));
            }
        }
        leads
    }

    fn write(&self, node: Node<'a>, detail: Detail) -> Value {
        let mut written = self.describe(node);
        // The list of techs, or the field that holds this one, says it.
        written.remove("type");
        let leads = self.leads(node);
        let opens = leads.opens.iter().map(|(later, instead)| {
            let mut opened = self.describe(*later);
            if detail != Detail::Full {
                opened.remove("category");
            }
            if detail == Detail::Short {
                opened.remove("effects");
            }
            if !instead.is_empty() {
                opened.insert("also_opened_by".into(), json!(instead));
            }
            Value::from(opened)
        });
        written.insert("opens".into(), opens.collect());
        let more = &leads.needs_more;
        let more = match detail {
            Detail::Count | Detail::Short => json!(more.len()),
            Detail::Names => more.iter().map(|(later, _)| later.name()).collect(),
            Detail::Full => {
                let more = more.iter().map(|(later, others)| {
                    let mut later = self.describe(*later);
                    later.insert("still_needs".into(), json!(others));
                    Value::from(later)
                });
                more.collect()
            }
        };
        written.insert("also_needed_for".into(), more);
        written.into()
    }

    fn describe(&self, node: Node<'a>) -> Map<String, Value> {
        let research = &self.research;
        let mut described = Map::new();
        described.insert("name".into(), json!(node.name()));
        let kind = if node.t == Tech { "tech" } else { "project" };
        described.insert("type".into(), json!(kind));
        let category = text(node.record, "techCategory");
        described.insert("category".into(), json!(category));
        let points = research.points(node);
        described.insert("cost".into(), json!(points.cost.map(round2)));
        if let Some(least) = points.cost_at_least {
            described.insert("cost_at_least".into(), json!(round2(least)));
            described.insert("unknown".into(), json!(["cost"]));
        }
        if research.may_be_lost(node) {
            let chance = research.unlock_chance(node);
            described.insert("unlock_chance_at_least".into(), json!(chance));
            if chance.is_none() {
                described.insert("unknown".into(), json!(["unlock_chance_at_least"]));
            }
        }
        let effects = node.record.get("effects").and_then(Value::as_array);
        let effects = effects.into_iter().flatten().filter_map(Value::as_str);
        let faction = research.s.player_faction.name.as_str();
        let lines = effects.filter_map(|id| self.effects.as_ref()?.line(id, Some(faction)));
        let lines: Vec<String> = lines.collect();
        if !lines.is_empty() {
            described.insert("effects".into(), json!(lines));
        }
        let modules = self.records.iter().filter(|(t, record)| {
            *t == HabModule
                && text(record, "requiredProjectName") == node.id()
                && research.view.shows(HabModule, record)
        });
        let modules: Vec<&str> = modules.map(|(_, m)| text(m, "display_name")).collect();
        if !modules.is_empty() {
            described.insert("hab_modules".into(), json!(modules));
        }
        described
    }

    fn notes(&self, nodes: &[Node<'a>]) -> Vec<String> {
        let research = &self.research;
        let mut steps = nodes.to_vec();
        for node in nodes {
            let opened = self.leads(*node).opens;
            for (later, _) in opened {
                if !steps.iter().any(|step| step.id() == later.id()) {
                    steps.push(later);
                }
            }
        }
        let mut notes = vec![
            research.cost_note(),
            "`opens` lists what only this still holds back. A project there still has to unlock, by \
             chance: `unlock_chance_at_least` is given if that can fail. Ship parts and what the game \
             does not show yet are never listed. End-game techs need every other tech and are not \
             listed."
                .to_string(),
        ];
        notes.extend(research.conditions(&Path {
            steps,
            needs_hidden: false,
        }));
        notes
    }
}

#[cfg(test)]
mod tests;

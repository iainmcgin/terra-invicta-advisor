//! What is left to research before a tech or project.
//!
//! The rules come from the disassembly of game version 1.0.65, not from running it:
//!
//! - **Prerequisites.** All of `prereqs` are needed. `altPrereq0` can stand in for the
//!   first of them and `altPrereq1` for the second: `TITechTemplate.TechPrereqsSatisfied`,
//!   `TIProjectTemplate.TechPrereqsSatisfied`. A name that no record has is skipped, and
//!   does not count for that numbering: `TIGenericTechTemplate.get_TechPrereqs`.
//! - **Other conditions of a project** (`TIProjectTemplate.PrereqsSatisfied`): its nation
//!   exists, nobody has finished it if it is `oneTimeGlobally`, and faction, objective and
//!   milestone. The last three hold for every project shown here, unless it is available
//!   or completed: `TIProjectTemplate.ShouldHide` hides it otherwise.
//! - **One-time projects** that anyone has finished count as a finished prerequisite for
//!   everyone: `TIFactionState.AddCompletedProject`, `finishedOneTimeOnlyProjects`.
//! - **End-game techs** can be picked only when every other tech is finished or in
//!   progress: `TIGlobalResearchState.AvailableTechs`.
//! - **Cost.** `researchCost` over the campaign's research speed. A repeatable project
//!   costs that times one more than the times this faction has finished it. An end-game
//!   tech, times one more than the end-game techs finished in its category:
//!   `TIProjectTemplate.GetResearchCost`, `TITechTemplate.GetResearchCost`.
//! - **Unlocking.** One roll when the last prerequisite finishes
//!   (`TIFactionState.RollToAddProjectTrigger`, `GetProjectUnlockChance`). If it succeeds,
//!   a monthly chance, applied day by day (`DailyProjectTriggerCheck`), which starts at
//!   `initialUnlockChance` and grows by `deltaUnlockChance` times one more than the
//!   research speed, up to `maxUnlockChance` (`MonthlyProjectTriggerChanceChange`).
//! - **Paused projects** keep their progress (`TIFactionState.SetProjectInSlot`). A file of an
//!   older mod does not hold it.

mod next;
mod report;
pub(crate) mod table;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use crate::contract::{self, Snapshot};
use crate::templates::TemplateType::{self, Project, Tech};
use crate::templates::{Record, Templates, View, text};
pub use next::next_techs;

/// Choices between two prerequisites that are compared in every combination. The
/// game's files need at most 4 for one target.
const MAX_CHOICES: usize = 10;

/// It becomes available when the player has missed a project, not by a roll:
/// `TIFactionState.CheckForMissedProjectProject`.
const PROJECT_REVIEW: &str = "Project_ReviewFailedProjects";

/// The factions' template names, which `factionAlways` holds, by the name in the
/// snapshot. From `TIFactionTemplate.en`.
const FACTIONS: [(&str, &str); 7] = [
    ("The Resistance", "ResistCouncil"),
    ("Humanity First", "DestroyCouncil"),
    ("The Initiative", "ExploitCouncil"),
    ("The Servants", "SubmitCouncil"),
    ("The Protectorate", "AppeaseCouncil"),
    ("The Academy", "CooperateCouncil"),
    ("Project Exodus", "EscapeCouncil"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Completed,
    InProgress,
    Available,
    /// A project whose prerequisites are finished, but which has not been unlocked.
    WaitingToUnlock,
    Locked,
    /// A one-time project that another faction is known to have finished.
    Closed,
}

impl Status {
    fn name(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::InProgress => "in_progress",
            Self::Available => "available",
            Self::WaitingToUnlock => "waiting_to_unlock",
            Self::Locked => "locked",
            Self::Closed => "closed",
        }
    }
}

/// A shown tech or project.
#[derive(Clone, Copy)]
struct Node<'a> {
    t: TemplateType,
    record: &'a Record,
}

impl<'a> Node<'a> {
    fn id(self) -> &'a str {
        text(self.record, "dataName")
    }

    fn name(self) -> &'a str {
        text(self.record, "display_name")
    }

    fn flag(self, field: &str) -> bool {
        self.record.get(field) == Some(&Value::Bool(true))
    }

    fn number(self, field: &str) -> Option<f64> {
        self.record.get(field).and_then(Value::as_f64)
    }

    /// Whether its cost grows each time it is finished.
    fn repeats(self) -> bool {
        self.flag("repeatable") || self.flag("endGameTech")
    }
}

/// A step, and which of its needs offers two prerequisites.
type Choice<'a> = (&'a str, usize);

/// What has to happen for one entry of a list of prerequisites.
enum Need<'a> {
    /// Any one of these, none of them finished. Never empty.
    AnyOf(Vec<Node<'a>>),
    /// Something that the game does not show.
    Hidden,
}

/// Research points. `None` is unknown.
struct Points {
    cost: Option<f64>,
    /// The least an unknown cost can be.
    cost_at_least: Option<f64>,
    progress: Option<f64>,
}

impl Points {
    fn left(&self) -> Option<f64> {
        Some((self.cost? - self.progress?).max(0.0))
    }

    /// The least that can be left, or `None` if that could be anything.
    fn at_least(&self) -> Option<f64> {
        let cost = self.cost.or(self.cost_at_least)?;
        Some((cost - self.progress?).max(0.0))
    }
}

/// The unfinished steps to one target, for one way of choosing between alternatives.
struct Path<'a> {
    /// Every step after those it needs. The target is last.
    steps: Vec<Node<'a>>,
    needs_hidden: bool,
}

struct Research<'a> {
    s: &'a Snapshot,
    /// Every tech and project in the files, hidden ones too, by `dataName`.
    all: HashMap<&'a str, (TemplateType, &'a Record)>,
    /// In the order of the files.
    techs: Vec<Node<'a>>,
    view: &'a View<'a>,
    /// Finished by the player, and one-time projects known to be finished by others.
    done: HashSet<&'a str>,
    done_by_others: HashSet<&'a str>,
    /// The campaign's research speed, if what is in progress shows it.
    speed: Option<f64>,
}

/// The answer to `research_path`. The error is written for the advisor.
pub fn research_path(
    templates: &Templates,
    s: &Snapshot,
    target: &str,
    research_per_month: Option<&str>,
) -> Result<Value, String> {
    let given = research_per_month.map(parse_rate).transpose()?;
    let records = templates.read_all()?;
    let view = View::new(&records, Some(s));
    let target = find_target(&view, target)?;
    Research::new(&records, &view, s).answer(target, given)
}

/// The status of a shown project that the player neither has nor can start, and what
/// this tool says stands before it.
pub(crate) fn why_locked(
    records: &[(TemplateType, Record)],
    view: &View,
    s: &Snapshot,
    project: &Record,
) -> (&'static str, String) {
    let research = Research::new(records, view, s);
    let target = Node {
        t: Project,
        record: project,
    };
    let status = research.status(target);
    if status == Status::Closed {
        return (status.name(), closed(target.name()));
    }
    let why = match research.best_path(target) {
        Some((path, ..)) => research.summary(target, status, &path),
        None => String::new(),
    };
    let more = "`research_path` gives the steps, the chance to unlock and other conditions.";
    (status.name(), format!("{why} {more}").trim().to_string())
}

fn closed(name: &str) -> String {
    format!(
        "Another faction has completed {name}, which only one faction can do. It is closed to you."
    )
}

fn parse_rate(text: &str) -> Result<f64, String> {
    let rate = text.trim().parse::<f64>().ok();
    rate.filter(|rate| rate.is_finite() && *rate > 0.0)
        .ok_or_else(|| {
            "`research_per_month` must be a number above 0, such as \"450\", without separators or \
             units. Leave it out to use the current income."
                .to_string()
        })
}

fn find_target<'a>(view: &View<'a>, name: &str) -> Result<Node<'a>, String> {
    let mut found: Vec<Node> = [Tech, Project]
        .into_iter()
        .flat_map(|t| {
            view.find(t, name)
                .into_iter()
                .map(move |record| Node { t, record })
        })
        .collect();
    // As in `lookup_template`, a `dataName` wins over what another record is called.
    let wanted = name.trim().to_lowercase();
    if let Some(exact) = found.iter().find(|n| n.id().to_lowercase() == wanted) {
        found = vec![*exact];
    }
    match found[..] {
        [node] => Ok(node),
        // The very words of `lookup_template`, so that a hidden project cannot be told
        // from a name that does not exist.
        [] => Err(view
            .lookup(Project, name)
            .err()
            .unwrap_or_else(|| format!("There is no tech or project named \"{name}\"."))),
        _ => {
            let names: Vec<&str> = found.iter().map(|n| n.id()).collect();
            Err(format!(
                "\"{name}\" matches more than one tech or project: {}. Ask for one of these.",
                names.join(", ")
            ))
        }
    }
}

fn listed(list: &[String], id: &str) -> bool {
    list.iter().any(|name| name == id)
}

fn count(number: usize, noun: &str) -> String {
    format!("{number} {noun}{}", if number == 1 { "" } else { "s" })
}

impl<'a> Research<'a> {
    fn new(records: &'a [(TemplateType, Record)], view: &'a View<'a>, s: &'a Snapshot) -> Self {
        let all: HashMap<_, _> = records
            .iter()
            .filter(|(t, _)| matches!(t, Tech | Project))
            .map(|(t, record)| (text(record, "dataName"), (*t, record)))
            .collect();
        let techs = records.iter().filter(|(t, _)| *t == Tech);
        let techs = techs.map(|(t, record)| Node { t: *t, record }).collect();

        let me = s.player_faction.id;
        let others = s.factions.iter().filter(|f| f.id != me);
        let done_by_others: HashSet<&str> = others
            .flat_map(|f| f.completed_projects.iter().flatten())
            .map(String::as_str)
            .filter(|id| {
                all.get(id)
                    .is_some_and(|(_, r)| r.get("oneTimeGlobally") == Some(&Value::Bool(true)))
            })
            .collect();
        let done = s.research.finished_techs.iter();
        let done = done.chain(&s.research.completed_projects);
        let done = done
            .map(String::as_str)
            .chain(done_by_others.iter().copied());
        let mut research = Self {
            s,
            done: done.collect(),
            all,
            techs,
            view,
            done_by_others,
            speed: None,
        };
        research.speed = research.find_speed();
        research
    }

    /// The factor by which this campaign's costs are lower than those in the files.
    /// `None` unless everything in progress agrees.
    fn find_speed(&self) -> Option<f64> {
        let research = &self.s.research;
        let techs = research.techs.iter().map(|t| (&t.data_name, t.cost));
        let projects = research.my_projects.iter().map(|p| (&p.data_name, p.cost));
        let mut speeds = techs.chain(projects).filter_map(|(id, cost)| {
            let node = self.node(id)?;
            let base = node.number("researchCost")?;
            (!node.repeats() && cost > 0.0 && base > 0.0).then_some(base / cost)
        });
        let first = speeds.next()?;
        speeds
            .all(|speed| (speed / first - 1.0).abs() < 1e-3)
            .then_some(first)
    }

    /// The tech or project called `id`, if the game shows it.
    fn node(&self, id: &str) -> Option<Node<'a>> {
        let (t, record) = *self.all.get(id)?;
        self.view.shows(t, record).then_some(Node { t, record })
    }

    /// The player's own record of a project, in a slot or paused.
    fn own(&self, node: Node) -> Option<&'a contract::Project> {
        let mut projects = self.s.research.my_projects.iter();
        projects.find(|p| node.t == Project && p.data_name == node.id())
    }

    /// Cost and progress. `None` when it is not in one of the slots, or is finished there.
    fn slot(&self, node: Node) -> Option<(f64, f64)> {
        let research = &self.s.research;
        if node.t == Tech {
            let mut slots = research.techs.iter();
            let slot = slots.find(|t| t.data_name == node.id())?;
            Some((slot.cost, slot.progress))
        } else {
            let slot = self.own(node)?;
            let runs = slot.paused != Some(true) && slot.completed != Some(true);
            runs.then_some((slot.cost, slot.progress))
        }
    }

    /// The same for a project that is in no slot, or that is finished and can be repeated.
    /// That one starts again from 0: `SetProjectInSlot`. The mod reads its cost from
    /// `GetResearchCost`, which by then counts the time it was finished.
    fn waiting(&self, node: Node) -> Option<(f64, f64)> {
        let project = self.own(node)?;
        match (project.completed, project.paused) {
            (Some(true), _) => Some((project.cost, 0.0)),
            (_, Some(true)) => Some((project.cost, project.progress)),
            _ => None,
        }
    }

    /// Started, not finished, and in no slot.
    fn is_paused(&self, node: Node<'a>) -> bool {
        if node.t != Project || self.status(node) != Status::Available {
            return false;
        }
        if let Some(project) = self.own(node) {
            return project.paused == Some(true) && project.completed != Some(true);
        }
        // A mod that writes the slots has every paused project in `my_projects`. It leaves out
        // a finished one in a closed slot. An older mod names both without their progress.
        if self.s.research.project_slots.is_some() && self.done.contains(node.id()) {
            return false;
        }
        let me = self.s.player_faction.id;
        let player = self.s.factions.iter().find(|f| f.id == me);
        let started = player.and_then(|f| f.current_projects.as_deref());
        started.is_some_and(|started| listed(started, node.id()))
    }

    fn is_available_project(&self, node: Node) -> bool {
        node.t == Project && listed(&self.s.research.available_projects, node.id())
    }

    fn status(&self, node: Node<'a>) -> Status {
        let id = node.id();
        if self.done.contains(id) && !node.repeats() {
            // The player's own list first: a one-time project can be in both.
            let own = listed(&self.s.research.completed_projects, id);
            return if self.done_by_others.contains(id) && !own {
                Status::Closed
            } else {
                Status::Completed
            };
        }
        if self.slot(node).is_some() {
            return Status::InProgress;
        }
        // Whatever its prerequisites: a project can also be had from another faction.
        if self.is_available_project(node) {
            return Status::Available;
        }
        if self.done.contains(id) && node.t == Project {
            return Status::Completed;
        }
        match (self.needs(node).is_empty(), node.t) {
            (false, _) => Status::Locked,
            (true, Tech) => Status::Available,
            (true, _) => Status::WaitingToUnlock,
        }
    }

    /// What is unfinished among the direct prerequisites. Nothing for a step that can
    /// be worked on now.
    fn needs(&self, node: Node<'a>) -> Vec<Need<'a>> {
        if self.slot(node).is_some() || self.is_available_project(node) {
            return Vec::new();
        }
        if node.flag("endGameTech") {
            let others = self.techs.iter().filter(|tech| {
                !tech.flag("endGameTech")
                    && !self.done.contains(tech.id())
                    && self.slot(**tech).is_none()
            });
            return others.map(|tech| Need::AnyOf(vec![*tech])).collect();
        }
        let prereqs = node.record.get("prereqs").and_then(Value::as_array);
        let prereqs = prereqs.into_iter().flatten().filter_map(Value::as_str);
        let known = prereqs.filter(|id| self.all.contains_key(id));
        let mut needs = Vec::new();
        for (i, id) in known.enumerate() {
            let alternative = match i {
                0 => text(node.record, "altPrereq0"),
                1 => text(node.record, "altPrereq1"),
                _ => "",
            };
            let options: Vec<&str> = [id, alternative]
                .into_iter()
                .filter(|id| self.all.contains_key(id))
                .collect();
            if options.iter().any(|id| self.done.contains(id)) {
                continue;
            }
            let shown: Vec<Node> = options.iter().filter_map(|id| self.node(id)).collect();
            needs.push(if shown.is_empty() {
                Need::Hidden
            } else {
                Need::AnyOf(shown)
            });
        }
        needs
    }

    fn points(&self, node: Node) -> Points {
        if let Some((cost, progress)) = self.slot(node).or_else(|| self.waiting(node)) {
            return Points {
                cost: Some(cost),
                cost_at_least: None,
                progress: Some(progress),
            };
        }
        let base = node.number("researchCost");
        let once = base.map(|base| base / self.speed.unwrap_or(1.0));
        let finished_before = if node.flag("endGameTech") {
            self.techs.iter().any(|tech| {
                tech.flag("endGameTech")
                    && text(tech.record, "techCategory") == text(node.record, "techCategory")
                    && self.done.contains(tech.id())
            })
        } else {
            node.repeats() && self.done.contains(node.id())
        };
        let (cost, cost_at_least) = if finished_before {
            // How many times is not in the snapshot.
            (None, once.map(|once| once * 2.0))
        } else {
            (once, None)
        };
        Points {
            cost,
            cost_at_least,
            progress: (!self.is_paused(node)).then_some(0.0),
        }
    }

    /// The choices between two unfinished prerequisites on any way to `target`.
    fn choices(&self, target: Node<'a>) -> Vec<Choice<'a>> {
        let (mut seen, mut queue, mut choices) = (HashSet::new(), vec![target], Vec::new());
        while let Some(node) = queue.pop() {
            if !seen.insert(node.id()) {
                continue;
            }
            for (i, need) in self.needs(node).into_iter().enumerate() {
                if let Need::AnyOf(options) = need {
                    if options.len() > 1 {
                        choices.push((node.id(), i));
                    }
                    queue.extend(options);
                }
            }
        }
        choices
    }

    /// The path that takes the second option wherever `second` holds that choice.
    /// `None` if it would go in a circle.
    fn path(&self, target: Node<'a>, second: &HashSet<Choice>) -> Option<Path<'a>> {
        // Depth first, with each step added after everything it needs.
        fn visit<'a>(
            research: &Research<'a>,
            node: Node<'a>,
            second: &HashSet<Choice>,
            open: &mut HashSet<&'a str>,
            added: &mut HashSet<&'a str>,
            path: &mut Path<'a>,
        ) -> Option<()> {
            if added.contains(node.id()) {
                return Some(());
            }
            if !open.insert(node.id()) {
                return None;
            }
            for (i, need) in research.needs(node).into_iter().enumerate() {
                match need {
                    Need::Hidden => path.needs_hidden = true,
                    Need::AnyOf(options) => {
                        let chosen = usize::from(second.contains(&(node.id(), i)));
                        let chosen = options.get(chosen).or(options.first())?;
                        visit(research, *chosen, second, open, added, path)?;
                    }
                }
            }
            added.insert(node.id());
            path.steps.push(node);
            Some(())
        }
        let mut path = Path {
            steps: Vec::new(),
            needs_hidden: false,
        };
        let (mut open, mut added) = (HashSet::new(), HashSet::new());
        visit(self, target, second, &mut open, &mut added, &mut path)?;
        // What can be worked on now goes first. It needs nothing, so the order still works.
        path.steps.sort_by_key(|step| match self.status(*step) {
            _ if step.id() == target.id() => 3,
            Status::InProgress => 0,
            Status::Available => 1,
            _ => 2,
        });
        Some(path)
    }

    /// The path with the fewest points left, the choices it makes, and whether every
    /// combination was compared.
    fn best_path(&self, target: Node<'a>) -> Option<(Path<'a>, HashSet<Choice<'a>>, bool)> {
        let choices = self.choices(target);
        let compared = choices.len().min(MAX_CHOICES);
        let paths = (0..1usize << compared).filter_map(|mask| {
            let second = (0..compared).filter(|i| mask & (1 << i) != 0);
            let second: HashSet<_> = second.map(|i| choices[i]).collect();
            Some((self.path(target, &second)?, second))
        });
        let rank = |path: &Path| {
            let least = path.steps.iter().map(|step| {
                let points = self.points(*step);
                let cost = points.cost.or(points.cost_at_least).unwrap_or(0.0);
                (cost - points.progress.unwrap_or(0.0)).max(0.0)
            });
            (path.needs_hidden, least.sum::<f64>(), path.steps.len())
        };
        let (path, second) = paths.min_by(|(a, _), (b, _)| {
            let (a, b) = (rank(a), rank(b));
            a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2))
        })?;
        Some((path, second, compared == choices.len()))
    }

    /// Whether the one roll for this project is still ahead, or may have failed.
    fn is_to_unlock(&self, node: Node<'a>) -> bool {
        let locked = matches!(self.status(node), Status::Locked | Status::WaitingToUnlock);
        node.t == Project && node.id() != PROJECT_REVIEW && locked
    }

    /// The least that the chance of the one roll can be, in percent:
    /// `GetProjectUnlockChance` only adds to it. `None` is unknown.
    ///
    /// The tech tree shows this chance, with its additions, for every project it shows:
    /// `ResearchScreenController.UpdateSelectedTechPanel`. No screen shows the numbers of
    /// the monthly chance, so they are left out. Never say which other faction
    /// `factionAlways` names.
    fn unlock_chance(&self, node: Node) -> Option<f64> {
        let mine = self.s.player_faction.name.to_lowercase();
        let mine = FACTIONS
            .iter()
            .find(|(name, _)| name.to_lowercase() == mine);
        match (text(node.record, "factionAlways"), mine) {
            ("" | "Random", _) => node.number("factionAvailableChance"),
            (always, Some((_, mine))) if always == *mine => Some(100.0),
            (_, Some(_)) => node.number("factionAvailableChance"),
            (_, None) => None,
        }
    }

    /// Whether the roll cannot fail: only a random number above the chance fails it, and that number
    /// goes up to 100.
    fn is_certain(&self, node: Node) -> bool {
        self.unlock_chance(node)
            .is_some_and(|chance| chance >= 100.0)
    }

    fn may_be_lost(&self, node: Node<'a>) -> bool {
        self.is_to_unlock(node) && !self.is_certain(node)
    }

    /// Whether its roll has normally been made: it comes when the last prerequisite
    /// finishes.
    fn has_rolled(&self, node: Node<'a>) -> bool {
        self.may_be_lost(node) && self.status(node) == Status::WaitingToUnlock
    }
}

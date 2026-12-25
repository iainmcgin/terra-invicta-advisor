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
pub(crate) mod table;

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value, json};

use crate::contract::{self, Snapshot};
use crate::rounding::{round1, round2};
use crate::templates::TemplateType::{self, Project, Tech};
use crate::templates::{Record, Templates, View, text};

pub use next::next_techs;

/// Choices between two prerequisites that are compared in every combination. The
/// game's files need at most 4 for one target.
const MAX_CHOICES: usize = 10;

/// Characters of JSON for the steps shown in full, and then for the names of the rest.
/// With the texts, an answer stays under about 6,000.
const STEPS_LENGTH: usize = 3000;
const NAMES_LENGTH: usize = 700;

/// Projects named because they may never unlock, among the steps that were cut.
const MAX_RISKY: usize = 8;

const MONTHS: &str = "months_if_all_your_research_went_into_it";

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

    fn step(&self, node: Node<'a>) -> Value {
        let points = self.points(node);
        let status = self.status(node);
        let mut step = Map::new();
        step.insert(
            "type".into(),
            if node.t == Tech { "tech" } else { "project" }.into(),
        );
        step.insert("name".into(), node.name().into());
        step.insert("data_name".into(), node.id().into());
        step.insert("status".into(), status.name().into());
        if self.is_paused(node) {
            step.insert("paused".into(), true.into());
        }
        if matches!(status, Status::Completed | Status::Closed) {
            return step.into();
        }
        step.insert("cost".into(), json!(points.cost.map(round2)));
        step.insert("points_left".into(), json!(points.left().map(round2)));
        let mut unknown = Vec::new();
        if points.cost.is_none() {
            unknown.push("cost");
        }
        if points.progress.is_none() {
            unknown.push("progress");
        }
        if points.left().is_none() {
            unknown.push("points_left");
        }
        if let Some(least) = points.cost_at_least {
            step.insert("cost_at_least".into(), json!(round2(least)));
        }
        if self.is_to_unlock(node) {
            let chance = self.unlock_chance(node);
            step.insert("unlock_chance_at_least".into(), json!(chance));
            if chance.is_none() {
                unknown.push("unlock_chance_at_least");
            }
        }
        if !unknown.is_empty() {
            step.insert("unknown".into(), json!(unknown));
        }
        step.into()
    }

    fn answer(&self, target: Node<'a>, given: Option<f64>) -> Result<Value, String> {
        let status = self.status(target);
        if matches!(status, Status::Completed | Status::Closed) {
            let name = target.name();
            return Ok(json!({
                "answer": if status == Status::Completed {
                    format!("{name} is already completed. Nothing is left to research.")
                } else {
                    closed(name)
                },
                "target": self.step(target),
            }));
        }
        let Some((path, second, all_compared)) = self.best_path(target) else {
            return Err(format!(
                "The prerequisites of \"{}\" go in a circle in the game's files, so no order can \
                 be given.",
                target.name()
            ));
        };

        let mut total = Total::default();
        for step in &path.steps {
            total.add(*step, &self.points(*step));
        }
        let at_least = total.at_least() || path.needs_hidden;
        let all_points = total.points();
        let me = self.s.player_faction.id;
        let player = self.s.factions.iter().find(|f| f.id == me);
        let income = player
            .and_then(|f| f.monthly_income.as_ref())
            .and_then(|income| income.get("Research").copied());
        let rate = given.or(income);
        let months = rate
            .filter(|rate| *rate > 0.0)
            .and_then(|rate| Some(round1(all_points? / rate)));

        let (steps, later, unlisted) = self.fit(&path.steps);
        let mut answer = json!({
            "answer": self.summary(target, status, &path),
            "target": self.step(target),
            "steps": steps,
            "total": {
                "techs": total.techs,
                "projects": total.projects,
                "points_left": all_points.map(round2),
                "in_global_techs": total.tech_points.value().map(round2),
                "in_your_projects": total.project_points.value().map(round2),
                "at_least": at_least,
                MONTHS: months,
            },
            "inputs": {
                "research_per_month": rate.map(round2),
                "research_per_month_from": if given.is_some() { "you" } else { "current income" },
                "research_speed": self.speed.map(round2),
            },
            "assumptions": self.assumptions(&path, all_compared),
        });
        for part in ["total", "inputs"] {
            let fields = answer[part].as_object().into_iter().flatten();
            let nulls = fields.filter(|(_, value)| value.is_null());
            let mut unknown: Vec<String> = nulls.map(|(field, _)| field.clone()).collect();
            // Without any income there is no number of months. That is not unknown.
            if rate.is_some_and(|rate| rate <= 0.0) {
                unknown.retain(|field| field != MONTHS);
            }
            if !unknown.is_empty() {
                answer[part]["unknown"] = json!(unknown);
            }
        }
        if rate.is_none_or(|rate| rate <= 0.0) {
            answer["months_note"] = json!(
                "The current research income is unknown or not above 0, so no months are given. Pass \
                 `research_per_month`."
            );
        }
        if !later.is_empty() || unlisted > 0 {
            answer["later_steps"] = json!(later);
            answer["cut"] = json!(format!(
                "Only the first {} of {} steps are shown in full, and the next {} by name; {} are \
                 not listed. The totals cover all of them.",
                steps.len(),
                path.steps.len(),
                later.len(),
                unlisted
            ));
            let cut = path.steps[steps.len()..].iter();
            let mut risky: Vec<String> = cut
                .filter(|step| step.id() != target.id() && self.may_be_lost(**step))
                .map(|step| match self.unlock_chance(*step) {
                    Some(chance) => format!("{} ({}%)", step.name(), round2(chance)),
                    None => format!("{} (unknown)", step.name()),
                })
                .collect();
            if risky.len() > MAX_RISKY {
                let more = risky.len() - MAX_RISKY;
                risky.truncate(MAX_RISKY);
                risky.push(format!("and {more} more"));
            }
            if !risky.is_empty() {
                answer["cut_projects_with_unlock_chance_below_100"] = json!(risky);
            }
        }
        let alternatives = self.alternatives(&path, &second);
        if !alternatives.is_empty() {
            answer["alternatives"] = json!(alternatives);
        }
        let conditions = self.conditions(&path);
        if !conditions.is_empty() {
            answer["conditions"] = json!(conditions);
        }
        Ok(answer)
    }

    /// The first steps in full, the names of the next, and how many are left over.
    fn fit(&self, path: &[Node<'a>]) -> (Vec<Value>, Vec<&'a str>, usize) {
        let mut length = 0;
        let mut fits = |text: usize, limit: usize| {
            length += text + 1;
            length <= limit
        };
        let steps: Vec<Value> = path
            .iter()
            .map(|step| self.step(*step))
            .take_while(|step| fits(step.to_string().chars().count(), STEPS_LENGTH))
            .collect();
        length = 0;
        let mut fits = |text: usize| {
            length += text + 3;
            length <= NAMES_LENGTH
        };
        let rest = &path[steps.len()..];
        let later = rest.iter().map(|step| step.name());
        let later: Vec<&str> = later.take_while(|n| fits(n.chars().count())).collect();
        let unlisted = rest.len() - later.len();
        (steps, later, unlisted)
    }

    fn summary(&self, target: Node<'a>, status: Status, path: &Path) -> String {
        let name = target.name();
        let mut summary = match (status, target.t) {
            (Status::InProgress, _) => {
                let (cost, progress) = self.slot(target).unwrap_or_default();
                format!(
                    "{name} is in progress: {} of {} points are done.",
                    round2(progress),
                    round2(cost)
                )
            }
            (Status::Available, Tech) => format!(
                "{name} can be picked as soon as one of the three global slots is free. Nothing \
                 comes before it."
            ),
            (Status::Available, _) => format!("{name} is available: you can start it now."),
            (Status::WaitingToUnlock, _) if target.id() == PROJECT_REVIEW => format!(
                "Everything before {name} is done. It becomes available when there is a project \
                 that you failed to unlock."
            ),
            (Status::WaitingToUnlock, _) if self.is_certain(target) => format!(
                "Everything to research before {name} is done, but it is not unlocked. Its roll \
                 cannot fail, so either its monthly chance has not come up yet, or another condition \
                 is not met. This data does not say which."
            ),
            (Status::WaitingToUnlock, _) => format!(
                "Everything to research before {name} is done, but it is not unlocked. The roll for \
                 it has normally been made already, so its chance is not still ahead. Either your \
                 faction failed it, the monthly chance has not come up yet, or another condition is \
                 not met. This data does not say which."
            ),
            _ => {
                let before = path.steps.iter().filter(|step| step.id() != target.id());
                let (techs, projects): (Vec<Node>, Vec<Node>) =
                    before.partition(|step| step.t == Tech);
                format!(
                    "{name} is locked. Still to finish before it: {} and {}.",
                    count(techs.len(), "global tech"),
                    count(projects.len(), "own project")
                )
            }
        };
        if self.done.contains(target.id()) {
            summary.push_str(" It has been finished before and can be repeated at a higher cost.");
        }
        if let Some((cost, progress)) = self.waiting(target).filter(|_| self.is_paused(target)) {
            summary.push_str(&format!(
                " It is paused at {} of {} points.",
                progress.round(),
                cost.round()
            ));
        }
        if status == Status::InProgress
            && self.own(target).is_some_and(|p| p.my_weight == Some(0.0))
        {
            summary.push_str(" Its slot has weight 0, so it gets no research now.");
        }
        if status == Status::Available && target.t == Project {
            summary.push_str(&self.slots_note());
        }
        if self.points(target).progress.is_none() {
            summary.push_str(" It was started before, progress unknown.");
        }
        if path.needs_hidden {
            summary.push_str(
                " Something that the game does not show yet is also needed, so this path is not \
                 complete.",
            );
        }
        summary
    }

    /// Where the player can start a project. Empty if the file has no slots.
    fn slots_note(&self) -> String {
        let slots = self.s.research.project_slots.iter().flatten();
        let mut open = slots.filter(|slot| slot.open).peekable();
        if open.peek().is_none() {
            return String::new();
        }
        match open.find(|slot| slot.needs_pick == Some(true)) {
            Some(slot) => format!(" Slot {} needs a pick, so nothing has to be paused.", slot.slot_number),
            None => " Every open slot is in use: the project you replace is paused and keeps its progress."
                .to_string(),
        }
    }

    /// Where the path takes one of two shown prerequisites. Says nothing of a hidden one.
    fn alternatives(&self, path: &Path<'a>, second: &HashSet<Choice>) -> Vec<Value> {
        let mut found = Vec::new();
        for step in &path.steps {
            for (i, need) in self.needs(*step).into_iter().enumerate() {
                if let Need::AnyOf(options) = need
                    && let [first, other] = options[..]
                {
                    let (used, other) = if second.contains(&(step.id(), i)) {
                        (other, first)
                    } else {
                        (first, other)
                    };
                    found.push(json!({
                        "for": step.name(),
                        "used": used.name(),
                        "instead_of": other.name(),
                    }));
                }
            }
        }
        found.truncate(6);
        found
    }

    /// What else has to be true, beyond research.
    fn conditions(&self, path: &Path<'a>) -> Vec<String> {
        let names = |wanted: &dyn Fn(Node) -> bool| {
            let steps = path.steps.iter().filter(|step| wanted(**step));
            let names: Vec<&str> = steps.map(|step| step.name()).collect();
            (!names.is_empty()).then(|| match names.len() {
                0..=6 => names.join(", "),
                more => format!("{} and {} more", names[..6].join(", "), more - 6),
            })
        };
        let locked = |n: Node<'_>| !self.is_available_project(n) && self.slot(n).is_none();
        let mut conditions = Vec::new();
        if let Some(names) = names(&|n| !text(n.record, "requiresNation").is_empty() && locked(n)) {
            conditions.push(format!(
                "These projects unlock only while a certain nation exists (the tech tree says which): \
                 {names}."
            ));
        }
        if let Some(names) = names(&|n| n.flag("oneTimeGlobally")) {
            conditions.push(format!(
                "Only one faction can complete each of these, and a rival may have done it already: \
                 {names}. That closes it to you, but it then counts as done for what needs it."
            ));
        }
        if let Some(names) = names(&|n| n.id() == PROJECT_REVIEW && locked(n)) {
            conditions.push(format!(
                "Available only when there is a project that you failed to unlock: {names}."
            ));
        }
        if let Some(names) = names(&|n| n.flag("endGameTech") && locked(n)) {
            conditions.push(format!(
                "Can be picked only when every other global tech is finished or in progress: {names}."
            ));
        }
        // Such a tech is missing from a campaign whose scenario lacks the tag. Anything
        // tagged in the snapshot shows that this one has it.
        let research = &self.s.research;
        let known = research.finished_techs.iter();
        let known = known
            .chain(&research.visible_projects)
            .chain(&research.available_projects)
            .chain(&research.completed_projects)
            .chain(research.techs.iter().map(|t| &t.data_name));
        let is_tagged = |record: &Record| {
            let tags = record.get("scenarioTags").and_then(Value::as_array);
            tags.is_some_and(|tags| !tags.is_empty())
        };
        let mut known = known.filter_map(|id| self.all.get(id.as_str()));
        if !known.any(|(_, record)| is_tagged(record))
            && let Some(names) = names(&|n| is_tagged(n.record))
        {
            conditions.push(format!(
                "Some starting scenarios leave this out, and this data does not say whether yours \
                 does: {names}."
            ));
        }
        conditions
    }

    fn cost_note(&self) -> String {
        match self.speed {
            Some(speed) if (speed - 1.0).abs() < 1e-3 => {
                "Costs of what is not in progress are the game's base costs, which are right for \
                 this campaign: what is in progress costs its base cost."
                    .to_string()
            }
            Some(speed) => format!(
                "Costs of what is not in progress are the game's base costs divided by {}, this \
                 campaign's research speed, worked out from what is in progress.",
                round2(speed)
            ),
            None => "Costs of what is not in progress are base costs. They are wrong if this \
                     campaign's research speed is not the normal one."
                .to_string(),
        }
    }

    fn assumptions(&self, path: &Path<'a>, all_compared: bool) -> Vec<String> {
        let any = |wanted: &dyn Fn(Node<'a>) -> bool| path.steps.iter().any(|n| wanted(*n));
        let mut all = vec![
            "The months are not a date: they assume that all your research goes into this path (it is \
             shared by weights: `my_share` in `get_research`) and nobody else helps, though every \
             faction adds to global techs. Bonuses for categories and slots are not counted."
                .to_string(),
        ];
        if any(&|n| self.slot(n).is_none()) {
            all.push(self.cost_note());
        }
        if any(&|n| n.t == Tech && self.slot(n).is_none()) {
            all.push(
                "Three global techs run at once, and the faction that gave the most to a finished one \
                 picks the next."
                    .to_string(),
            );
        }
        if any(&|n| self.is_to_unlock(n)) {
            let mut unlock =
                "A project unlocks by chance after its prerequisites, and that wait is \
                              not in the months. `unlock_chance_at_least` is the one roll, in \
                              percent, for whether you can get it at all. After that it appears by \
                              a chance that usually rises month by month."
                    .to_string();
            if any(&|n| self.may_be_lost(n)) {
                unlock.push_str(
                    " Below 100 it is a minimum: your share of the research in its techs and your \
                     council's Science add to it. A project that fails the roll does not appear by \
                     waiting, but other events can still bring it.",
                );
            }
            if any(&|n| self.has_rolled(n)) {
                unlock.push_str(
                    " For one that is `waiting_to_unlock`, the roll has normally been made already.",
                );
            }
            all.push(unlock);
        }
        if any(&|n| self.points(n).progress.is_none()) {
            all.push(
                "A paused project keeps its progress, but this data does not say how much, so it is \
                 left out of the total."
                    .to_string(),
            );
        }
        if any(&|n| self.points(n).cost_at_least.is_some()) {
            all.push(
                "Something here has been finished before and costs more each time. How often is not \
                 known, so the total counts only twice the base cost for it."
                    .to_string(),
            );
        }
        // The current mod says whether it is finished.
        let unmarked = |n| self.own(n).is_none_or(|p| p.completed.is_none());
        if any(&|n| self.done.contains(n.id()) && self.slot(n).is_some() && unmarked(n)) {
            all.push(
                "If something repeatable in progress has only just been finished, its progress starts \
                 again from 0 when you pick it again."
                    .to_string(),
            );
        }
        if !all_compared {
            all.push(
                "There were too many alternatives to compare them all, so a shorter path may exist."
                    .to_string(),
            );
        }
        all
    }
}

/// A sum in which a part can be unknown.
#[derive(Default, Clone, Copy)]
struct Sum {
    known: f64,
    /// Some part is unknown, so the sum is only a minimum.
    at_least: bool,
}

impl Sum {
    /// `None` if nothing is known, because that is not 0.
    fn value(self) -> Option<f64> {
        (self.known > 0.0 || !self.at_least).then_some(self.known)
    }
}

#[derive(Default)]
struct Total {
    techs: usize,
    projects: usize,
    tech_points: Sum,
    project_points: Sum,
}

impl Total {
    fn add(&mut self, step: Node, points: &Points) {
        let (count, sum) = if step.t == Tech {
            (&mut self.techs, &mut self.tech_points)
        } else {
            (&mut self.projects, &mut self.project_points)
        };
        *count += 1;
        sum.at_least |= points.left().is_none();
        sum.known += points.at_least().unwrap_or(0.0);
    }

    fn at_least(&self) -> bool {
        self.tech_points.at_least || self.project_points.at_least
    }

    fn points(&self) -> Option<f64> {
        let known = self.tech_points.known + self.project_points.known;
        let at_least = self.at_least();
        Sum { known, at_least }.value()
    }
}

#[cfg(test)]
mod tests;

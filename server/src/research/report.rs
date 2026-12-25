//! The answer of `research_path`, and what it says about the way there.

use std::collections::HashSet;

use serde_json::{Map, Value, json};

use super::{Choice, Need, Node, PROJECT_REVIEW, Path, Points, Research, Status, closed, count};
use crate::campaign::player;
use crate::rounding::{round1, round2};
use crate::templates::TemplateType::{Project, Tech};
use crate::templates::{Record, text};

/// Characters of JSON for the steps shown in full, and then for the names of the rest.
/// With the texts, an answer stays under about 6,000.
const STEPS_LENGTH: usize = 3000;

const NAMES_LENGTH: usize = 700;

/// Projects named because they may never unlock, among the steps that were cut.
const MAX_RISKY: usize = 8;

pub(super) const MONTHS: &str = "months_if_all_your_research_went_into_it";

impl<'a> Research<'a> {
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

    pub fn answer(&self, target: Node<'a>, given: Option<f64>) -> Result<Value, String> {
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
        let income = player(self.s)
            .and_then(|f| f.monthly_income.as_ref())
            .and_then(|income| income.get("Research").copied());
        let rate = given.or(income);
        let months = rate
            .filter(|rate| *rate > 0.0)
            .and_then(|rate| Some(round1(all_points? / rate)));

        let (steps, later) = self.fit(&path.steps);
        let shown = steps.len();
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
        if shown < path.steps.len() {
            answer["later_steps"] = json!(later);
            self.say_cut(&mut answer, target, &path.steps, shown, later.len());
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

    /// Says what `fit` left out of `steps`, and which of it can stay locked.
    fn say_cut(
        &self,
        answer: &mut Value,
        target: Node<'a>,
        steps: &[Node<'a>],
        shown: usize,
        named: usize,
    ) {
        answer["cut"] = json!(format!(
            "Only the first {} of {} steps are shown in full, and the next {} by name; {} are \
             not listed. The totals cover all of them.",
            shown,
            steps.len(),
            named,
            steps.len() - shown - named
        ));
        let cut = steps[shown..].iter();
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

    /// The first steps in full, and the names of the next.
    fn fit(&self, path: &[Node<'a>]) -> (Vec<Value>, Vec<&'a str>) {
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
        let later = later.take_while(|n| fits(n.chars().count())).collect();
        (steps, later)
    }

    /// How the target stands, in one sentence or a few.
    fn standing(&self, target: Node<'a>, status: Status, path: &Path) -> String {
        let name = target.name();
        match (status, target.t) {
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
        }
    }

    /// How the target stands, and what is special about it.
    pub fn summary(&self, target: Node<'a>, status: Status, path: &Path) -> String {
        let mut summary = self.standing(target, status, path);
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

    /// Where the path takes one of two shown prerequisites. A hidden one is never mentioned.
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
    pub fn conditions(&self, path: &Path<'a>) -> Vec<String> {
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

    pub fn cost_note(&self) -> String {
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

    /// How projects unlock, as far as it matters for those on the path.
    fn unlock_note(&self, path: &Path<'a>) -> String {
        let any = |wanted: &dyn Fn(Node<'a>) -> bool| path.steps.iter().any(|n| wanted(*n));
        let mut unlock = "A project unlocks by chance after its prerequisites, and that wait is \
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
        unlock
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
            all.push(self.unlock_note(path));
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

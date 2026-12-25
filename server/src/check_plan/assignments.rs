//! The missions of a plan, with those already assigned that it leaves as they are.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use super::request::PlannedMission;
use super::{Check, Dropped, Kind};
use crate::contract::{AssignedMission, Entry, Ref, Screen};
use crate::control_points::{self, Standing};
use crate::missions::{
    Assigned, Member, NameOrId, Refund, UNKNOWN_ID, Want, Wanted, assigned_mission, known_stock,
    refund, resolve_want,
};
use crate::names::{Match, find, fold, same_target};
use crate::odds::find_councilor;
use crate::rounding::round2;
use crate::steps;
use crate::target;

const NO_SPEND: &str = "None given, so nothing is spent.";

/// A mission of the plan that counts.
pub(super) struct Planned {
    pub councilor: i64,
    /// `dataName`
    mission: String,
    mission_name: String,
    target: Ref,
    /// The same as the mission that they already have.
    keeps: bool,
}

type AssignedTo = (i64, Assigned);

impl<'a> Check<'a> {
    pub fn missions(
        &mut self,
        wanted: &[PlannedMission],
        gives: &[(i64, String, String)],
    ) -> (Vec<Value>, Vec<Planned>) {
        let (mut rows, mut planned) = (Vec::new(), Vec::<Planned>::new());
        for (i, item) in wanted.iter().enumerate() {
            let label = format!("missions[{i}]");
            let councilor = match find_councilor(self.s, &item.councilor.text()) {
                Ok(councilor) => councilor,
                Err(why) => {
                    self.drop_item(&label, (Kind::NotTheirs, why));
                    continue;
                }
            };
            let Some(member) = self.member(councilor.id) else {
                continue;
            };
            if planned.iter().any(|p| p.councilor == councilor.id) {
                self.problem(
                    Kind::UsedTwice,
                    format!(
                        "{label}: {} already has a mission in this plan. A councilor does one a \
                         phase. {} is not counted.",
                        councilor.name, item.mission
                    ),
                );
                continue;
            }
            let label = format!("{label} ({}, {})", councilor.name, item.mission);
            match self.mission(&label, &member, item, gives) {
                Ok((row, mission)) => {
                    rows.push(row);
                    planned.push(mission);
                }
                Err(why) => self.drop_item(&label, why),
            }
        }
        (rows, planned)
    }

    fn member(&self, councilor: i64) -> Option<Member<'a>> {
        let mut team = self.team.iter();
        team.find(|m| m.record.id == councilor).copied()
    }

    /// The row of a mission, whose cost it adds to the sums.
    fn mission(
        &mut self,
        label: &str,
        member: &Member<'a>,
        item: &PlannedMission,
        gives: &[(i64, String, String)],
    ) -> Result<(Value, Planned), Dropped> {
        let id = member.record.id;
        let wanted = Wanted {
            mission: item.mission.clone(),
            target: item.target.clone(),
            councilor: Some(NameOrId::Id(id)),
            weight: None,
        };
        let want = resolve_want(self.s, self.odds, &self.team, &wanted, self.rules.mission)
            .map_err(|why| (Kind::NotPossible, why))?;
        let entries = self.odds.entries.iter();
        let entries: Vec<&Entry> = entries
            .filter(|e| e.councilor.id == id && e.mission == want.mission)
            .collect();
        self.check_possible(label, member, &want, &entries, gives)?;
        let (entry, target) = self.choose_target(&want, &entries)?;

        let mut row = json!({
            "councilor": member.name(),
            "mission": want.mission_name,
            "target": target.name,
        });
        let paid = self.paid(id);
        let keeps = keeps(member, &want, &target, item.spend, entry, paid.as_ref());
        if keeps {
            row["already_assigned"] = json!(true);
            if let Some((resource, amount)) = paid.filter(|(_, amount)| *amount > 0.0) {
                row["already_paid"] = json!(format!("{amount} {resource}"));
            }
        } else {
            self.charge(label, member, item, &want, entry, &mut row);
        }
        let planned = Planned {
            councilor: id,
            mission: want.mission,
            mission_name: want.mission_name,
            target,
            keeps,
        };
        Ok((row, planned))
    }

    /// `Err` if it is certain that the councilor cannot do the mission.
    fn check_possible(
        &mut self,
        label: &str,
        member: &Member,
        want: &Want,
        entries: &[&Entry],
        gives: &[(i64, String, String)],
    ) -> Result<(), Dropped> {
        let id = member.record.id;
        if entries.is_empty() && member.record.missions.is_some() && !member.has(&want.mission_name)
        {
            self.check_given(label, id, want, gives)?;
        } else if self.has_odds
            && let Some(why) = &want.impossible
        {
            if self.proves(id, &want.mission) {
                return Err((Kind::NotPossible, why.clone()));
            }
            self.not_checked
                .push(format!("{label}: target and chance. {why}"));
        }
        Ok(())
    }

    /// The target, and its odds if there are any. Without a name it must be the only one.
    fn choose_target<'e>(
        &self,
        want: &Want,
        entries: &[&'e Entry],
    ) -> Result<(Option<&'e Entry>, Ref), Dropped> {
        let entry = match &want.target {
            Some(target) => entries.iter().find(|e| e.target.id == target.id).copied(),
            None if entries.len() <= 1 => entries.first().copied(),
            None => {
                let why = format!(
                    "name a target. There are {}: `evaluate_mission` has the best.",
                    entries.len()
                );
                return Err((Kind::NotPossible, why));
            }
        };
        let target = match (entry, &want.target) {
            (Some(entry), _) => entry.target.clone(),
            (None, Some(target)) => self.place(&target.name),
            (None, None) => Ref {
                id: UNKNOWN_ID,
                name: "a target that is not named".to_string(),
            },
        };
        Ok((entry, target))
    }

    /// Adds the cost of a new mission to the sums, and gives back that of the one it replaces.
    fn charge(
        &mut self,
        label: &str,
        member: &Member<'a>,
        item: &PlannedMission,
        want: &Want,
        entry: Option<&Entry>,
        row: &mut Value,
    ) {
        let cost = match entry {
            Some(entry) => self.cost(label, item, entry, row),
            None => self.cost_by_rules(label, item, &want.mission, row),
        };
        if let Some((resource, amount)) = cost {
            self.pay("missions", &resource, amount);
        }
        if let Some(current) = member.current {
            row["replaces"] = json!(match &member.record.mission_target {
                Some(target) => format!("{current}, {target}"),
                None => current.to_string(),
            });
            self.give_back(member, current);
        }
    }

    /// For a mission that the councilor does not have: whether an org of the plan gives it.
    fn check_given(
        &mut self,
        label: &str,
        councilor: i64,
        want: &Want,
        gives: &[(i64, String, String)],
    ) -> Result<(), Dropped> {
        let given = gives
            .iter()
            .find(|(id, mission, _)| *id == councilor && fold(mission) == fold(&want.mission_name));
        let Some((_, _, org)) = given else {
            let why = "they do not have this mission.".to_string();
            return Err((Kind::NotTheirs, why));
        };
        self.not_checked.push(format!(
            "{label}: only {org}, in this plan, gives them this mission. Target and chance \
             are known once they have it."
        ));
        Ok(())
    }

    /// Whether the odds prove that a target they lack is impossible. Only odds that are whole and
    /// of today do.
    fn proves(&self, councilor: i64, mission: &str) -> bool {
        let o = self.odds;
        o.errors.is_empty()
            && o.game_date == self.s.game_date
            && o.skipped_missions.iter().all(|m| m.mission != mission)
            && o.not_computed
                .iter()
                .all(|n| n.councilor.id != councilor || n.mission != mission)
    }

    /// The cost of a mission without odds. The rules file has the resource, and the amount if it
    /// is fixed.
    fn cost_by_rules(
        &mut self,
        label: &str,
        item: &PlannedMission,
        mission: &str,
        row: &mut Value,
    ) -> Option<(String, f64)> {
        let Ok(record) = (self.rules.mission)(mission) else {
            self.cannot_tell.push(format!("{label}: its cost."));
            return None;
        };
        let cost = &record["cost"];
        let resource = cost["resourceType"].as_str()?.to_string();
        let fixed = cost["value"].as_f64();
        let amount = fixed.or(item.spend).unwrap_or(0.0);
        if fixed.is_none() && item.spend.is_none() {
            row["spend_note"] = json!(NO_SPEND);
        }
        row["spend"] = json!(amount);
        row["resource"] = json!(resource);
        Some((resource, amount))
    }

    /// The cost of a mission, with the chance that it buys, which goes into `row`.
    fn cost(
        &mut self,
        label: &str,
        item: &PlannedMission,
        entry: &Entry,
        row: &mut Value,
    ) -> Option<(String, f64)> {
        if let Some(resource) = &entry.resource {
            row["resource"] = json!(resource);
        }
        let paid_in = |amount: f64| Some((entry.resource.clone()?, amount));
        if entry.certain {
            let fixed = entry.chances.first().map_or(0.0, |c| c.spend);
            row["spend"] = json!(fixed);
            row["chance"] = json!("always succeeds");
            if item.spend.is_some_and(|spend| (spend - fixed).abs() > 1e-6) {
                row["spend_note"] = json!("The cost is fixed.");
            }
            return paid_in(fixed);
        }
        let spend = item.spend.unwrap_or(0.0);
        row["spend"] = json!(spend);
        let mut chances = entry.chances.iter();
        match chances.find(|c| (c.spend - spend).abs() < 1e-6) {
            Some(chance) => {
                row["chance"] = json!(chance.chance);
                if chance.above_stock == Some(true) {
                    // `resources` says whether it can be paid.
                    row["chance_note"] =
                        json!("Worked out for a spend above the stock when the odds were written.");
                }
                if chance.chance <= 0.0 {
                    self.problem(Kind::NotPossible, format!("{label}: the chance is 0%."));
                }
            }
            None => self.no_chance(label, entry, spend, row),
        }
        if item.spend.is_none() {
            row["spend_note"] = json!(NO_SPEND);
        }
        paid_in(spend)
    }

    /// Says why the odds have no chance for `spend`.
    fn no_chance(&mut self, label: &str, entry: &Entry, spend: f64, row: &mut Value) {
        let steps: Vec<f64> = steps::payable(entry).map(|c| c.spend).collect();
        let top = steps.last().copied().unwrap_or(0.0);
        let resource = entry.resource.as_deref().unwrap_or_default();
        let stock = known_stock(self.s).get(resource).copied();
        // Each step costs twice the one before.
        let doublings = (spend / top).log2();
        let above = spend > top && (top == 0.0 || (doublings - doublings.round()).abs() < 1e-6);
        let why = match stock {
            Some(stock) if spend > stock => format!(
                "the spend is above the stock of {} {resource}",
                round2(stock)
            ),
            _ if above => {
                format!("the odds go up to {top}, what was affordable when they were computed")
            }
            _ => "the slider has no such step".to_string(),
        };
        row["chance"] = json!(format!("not known: {why}"));
        if above {
            // `resources` says whether it can be paid.
            self.not_checked
                .push(format!("{label}: the chance at {spend} {resource}: {why}."));
        } else {
            let steps: Vec<String> = steps.iter().map(f64::to_string).collect();
            self.problem(
                Kind::NotPossible,
                format!(
                    "{label}: {spend} is not a step in the odds. They have {}, up to what \
                     was affordable when they were computed.",
                    steps.join(", ")
                ),
            );
        }
    }

    /// A target that the odds do not have: a nation, if one has this name.
    fn place(&self, name: &str) -> Ref {
        let meant = target::meant(self.s, None, name).unwrap_or_else(|_| name.to_string());
        match find(&self.s.nations, &meant, |n| n.id, |n| &n.name) {
            Match::One(nation) => Ref {
                id: nation.id,
                name: nation.name.clone(),
            },
            _ => Ref {
                id: UNKNOWN_ID,
                name: name.to_string(),
            },
        }
    }

    /// What the assigned mission of a councilor took, from the open screen. Only if both
    /// files are about the same mission on the same target: the screen is newer.
    fn paid(&self, councilor: i64) -> Option<(String, f64)> {
        let member = self.member(councilor)?;
        let mut assigned = self.screen?.assigned_missions.iter();
        let mission = assigned.find(|m| m.councilor.id == councilor)?;
        is_shown(&member, Some(mission)).then_some(())?;
        // Without a cost it took nothing.
        let resource = mission.resource.clone().unwrap_or_default();
        Some((resource, mission.spend.unwrap_or(0.0)))
    }

    /// Whether the rules give the mission on the open screen a fixed cost.
    fn has_fixed_cost(&self, councilor: i64) -> bool {
        let assigned = self.screen.map(|screen| screen.assigned_missions.iter());
        let mission = assigned.into_iter().flatten();
        let mut mission = mission.filter(|m| m.councilor.id == councilor);
        let record = mission.next().map(|m| (self.rules.mission)(&m.mission));
        record.is_some_and(|record| record.is_ok_and(|r| r["cost"]["value"].is_number()))
    }

    /// Counts what the present mission of `member` took, which replacing it returns.
    fn give_back(&mut self, member: &Member, current: &str) {
        let from_odds = match refund(self.odds, member) {
            Refund::Known(refund) => {
                Some(refund.map_or((String::new(), 0.0), |(r, a)| (r.to_string(), a)))
            }
            Refund::Unknown(_) => None,
        };
        let paid = self.paid(member.record.id);
        if let Some((resource, amount)) = &paid
            && from_odds.is_none()
            && *amount > 0.0
            && !self.has_fixed_cost(member.record.id)
        {
            *self.returned_by_screen.entry(resource.clone()).or_default() += amount;
        }
        match paid.or(from_odds) {
            Some((resource, amount)) if amount > 0.0 => {
                *self.returned.entry(resource).or_default() += amount;
            }
            Some(_) => {}
            None => self.not_checked.push(format!(
                "What {} gets back for {current}, which this plan replaces. It is counted as \
                 nothing, so more may be left than `left` says.",
                member.name()
            )),
        }
    }

    /// The missions already assigned that stay. Outside the phase they are under way.
    pub fn kept(&mut self, planned: &[Planned]) -> Vec<AssignedTo> {
        let mut kept = Vec::new();
        for member in &self.team {
            let id = member.record.id;
            let replaced = planned.iter().any(|p| p.councilor == id);
            if (replaced && self.s.mission_phase_active) || member.record.current_mission.is_none()
            {
                continue;
            }
            let assigned =
                assigned_mission(self.s, self.odds, &self.team, member, self.rules.mission);
            kept.extend(assigned.map(|assigned| (id, assigned)));
        }
        for (id, assigned) in &kept {
            if assigned.data_name.is_none() {
                let name = self.name(*id);
                self.not_checked.push(format!(
                    "{name} has {}, which could not be looked up. If it gains a control point, the \
                     use of capacity here is too low.",
                    assigned.name
                ));
            }
        }
        let differs = |screen: &Screen| {
            screen.mission_phase.is_some()
                && self.s.mission_phase_active
                && self.team.iter().any(|m| {
                    let mut assigned = screen.assigned_missions.iter();
                    let shown = assigned.find(|a| a.councilor.id == m.record.id);
                    !is_shown(m, shown)
                })
        };
        if self.screen.is_some_and(differs) {
            self.not_checked.push(
                "The missions assigned in the last seconds: the open screen has others than the \
                 snapshot, whose stock and missions are used here. Ask again in about 10 seconds."
                    .to_string(),
            );
        }
        kept
    }

    fn name(&self, id: i64) -> String {
        let member = self.member(id);
        member.map_or("Someone", |m| &m.record.name).to_string()
    }

    /// The same mission twice on one target, those that stay included.
    pub fn same_target(&mut self, planned: &[Planned], kept: &[AssignedTo]) {
        /// Who has the mission on one target, with the names of both.
        type Same<'x> = Vec<(i64, &'x String, &'x Ref)>;
        let ours = planned
            .iter()
            .filter(|p| p.target.id != UNKNOWN_ID)
            .map(|p| (p.councilor, &p.mission, &p.mission_name, &p.target));
        let theirs = kept
            .iter()
            .filter(|_| self.s.mission_phase_active)
            .filter_map(|(id, a)| Some((*id, a.data_name.as_ref()?, &a.name, &a.target)));
        let mut on: Vec<(&String, Same)> = Vec::new();
        for (councilor, mission, name, target) in ours.chain(theirs) {
            let one = (councilor, name, target);
            let mut groups = on.iter_mut();
            match groups.find(|(m, same)| {
                *m == mission
                    && same
                        .iter()
                        .any(|(_, _, t)| same_target(&t.name, &target.name))
            }) {
                Some((_, same)) => same.push(one),
                None => on.push((mission, vec![one])),
            }
        }
        let (mut found, mut notes) = (Vec::new(), Vec::new());
        for (mission, who) in on.iter().filter(|(_, who)| who.len() > 1) {
            let (_, name, target) = who[0];
            let names: Vec<String> = who.iter().map(|(id, _, _)| self.name(*id)).collect();
            let text = format!("{name} on {} by {}", target.name, names.join(" and "));
            match mission.as_str() {
                // Both by the rules in `primer.md`.
                "Advise" => notes.push(format!(
                    "{text}: both count. For each attribute the best adviser counts in full, the \
                     second half, the third a third."
                )),
                "Propaganda" => notes.push(format!(
                    "{text}: each success moves opinion again, the second from where the first \
                     left it."
                )),
                // Each success takes one free point, so several fit in a nation with several.
                "GainInfluence" => {
                    let free = self.free_points(target).filter(|free| *free < who.len());
                    found.extend(free.map(|free| {
                        format!("{text}: only {free} control point(s) there are free.")
                    }));
                }
                _ => found.push(format!(
                    "{text}: after one success, the second may gain nothing."
                )),
            }
        }
        self.notes.extend(notes);
        for text in found {
            self.problem(Kind::SameTarget, text);
        }
    }

    /// How many control points of a nation nobody holds.
    fn free_points(&self, nation: &Ref) -> Option<usize> {
        let mut nations = self.s.nations.iter();
        let nation = nations.find(|n| fold(&n.name) == fold(&nation.name))?;
        let points = nation.control_points.iter();
        Some(points.filter(|p| p.faction.is_none()).count())
    }

    pub fn control_points(
        &mut self,
        planned: &[Planned],
        kept: &[AssignedTo],
        from_orgs: f64,
    ) -> Value {
        let ours = planned.iter().map(|p| (p.mission.as_str(), &p.target));
        let theirs = kept
            .iter()
            .filter_map(|(_, a)| Some((a.data_name.as_deref()?, &a.target)));
        let all: Vec<(&str, &Ref)> = ours.chain(theirs).collect();
        let (standing, mut fields) = control_points::after_all(self.s, &all);
        let capacity = number(&fields, "capacity");
        for (use_of, cost) in [
            ("use_now", "total_influence_lost_a_month_now"),
            (
                "use_after_success",
                "total_influence_lost_a_month_after_success",
            ),
        ] {
            if let Some((used, capacity)) = number(&fields, use_of).zip(capacity) {
                let lost = control_points::influence_a_month(used, capacity);
                fields.insert(cost.into(), json!(round2(lost)));
            }
        }
        if from_orgs != 0.0 {
            add_orgs(&mut fields, from_orgs);
        }
        fields.insert(
            "about".into(),
            json!("After success of every mission of the plan and of `kept_missions`."),
        );
        // An excess that is there without the plan is no problem of the plan.
        let gains = planned
            .iter()
            .filter(|p| !p.keeps && control_points::gains_a_point(&p.mission))
            .any(|p| !control_points::already_mine(self.s, &p.mission, &p.target));
        if gains
            && standing != Standing::Fits
            && let Some(Value::String(warning)) = fields.remove("control_point_warning")
        {
            match standing {
                Standing::NotKnown => self.not_checked.push(warning),
                Standing::Fits | Standing::MayExceed | Standing::Exceeds => {
                    self.problem(Kind::OverLimit, warning)
                }
            }
        }
        let notes: BTreeSet<&str> = all
            .iter()
            .filter_map(|(mission, _)| control_points::note(mission))
            .collect();
        if !notes.is_empty() {
            fields.insert("notes".into(), json!(notes));
        }
        Value::Object(fields)
    }
}

fn number(fields: &Map<String, Value>, name: &str) -> Option<f64> {
    fields.get(name)?.as_f64()
}

/// Adds the control point capacity `from_orgs`, and what Influence is lost with it.
fn add_orgs(fields: &mut Map<String, Value>, from_orgs: f64) {
    fields.insert("capacity_from_orgs".into(), json!(round2(from_orgs)));
    fields.insert(
        "orgs_note".into(),
        json!(
            "The orgs of the plan work, and count here, from the next assignment phase. All \
             other numbers are without them."
        ),
    );
    let Some(capacity) = number(fields, "capacity") else {
        return;
    };
    let with_orgs = capacity + from_orgs;
    fields.insert("capacity_with_orgs".into(), json!(round2(with_orgs)));
    if let Some(used) = number(fields, "use_after_success").or(number(fields, "use_now")) {
        let lost = control_points::influence_a_month(used, with_orgs);
        fields.insert(
            "total_influence_lost_a_month_with_orgs".into(),
            json!(round2(lost)),
        );
    }
}

pub(super) fn kept_rows(team: &[Member], kept: &[AssignedTo]) -> Vec<Value> {
    kept.iter()
        .map(|(id, assigned)| {
            let member = team.iter().find(|m| m.record.id == *id);
            json!({
                "councilor": member.map(|m| m.name()),
                "mission": assigned.name,
                "target": assigned.target.name,
            })
        })
        .collect()
}

/// Whether the wanted mission is the one that `member` already has. Without a spend, or with the
/// one already made, it stays as it is.
fn keeps(
    member: &Member,
    want: &Want,
    target: &Ref,
    spend: Option<f64>,
    entry: Option<&Entry>,
    paid: Option<&(String, f64)>,
) -> bool {
    let (mission, now_on) = (member.current, member.record.mission_target.as_deref());
    let is_fixed = entry.is_some_and(|e| e.certain);
    mission.is_some_and(|name| fold(name) == fold(&want.mission_name))
        && now_on.is_some_and(|name| same_target(name, &target.name))
        && spend.is_none_or(|spend| {
            is_fixed || paid.is_some_and(|(_, amount)| (amount - spend).abs() < 1e-6)
        })
}

/// Whether the open screen shows the mission and target that the snapshot has for `member`.
fn is_shown(member: &Member, shown: Option<&AssignedMission>) -> bool {
    let Some(shown) = shown else {
        return member.current.is_none();
    };
    let target = shown.target.as_ref().map(|t| t.name.as_str());
    member.current == Some(&shown.mission_name)
        && match (target, member.record.mission_target.as_deref()) {
            (Some(shown), Some(target)) => same_target(shown, target),
            (shown, target) => shown.is_none() && target.is_none(),
        }
}

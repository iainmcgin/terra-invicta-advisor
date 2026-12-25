//! The launches of a plan, and the mission control that they need.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::request::PlannedLaunch;
use super::{Check, Kind, not_one};
use crate::campaign::player;
use crate::contract::{HabSite, LaunchKind, Snapshot, SpaceBody, SpaceBodySurvey};
use crate::forecast::forecast;
use crate::names::{Match, find};
use crate::space_bodies::is_free;

pub(super) const OUTPOST_NOTE: &str = "Whether the site is free is not known here: the game decides it in the \
    target list of the launch.";

/// A launch that the game offers.
pub(super) struct Launching<'a> {
    kind: LaunchKind,
    body: &'a str,
    site: Option<&'a str>,
    cost: &'a BTreeMap<String, f64>,
    days: Option<f64>,
    /// Whether the site is known to be free. Without a named site, that for which the price is.
    is_free: bool,
    /// Why the price can be for another place than that of the plan.
    other_place: Option<String>,
}

impl<'a> Check<'a> {
    /// The rows, and the mission control that the launches use, if known for all.
    pub fn launches(&mut self, wanted: &[PlannedLaunch]) -> (Vec<Value>, Option<f64>) {
        let (mut rows, mut control) = (Vec::new(), Some(0.0));
        let mut taken = BTreeSet::new();
        for (i, item) in wanted.iter().enumerate() {
            let label = format!("launches[{i}] ({}, {})", item.kind, item.body.text());
            let launch = match launch(self.s, item) {
                Ok(launch) => launch,
                Err(why) => {
                    self.drop_item(&label, (Kind::NotPossible, why));
                    continue;
                }
            };
            // A second station has another orbit, and an outpost without a site no place yet.
            let once = launch.kind == LaunchKind::Probe || launch.site.is_some();
            if once && !taken.insert((launch.kind, launch.body, launch.site)) {
                let why = "the plan already has this launch.".to_string();
                self.drop_item(&label, (Kind::SameTarget, why));
                continue;
            }
            for (resource, amount) in launch.cost {
                self.pay("launches", resource, *amount);
            }
            let mut row = json!({"kind": item.kind, "body": launch.body, "cost": launch.cost});
            if let Some(site) = launch.site {
                row["site"] = json!(site);
            }
            if let Some(days) = launch.days {
                row["days"] = json!(days);
            }
            if let Some(note) = launch.other_place {
                self.not_checked.push(format!(
                    "{label}: the price at its place. {note} Count with at least this much."
                ));
            }
            if launch.kind == LaunchKind::Outpost && !launch.is_free {
                self.standing.push(format!("{label}: {OUTPOST_NOTE}"));
            }
            let core = match launch.kind {
                LaunchKind::Outpost => Some("OutpostCore"),
                LaunchKind::Platform => Some("PlatformCore"),
                LaunchKind::Probe => None,
            };
            if let Some(core) = core {
                let used = self.mission_control_of(core);
                match used {
                    Some(used) => row["mission_control"] = json!(used),
                    None => self
                        .not_checked
                        .push(format!("{label}: the mission control that it uses.")),
                }
                control = control.zip(used).map(|(sum, used)| sum + used);
            }
            rows.push(row);
        }
        (rows, control)
    }

    /// What a module uses, from the rules file, where a use is below zero.
    fn mission_control_of(&self, module: &str) -> Option<f64> {
        let record = (self.rules.module)(module).ok()?;
        record["missionControl"].as_f64().map(|given| -given)
    }

    /// `new` is what the launches use.
    pub fn mission_control(&mut self, new: Option<f64>) -> Value {
        let me = player(self.s);
        let used = me.and_then(|f| f.mission_control_used);
        let capacity = me.and_then(|f| f.mission_control_capacity);
        let (Some(used), Some(capacity)) = (used, capacity) else {
            if new != Some(0.0) {
                self.cannot_tell.push(
                    "Whether mission control is enough: use or capacity is not known.".into(),
                );
            }
            return json!("not known");
        };
        let mut answer = json!({"capacity": capacity, "used": used});
        if let Some(new) = new {
            answer["added_by_launches"] = json!(new);
            answer["free_after"] = json!(capacity - used - new);
            if new > 0.0 && used + new > capacity {
                self.problem(
                    Kind::OverLimit,
                    format!(
                        "Mission control: the launches need {new}, and {} of {capacity} is free.",
                        (capacity - used).max(0.0)
                    ),
                );
            }
        }
        answer
    }
}

/// What a launch costs, or why the game does not allow it.
pub(super) fn launch<'a>(s: &'a Snapshot, item: &PlannedLaunch) -> Result<Launching<'a>, String> {
    let kind = LaunchKind::try_from(item.kind.as_str())
        .map_err(|_| "`kind` must be probe, outpost or platform.")?;
    let bodies = s
        .space_bodies
        .as_ref()
        .ok_or("The mod did not write the bodies in space.")?;
    let name = item.body.text();
    let name = crate::space_bodies::name_in_game(&name);
    let body: &SpaceBody = match find(bodies, name, |b| b.id, |b| &b.name) {
        Match::One(body) => body,
        other => return Err(not_one(other, "body")),
    };
    let Some(launches) = &body.launches else {
        return Err("What can be launched there is not known.".to_string());
    };
    let Some(launch) = launches.iter().find(|l| l.kind == kind) else {
        use SpaceBodySurvey::{Done, FleetSurveying, None, ProbeOnItsWay};
        return Err(match (kind, body.survey) {
            (LaunchKind::Probe, Done) => "It is already surveyed.".to_string(),
            (LaunchKind::Probe, ProbeOnItsWay | FleetSurveying) => {
                "A survey is already under way.".to_string()
            }
            (LaunchKind::Outpost, ProbeOnItsWay | FleetSurveying | None) => {
                "A base needs your own finished survey first.".to_string()
            }
            (LaunchKind::Probe, None) | (LaunchKind::Outpost, Done) | (LaunchKind::Platform, _) => {
                format!("The game does not offer to launch a {kind} there now.")
            }
        });
    };
    let cheapest = match &launch.to {
        Some(to) => format!("The price is for {to}, which needs the least Boost."),
        None => "The price is for the place that needs the least Boost.".to_string(),
    };
    let mut launching = Launching {
        kind,
        body: &body.name,
        site: None,
        cost: &launch.cost,
        days: launch.days,
        // A file without `free` cannot say it, and the price could be for a site with a hidden base.
        is_free: body.sites.iter().all(|site| is_free(site).is_some()),
        other_place: None,
    };
    match (&item.site, kind) {
        (Some(site), LaunchKind::Outpost) => {
            let site = open_site(body, site)?;
            launching.site = Some(&site.site);
            launching.is_free = is_free(site) == Some(true);
            if let Some(price) = &site.outpost {
                launching.cost = &price.cost;
                launching.days = price.days;
            } else if launch.to.as_ref() != Some(&site.site) {
                launching.other_place =
                    Some(format!("{cheapest} That of {} is not known.", site.site));
            }
        }
        (None, LaunchKind::Outpost) => {
            launching.other_place = Some(format!("No site given. {cheapest}"));
        }
        (_, LaunchKind::Platform) => launching.other_place = Some(cheapest),
        (_, LaunchKind::Probe) => {}
    }
    Ok(launching)
}

/// The site of `body` that `name` names, if no base is known to stand there.
fn open_site<'a>(body: &'a SpaceBody, name: &str) -> Result<&'a HabSite, String> {
    let Match::One(site) = find(&body.sites, name, |_| i64::MIN, |site| &site.site) else {
        let names: Vec<&str> = body.sites.iter().map(|x| x.site.as_str()).collect();
        return Err(format!(
            "No single site there fits \"{name}\". Its sites: {}.",
            names.join(", ")
        ));
    };
    if let Some(base) = &site.base {
        return Err(format!("{} already stands on {}.", base.name, site.site));
    }
    if is_free(site) == Some(false) {
        return Err(format!(
            "{} is taken, by a base that you know nothing else about.",
            site.site
        ));
    }
    Ok(site)
}

/// When the stock of one resource covers `cost`, at the present income.
pub(super) fn when(s: &Snapshot, resource: &str, cost: f64) -> String {
    let question = json!({"costs": {resource: cost}});
    let answer = question.as_object().map(|question| forecast(s, question));
    let Some(Ok(answer)) = answer else {
        return "When it is enough is not known.".to_string();
    };
    let afford = &answer["afford"];
    match (afford["when"].as_str(), afford["date"].as_str()) {
        (_, Some(date)) => format!("Enough at the present income: {date}."),
        (Some("never"), None) => "At the present income it is never enough.".to_string(),
        _ => "When it is enough is not known.".to_string(),
    }
}

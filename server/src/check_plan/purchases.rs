//! The direct investments and orgs of a plan.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

use super::request::{PlannedInvestment, PlannedOrg};
use super::{Check, Dropped, Kind, not_one, rounding};
use crate::contract::{InvestmentPrice, Nation, Org, Ref, Snapshot};
use crate::names::{Match, find};
use crate::odds::find_councilor;
use crate::orgs;
use crate::rounding::round2;

pub(super) struct Orgs {
    pub rows: Vec<Value>,
    /// Missions that an org of the plan gives a councilor: councilor, mission name, org.
    pub gives: Vec<(i64, String, String)>,
    /// What they add to the control point capacity, from the next assignment phase.
    pub capacity: f64,
}

impl<'a> Check<'a> {
    pub fn investments(&mut self, wanted: &[PlannedInvestment]) -> Vec<Value> {
        let mut rows = Vec::new();
        // The points bought by nation, against the limit for all its priorities.
        let mut bought: BTreeMap<i64, f64> = BTreeMap::new();
        let mut bought_for: BTreeMap<(i64, &str), f64> = BTreeMap::new();
        for (i, item) in wanted.iter().enumerate() {
            let label = format!(
                "investments[{i}] ({}, {})",
                item.nation.text(),
                item.priority
            );
            let (nation, price) = match price_of(self.s, item) {
                Ok((nation, Some(price))) => (nation, price),
                Ok((_, None)) => {
                    self.cannot_tell.push(format!(
                        "{label}: the price, so it is not counted. It is exported only where you \
                         hold a control point. The nation screen shows it."
                    ));
                    continue;
                }
                Err(why) => {
                    self.drop_item(&label, why);
                    continue;
                }
            };
            let sum = bought.entry(nation.id).or_default();
            *sum += item.amount;
            let of_this = bought_for.entry((nation.id, &price.priority)).or_default();
            *of_this += item.amount;
            let can_buy = price.can_buy as f64;
            // Without the limit of the nation, that of the priority stands for it.
            let left = nation.direct_investment_left.map_or(can_buy, |x| x as f64);
            if *of_this > can_buy {
                let priority = &price.priority;
                self.problem(
                    Kind::NotPossible,
                    format!(
                        "{label}: the plan buys {of_this} for {priority} here, and only {can_buy} \
                         can be bought now."
                    ),
                );
            } else if *sum > left {
                self.problem(
                    Kind::NotPossible,
                    format!(
                        "{label}: the plan buys {sum} in this nation, and {left} is left this year."
                    ),
                );
            }
            let mut cost = Map::new();
            for (resource, each) in &price.cost {
                self.pay("investments", resource, each * item.amount);
                *self.rounding.entry(resource.clone()).or_default() +=
                    rounding(*each) * item.amount;
                cost.insert(resource.clone(), json!(round2(each * item.amount)));
            }
            rows.push(json!({
                "nation": nation.name,
                "priority": price.priority,
                "points": item.amount,
                "cost": cost,
                "note": "From the rounded price on the screen.",
            }));
        }
        rows
    }

    pub fn orgs(&mut self, wanted: &[PlannedOrg]) -> Orgs {
        let (mut rows, mut gives) = (Vec::new(), Vec::new());
        let mut given: Vec<(i64, &Org)> = Vec::new();
        let (mut taken, mut receivers) = (BTreeSet::new(), BTreeMap::<i64, usize>::new());
        let Some(orgs) = &self.s.orgs else {
            if !wanted.is_empty() {
                self.not_checked
                    .push("The orgs: the mod did not write them.".to_string());
            }
            return Orgs {
                rows,
                gives,
                capacity: 0.0,
            };
        };
        for (i, item) in wanted.iter().enumerate() {
            let label = format!("orgs[{i}] ({})", item.org.text());
            let (org, councilor) = match receiver_of(self.s, orgs, item) {
                Ok(found) => found,
                Err(why) => {
                    self.drop_item(&label, why);
                    continue;
                }
            };
            if !taken.insert(org.id) {
                let why = "the plan already gives it to someone.".to_string();
                self.drop_item(&label, (Kind::UsedTwice, why));
                continue;
            }
            let Some(cost) = &org.cost else {
                let owner = org.councilor.as_ref().map_or("A councilor", |c| &c.name);
                self.not_checked.push(format!(
                    "{label}: {owner} has it. What moving it costs is not exported."
                ));
                continue;
            };
            self.check_taker(&label, org, &councilor);
            for (resource, amount) in cost {
                self.pay("orgs", resource, *amount);
            }
            for mission in org.missions.iter().flatten() {
                gives.push((councilor.id, mission.clone(), org.name.clone()));
            }
            given.push((councilor.id, org));
            let count = receivers.entry(councilor.id).or_default();
            *count += 1;
            if *count == 2 {
                self.not_checked.push(format!(
                    "Whether {} has room for all orgs of this plan together: each was checked alone.",
                    councilor.name
                ));
            }
            rows.push(json!({
                "org": org.name,
                "councilor": councilor.name,
                "cost": cost,
                "monthly_income": org.monthly_income,
                "attributes": org.attributes,
            }));
        }
        let capacity = self.capacity_of(&given);
        if rows
            .iter()
            .any(|row| row["monthly_income"].get("MissionControl").is_some())
        {
            self.not_checked
                .push("The mission control of the orgs is not counted.".to_string());
        }
        Orgs {
            rows,
            gives,
            capacity,
        }
    }

    fn check_taker(&mut self, label: &str, org: &Org, councilor: &Ref) {
        let Some(able) = &org.can_take else {
            self.not_checked
                .push(format!("{label}: whether {} can take it.", councilor.name));
            return;
        };
        if able.iter().any(|c| c.id == councilor.id) {
            return;
        }
        let able: Vec<&str> = able.iter().map(|c| c.name.as_str()).collect();
        let able = if able.is_empty() {
            "Nobody can now.".to_string()
        } else {
            format!("These can: {}.", able.join(", "))
        };
        self.problem(
            Kind::NotTheirs,
            format!("{label}: {} cannot take it now. {able}", councilor.name),
        );
    }

    /// What these orgs, each with the councilor who gets it, add to the control point capacity.
    fn capacity_of(&mut self, given: &[(i64, &Org)]) -> f64 {
        let mut added: BTreeMap<(i64, &str), f64> = BTreeMap::new();
        for (councilor, org) in given {
            if org.attributes.is_none() {
                self.not_checked.push(format!(
                    "What {} adds to the control point capacity: its attributes are not known.",
                    org.name
                ));
            }
            for (name, x) in org.attributes.iter().flatten() {
                if orgs::FOR_CAPACITY.contains(&name.as_str()) && *x != 0.0 {
                    *added.entry((*councilor, name.as_str())).or_default() += x;
                }
            }
        }
        let mut capacity = 0.0;
        for ((councilor, name), more) in added {
            let of = self.s.councilors.iter().find(|c| c.id == councilor);
            let now = of.and_then(|c| c.attributes.as_ref()?.get(name).copied());
            match now {
                Some(now) => capacity += more.min((orgs::MOST_OF_ONE - now).max(0.0)),
                None => self.not_checked.push(format!(
                    "What {name} {more:+} of an org adds to the control point capacity: that of the \
                     councilor is not known, and it stops at 25."
                )),
            }
        }
        capacity
    }
}

/// The nation and price of an investment. `None`: the snapshot does not have its prices.
fn price_of<'a>(
    s: &'a Snapshot,
    item: &PlannedInvestment,
) -> Result<(&'a Nation, Option<&'a InvestmentPrice>), Dropped> {
    let refuse = |why: String| Err((Kind::NotPossible, why));
    let nation = match find(&s.nations, &item.nation.text(), |n| n.id, |n| &n.name) {
        Match::One(nation) => nation,
        other => return refuse(not_one(other, "nation")),
    };
    if !item.amount.is_finite() || item.amount < 1.0 || item.amount.fract() != 0.0 {
        return refuse(
            "`amount` must be a whole number of investment points, 1 or more.".to_string(),
        );
    }
    let Some(prices) = &nation.direct_investment else {
        return Ok((nation, None));
    };
    let Match::One(price) = find(prices, &item.priority, |_| i64::MIN, |p| &p.priority) else {
        let names: Vec<&str> = prices.iter().map(|p| p.priority.as_str()).collect();
        return refuse(format!(
            "you cannot invest in that there. It has {}.",
            names.join(", ")
        ));
    };
    Ok((nation, Some(price)))
}

/// The org, and the councilor who gets it.
fn receiver_of<'a>(
    s: &Snapshot,
    orgs: &'a [Org],
    item: &PlannedOrg,
) -> Result<(&'a Org, Ref), Dropped> {
    let org = match find(orgs, &item.org.text(), |o| o.id, |o| &o.name) {
        Match::One(org) => org,
        other => return Err((Kind::NotPossible, not_one(other, "org"))),
    };
    let councilor =
        find_councilor(s, &item.councilor.text()).map_err(|why| (Kind::NotTheirs, why))?;
    Ok((org, councilor))
}

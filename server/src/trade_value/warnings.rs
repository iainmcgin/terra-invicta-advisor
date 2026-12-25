//! What a deal would cost the player beside its price.

use std::collections::BTreeMap;

use super::deal::{Deal, facts};
use super::market::Market;
use crate::campaign::player;
use crate::contract::Org;
use crate::control_points;
use crate::orgs;
use crate::rounding::round1;
use crate::trade_window::{BOOST, COUNT, Of, RESOURCES, WATER, amounts};

/// The part of an income or a capacity of the player that makes an org one to keep.
const LARGE_PART: f64 = 0.1;

impl Market<'_> {
    /// Returns what the player loses each month without these orgs, with their present income if
    /// that is known. Of an org in the pool, only the costs count
    /// (`TIFactionState.GetNegativeMonthlyIncomeFromUnassignedOrgs`).
    pub(super) fn income_lost(&self, orgs: &[&Org]) -> Vec<(String, f64, Option<f64>)> {
        let mut lost: BTreeMap<&str, f64> = BTreeMap::new();
        for org in orgs.iter().filter(|org| org.councilor.is_some()) {
            for (name, x) in org.monthly_income.iter().flatten() {
                *lost.entry(name).or_default() += x;
            }
        }
        let me = player(self.s);
        let now = |name: &str| amounts(me?, Of::Income)(name);
        // Mission control is a capacity: see `mission_control_lost`.
        let lost = lost
            .into_iter()
            .filter(|(name, x)| *x > 0.0 && *name != "MissionControl");
        lost.map(|(name, x)| (name.to_string(), x, now(name)))
            .collect()
    }

    /// Returns the mission control of these orgs, what is used and what there is in all.
    pub(super) fn mission_control_lost(&self, orgs: &[&Org]) -> MissionControl {
        let held = orgs.iter().filter(|org| org.councilor.is_some());
        let me = player(self.s);
        MissionControl {
            lost: held.map(|org| facts(org).mission_control).sum(),
            used: me.and_then(|me| me.mission_control_used),
            all: me.and_then(|me| me.mission_control_capacity),
        }
    }

    pub(super) fn is_one_to_keep(&self, org: &Org) -> bool {
        let is_large = |x: f64, all: f64| x >= LARGE_PART * all;
        let income = self.income_lost(&[org]);
        let capacity = capacity_lost(&[org]);
        let (used, all) = self.capacity();
        income
            .into_iter()
            .any(|(_, x, now)| now.is_some_and(|now| is_large(x, now)))
            || self.mission_control_lost(&[org]).is_needed()
            || capacity > 0.0
                && all.is_some_and(|all| {
                    // Above the capacity, the player loses Influence, faster and faster.
                    is_large(capacity, all) || used.is_some_and(|used| used > all - capacity)
                })
    }

    /// Returns the control point capacity that is used, and all of it.
    fn capacity(&self) -> (Option<f64>, Option<f64>) {
        let budget = control_points::budget(self.s);
        (budget["use"].as_f64(), budget["capacity"].as_f64())
    }

    /// Says that the player loses by the game's count.
    ///
    /// It is not among `warnings`, because it is true of most payments that they are likely to
    /// accept. There it would hide which payments the player cannot spare.
    pub(super) fn lost_by_count(&self, deal: &Deal) -> Option<String> {
        let is_whole = deal.gives() && deal.takes() && deal.not_known().is_none();
        if !is_whole || self.not_priced(deal).is_some() {
            return None;
        }
        if self.said(deal).is_some_and(|said| !said.accepts) {
            return None;
        }
        let middle = self.middle(deal);
        (middle.players <= 0.0 && middle.theirs > 0.0)
            .then(|| "By the game's count you lose on this deal.".to_string())
    }

    /// Returns what `warnings` says only because of `more` of a resource.
    pub(super) fn warnings_of_more(&self, deal: &Deal, r: usize, more: f64) -> Vec<Warning> {
        let before = match deal.gives() {
            true => self.warnings(deal),
            false => Vec::new(),
        };
        let mut after = self.warnings(&deal.giving(r, deal.give[r] + more));
        after.retain(|warning| !before.contains(warning));
        after
    }

    /// Returns whether the exchanges, which are only ideas, can offer the resource.
    pub(super) fn may_offer(&self, r: usize) -> bool {
        self.their_stock[r].is_some() && !self.is_short(r)
    }

    /// Returns whether the player loses the resource each month and has little left.
    fn is_short(&self, r: usize) -> bool {
        self.income[r] < 0.0 && self.stock[r] < -6.0 * self.income[r]
    }

    pub(super) fn warnings(&self, deal: &Deal) -> Vec<Warning> {
        let given = (0..COUNT).filter(|r| deal.give[*r] > 0.0);
        let mut warnings: Vec<Warning> = given
            .filter_map(|r| self.warning_of_stock(r, deal.give[r]))
            .collect();
        // Without a deal, the warning is for the exchanges. Each way to pay has its own warnings.
        let could_be_boost = deal.give[BOOST] > 0.0 || !deal.gives() && !deal.takes();
        if could_be_boost && self.income[WATER] < 0.0 && deal.get[WATER] == 0.0 {
            warnings.push(Warning {
                text: "You use more Water than you make, and what is missing is sent up with Boost: ask \
                       for Water before you sell Boost."
                    .to_string(),
                cannot_spare: false,
            });
        }
        warnings.extend(self.warnings_of_orgs(&deal.orgs));
        warnings
    }

    fn warning_of_stock(&self, r: usize, given: f64) -> Option<Warning> {
        let name = RESOURCES[r];
        let left = self.stock[r] - given;
        if self.income[r] < 0.0 && left < -6.0 * self.income[r] {
            return Some(Warning {
                text: format!(
                    "You lose {} {name} a month and would have {} left.",
                    round1(-self.income[r]),
                    round1(left.max(0.0))
                ),
                cannot_spare: true,
            });
        }
        (given > self.stock[r] / 2.0).then(|| Warning {
            text: format!("This is more than half of your {name}."),
            cannot_spare: false,
        })
    }

    /// Returns warnings on the incomes and capacities that go with orgs of the player.
    fn warnings_of_orgs(&self, orgs: &[&Org]) -> Vec<Warning> {
        let mut warnings = Vec::new();
        let lost = self.income_lost(orgs).into_iter();
        let lost: Vec<String> = lost
            .map(|(name, x, now)| match now {
                Some(now) => format!("{} of your {} {name}", round1(x), round1(now)),
                None => format!("{} {name}", round1(x)),
            })
            .collect();
        if !lost.is_empty() {
            warnings.push(Warning {
                text: format!("With these orgs you lose each month: {}.", lost.join(", ")),
                cannot_spare: true,
            });
        }
        let in_use = |used: Option<f64>, all: Option<f64>| match (used, all) {
            (Some(used), Some(all)) => format!(": you use {} of {}", round1(used), round1(all)),
            _ => String::new(),
        };
        let mission_control = self.mission_control_lost(orgs);
        if mission_control.lost > 0.0 {
            let is_needed = mission_control.is_needed();
            let needed = match is_needed {
                true => ", more than you would have left",
                false => "",
            };
            warnings.push(Warning {
                text: format!(
                    "These orgs give {} of your mission control{}{needed}.",
                    round1(mission_control.lost),
                    in_use(mission_control.used, mission_control.all)
                ),
                cannot_spare: is_needed,
            });
        }
        let capacity = capacity_lost(orgs);
        if capacity > 0.0 {
            let (used, all) = self.capacity();
            warnings.push(Warning {
                text: format!(
                    "These orgs give {} of your control point capacity{}.",
                    round1(capacity),
                    in_use(used, all)
                ),
                cannot_spare: true,
            });
        }
        warnings
    }
}

pub(super) struct MissionControl {
    pub(super) lost: f64,
    used: Option<f64>,
    all: Option<f64>,
}

impl MissionControl {
    /// Returns whether more is in use than would be left.
    fn is_needed(&self) -> bool {
        let known = self.used.zip(self.all);
        self.lost > 0.0 && known.is_some_and(|(used, all)| used > all - self.lost)
    }
}

/// Something that a deal would do to the player.
#[derive(PartialEq)]
pub(super) struct Warning {
    text: String,
    /// The resource is running out, or an income or capacity goes with it.
    ///
    /// Only this moves a way to pay behind dearer ones. The other warnings are only told beside it:
    /// 2 Boost with a word about Water is still better advice than 121 Influence.
    cannot_spare: bool,
}

pub(super) fn texts(warnings: &[Warning]) -> Vec<String> {
    warnings
        .iter()
        .map(|warning| warning.text.clone())
        .collect()
}

pub(super) fn cannot_spare(warnings: &[Warning]) -> bool {
    warnings.iter().any(|warning| warning.cannot_spare)
}

/// Returns the control point capacity that goes with these orgs. Only orgs of councilors count.
pub(super) fn capacity_lost(orgs: &[&Org]) -> f64 {
    let held = orgs.iter().filter(|org| org.councilor.is_some());
    held.map(|org| orgs::capacity(org)).sum()
}

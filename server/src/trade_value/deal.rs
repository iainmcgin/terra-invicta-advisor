//! A deal between the player and one faction: what each side gives, from the arguments of the tool
//! or from the open trade window.

use std::collections::BTreeMap;

use super::model::OrgFacts;
use super::their_orgs::TheirOrg;
use crate::contract::{Faction, Org, Snapshot, Trade};
use crate::history::orgs::{Sighting, Sightings};
use crate::names::{Match, find, fold};
use crate::trade_window::{COUNT, RESOURCES, is_shown};

/// What lies on the table, seen from the player.
#[derive(Clone, Default)]
pub(super) struct Deal<'a> {
    pub(super) give: [f64; COUNT],
    pub(super) get: [f64; COUNT],
    pub(super) orgs: Vec<&'a Org>,
    pub(super) their_orgs: Vec<TheirOrg<'a>>,
    /// Treaties, habs, projects and the like, which have no number here.
    pub(super) not_counted: Vec<String>,
}

pub(super) fn resource(name: &str) -> Option<usize> {
    let name: String = fold(name).chars().filter(|c| c.is_alphabetic()).collect();
    let name = match name.as_str() {
        "cash" => "money",
        "ops" => "operations",
        "nobles" => "noblemetals",
        "basemetals" => "metals",
        "isotopes" => "fissiles",
        name => name,
    };
    RESOURCES.iter().position(|r| r.to_lowercase() == name)
}

pub(super) fn shown(s: &Snapshot) -> Vec<&'static str> {
    let shown = (0..COUNT).filter(|r| is_shown(s, *r));
    shown.map(|r| RESOURCES[r]).collect()
}

/// Splits "3 Influence" into its amount and its name. `None` if there is no amount.
fn amount_of(item: &str) -> Option<(f64, &str)> {
    let (amount, name) = item.trim().split_once(' ')?;
    let amount: f64 = amount.parse().ok()?;
    Some((amount, name.trim()))
}

impl<'a> Deal<'a> {
    pub(super) fn of(
        s: &'a Snapshot,
        faction: &Faction,
        give: &[String],
        get: &[String],
        seen: &'a Sightings,
    ) -> Result<Self, String> {
        let theirs: Vec<&Sighting> = seen.of(faction.id).collect();
        let resource = |name: &str| resource(name).filter(|r| is_shown(s, *r));
        let mut deal = Self::default();
        for (items, is_given) in [(give, true), (get, false)] {
            for item in items {
                if let Some((amount, name)) = amount_of(item)
                    && let Some(r) = resource(name)
                {
                    if !(amount.is_finite() && amount > 0.0) {
                        return Err(format!("\"{item}\" must be an amount above 0."));
                    }
                    let side = if is_given {
                        &mut deal.give
                    } else {
                        &mut deal.get
                    };
                    side[r] += amount;
                } else if resource(item).is_some() {
                    return Err(format!("\"{item}\" needs an amount, such as \"3 {item}\"."));
                } else if is_given {
                    deal.orgs.push(own_org(s, item)?);
                } else {
                    let named = find(&theirs, item, |seen| seen.org.id, |seen| &seen.org.name);
                    deal.their_orgs.push(match named {
                        Match::One(seen) => TheirOrg {
                            name: seen.org.name.clone(),
                            seen: Some(seen),
                        },
                        Match::Many(names) => {
                            return Err(format!(
                                "\"{item}\" fits more than one org of theirs: {}.",
                                names.join(", ")
                            ));
                        }
                        Match::None(_) => TheirOrg {
                            name: item.clone(),
                            seen: None,
                        },
                    });
                }
            }
        }
        Ok(deal)
    }

    /// Returns the deal with `amount` of resource `r` on the player's side.
    pub(super) fn giving(&self, r: usize, amount: f64) -> Self {
        let mut deal = self.clone();
        deal.give[r] = amount;
        deal
    }

    /// Returns the deal with `amount` of resource `r` on their side.
    pub(super) fn getting(&self, r: usize, amount: f64) -> Self {
        let mut deal = self.clone();
        deal.get[r] = amount;
        deal
    }

    pub(super) fn gives(&self) -> bool {
        self.give.iter().any(|x| *x > 0.0) || !self.orgs.is_empty()
    }

    /// Returns the first org of theirs for which there is no number.
    pub(super) fn not_known(&self) -> Option<String> {
        let mut orgs = self.their_orgs.iter();
        let unknown = orgs.find(|org| org.facts().is_none())?;
        Some(format!("not known: {}", unknown.why_not_known()))
    }

    pub(super) fn has_no_resources(&self) -> bool {
        self.give.iter().chain(&self.get).all(|x| *x == 0.0)
    }

    pub(super) fn takes(&self) -> bool {
        self.get.iter().any(|x| *x > 0.0) || !self.their_orgs.is_empty()
    }
}

fn own_org<'a>(s: &'a Snapshot, name: &str) -> Result<&'a Org, String> {
    let orgs = s.orgs.as_deref().unwrap_or_default();
    match find(orgs, name, |o| o.id, |o| &o.name) {
        Match::One(org) => Ok(org),
        Match::Many(names) => Err(format!(
            "\"{name}\" fits more than one org: {}.",
            names.join(", ")
        )),
        Match::None(_) => Err(format!(
            "\"{name}\" is no org of yours or on your market, and no amount of a resource, such as \
             \"3 Influence\". Resources: {}.",
            shown(s).join(", ")
        )),
    }
}

pub(super) fn on_the_table<'a>(
    s: &'a Snapshot,
    open: &Trade,
    seen: &'a Sightings,
) -> Result<Deal<'a>, String> {
    let mut deal = Deal::default();
    for (items, is_given) in [(&open.deal.give, true), (&open.deal.get, false)] {
        for item in items {
            let kind = item.kind.to_string();
            match (kind.as_str(), resource(&item.name), item.amount) {
                ("resource", Some(r), Some(amount)) => {
                    let side = if is_given {
                        &mut deal.give
                    } else {
                        &mut deal.get
                    };
                    side[r] += amount;
                }
                ("org", _, _) if is_given => {
                    let orgs = s.orgs.iter().flatten();
                    match orgs.into_iter().find(|org| Some(org.id) == item.id) {
                        Some(org) => deal.orgs.push(org),
                        None => deal.not_counted.push(item.name.clone()),
                    }
                }
                ("org", _, _) => {
                    let mut seen = seen.of(open.deal.faction.id);
                    deal.their_orgs.push(TheirOrg {
                        name: item.name.clone(),
                        seen: seen.find(|seen| Some(seen.org.id) == item.id),
                    });
                }
                _ => deal.not_counted.push(format!("{} ({kind})", item.name)),
            }
        }
    }
    let treaty = open.deal.treaty.as_deref();
    deal.not_counted
        .extend(treaty.map(|treaty| format!("the treaty ({treaty})")));
    if open.deal.exchange_intel {
        deal.not_counted.push("the exchange of intel".into());
    }
    Ok(deal)
}

pub(super) fn facts(org: &Org) -> OrgFacts {
    let of = |map: &Option<BTreeMap<String, f64>>, name: &str| {
        map.as_ref()
            .and_then(|map| map.get(name))
            .copied()
            .unwrap_or(0.0)
    };
    let income = |name: &str| of(&org.monthly_income, name);
    let attribute = |name: &str| of(&org.attributes, name);
    OrgFacts {
        income: RESOURCES.map(income),
        research: income("Research"),
        projects: income("Projects"),
        mission_control: income("MissionControl"),
        persuasion: attribute("Persuasion"),
        investigation: attribute("Investigation"),
        command: attribute("Command"),
        espionage: attribute("Espionage"),
        security: attribute("Security"),
        administration: attribute("Administration"),
        science: attribute("Science"),
        missions: org
            .missions
            .as_ref()
            .map_or(0.0, |missions| missions.len() as f64),
        research_bonuses: org.research_bonuses.iter().flatten().map(|(_, x)| *x).sum(),
        priorities: org
            .priority_bonuses
            .iter()
            .flatten()
            .map(|(n, x)| (n.clone(), *x))
            .collect(),
        mining: org.mining_bonus.unwrap_or(0.0),
    }
}

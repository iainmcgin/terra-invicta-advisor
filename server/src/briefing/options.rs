//! Possible missions for each councilor, by the rule in `RULE`.

use std::collections::{BTreeMap, BTreeSet};

use chrono::Days;

use super::named::{self, Named};
use crate::continuity::Plan;
use crate::contract::{Entry, Nation, Odds, Snapshot};
use crate::control_points::{self, is_mine};
use crate::missions::{Member, Refund, known_stock, refund};
use crate::rounding::round2;
use crate::steps;

/// The chance that `decisions.md` asks for before a mission is worth its cost.
const GOOD_CHANCE: f64 = 0.6;

/// The loyalty below which Inspire is worth a turn, as `decisions.md` says. At 8, a strong rival
/// with the nearest views turns a councilor in half of the attempts.
const LOW_LOYALTY: f64 = 8.0;

/// The chance below which not even the XP is worth the turn, as `decisions.md` says.
pub(super) const LEAST_CHANCE: f64 = 0.3;

/// The missions that can fail, in the order of the rule. `decisions.md` says what each does.
pub(super) const CONTESTED: [&str; 7] = [
    "GainInfluence",
    "Purge",
    "Crackdown",
    "Propaganda",
    "Stabilize",
    "Inspire",
    "InvestigateCouncilor",
];

/// The missions that always succeed. The last is only for a councilor who has none of the others.
pub(super) const CERTAIN: [&str; 4] = [
    "DefendInterests",
    "InvestigateAlienActivity",
    "Advise",
    "DetectCouncilActivity",
];

/// One possible mission.
pub(super) struct Shown {
    contested: bool,
    /// The strategy or a decision names it for this councilor, so it is always shown.
    named: bool,
    /// The option as a line of the answer.
    pub(super) text: String,
}

/// Picks up to `most` options, half of them contested. If one kind has fewer, the other fills up.
pub(super) fn pick(options: &[Shown], most: usize) -> Vec<&Shown> {
    let (named, others): (Vec<_>, Vec<_>) = options.iter().partition(|o| o.named);
    let most = most.saturating_sub(named.len());
    let (contested, certain): (Vec<_>, Vec<_>) = others.into_iter().partition(|o| o.contested);
    let half = most.div_ceil(2);
    let of_contested = half.max(most.saturating_sub(certain.len()));
    let of_contested = of_contested.min(contested.len());
    let mut shown = named;
    shown.extend(contested.into_iter().take(of_contested));
    shown.extend(certain.into_iter().take(most - of_contested));
    shown
}

fn payable(stock: &BTreeMap<String, f64>, entry: &Entry, spend: f64) -> bool {
    let can = |r: &String| stock.get(r).is_some_and(|x| *x >= spend);
    spend == 0.0 || entry.resource.as_ref().is_none_or(can)
}

/// Returns the chance and the spend to choose for an entry: the lowest spend that `stock` can pay
/// for a good chance, or else the spend with the best chance.
pub(super) fn best_step(stock: &BTreeMap<String, f64>, entry: &Entry) -> Option<(f64, f64)> {
    let steps = steps::payable(entry);
    let steps: Vec<_> = steps.filter(|c| payable(stock, entry, c.spend)).collect();
    let cheap = steps.iter().filter(|c| c.chance >= GOOD_CHANCE);
    let cheap = cheap.min_by(|a, b| a.spend.total_cmp(&b.spend));
    let highest = steps.iter().max_by(|a, b| {
        let chance = a.chance.total_cmp(&b.chance);
        chance.then(b.spend.total_cmp(&a.spend))
    });
    cheap.or(highest).map(|step| (step.chance, step.spend))
}

/// The councilors of the player, with their odds and what each can pay with.
pub(super) struct Choices<'a> {
    pub(super) s: &'a Snapshot,
    pub(super) odds: &'a Odds,
    pub(super) team: &'a [Member<'a>],
    /// For each of `team`, the stock and what their present mission would return.
    pub(super) stocks: Vec<BTreeMap<String, f64>>,
}

/// A target of a contested mission.
struct Candidate<'a> {
    rank: u8,
    chance: f64,
    spend: f64,
    /// The index in `Choices::team`.
    who: usize,
    entry: &'a Entry,
}

impl<'a> Choices<'a> {
    pub(super) fn new(s: &'a Snapshot, odds: &'a Odds, team: &'a [Member<'a>]) -> Self {
        let stock_of = |member: &Member| {
            let mut stock = known_stock(s);
            if let Refund::Known(Some((resource, amount))) = refund(odds, member) {
                *stock.entry(resource.to_string()).or_default() += amount;
            }
            stock
        };
        Self {
            s,
            odds,
            team,
            stocks: team.iter().map(stock_of).collect(),
        }
    }

    /// Returns the options of each of the team, one for each mission: first what the plans name,
    /// then all that the rule allows.
    pub(super) fn options(&self, plans: &[Plan]) -> Vec<Vec<Shown>> {
        let mut options: Vec<Vec<Shown>> = self.team.iter().map(|_| Vec::new()).collect();
        for mission in CONTESTED {
            self.add_contested(mission, &mut options);
        }
        self.add_certain(&mut options);
        for (who, options) in options.iter_mut().enumerate() {
            self.put_named_first(who, plans, options);
        }
        options
    }

    fn entries(&self, who: usize) -> impl Iterator<Item = &'a Entry> {
        let id = self.team[who].record.id;
        let entries = self.odds.entries.iter();
        entries.filter(move |entry| entry.councilor.id == id)
    }

    /// Returns whether another councilor is assigned to it already. That is known only while the
    /// phase is open: `Member::current`.
    fn is_assigned_to_another(&self, who: usize, entry: &Entry) -> bool {
        let others = self.team.iter().enumerate();
        let mut others = others.filter(|(other, _)| *other != who);
        others.any(|(_, member)| member.already_has(entry))
    }

    fn add_contested(&self, mission: &str, options: &mut [Vec<Shown>]) {
        // The best goes first, and the others get another target while there is one.
        let candidates = self.candidates(mission);
        let (mut served, mut taken) = (BTreeSet::new(), BTreeSet::new());
        for again in [false, true] {
            for candidate in &candidates {
                let (who, entry) = (candidate.who, candidate.entry);
                let is_given =
                    taken.contains(&entry.target.id) || self.is_assigned_to_another(who, entry);
                if served.contains(&who) || (!again && is_given) {
                    continue;
                }
                served.insert(who);
                taken.insert(entry.target.id);
                let text = format!(
                    "{}: {}, {:.0}% for {}{}",
                    entry.mission_name,
                    entry.target.name,
                    candidate.chance * 100.0,
                    price(entry, candidate.spend),
                    control_points::in_words(self.s, mission, &entry.target)
                );
                options[who].push(Shown {
                    contested: true,
                    named: false,
                    text,
                });
            }
        }
    }

    /// Returns the targets of a mission, the best first.
    fn candidates(&self, mission: &str) -> Vec<Candidate<'a>> {
        let mut candidates = Vec::new();
        for (who, stock) in self.stocks.iter().enumerate() {
            for entry in self.entries(who).filter(|e| e.mission == mission) {
                let Some(rank) = rank(self.s, mission, entry) else {
                    continue;
                };
                if let Some((chance, spend)) = best_step(stock, entry)
                    && chance >= LEAST_CHANCE
                {
                    candidates.push(Candidate {
                        rank,
                        chance,
                        spend,
                        who,
                        entry,
                    });
                }
            }
        }
        candidates.sort_by(|a, b| {
            (a.rank.cmp(&b.rank))
                .then(b.chance.total_cmp(&a.chance))
                .then(a.spend.total_cmp(&b.spend))
                .then(a.entry.target.name.cmp(&b.entry.target.name))
        });
        candidates
    }

    /// Adds the missions that always succeed. Two councilors do not get the same target.
    fn add_certain(&self, options: &mut [Vec<Shown>]) {
        let mut offered = BTreeSet::new();
        for (who, options) in options.iter_mut().enumerate() {
            for mission in CERTAIN {
                // Its region is the player's choice.
                let is_watch = mission == "DetectCouncilActivity";
                let is_free = |entry: &&Entry| {
                    let is_given = offered.contains(&(mission, entry.target.id))
                        || self.is_assigned_to_another(who, entry);
                    is_watch || !is_given
                };
                let first_spend = |entry: &Entry| entry.chances.first().map(|step| step.spend);
                let can_pay = |entry: &&Entry| {
                    first_spend(entry).is_none_or(|spend| payable(&self.stocks[who], entry, spend))
                };
                let entries = self.entries(who).filter(|e| e.mission == mission);
                let best = entries
                    .filter(is_free)
                    .filter(can_pay)
                    .filter_map(|entry| Some((worth(self.s, mission, entry)?, entry)))
                    .max_by(|(a, e), (b, f)| {
                        a.total_cmp(b).then(f.target.name.cmp(&e.target.name))
                    });
                let Some((_, entry)) = best else {
                    continue;
                };
                if is_watch && options.iter().any(|option| !option.contested) {
                    continue;
                }
                offered.insert((mission, entry.target.id));
                let target = match is_watch {
                    true => "a region that you choose",
                    false => &entry.target.name,
                };
                let spend = first_spend(entry).unwrap_or(0.0);
                options.push(Shown {
                    contested: false,
                    named: false,
                    text: format!(
                        "{}: {target}, always succeeds, {}",
                        entry.mission_name,
                        price(entry, spend)
                    ),
                });
            }
        }
    }

    /// Puts what the plans name for a councilor before the other options, in place of the same
    /// mission there.
    fn put_named_first(&self, who: usize, plans: &[Plan], options: &mut Vec<Shown>) {
        let record = self.team[who].record;
        let missions = self.entries(who).map(|e| e.mission_name.as_str());
        let mut missions: BTreeSet<&str> = missions.collect();
        missions.extend(record.missions.iter().flatten().map(String::as_str));
        let missions: Vec<&str> = missions.into_iter().collect();
        let mut found = Vec::new();
        for named in named::of(plans, self.team, who, &missions) {
            let what = self
                .best_for(who, &named)
                .unwrap_or_else(|| "no odds that you can pay now".to_string());
            options.retain(|other| !other.text.starts_with(&format!("{}: ", named.mission)));
            found.push(Shown {
                contested: true,
                named: true,
                text: format!("{}: {what} (named in note {})", named.mission, named.note),
            });
        }
        options.splice(0..0, found);
    }

    /// Returns the target that fits the words of the plan best, with chance and price.
    fn best_for(&self, who: usize, named: &Named) -> Option<String> {
        let is_own = |entry: &Entry| self.team.iter().any(|m| m.record.id == entry.target.id);
        let candidates = self
            .entries(who)
            .filter(|e| e.mission_name == named.mission)
            .filter(|e| e.mission != "InvestigateCouncilor" || !is_own(e));
        let candidates = candidates.filter_map(|entry| {
            let (chance, spend) = best_step(&self.stocks[who], entry)?;
            let nation = place(self.s, entry).map(|nation| nation.name.as_str());
            let mut councilors = self.s.councilors.iter();
            let councilor = councilors.find(|c| c.id == entry.target.id);
            let faction = councilor.and_then(|c| Some(c.faction.as_ref()?.name.as_str()));
            let names = [Some(entry.target.name.as_str()), nation, faction];
            let names: Vec<&str> = names.into_iter().flatten().collect();
            Some((named.is_about(&names), chance, spend, entry))
        });
        let (_, chance, spend, entry) = candidates.max_by(|a, b| {
            (a.0.cmp(&b.0))
                .then(a.1.total_cmp(&b.1))
                .then(b.2.total_cmp(&a.2))
                .then(b.3.target.name.cmp(&a.3.target.name))
        })?;
        let chance = match entry.certain {
            true => "always succeeds,".to_string(),
            false => format!("{:.0}% for", chance * 100.0),
        };
        Some(format!(
            "{}, {chance} {}{}",
            entry.target.name,
            price(entry, spend),
            control_points::in_words(self.s, &entry.mission, &entry.target)
        ))
    }
}

pub(super) fn price(entry: &Entry, spend: f64) -> String {
    match &entry.resource {
        Some(resource) if spend > 0.0 => format!("{} {resource}", round2(spend)),
        _ => "free".to_string(),
    }
}

/// Returns the nation that a target is or is in. A control point is written as "Norway (Mass
/// Media)".
pub(super) fn place<'a>(s: &'a Snapshot, entry: &Entry) -> Option<&'a Nation> {
    let target = &entry.target;
    let by_id = s.nations.iter().find(|n| n.id == target.id);
    by_id.or_else(|| {
        let (name, _) = target.name.rsplit_once(" (")?;
        s.nations.iter().find(|n| n.name == name)
    })
}

/// Ranks a target of a contested mission: the lowest goes first. `None` if it is not shown.
fn rank(s: &Snapshot, mission: &str, entry: &Entry) -> Option<u8> {
    if mission == "Inspire" {
        let target = s.councilors.iter().find(|c| c.id == entry.target.id)?;
        let loyalty = target.attributes.as_ref()?.get("ApparentLoyalty")?;
        return (target.is_mine && *loyalty < LOW_LOYALTY).then_some(0);
    }
    if mission == "InvestigateCouncilor" {
        let own = s.councilors.iter();
        let own = own.filter(|c| c.is_mine).any(|c| c.id == entry.target.id);
        return (!own).then_some(0);
    }
    let nation = place(s, entry)?;
    let mine = nation.control_points.iter().any(|p| is_mine(s, p));
    let free = nation.control_points.iter().any(|p| p.faction.is_none());
    match mission {
        "Stabilize" => (mine && nation.unrest > 2.0).then_some(0),
        "Propaganda" => match (mine, free) {
            (true, true) => Some(0),
            (false, true) => Some(1),
            (true, false) => Some(2),
            (false, false) => None,
        },
        _ => Some(u8::from(!mine)),
    }
}

/// Ranks a target of a mission that always succeeds: only the highest is shown. `None` if it is not
/// shown.
fn worth(s: &Snapshot, mission: &str, entry: &Entry) -> Option<f64> {
    let nation = || place(s, entry).filter(|n| n.control_points.iter().any(|p| is_mine(s, p)));
    match mission {
        "DefendInterests" => {
            let next = s.game_date + Days::new(16);
            let open = nation()?.control_points.iter().filter(|p| {
                is_mine(s, p) && (!p.defended || p.defended_until.is_some_and(|date| date <= next))
            });
            Some(open.count() as f64).filter(|count| *count > 0.0)
        }
        "Advise" => nation()?.investment_points_month,
        _ => Some(0.0),
    }
}

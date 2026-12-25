//! What of a nation's production reaches the player.
//!
//! From `TIFederationState.MemberPooledResource_Year`: a federation pools Boost and Funding,
//! and gives each member a part by the cube of its number of control points. Research and
//! mission control are not pooled. Each control point then gets an equal part, and one with
//! `benefits_disabled` gives its owner nothing.

use std::collections::BTreeMap;

use crate::contract::{Nation, Snapshot};
use crate::control_points::is_mine;

/// `TIGlobalConfig.financialSectorFundingBonus`, for all points in the nation of the faction
/// that holds this one.
const FINANCIAL: (&str, f64) = ("FinancialSector", 1.05);
/// `TIGlobalConfig.knowledgeSectorResearchBonus`, likewise.
const KNOWLEDGE: (&str, f64) = ("KnowledgeSector", 1.05);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Pooled {
    Boost,
    Funding,
}

/// With whom a nation shares.
pub(crate) enum Sharing<'a> {
    Nobody,
    Federation {
        name: &'a str,
        members: Vec<&'a Nation>,
    },
    /// The file does not say whether there is a federation.
    NotKnown,
}

pub(crate) fn sharing<'a>(s: &'a Snapshot, nation: &'a Nation) -> Sharing<'a> {
    let hidden = |field: &str| nation.unknown.iter().any(|u| u == field);
    let (Some(federations), false) = (&s.federations, hidden("federation")) else {
        return Sharing::NotKnown;
    };
    let Some(federation) = &nation.federation else {
        return Sharing::Nobody;
    };
    let Some(federation) = federations.iter().find(|f| f.id == federation.id) else {
        return Sharing::NotKnown;
    };
    let members: Vec<&Nation> = federation
        .members
        .iter()
        .filter_map(|member| s.nations.iter().find(|n| n.id == member.id))
        .collect();
    // Without one of them, the parts of the others would be too large.
    if members.len() != federation.members.len() {
        return Sharing::NotKnown;
    }
    Sharing::Federation {
        name: &federation.name,
        members,
    }
}

/// Which control points count as the player's.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Holding {
    AsNow,
    /// As now, with the player's disabled points recovered.
    Recovered,
    /// As if the player also held every point of the nation with this id.
    AllOf(i64),
}

/// The player's part (0 to 1) of what the points of `nation` get, with the bonus of a sector.
fn part(s: &Snapshot, nation: &Nation, holding: Holding, sector: (&str, f64)) -> f64 {
    let points = &nation.control_points;
    if points.is_empty() {
        return 0.0;
    }
    let all = holding == Holding::AllOf(nation.id);
    let recovered = holding == Holding::Recovered;
    let active = points
        .iter()
        .filter(|p| all || (is_mine(s, p) && (!p.benefits_disabled || recovered)));
    let has_sector = points
        .iter()
        .any(|p| p.type_ == sector.0 && (all || is_mine(s, p)));
    let bonus = if has_sector { sector.1 } else { 1.0 };
    active.count() as f64 / points.len() as f64 * bonus
}

fn sector(kind: Pooled) -> (&'static str, f64) {
    match kind {
        Pooled::Boost => ("", 1.0),
        Pooled::Funding => FINANCIAL,
    }
}

/// How much of one more unit that `nation` makes reaches the player, by the member nation
/// through which it does. `None`: not known.
pub(crate) fn of_one_more(
    s: &Snapshot,
    nation: &Nation,
    kind: Pooled,
    holding: Holding,
) -> Option<BTreeMap<String, f64>> {
    let members = match sharing(s, nation) {
        Sharing::NotKnown => return None,
        Sharing::Nobody => vec![nation],
        Sharing::Federation { members, .. } => members,
    };
    let cube = |n: &Nation| (n.control_points.len() as f64).powi(3);
    let all: f64 = members.iter().map(|n| cube(n)).sum();
    let parts = members.iter().map(|n| {
        let part = cube(n) / all * part(s, n, holding, sector(kind));
        (n.name.clone(), part)
    });
    Some(parts.filter(|(_, part)| *part > 0.0).collect())
}

/// What the nation has a month after sharing. `None`: not known.
pub(crate) fn after_sharing(s: &Snapshot, nation: &Nation, kind: Pooled) -> Option<f64> {
    match sharing(s, nation) {
        Sharing::NotKnown => None,
        Sharing::Nobody => made(nation, kind),
        Sharing::Federation { .. } => match kind {
            Pooled::Boost => nation.boost_month_shared,
            Pooled::Funding => nation.funding_month_shared,
        },
    }
}

/// What the nation makes itself a month. `None`: it could not be read, so the number that the
/// file must have means nothing.
pub(crate) fn made(nation: &Nation, kind: Pooled) -> Option<f64> {
    let (field, value) = match kind {
        Pooled::Boost => ("boost_month", nation.boost_month),
        Pooled::Funding => ("funding_month", nation.funding_month),
    };
    (!nation.unknown.iter().any(|u| u == field)).then_some(value)
}

/// What the player gets a month of an amount that the nation has after sharing.
pub(crate) fn of_amount(
    s: &Snapshot,
    nation: &Nation,
    kind: Pooled,
    holding: Holding,
    amount: f64,
) -> f64 {
    amount * part(s, nation, holding, sector(kind))
}

pub(crate) fn research(s: &Snapshot, nation: &Nation, holding: Holding) -> Option<f64> {
    Some(nation.research_month? * part(s, nation, holding, KNOWLEDGE))
}

/// What of a nation's amount after sharing one more control point there would bring. A bonus of
/// a sector counts only if the player holds that sector already. In a federation, the parts of
/// the members go by their number of points, whoever holds them, so nothing else changes.
fn part_of_one_point(s: &Snapshot, nation: &Nation, sector: (&str, f64)) -> f64 {
    let points = &nation.control_points;
    let held = points.iter().any(|p| p.type_ == sector.0 && is_mine(s, p));
    (if held { sector.1 } else { 1.0 }) / points.len().max(1) as f64
}

/// Boost or Money a month from one more control point in `nation`. `None`: not known.
pub(crate) fn from_one_point(s: &Snapshot, nation: &Nation, kind: Pooled) -> Option<f64> {
    Some(after_sharing(s, nation, kind)? * part_of_one_point(s, nation, sector(kind)))
}

pub(crate) fn research_from_one_point(s: &Snapshot, nation: &Nation) -> Option<f64> {
    Some(nation.research_month? * part_of_one_point(s, nation, KNOWLEDGE))
}

/// The least and the most mission control that one more point brings: see `mission_control`.
/// `None`: the player holds them all.
pub(crate) fn mission_control_from_one_point(s: &Snapshot, nation: &Nation) -> Option<(i64, i64)> {
    let points = nation.control_points.len() as i64;
    let others = (0..points).filter(|i| !is_mine(s, &nation.control_points[*i as usize]));
    let gives = others.map(|i| {
        let rest = nation.mission_control % points;
        nation.mission_control / points + i64::from(i >= points - rest)
    });
    gives.clone().min().zip(gives.max())
}

/// The mission control that the player gets, and whether one more would be theirs.
///
/// The game divides it without a remainder, and gives the rest one by one to the last
/// points. The executive is the last. In both real files the sum over the player's nations is
/// their capacity less two from elsewhere.
pub(crate) fn mission_control(s: &Snapshot, nation: &Nation) -> (i64, bool) {
    let points = nation.control_points.len() as i64;
    if points == 0 {
        return (0, false);
    }
    let gives = |i: i64| {
        let point = &nation.control_points[i as usize];
        is_mine(s, point) && !point.benefits_disabled
    };
    let (each, rest) = (
        nation.mission_control / points,
        nation.mission_control % points,
    );
    let now = (0..points)
        .filter(|i| gives(*i))
        .map(|i| each + i64::from(i >= points - rest))
        .sum();
    (now, gives(points - 1 - rest))
}

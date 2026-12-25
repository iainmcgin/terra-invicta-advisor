//! The `trade_value` tool: whether a faction would take a trade, and what to pay with.
//!
//! The one place that uses the game's code for the computer players (`docs/decisions.md`), and
//! only with what the player can see. What is hidden, such as what a rival spends, is not filled
//! in: each deal is tried with every combination of low, middle and high assumptions.

use std::collections::BTreeMap;
use std::path::Path;

use rmcp::model::JsonObject;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::campaign::{find_faction, player};
use crate::contract::{Faction, Org, OrgPlace, Screen, Snapshot, Trade};
use crate::control_points;
use crate::history::answers::{Answer, Answers};
use crate::history::orgs::{Sighting, Sightings};
use crate::ledger::Payment;
use crate::names::{Match, find, fold};
use crate::orgs;
use crate::query::rounded;
use crate::rounding::{round1, round2};
use crate::space_bodies::is_free;
use crate::trade_window::{
    BOOST, COUNT, FISSILES, INFLUENCE, MONEY, OPERATIONS, Of, RESOURCES, Standing, WATER, Window,
    amounts, in_order, is_shown, most_of_a_stock,
};
use appetite::{Files, Wants};
use learned::{in_words, learn, of_now};
use model::{
    BASE, BASES_ON_MARS, INCOME_LEFT, LATE_BOOST, MOST_ORGS_MORE, OWN_ORG, OrgFacts, SPARE_A_DAY,
    Side, Strongest, distrust, least_part, their_part,
};
use their_orgs::{TheirOrg, find_orgs, seen_text};

mod appetite;
mod learned;
mod model;
#[cfg(test)]
mod tests;
mod their_orgs;

pub(crate) const DESCRIPTION: &str = "Whether another faction would accept a trade, by the game's formula, and why. With `give` and `get`: each item's worth to them, and the smallest change that helps. Only `get`: what to pay with. Only `give`: what to ask for. Neither: the open trade window, else what they lack, good exchanges, and which orgs to swap. `find`: who was seen with an org, when, and which of yours buys it. Prices are ranges: their spending is hidden. The window's words count for more. Rules: `trade` in `lookup_rules`. Only what your faction can see.";

/// By how much Operations can count for more, and whether Investigation and Espionage of an org do
/// (`Side::searching`). When is part of the story, so all are tried. With the highest factor both
/// always do.
///
/// The middle one does: a real window refused an org with two points of Investigation and four
/// missions, worth 1,100 without this, for one that is worth 2,190.
const SEARCHES: [(f64, bool); 3] = [(1.5, true), (1.0, false), (2.0, true)];
const DAYS_PER_MONTH: f64 = 365.242_187_5 / 12.0;
/// `TradeAI.GetResourceTradeData` looks back 1.5 years.
const WINDOW_DAYS: f64 = 547.863_281_25;
/// A deal that is accepted in this part of the cases is called likely.
const LIKELY: f64 = 0.8;
const HOW: &str = "Of the combinations in `assumed`: likely: at least 80% accept; middle: the middle one accepts; \
    at best: at least one does; likely refused: at most 20%, and not the middle one. A range is written: middle (lowest to highest).";
const HOW_FOUND: &str = "`to_them`, `to_you`: worth in the game's points, middle case. `they_would_take`: one org of yours \
    against it, the cheapest to you first; likely: accepted in at least 80% of the cases, middle: in the middle one.";
const THEIR_OWN: &str = "The deal in the window now is their own offer, which they keep to whatever it is worth to them, so \
    nothing is learned from it. Once you change it, they judge it anew.";
const WHOSE_IS_NOT_KNOWN: &str = "The file does not say whether the deal in the window now is their own offer, so nothing is \
    learned from it.";
const TRY_BORDERLINE: &str = "Put it on the table as it is: a try in the window costs nothing until you confirm it. If they \
    accept, ask for a little more until they refuse, and take one step back. If they refuse, add to your side in small steps. \
    Confirm only if it is worth it to you.";
const TRY_REFUSED: &str = "A try in the window costs nothing until you confirm it, and this can be too careful. Start with less \
    than `to_make_it_likely` and add in small steps until they accept: that is the cheap side of the limit. \
    Confirm only if it is worth it to you.";
/// An org with this part of an income of the player, or of their capacity, is one to keep.
const LARGE_PART: f64 = 0.1;
/// Rare resources: base value from here on.
const RARE: f64 = 20.0;
/// How many times what they are worth in the game's table.
const FAR_ABOVE_THE_PRICE: f64 = 2.0;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Question {
    faction: Option<String>,
    #[serde(default)]
    give: Vec<String>,
    #[serde(default)]
    get: Vec<String>,
    find: Option<String>,
}

pub(crate) fn schema() -> JsonObject {
    let items = |description: &str| json!({"type": "array", "items": {"type": "string"}, "description": description});
    let schema = json!({
        "type": "object",
        "properties": {
            "faction": {
                "type": "string",
                "description": "Default: the trade window's.",
            },
            "give": items("The player gives, such as [\"3 Influence\", \"an org's name\"]."),
            "get": items("What the player gets."),
            "find": {
                "type": "string",
                "description": "Attribute, income, mission or name. `orgs`: all.",
            },
        },
    });
    schema.as_object().cloned().unwrap_or_default()
}

/// What lies on the table, seen from the player.
#[derive(Clone, Default)]
struct Deal<'a> {
    give: [f64; COUNT],
    get: [f64; COUNT],
    orgs: Vec<&'a Org>,
    their_orgs: Vec<TheirOrg<'a>>,
    /// Treaties, habs, projects and the like.
    not_counted: Vec<String>,
}

/// `seen`: the orgs of others that are remembered, with those on the screens now. `answers`: what
/// they said to other deals.
pub(crate) fn trade_value(
    s: &Snapshot,
    given: &JsonObject,
    templates: &Path,
    screen: Option<&Screen>,
    payments: &[Payment],
    seen: &Sightings,
    answers: &Answers,
) -> Result<Value, String> {
    let question = parse(given)?;
    let screen = screen.filter(|screen| screen.session == s.session);
    let open = screen.and_then(|screen| screen.trade.as_ref());
    let window_with = |faction: &Faction| open.filter(|open| open.deal.faction.id == faction.id);
    let market = |faction| {
        let open = window_with(faction);
        Market::new(s, faction, templates, payments, open, seen, &answers.all)
    };
    if let Some(text) = question
        .find
        .as_deref()
        .filter(|text| !text.trim().is_empty())
    {
        if !question.give.is_empty() || !question.get.is_empty() {
            return Err("`find` goes alone or with `faction`: then ask about a deal.".to_string());
        }
        let only = question.faction.as_deref().map(|name| rival(s, name));
        let mut answer = find_orgs(s, text, only.transpose()?, seen, market)?;
        answer["how"] = json!(HOW_FOUND);
        return Ok(answer);
    }
    let name = question.faction.as_deref();
    let name = name.or(open.map(|open| open.deal.faction.name.as_str()));
    let name = name.ok_or("No trade window is open, so `trade_value` needs `faction`.")?;
    let faction = rival(s, name)?;
    let open = open.filter(|open| open.deal.faction.id == faction.id);

    let is_asked = !question.give.is_empty() || !question.get.is_empty();
    let window = open.filter(|_| !is_asked);
    let deal = match window {
        Some(open) => on_the_table(s, open, seen)?,
        None => Deal::of(s, faction, &question.give, &question.get, seen)?,
    };
    let market = match market(faction) {
        Ok(market) => market,
        // The game's own words need no estimate.
        Err(why) => {
            return match window {
                Some(open) => Ok(json!({
                    "faction": faction.name,
                    "window": words(open),
                    "estimate": format!("none: {why}"),
                })),
                None => Err(why),
            };
        }
    };
    let mut answer = if let Some(answer) = market.not_priced(&deal) {
        answer
    } else if deal.gives() && deal.takes() {
        market.judge(&deal)
    } else if deal.takes() {
        market.what_to_pay(&deal)
    } else if deal.gives() {
        market.what_to_ask(&deal)
    } else {
        market.overview()
    };
    answer["faction"] = json!(faction.name);
    answer["how"] = json!(HOW);
    if let Some(note) = market.least_certain(&deal, &answer) {
        answer["least_certain"] = json!(note);
    }
    if let Some(open) = window {
        answer["window"] = words(open);
    }
    if !deal.not_counted.is_empty() {
        answer["not_estimated"] = json!(format!(
            "{}: its worth is not known here, which does not mean 0. The estimate is for the rest.",
            deal.not_counted.join(", ")
        ));
    }
    let mut warnings = texts(&market.warnings(&deal));
    warnings.extend(market.lost_by_count(&deal));
    if !warnings.is_empty() {
        answer["warnings"] = json!(warnings);
    }
    answer["assumed"] = json!(market.assumed);
    let nothing_now = match window_with(faction).map(|open| open.their_offer) {
        None | Some(Some(false)) => None,
        Some(Some(true)) => Some(THEIR_OWN),
        Some(None) => Some(WHOSE_IS_NOT_KNOWN),
    };
    let learned = market.learned.as_deref();
    let learned = [learned, nothing_now, answers.problem.as_deref()];
    let learned: Vec<&str> = learned.into_iter().flatten().collect();
    if !learned.is_empty() {
        answer["learned"] = json!(learned.join(" "));
    }
    // "Not seen with them" is no fact then.
    if let Some(problem) = &seen.problem
        && deal.their_orgs.iter().any(|org| org.seen.is_none())
    {
        answer["missing"] = json!(problem);
    }
    Ok(answer)
}

fn rival<'a>(s: &'a Snapshot, name: &str) -> Result<&'a Faction, String> {
    let faction = find_faction(s, name)?;
    if faction.is_alien || faction.id == s.player_faction.id {
        return Err(format!(
            "{} is not a faction whose trades can be estimated.",
            faction.name
        ));
    }
    Ok(faction)
}

fn words(open: &Trade) -> Value {
    let sides = open.offers.iter().flat_map(|o| [&o.mine, &o.theirs]);
    let is_empty = sides.into_iter().any(|side| side.limits.is_none());
    json!({
        "answer": open.answer,
        "can_accept": open.can_accept,
        "attitude": open.attitude,
        "note": if is_empty {
            "An amount on the table is empty. Until it is filled in, this is the answer to the deal before."
        } else if open.their_offer == Some(true) {
            "This is their own offer: they keep to it as it is, whatever it is worth to them. Once you change it, they judge it anew."
        } else {
            "What the game says of the deal on the table now. It counts for more than the estimate."
        },
    })
}

fn parse(given: &JsonObject) -> Result<Question, String> {
    let mut given = given.clone();
    // Some clients send null for what they leave out, and one alone is as clear as a list.
    given.retain(|_, value| !value.is_null());
    for side in ["give", "get"] {
        if let Some(value) = given.get_mut(side).filter(|value| value.is_string()) {
            *value = json!([value.take()]);
        }
    }
    serde_json::from_value(given.into()).map_err(|error| {
        format!("{error}. `trade_value` takes `faction`, `give`, `get` and `find`.")
    })
}

fn resource(name: &str) -> Option<usize> {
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

fn shown(s: &Snapshot) -> Vec<&'static str> {
    let shown = (0..COUNT).filter(|r| is_shown(s, *r));
    shown.map(|r| RESOURCES[r]).collect()
}

/// "3 Influence", or `None` if it is a name without an amount.
fn amount_of(item: &str) -> Option<(f64, &str)> {
    let (amount, name) = item.trim().split_once(' ')?;
    let amount: f64 = amount.parse().ok()?;
    Some((amount, name.trim()))
}

impl<'a> Deal<'a> {
    fn of(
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

    fn gives(&self) -> bool {
        self.give.iter().any(|x| *x > 0.0) || !self.orgs.is_empty()
    }

    /// The first org of theirs for which there is no number.
    fn not_known(&self) -> Option<String> {
        let mut orgs = self.their_orgs.iter();
        let unknown = orgs.find(|org| org.facts().is_none())?;
        Some(format!("not known: {}", unknown.why_not_known()))
    }

    fn has_no_resources(&self) -> bool {
        self.give.iter().chain(&self.get).all(|x| *x == 0.0)
    }

    fn takes(&self) -> bool {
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

fn on_the_table<'a>(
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

/// `IsAgreementAcceptable`: what the orgs bring and cost a month, those that they get less those
/// that they give. `control`: their mission control, used and in all.
fn cannot_let_go(
    come: &[OrgFacts],
    go: &[OrgFacts],
    their_income: &[Option<f64>; COUNT],
    control: Option<(f64, f64)>,
) -> Vec<String> {
    let mut why = Vec::new();
    let net = |of: &dyn Fn(&OrgFacts) -> f64| {
        come.iter().map(of).sum::<f64>() - go.iter().map(of).sum::<f64>()
    };
    let change = net(&|org| org.mission_control);
    if let Some((used, all)) =
        control.filter(|(used, all)| change < 0.0 && all - used + change < 0.0)
    {
        why.push(format!(
            "They use {} of {} mission control and would lose {}.",
            round1(used),
            round1(all),
            round1(-change)
        ));
    }
    for r in 0..COUNT {
        let change = net(&|org| org.income[r]);
        if let Some(income) = their_income[r].filter(|_| change < 0.0)
            && (income <= 0.0 || (income + change) / income < INCOME_LEFT)
        {
            why.push(format!(
                "The orgs would cost them {} {} a month of {}, more than they let go.",
                round1(-change),
                RESOURCES[r],
                round1(income)
            ));
        }
    }
    why
}

fn facts(org: &Org) -> OrgFacts {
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

/// One combination of what is not known.
struct Case {
    them: Side,
    player: Side,
    their_distrust: f64,
    players_distrust: f64,
    /// How well it agrees with what they answered: 1 for those that agree best.
    weight: f64,
}

/// What the scores say of a deal in one case.
struct Outcome {
    theirs: f64,
    players: f64,
    /// `None`: they lose.
    part: Option<f64>,
    least: f64,
}

impl Case {
    /// `come`: what they get of each resource, below 0 for what they give.
    fn outcome(&self, come: &[f64; COUNT], orgs: &[OrgFacts], their_orgs: &[OrgFacts]) -> Outcome {
        let go = come.map(|x| -x);
        let worth =
            |side: &Side, orgs: &[OrgFacts]| orgs.iter().map(|org| side.org(org)).sum::<f64>();
        let both = |side: &Side| (worth(side, orgs), worth(side, their_orgs));
        let (come_in, go_out) = both(&self.them);
        let theirs = self.them.score(come, come_in, go_out, self.their_distrust);
        let (go_out, come_in) = both(&self.player);
        let players = self
            .player
            .score(&go, come_in, go_out, self.players_distrust);
        Outcome {
            theirs,
            players,
            part: their_part(theirs, players),
            least: least_part(self.their_distrust),
        }
    }
}

impl Outcome {
    fn accepts(&self) -> bool {
        self.part.is_some_and(|part| part >= self.least)
    }
}

/// Both sides, as far as the player can see them.
struct Market<'a> {
    s: &'a Snapshot,
    them: &'a Faction,
    /// `None`: hidden.
    their_stock: [Option<f64>; COUNT],
    /// Their stock is hidden elsewhere.
    from_the_window: [bool; COUNT],
    /// Of the window's list: see `Window::is_capped`.
    is_capped: Option<bool>,
    their_income: [Option<f64>; COUNT],
    stock: [f64; COUNT],
    income: [f64; COUNT],
    /// The first is the middle one.
    cases: Vec<Case>,
    assumed: Vec<String>,
    /// If it is open with them.
    window: Option<Window<'a>>,
    seen: &'a Sightings,
    /// What the answers of the window say.
    learned: Option<String>,
    /// The answers that settle a deal now.
    said_now: Vec<&'a Answer>,
}

/// What a rival uses a day: low, middle and high, the middle first.
///
/// The game counts what is spent, what comes in once (Spoils and the like) and the costs in the
/// income. Over 1.5 years a faction spends about what it earns, so the income is the measure.
/// Money comes in by one-off gains too, and those count twice, as a gain and when they are
/// spent.
///
/// The middle ones agree with 61 of 63 answers of real windows with one faction, on three days in
/// two months (`docs/decisions.md`). They were fitted to these, so they are no proof. Settings
/// that fit as well have Money at 3.4 to 4.3 times the income, Influence at 1.1 to 1.6 and Boost
/// at 1.5 to 2.4.
fn use_a_day(r: usize, income: Option<f64>) -> [f64; 3] {
    let a_day = income.map(|income| income / DAYS_PER_MONTH);
    match r {
        MONEY => match a_day.filter(|income| *income > 0.0) {
            Some(income) => [4.25 * income, 2.0 * income, 7.0 * income],
            None => [8.0, 2.5, 15.0].map(|x| x * SPARE_A_DAY[r]),
        },
        INFLUENCE | OPERATIONS | BOOST => match a_day.filter(|income| *income > 0.0) {
            Some(income) if r == BOOST => [2.3, 1.0, 4.0].map(|x| x * income),
            Some(income) if r == INFLUENCE => [1.45, 0.7, 2.5].map(|x| x * income),
            Some(income) => [1.5, 0.75, 2.5].map(|x| x * income),
            None => [1.5, 0.3, 3.5].map(|x| x * SPARE_A_DAY[r]),
        },
        _ => {
            let costs = a_day.map_or(0.0, |income| (-income).max(0.0));
            [0.4, 0.0, 1.5].map(|x| costs + x * SPARE_A_DAY[r])
        }
    }
}

/// What the player used a day, by their own ledger: the middle first. The game counts more than the
/// ledger has, such as the costs in the income, and the middle one fits the answers of real windows
/// better than the ledger alone.
fn own_use(s: &Snapshot, payments: &[Payment], income: &[f64; COUNT]) -> [[f64; COUNT]; 3] {
    let age = |p: &Payment| (s.game_date - p.date).num_days() as f64;
    let recent: Vec<&Payment> = payments
        .iter()
        .filter(|p| (0.0..=WINDOW_DAYS).contains(&age(p)))
        .collect();
    // The ledger can begin later than the window.
    let days = recent.iter().map(|p| age(p)).fold(30.0, f64::max);
    [(1.3, 0.5), (1.0, 0.0), (1.6, 1.0)].map(|(more, of_income)| {
        std::array::from_fn(|r| {
            let rows = recent.iter().filter(|p| p.resource == RESOURCES[r]);
            let moved: f64 = rows.map(|p| p.amount.abs()).sum();
            let income = income[r] / DAYS_PER_MONTH;
            more * moved / days + (-income).max(0.0) + of_income * income.abs()
        })
    })
}

/// What the player cannot see of either side, or only in part: the same at each moment.
struct Hidden {
    theirs: Wants,
    mine: Wants,
    own_use: [[f64; COUNT]; 3],
    boost: f64,
}

impl Hidden {
    /// Each combination at one moment, for each stock that they can have. At another moment it has
    /// the same place among those of one stock.
    fn cases(&self, at: &Standing) -> Vec<Case> {
        let stocks = at.their_stocks();
        let cases = stocks.iter().map(|stock| self.cases_with(at, stock));
        cases.flatten().collect()
    }

    fn cases_with(&self, at: &Standing, their_stock: &[Option<f64>; COUNT]) -> Vec<Case> {
        let distance = self.theirs.distance(&self.mine);
        let wars = match (at.has("Truce"), at.has("NAP")) {
            (true, _) => [0.0; 3],
            (_, true) => [0.0, 0.0, 0.3],
            _ => [0.3, 0.0, 1.0],
        };
        let sides = [
            (Strongest::Neither, Strongest::Neither),
            (Strongest::Itself, Strongest::TheOther),
            (Strongest::TheOther, Strongest::Itself),
        ];
        let distrusts: Vec<(f64, f64)> = wars
            .iter()
            .zip(sides)
            .map(|(war, (they, we))| (distrust(distance, *war, they), distrust(distance, *war, we)))
            .collect();
        let their_income = in_order(&at.their_income);
        let own = |of: &BTreeMap<String, f64>| in_order(of).map(|x| x.unwrap_or(0.0));
        let (stock, income) = (own(&at.stock), own(&at.income));
        let grows = |r: &usize| their_income[*r];
        // `basicSpaceResources`.
        let space = WATER..=FISSILES;
        let boost_twice: &[bool] = if space.clone().any(|r| grows(&r).is_some_and(|x| x < 0.0)) {
            &[false]
        } else if space.clone().all(|r| grows(&r).is_some()) {
            &[true]
        } else {
            &[false, true]
        };
        let own_twice = space.clone().all(|r| income[r] >= 0.0);
        let uses: [[f64; 3]; COUNT] = std::array::from_fn(|r| use_a_day(r, their_income[r]));
        let known_stock = their_stock.map(|x| x.unwrap_or(f64::NAN));
        let mut cases = Vec::new();
        for money in 0..3 {
            for rest in 0..3 {
                let a_day = std::array::from_fn(|r| uses[r][if r == MONEY { money } else { rest }]);
                for appetite in &self.theirs.sets {
                    for twice in boost_twice {
                        let them = Side::new(known_stock, a_day, *appetite, self.boost, *twice);
                        let own_use = self.own_use[rest];
                        let wants = self.mine.sets[0];
                        let player = Side::new(stock, own_use, wants, self.boost, own_twice);
                        for (operations, is_searching) in SEARCHES {
                            let now = |side: &Side| {
                                let side = side.clone().with_operations(operations);
                                side.searching(is_searching)
                            };
                            for (their_distrust, players_distrust) in &distrusts {
                                cases.push(Case {
                                    them: now(&them),
                                    player: now(&player),
                                    their_distrust: *their_distrust,
                                    players_distrust: *players_distrust,
                                    weight: 1.0,
                                });
                            }
                        }
                    }
                }
            }
        }
        cases
    }
}

/// Why a deal is refused whatever it is worth.
struct Barriers {
    /// Other amounts of the same resources can be possible.
    amounts: Vec<String>,
    /// These stay at any price.
    rules: Vec<String>,
}

impl Barriers {
    fn is_empty(&self) -> bool {
        self.amounts.is_empty() && self.rules.is_empty()
    }

    fn texts(self) -> Vec<String> {
        [self.amounts, self.rules].concat()
    }
}

/// Sites on Mars that are known to be taken.
fn bases_on_mars(s: &Snapshot) -> usize {
    let mars = s
        .space_bodies
        .iter()
        .flatten()
        .find(|body| body.name == "Mars");
    mars.map_or(0, |mars| {
        let taken = mars
            .sites
            .iter()
            .filter(|site| is_free(site) == Some(false));
        taken.count()
    })
}

impl<'a> Market<'a> {
    fn new(
        s: &'a Snapshot,
        them: &'a Faction,
        templates: &Path,
        payments: &[Payment],
        open: Option<&'a Trade>,
        seen: &'a Sightings,
        answers: &'a [Answer],
    ) -> Result<Self, String> {
        let standing = Standing::of(s, them, open);
        let standing = standing.ok_or("The player's own faction is not in the snapshot.")?;
        let me = player(s);
        let me = me.ok_or("The player's own faction is not in the snapshot.")?;
        let window = open.and_then(Window::of);
        let known = RESOURCES.map(amounts(them, Of::Stock));
        let their_stock = in_order(&standing.their_stock);
        let their_income = in_order(&standing.their_income);
        if their_stock.iter().all(Option::is_none) {
            return Err(format!(
                "The stocks of {} are hidden, and every price depends on them. They need more intel, \
                 or the open trade window tells what they accept.",
                them.name
            ));
        }
        let from_the_window: [bool; COUNT] =
            std::array::from_fn(|r| known[r].is_none() && their_stock[r].is_some());
        let is_capped = window.and_then(|window| {
            let known = known.iter().zip(RESOURCES);
            let known = known.filter_map(|(x, name)| Some((name.to_string(), (*x)?)));
            window.is_capped(&known.collect())
        });
        let own = |of: &BTreeMap<String, f64>| in_order(of).map(|x| x.unwrap_or(0.0));
        let (stock, income) = (own(&standing.stock), own(&standing.income));

        let files = Files::read(templates)?;
        let hidden = Hidden {
            theirs: files.of(&them.name)?,
            mine: files.of(&me.name)?,
            own_use: own_use(s, payments, &income),
            boost: if bases_on_mars(s) > BASES_ON_MARS {
                LATE_BOOST
            } else {
                BASE[BOOST]
            },
        };
        let bases = bases_on_mars(s);
        let mut cases = hidden.cases(&standing);
        let tried = cases.len();
        let learned = learn(
            &mut cases,
            &hidden,
            &standing,
            them.id,
            s.game_date,
            answers,
        );
        let said_now = of_now(answers, &standing, them.id, s.game_date);
        let distrusts: Vec<f64> = cases.iter().map(|case| case.their_distrust).collect();

        let mut assumed = vec![
            format!(
                "Hidden, so {} combinations of low, middle and high were tried: what they spend and gain once \
                 (for Money 2 to 7 times their income, for the rest about 1 to 4), their distrust ({} to {}), and which \
                 of their sets of wants applies. Operations (up to twice) and an org's Investigation (5 times) and Espionage (4 times) can count \
                 for more at times.",
                tried,
                round2(distrusts.iter().copied().fold(f64::MAX, f64::min)),
                round2(distrusts.iter().copied().fold(0.0, f64::max)),
            ),
            "Worth is in the game's own points, about 6 for 1 Influence at an average need."
                .to_string(),
            "The middle was fitted to real offers of one faction, The Initiative. Others can differ more."
            .to_string(),
        "Your side of the count is a guess too: your own wants are those of your faction in the game's \
             files, and your spending is from the part of your ledger that is known."
                .to_string(),
        ];
        let hidden: Vec<&str> = (0..COUNT)
            .filter(|r| their_stock[*r].is_none() && is_shown(s, *r))
            .map(|r| RESOURCES[r])
            .collect();
        if from_the_window.contains(&true) {
            assumed.push(
                match is_capped {
                    Some(true) => {
                        "Stocks that are hidden elsewhere are worked out from the open window, which shows the most \
                         that they give: 40%, or less of the rarest things and of Boost."
                    }
                    Some(false) => "Stocks that are hidden elsewhere are from the open window.",
                    None => {
                        "Stocks that are hidden elsewhere are from the open window. Its numbers can be the most that \
                         they give (40%) or, if it was only just opened, the whole stock: both were tried. One \
                         resource of theirs on the table tells which."
                    }
                }
                .to_string(),
            );
        }
        if !hidden.is_empty() {
            assumed.push(format!(
                "Their stock of {} is hidden: it gets no price here, and what an org brings of it counts at \
                 the usual need.",
                hidden.join(", ")
            ));
        }
        let without: Vec<&str> = [MONEY, INFLUENCE, OPERATIONS, BOOST]
            .into_iter()
            .filter(|r| their_income[*r].is_none())
            .map(|r| RESOURCES[r])
            .collect();
        if !without.is_empty() {
            assumed.push(format!(
                "Their income of {} is not known, so a usual one stands in for it.",
                without.join(", ")
            ));
        }
        if (10..=BASES_ON_MARS).contains(&bases) {
            assumed.push(format!(
                "You know of {bases} bases on Mars. Above {BASES_ON_MARS}, Boost counts for a sixth."
            ));
        }
        Ok(Self {
            s,
            them,
            their_stock,
            their_income,
            stock,
            income,
            from_the_window,
            is_capped,
            cases,
            assumed,
            window,
            seen,
            learned,
            said_now,
        })
    }

    fn outcome(&self, case: &Case, deal: &Deal) -> Outcome {
        let come: [f64; COUNT] = std::array::from_fn(|r| deal.give[r] - deal.get[r]);
        let orgs: Vec<OrgFacts> = deal.orgs.iter().map(|org| facts(org)).collect();
        let their_orgs = deal.their_orgs.iter().filter_map(TheirOrg::facts);
        case.outcome(&come, &orgs, &their_orgs.collect::<Vec<_>>())
    }

    /// The answer for a deal with something whose stock is hidden: the price depends on it.
    fn not_priced(&self, deal: &Deal) -> Option<Value> {
        let hidden: Vec<&str> = (0..COUNT)
            .filter(|r| self.their_stock[*r].is_none())
            .filter(|r| deal.give[*r] > 0.0 || deal.get[*r] > 0.0)
            .map(|r| RESOURCES[r])
            .collect();
        (!hidden.is_empty()).then(|| {
            json!({
                "estimate": format!("not known: their stock of {} is hidden", hidden.join(", ")),
                "try": "Leave it out here, or put the deal on the table: the window tells if they agree.",
            })
        })
    }

    /// One Fissiles was refused for 3 Influence and taken for 4, and a month before taken for 3.
    /// The middle case agrees with all three, but four in five of the others refuse it at 4 too.
    fn least_certain(&self, deal: &Deal, answer: &Value) -> Option<&'static str> {
        let is_small = |r: usize, x: f64| BASE[r] >= RARE && r != BOOST && x > 0.0 && x <= 2.0;
        let asks = answer.get("ask_for_one_of").and_then(Value::as_array);
        let asked = asks.into_iter().flatten().any(|ask| {
            let r = ask["resource"].as_str().and_then(resource);
            let likely = ask["likely"].as_f64();
            r.zip(likely).is_some_and(|(r, x)| is_small(r, x.max(1.0)))
        });
        let is_there = (0..COUNT).any(|r| is_small(r, deal.get[r]) || is_small(r, deal.give[r]));
        (asked || is_there).then_some(
            "Amounts of 1 or 2 of a rare resource (NobleMetals, Fissiles) are least certain: one step decides, \
             and how much they use of it is hidden. Try it in the window.",
        )
    }

    /// In which part of the cases they accept. What they said today counts for more than any.
    fn accepted(&self, deal: &Deal) -> f64 {
        if let Some(said) = self.said(deal) {
            return if said.accepts { 1.0 } else { 0.0 };
        }
        self.part_of_cases(|_, case| self.outcome(case, deal).accepts())
    }

    /// By weight.
    fn part_of_cases(&self, is_so: impl Fn(usize, &Case) -> bool) -> f64 {
        let (mut yes, mut all) = (0.0, 0.0);
        for (i, case) in self.cases.iter().enumerate() {
            all += case.weight;
            if is_so(i, case) {
                yes += case.weight;
            }
        }
        yes / all
    }

    fn is_likely(&self, deal: &Deal) -> bool {
        self.accepted(deal) >= LIKELY
    }

    fn middle(&self, deal: &Deal) -> Outcome {
        self.outcome(&self.cases[0], deal)
    }

    fn middle_accepts(&self, deal: &Deal) -> bool {
        match self.said(deal) {
            Some(said) => said.accepts,
            None => self.middle(deal).accepts(),
        }
    }

    /// The most of a stock that they offer, in whole numbers as the window has them.
    fn limit(&self, r: usize) -> f64 {
        // A stock that is worked out from this very limit must not fall below it.
        let by_rule = |stock: f64| (stock * most_of_a_stock(r) + 1e-6).floor();
        let rule = self.their_stock[r].map_or(0.0, by_rule);
        match self.window_limit(r) {
            // This can be the whole stock.
            Some(shown) if self.is_capped.is_none() => shown.min(rule),
            Some(limit) => limit,
            None => rule,
        }
    }

    /// The same as the window shows it.
    fn window_limit(&self, r: usize) -> Option<f64> {
        let window = self.window.filter(|_| is_shown(self.s, r))?;
        // If it can be either, they give no more than this in any case.
        let listed = || window.shown(r).filter(|_| self.is_capped != Some(false));
        window.row_limit(r).or_else(listed)
    }

    fn is_too_much(&self, deal: &Deal, r: usize) -> bool {
        deal.get[r] > self.limit(r)
    }

    /// Middle, and lowest to highest.
    fn range(&self, value: impl Fn(&Case) -> f64) -> String {
        let all: Vec<f64> = self.cases.iter().map(value).collect();
        let low = all.iter().copied().fold(f64::MAX, f64::min);
        let high = all.iter().copied().fold(f64::MIN, f64::max);
        format!("{} ({} to {})", round1(all[0]), round1(low), round1(high))
    }

    /// Why the game refuses a deal whatever it is worth.
    fn barriers(&self, deal: &Deal) -> Barriers {
        Barriers {
            amounts: self.above_a_stock(deal),
            rules: self.against_a_rule(deal),
        }
    }

    fn above_a_stock(&self, deal: &Deal) -> Vec<String> {
        let mut why = Vec::new();
        for r in 0..COUNT {
            if deal.give[r] > self.stock[r] {
                why.push(format!(
                    "You have only {} {}.",
                    round1(self.stock[r]),
                    RESOURCES[r]
                ));
            }
            if self.is_too_much(deal, r) {
                why.push(match self.their_stock[r] {
                    _ if self.window_limit(r).is_some() => format!(
                        "They give at most {} {}, by the open window.",
                        self.limit(r),
                        RESOURCES[r]
                    ),
                    Some(stock) => format!(
                        "They give at most {} {}: {}% of their {}{}.",
                        self.limit(r),
                        RESOURCES[r],
                        round1(100.0 * most_of_a_stock(r)),
                        round1(stock),
                        if r == BOOST {
                            ", and it can be less"
                        } else {
                            ""
                        }
                    ),
                    None => format!("Their stock of {} is hidden.", RESOURCES[r]),
                });
            }
        }
        why
    }

    fn against_a_rule(&self, deal: &Deal) -> Vec<String> {
        let mut why = Vec::new();
        if deal.their_orgs.len() > deal.orgs.len() + MOST_ORGS_MORE {
            why.push(format!(
                "They give at most {MOST_ORGS_MORE} orgs more than they get."
            ));
        }
        if let Some(window) = &self.window {
            let theirs = deal.their_orgs.iter().filter_map(|org| org.seen);
            let theirs = theirs.filter(|seen| window.lists(seen.org.id) == Some(false));
            why.extend(theirs.map(|seen| {
                format!(
                    "{} is not on offer now: the open window does not list it.",
                    seen.org.name
                )
            }));
            let own = deal.orgs.iter().filter(|org| org.place != OrgPlace::Market);
            let own = own.filter(|org| window.lists_own(org.id) == Some(false));
            why.extend(own.map(|org| {
                format!(
                    "{} cannot go to them now: the open window does not list it.",
                    org.name
                )
            }));
        }
        let come: Vec<OrgFacts> = deal.orgs.iter().map(|org| facts(org)).collect();
        let go: Vec<OrgFacts> = deal.their_orgs.iter().filter_map(TheirOrg::facts).collect();
        let control = self.them.mission_control_used;
        let control = control.zip(self.them.mission_control_capacity);
        why.extend(cannot_let_go(&come, &go, &self.their_income, control));
        let market = deal.orgs.iter().filter(|org| org.place == OrgPlace::Market);
        why.extend(market.map(|org| format!("{} is on your market: buy it first.", org.name)));
        why
    }

    fn judge(&self, deal: &Deal) -> Value {
        let barriers = self.barriers(deal);
        let is_possible = barriers.is_empty();
        let price_can_help = barriers.rules.is_empty();
        let not_known = deal.not_known();
        let middle = self.middle(deal);
        let accepted = self.accepted(deal);
        // What is refused by a rule stays refused.
        let said = self.said(deal).filter(|_| is_possible);
        let mut why = barriers.texts();
        match middle.part {
            _ if not_known.is_some() => {}
            // The count can say the opposite.
            _ if said.is_some() => {}
            None => why.push("They lose by their own count.".to_string()),
            Some(part) => {
                let wants = self.range(|case| 100.0 * least_part(case.their_distrust));
                why.push(match part >= 1.0 {
                    true if !is_possible => "You lose by the game's count.".to_string(),
                    true => "You lose by the game's count, and then they always agree.".to_string(),
                    false => format!(
                        "They get {:.0}% of what both gain, and want at least this percentage: {wants}.",
                        100.0 * part
                    ),
                });
            }
        }
        if !deal.orgs.is_empty() || !deal.their_orgs.is_empty() {
            why.push(
                "Orgs and resources are counted apart, and the kind in which a side loses counts \
                 three times: set orgs against orgs."
                    .to_string(),
            );
        }
        let estimate = if !is_possible {
            "refused"
        } else if let Some(why) = &not_known {
            why
        } else if accepted >= LIKELY {
            "likely accepted"
        } else if accepted <= 1.0 - LIKELY && !self.middle_accepts(deal) {
            "likely refused"
        } else {
            "borderline"
        };
        let mut answer = json!({
            "estimate": estimate,
            "why": why,
            "worth_to_them": self.worth_to_them(deal),
        });
        if not_known.is_none() {
            if let Some(said) = said {
                answer["window_said"] = json!(format!(
                    "Today they {} in the window: {}. The estimate goes by that.",
                    if said.accepts { "accepted" } else { "refused" },
                    in_words(said)
                ));
            } else if is_possible {
                answer["accepted_in"] = json!(match self.learned {
                    None => format!(
                        "{:.0} of {} combinations",
                        accepted * self.cases.len() as f64,
                        self.cases.len()
                    ),
                    Some(_) => format!(
                        "{:.0}% of the combinations, by how well each fits what they answered",
                        100.0 * accepted
                    ),
                });
            }
            if price_can_help {
                let (name, changes) = match self.is_likely(deal) && is_possible {
                    true => self.room(deal),
                    false => self.changes(deal),
                };
                answer[name] = json!(changes);
            }
            if is_possible && estimate != "likely accepted" {
                answer["try"] = json!(match estimate {
                    "borderline" => TRY_BORDERLINE,
                    _ => TRY_REFUSED,
                });
            }
        } else {
            answer["not_known"] = json!(
                "The numbers here are without it. Put the deal on the table: the window tells if they agree."
            );
        }
        answer
    }

    fn worth_to_them(&self, deal: &Deal) -> Vec<String> {
        let mut items = Vec::new();
        for r in 0..COUNT {
            let net = deal.give[r] - deal.get[r];
            if net != 0.0 {
                let worth = self.range(|case| {
                    let value = case.them.value(r, net, 0.0);
                    if value < 0.0 {
                        value * case.their_distrust
                    } else {
                        value
                    }
                });
                let what = if net > 0.0 { "they get" } else { "they give" };
                items.push(format!(
                    "{what} {} {}: {worth}",
                    round1(net.abs()),
                    RESOURCES[r]
                ));
            }
        }
        for org in &deal.orgs {
            let worth = self.range(|case| case.them.org(&facts(org)));
            let project = match &org.project {
                Some(project) if !self.has_done(project) => ", more if its project is new to them",
                _ => "",
            };
            items.push(format!("they get {}: {worth}{project}", org.name));
        }
        for org in &deal.their_orgs {
            if let Some((seen, facts)) = org.seen.zip(org.facts()) {
                let worth =
                    self.range(|case| -case.them.org(&facts) * case.their_distrust * OWN_ORG);
                let seen = seen_text(self.s, seen, self.window.as_ref());
                items.push(format!("they give {}: {worth}; {seen}", org.name));
            }
        }
        items
    }

    fn has_done(&self, project: &str) -> bool {
        let done = self.them.completed_projects.iter().flatten();
        done.into_iter().any(|done| done == project)
    }

    /// The least whole amount of `r` that must come on top, first so that they likely agree, and
    /// so that they agree in the middle case.
    fn least_more(&self, deal: &Deal, r: usize) -> Option<(f64, f64)> {
        let most = (self.stock[r] - deal.give[r]).floor();
        // Without their stock there is no price.
        self.their_stock[r]?;
        // What they give of it as well would only be taken off again.
        if deal.get[r] > 0.0 || most < 1.0 {
            return None;
        }
        let with = |more: f64| {
            let mut deal = deal.clone();
            deal.give[r] += more;
            deal
        };
        let likely = least(most, |x| self.is_likely(&with(x)))?;
        let middle = least(likely, |x| self.middle_accepts(&with(x))).unwrap_or(likely);
        Some((likely, middle))
    }

    /// The most of `r` that they likely give, and the most in the middle case and in the best.
    fn most_of(&self, deal: &Deal, r: usize) -> [f64; 3] {
        let limit = if deal.give[r] > 0.0 {
            0.0
        } else {
            self.limit(r)
        };
        let with = |x: f64| {
            let mut deal = deal.clone();
            deal.get[r] = x;
            deal
        };
        let most = |ok: &dyn Fn(&Deal) -> bool| {
            // The first amount that is too much.
            match least(limit, |x| !ok(&with(x))) {
                Some(too_much) => too_much - 1.0,
                None => limit,
            }
        };
        [
            most(&|deal| self.is_likely(deal)),
            most(&|deal| self.middle_accepts(deal)),
            most(&|deal| self.accepted(deal) > 0.0),
        ]
    }

    /// The part of what the player has, with three months of income, that an amount is.
    fn weight(&self, r: usize, amount: f64) -> f64 {
        amount / (self.stock[r] + 3.0 * self.income[r].max(0.0)).max(0.001)
    }

    /// The smallest changes that make it likely.
    fn changes(&self, deal: &Deal) -> (&'static str, Vec<String>) {
        const NAME: &str = "to_make_it_likely";
        let mut deal = deal.clone();
        let mut changes = Vec::new();
        for r in 0..COUNT {
            if self.is_too_much(&deal, r) {
                deal.get[r] = self.limit(r);
                changes.push(format!("take {} {} or less", self.limit(r), RESOURCES[r]));
            }
        }
        for r in 0..COUNT {
            if deal.give[r] > self.stock[r] {
                deal.give[r] = self.stock[r].floor().max(0.0);
                // The smallest that is still enough, not all that the player has.
                let with = |x: f64| {
                    let mut deal = deal.clone();
                    deal.give[r] = x;
                    deal
                };
                let enough = least(deal.give[r], |x| self.is_likely(&with(x)));
                deal.give[r] = enough.unwrap_or(deal.give[r]);
                changes.push(match deal.give[r] > 0.0 {
                    true => format!("give only {} {}", deal.give[r], RESOURCES[r]),
                    false => format!("leave out {}", RESOURCES[r]),
                });
            }
        }
        let first = changes.join(", and ");
        let and = |change: String| match first.is_empty() {
            true => change,
            false => format!("{first}, and {change}"),
        };
        if !first.is_empty() && self.is_likely(&deal) {
            return (NAME, vec![first]);
        }
        let mut more: Vec<(bool, f64, String)> = (0..COUNT)
            .filter_map(|r| {
                let (likely, _) = self.least_more(&deal, r)?;
                let warnings = self.warnings_of_more(&deal, r, likely);
                let mut text = format!("give {likely} {} more", RESOURCES[r]);
                if !warnings.is_empty() {
                    text = format!("{text} (but: {})", texts(&warnings).join(" "));
                }
                Some((cannot_spare(&warnings), self.weight(r, likely), text))
            })
            .collect();
        more.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        more.truncate(2);
        let (warned, good): (Vec<_>, Vec<_>) = more.into_iter().partition(|(warned, ..)| *warned);
        let mut all: Vec<String> = good.into_iter().map(|(.., text)| and(text)).collect();
        for r in (0..COUNT).filter(|r| deal.get[*r] > 0.0) {
            let [likely, ..] = self.most_of(&deal, r);
            if likely >= 1.0 && likely < deal.get[r] {
                all.push(and(format!("take only {likely} {}", RESOURCES[r])));
            }
        }
        all.extend(warned.into_iter().map(|(.., text)| and(text)));
        if all.is_empty() {
            all.push("No single change of a resource is enough: ask for less.".to_string());
        }
        (NAME, all)
    }

    /// What the player could keep or ask for on top, and it would still be likely.
    fn room(&self, deal: &Deal) -> (&'static str, Vec<String>) {
        let mut room = Vec::new();
        for r in (0..COUNT).filter(|r| deal.give[*r] > 1.0) {
            let with = |x: f64| {
                let mut deal = deal.clone();
                deal.give[r] = x;
                deal
            };
            let least = least(deal.give[r].floor(), |x| self.is_likely(&with(x)));
            if let Some(least) = least.filter(|least| *least < deal.give[r]) {
                room.push(format!("give only {least} {}", RESOURCES[r]));
            }
        }
        for r in (0..COUNT).filter(|r| deal.get[*r] > 0.0) {
            let [likely, ..] = self.most_of(deal, r);
            if likely > deal.get[r] {
                room.push(format!("ask for {likely} {}", RESOURCES[r]));
            }
        }
        if room.is_empty() {
            room.push("Nothing: they give no more of it, or a smaller price is not likely.".into());
        }
        ("still_likely_if_you_change_one", room)
    }

    fn what_to_pay(&self, deal: &Deal) -> Value {
        let barriers = self.barriers(deal);
        if !barriers.is_empty() {
            return json!({ "estimate": "refused", "why": barriers.texts() });
        }
        if let Some(why) = deal.not_known() {
            return json!({
                "estimate": why,
                "try": "Offer an org of yours that they rate highly (call this tool with only `faction`), \
                    since resources count at a third against an org.",
            });
        }
        let mut ways: Vec<(bool, f64, Value)> = (0..COUNT)
            .filter_map(|r| {
                let (likely, middle) = self.least_more(deal, r)?;
                let mut way = json!({
                    "give": format!("{likely} {}", RESOURCES[r]),
                    "perhaps_enough": format!("{middle} {}", RESOURCES[r]),
                    "you_have": rounded(round1(self.stock[r])),
                });
                let warnings = self.warnings_of_more(deal, r, likely);
                if !warnings.is_empty() {
                    way["warnings"] = json!(texts(&warnings));
                }
                Some((cannot_spare(&warnings), self.weight(r, likely), way))
            })
            .collect();
        ways.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let ways: Vec<Value> = ways.into_iter().take(3).map(|(.., way)| way).collect();
        let mut answer = json!({
            "pay_with": ways,
            "order": "Cheapest first, by the part of your stock and three months of income. Last: what you lose each month and have little of.",
            "worth_to_them": self.worth_to_them(deal),
        });
        if ways.is_empty() {
            answer["pay_with"] = json!("No single resource of yours is enough. Ask for less.");
        }
        if let [org] = &deal.their_orgs[..]
            && let Some(seen) = org.seen.filter(|_| deal.has_no_resources())
        {
            answer["or_give_one_org"] = self.orgs_for(seen);
        }
        answer
    }

    fn what_to_ask(&self, deal: &Deal) -> Value {
        let barriers = self.barriers(deal);
        if !barriers.is_empty() {
            return json!({ "estimate": "refused", "why": barriers.texts() });
        }
        let mut asks: Vec<(f64, Value)> = (0..COUNT)
            .filter_map(|r| {
                let most = self.most_of(deal, r);
                (most[2] >= 1.0).then(|| (most[1] * BASE[r], self.ask(r, most)))
            })
            .collect();
        asks.sort_by(|a, b| b.0.total_cmp(&a.0));
        let asks: Vec<Value> = asks.into_iter().map(|(_, ask)| ask).collect();
        let mut answer = json!({
            "ask_for_one_of": asks,
            "worth_to_them": self.worth_to_them(deal),
        });
        if let [org] = deal.orgs[..]
            && deal.has_no_resources()
        {
            let theirs = self.theirs_for(org);
            if !theirs.is_empty() {
                answer["or_for_one_org"] = json!(theirs);
            }
        }
        answer
    }

    fn ask(&self, r: usize, [likely, middle, best]: [f64; 3]) -> Value {
        let mut ask = json!({
            "resource": RESOURCES[r],
            "likely": rounded(likely),
            "middle": rounded(middle),
            "at_best": rounded(best),
        });
        if best >= self.limit(r) {
            ask["they_give_at_most"] = match r {
                // `GetMaximumTradeQuantity` has a second limit for it, by gains that are hidden.
                _ if self.is_capped.is_none() && self.from_the_window[r] => {
                    json!(format!("{}, can be less", self.limit(r)))
                }
                BOOST if self.window_limit(r).is_none() => {
                    json!(format!("{}, can be less", self.limit(r)))
                }
                _ => rounded(self.limit(r)),
            };
        }
        ask
    }

    fn overview(&self) -> Value {
        let them = &self.cases[0].them;
        let known: Vec<usize> = (0..COUNT)
            .filter(|r| self.their_stock[*r].is_some())
            .collect();
        let list = |fits: &dyn Fn(f64) -> bool, order: f64| -> Vec<String> {
            let mut found: Vec<(f64, usize)> = known
                .iter()
                .filter(|r| self.their_stock[**r] != Some(0.0))
                .map(|r| (them.need(*r, 0.0), *r))
                .filter(|(need, _)| fits(*need))
                .collect();
            found.sort_by(|a, b| (order * a.0).total_cmp(&(order * b.0)));
            let text = |(_, r): (f64, usize)| {
                let stock = round1(self.their_stock[r].unwrap_or(0.0));
                let need = self.range(|case| case.them.need(r, 0.0));
                format!("{}: has {stock}, pays {need} times the usual", RESOURCES[r])
            };
            found.into_iter().map(text).collect()
        };
        let none: Vec<&str> = known
            .iter()
            .filter(|r| self.their_stock[**r] == Some(0.0))
            .map(|r| RESOURCES[*r])
            .collect();
        let mut answer = json!({
            "short_of": list(&|need| need >= 1.15, -1.0),
            "plenty_of": list(&|need| need <= 0.87, 1.0),
            "good_exchanges": self.exchanges(),
            "orgs": self.orgs(),
            "their_orgs": self.their_orgs(),
        });
        if !none.is_empty() {
            answer["has_none_of"] = json!(format!(
                "{}: by a quirk of the formula they pay almost nothing for these.",
                none.join(", ")
            ));
        }
        answer
    }

    /// For each resource of theirs the payment that gets the most, in small amounts.
    fn exchanges(&self) -> Vec<Value> {
        const SMALL: [f64; 9] = [1.0, 2.0, 3.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0];
        let mut found = Vec::new();
        for r in (0..COUNT).filter(|r| self.limit(*r) >= 1.0) {
            let mut best: Option<(f64, usize, f64)> = None;
            for g in (0..COUNT).filter(|g| *g != r && self.may_offer(*g)) {
                for amount in SMALL.into_iter().filter(|x| *x <= self.stock[g] / 8.0) {
                    let mut deal = Deal::default();
                    deal.give[g] = amount;
                    let most = {
                        let with = |x: f64| {
                            let mut deal = deal.clone();
                            deal.get[r] = x;
                            deal
                        };
                        let limit = self.limit(r);
                        least(limit, |x| !self.middle_accepts(&with(x))).map_or(limit, |x| x - 1.0)
                    };
                    let times = most * BASE[r] / (amount * BASE[g]);
                    if most >= 1.0 && best.is_none_or(|(most, ..)| times > most) {
                        best = Some((times, g, amount));
                    }
                }
            }
            if let Some((times, g, amount)) = best {
                let mut deal = Deal::default();
                deal.give[g] = amount;
                let mut exchange = self.ask(r, self.most_of(&deal, r));
                exchange["give"] = json!(format!("{amount} {}", RESOURCES[g]));
                exchange["times_the_base_price"] = json!(round1(times));
                found.push((times, exchange));
            }
        }
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        found
            .into_iter()
            .take(5)
            .map(|(_, exchange)| exchange)
            .collect()
    }

    /// Orgs of the market whose price is far below what they are worth to them, and what the
    /// player's own are worth.
    fn orgs(&self) -> Value {
        let all = self.s.orgs.as_deref().unwrap_or_default();
        let worth = |side: &Side, org: &Org| side.org(&facts(org));
        let Case { them, player, .. } = &self.cases[0];
        let is_on_market = |org: &&Org| org.place == OrgPlace::Market;
        let mut market: Vec<(f64, String)> = all
            .iter()
            .filter(is_on_market)
            .filter_map(|org| {
                let cost = org.cost.as_ref()?;
                let points = |(name, x): (&String, &f64)| Some(0.6 * BASE[resource(name)?] * x);
                let points: f64 = cost.iter().filter_map(points).sum();
                let price: Vec<String> = cost
                    .iter()
                    .map(|(name, x)| format!("{} {name}", round1(*x)))
                    .collect();
                let times = worth(them, org) / points.max(1.0);
                let text = format!(
                    "{} ({}): {} to them, about {:.1} times its price",
                    org.name,
                    price.join(", "),
                    self.range(|case| worth(&case.them, org)),
                    times
                );
                (times >= FAR_ABOVE_THE_PRICE).then_some((times, text))
            })
            .collect();
        market.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut own: Vec<(bool, f64, &str, String)> = all
            .iter()
            .filter(|org| !is_on_market(org))
            .map(|org| {
                let (theirs, yours) = (worth(them, org), worth(player, org));
                let holder = org.councilor.as_ref().map_or("pool", |c| c.name.as_str());
                let lost: Vec<String> = self
                    .income_lost(&[org])
                    .into_iter()
                    .map(|(name, x, _)| format!("{} {name}", round1(x)))
                    .collect();
                let mut text = format!(
                    "{} ({holder}): {} to them, {} to you",
                    org.name,
                    self.range(|case| worth(&case.them, org)),
                    self.range(|case| worth(&case.player, org)),
                );
                if !lost.is_empty() {
                    text += &format!("; you lose {} a month", lost.join(", "));
                }
                let capacity = capacity_lost(&[org]);
                if capacity > 0.0 {
                    text += &format!("; you lose {} control point capacity", round1(capacity));
                }
                let mission_control = self.mission_control_lost(&[org]).lost;
                if mission_control > 0.0 {
                    text += &format!("; you lose {} mission control", round1(mission_control));
                }
                let keep = self.is_one_to_keep(org);
                if keep {
                    text += "; better keep it";
                }
                (keep, theirs / yours.max(1.0), org.name.as_str(), text)
            })
            .collect();
        // Never first, however much they would pay: one of these can bring a
        // third of the player's Money.
        own.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)));
        const SHOWN: usize = 4;
        let kept: Vec<&str> = own
            .iter()
            .skip(SHOWN)
            .filter(|(keep, ..)| *keep)
            .map(|(_, _, name, _)| *name)
            .collect();
        let own: Vec<String> = own.into_iter().take(SHOWN).map(|(.., text)| text).collect();
        let market: Vec<String> = market.into_iter().take(3).map(|(_, text)| text).collect();
        let mut orgs = json!({
            "on_your_market": market,
            "yours": own,
            "note": "Set orgs against orgs: against resources they count at a third. The game may not let an \
                org go to them: the window lists those that can.",
        });
        if !kept.is_empty() {
            orgs["better_keep"] = json!(format!(
                "{}: each brings a large part of an income of yours, or capacity (control points, mission control) that you need.",
                kept.join(", ")
            ));
        }
        orgs
    }

    /// What the player no longer gets each month without these orgs, with what they get now if
    /// that is known. One in the pool brings nothing, only its costs count
    /// (`TIFactionState.GetNegativeMonthlyIncomeFromUnassignedOrgs`).
    fn income_lost(&self, orgs: &[&Org]) -> Vec<(String, f64, Option<f64>)> {
        let mut lost: BTreeMap<&str, f64> = BTreeMap::new();
        for org in orgs.iter().filter(|org| org.councilor.is_some()) {
            for (name, x) in org.monthly_income.iter().flatten() {
                *lost.entry(name).or_default() += x;
            }
        }
        let me = player(self.s);
        let now = |name: &str| amounts(me?, Of::Income)(name);
        // A capacity, not an income: see `mission_control_lost`.
        let lost = lost
            .into_iter()
            .filter(|(name, x)| *x > 0.0 && *name != "MissionControl");
        lost.map(|(name, x)| (name.to_string(), x, now(name)))
            .collect()
    }

    /// The mission control of these orgs, what is used and what there is in all.
    fn mission_control_lost(&self, orgs: &[&Org]) -> MissionControl {
        let held = orgs.iter().filter(|org| org.councilor.is_some());
        let me = player(self.s);
        MissionControl {
            lost: held.map(|org| facts(org).mission_control).sum(),
            used: me.and_then(|me| me.mission_control_used),
            all: me.and_then(|me| me.mission_control_capacity),
        }
    }

    fn is_one_to_keep(&self, org: &Org) -> bool {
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
                    // Above it, Influence is lost, faster and faster.
                    is_large(capacity, all) || used.is_some_and(|used| used > all - capacity)
                })
    }

    /// Used and in all.
    fn capacity(&self) -> (Option<f64>, Option<f64>) {
        let budget = control_points::budget(self.s);
        (budget["use"].as_f64(), budget["capacity"].as_f64())
    }

    /// Not in `warnings`: it is a verdict on the price, true of most payments that are likely to be
    /// accepted, and would hide which of them the player cannot spare.
    fn lost_by_count(&self, deal: &Deal) -> Option<String> {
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

    /// What `warnings` says only because of `more` of a resource.
    fn warnings_of_more(&self, deal: &Deal, r: usize, more: f64) -> Vec<Warning> {
        let before = match deal.gives() {
            true => self.warnings(deal),
            false => Vec::new(),
        };
        let mut deal = deal.clone();
        deal.give[r] += more;
        let mut after = self.warnings(&deal);
        after.retain(|warning| !before.contains(warning));
        after
    }

    /// For the exchanges, which are only ideas.
    fn may_offer(&self, r: usize) -> bool {
        self.their_stock[r].is_some() && !self.is_short(r)
    }

    /// The player loses it each month, and has little left.
    fn is_short(&self, r: usize) -> bool {
        self.income[r] < 0.0 && self.stock[r] < -6.0 * self.income[r]
    }

    fn warnings(&self, deal: &Deal) -> Vec<Warning> {
        let mut warnings = Vec::new();
        for r in (0..COUNT).filter(|r| deal.give[*r] > 0.0) {
            let name = RESOURCES[r];
            let left = self.stock[r] - deal.give[r];
            if self.income[r] < 0.0 && left < -6.0 * self.income[r] {
                warnings.push(Warning {
                    text: format!(
                        "You lose {} {name} a month and would have {} left.",
                        round1(-self.income[r]),
                        round1(left.max(0.0))
                    ),
                    cannot_spare: true,
                });
            } else if deal.give[r] > self.stock[r] / 2.0 {
                warnings.push(Warning {
                    text: format!("This is more than half of your {name}."),
                    cannot_spare: false,
                });
            }
        }
        // Without a deal it is for the exchanges. Each way to pay has its own warnings.
        let could_be_boost = deal.give[BOOST] > 0.0 || !deal.gives() && !deal.takes();
        if could_be_boost && self.income[WATER] < 0.0 && deal.get[WATER] == 0.0 {
            warnings.push(Warning {
                text: "You use more Water than you make, and what is missing is sent up with Boost: ask \
                       for Water before you sell Boost."
                    .to_string(),
                cannot_spare: false,
            });
        }
        let lost: Vec<String> = self
            .income_lost(&deal.orgs)
            .into_iter()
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
        let mission_control = self.mission_control_lost(&deal.orgs);
        if mission_control.lost > 0.0 {
            let now = mission_control.used.zip(mission_control.all);
            let now = now.map_or(String::new(), |(used, all)| {
                format!(": you use {} of {}", round1(used), round1(all))
            });
            let is_needed = mission_control.is_needed();
            let needed = match is_needed {
                true => ", more than you would have left",
                false => "",
            };
            warnings.push(Warning {
                text: format!(
                    "These orgs give {} of your mission control{now}{needed}.",
                    round1(mission_control.lost)
                ),
                cannot_spare: is_needed,
            });
        }
        let capacity = capacity_lost(&deal.orgs);
        if capacity > 0.0 {
            let (used, all) = self.capacity();
            let now = used.zip(all);
            let now = now.map_or(String::new(), |(used, all)| {
                format!(": you use {} of {}", round1(used), round1(all))
            });
            warnings.push(Warning {
                text: format!(
                    "These orgs give {} of your control point capacity{now}.",
                    round1(capacity)
                ),
                cannot_spare: true,
            });
        }
        warnings
    }
}

struct MissionControl {
    lost: f64,
    used: Option<f64>,
    all: Option<f64>,
}

impl MissionControl {
    /// More is in use than would be left.
    fn is_needed(&self) -> bool {
        let known = self.used.zip(self.all);
        self.lost > 0.0 && known.is_some_and(|(used, all)| used > all - self.lost)
    }
}

/// Something that a deal would do to the player.
#[derive(PartialEq)]
struct Warning {
    text: String,
    /// It is running out, or an income or capacity goes with it. Only this moves a way to pay
    /// behind dearer ones. The others are told beside it: 2 Boost with a word about Water is still
    /// better advice than 121 Influence.
    cannot_spare: bool,
}

fn texts(warnings: &[Warning]) -> Vec<String> {
    warnings
        .iter()
        .map(|warning| warning.text.clone())
        .collect()
}

fn cannot_spare(warnings: &[Warning]) -> bool {
    warnings.iter().any(|warning| warning.cannot_spare)
}

/// Of the control points. An org in the pool gives none.
fn capacity_lost(orgs: &[&Org]) -> f64 {
    let held = orgs.iter().filter(|org| org.councilor.is_some());
    held.map(|org| orgs::capacity(org)).sum()
}

/// The least whole number from 1 to `most` that is `ok`, if a larger one stays so.
fn least(most: f64, ok: impl Fn(f64) -> bool) -> Option<f64> {
    let most = most.floor();
    if most < 1.0 || !ok(most) {
        return None;
    }
    let (mut no, mut yes) = (0.0, most);
    while yes - no > 1.0 {
        let middle = f64::midpoint(no, yes).floor();
        if middle <= no || middle >= yes {
            // Above 2^53 there is not always a number between two that are more than 1 apart.
            break;
        }
        if ok(middle) {
            yes = middle;
        } else {
            no = middle;
        }
    }
    Some(yes)
}

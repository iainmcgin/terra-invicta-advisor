//! The `trade_value` tool: whether a faction would take a trade, and what to pay with.
//!
//! This is the one place that uses the game's code for the computer players (`docs/decisions.md`),
//! and only with what the player can see. It does not fill in what is hidden, such as what a rival
//! spends: it tries each deal with every combination of low, middle and high assumptions.

use std::path::Path;

use rmcp::model::JsonObject;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::campaign::find_faction;
use crate::contract::{Faction, Screen, Snapshot, Trade};
use crate::history::answers::Answers;
use crate::history::orgs::Sightings;
use crate::ledger::Payment;
use deal::{Deal, on_the_table};
use market::Market;
use their_orgs::find_orgs;
use warnings::texts;

mod appetite;
mod barriers;
mod cases;
mod deal;
mod judge;
mod learned;
mod market;
mod model;
mod overview;
mod prices;
#[cfg(test)]
mod tests;
mod their_orgs;
mod warnings;

pub(crate) const DESCRIPTION: &str = "Whether another faction would accept a trade, by the game's formula, and why. With `give` and `get`: each item's worth to them, and the smallest change that helps. Only `get`: what to pay with. Only `give`: what to ask for. Neither: the open trade window, else what they lack, good exchanges, and which orgs to swap. `find`: who was seen with an org, when, and which of yours buys it. Prices are ranges: their spending is hidden. The window's words count for more. Rules: `trade` in `lookup_rules`. Only what your faction can see.";

/// The part of the cases that must accept a deal to call it likely.
const LIKELY: f64 = 0.8;
const HOW: &str = "Of the combinations in `assumed`: likely: at least 80% accept; middle: the middle one accepts; \
    at best: at least one does; likely refused: at most 20%, and not the middle one. A range is written: middle (lowest to highest).";
const HOW_FOUND: &str = "`to_them`, `to_you`: worth in the game's points, middle case. `they_would_take`: one org of yours \
    against it, the cheapest to you first; likely: accepted in at least 80% of the cases, middle: in the middle one.";
const THEIR_OWN: &str = "The deal in the window now is their own offer, which they keep to whatever it is worth to them, so \
    nothing is learned from it. Once you change it, they judge it anew.";
const WHOSE_IS_NOT_KNOWN: &str = "The file does not say whether the deal in the window now is their own offer, so nothing is \
    learned from it.";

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

/// Answers a call. `seen` has the orgs of others that are remembered, with those on the screens.
/// `answers` has what the factions said to other deals.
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
    let is_asked = !question.give.is_empty() || !question.get.is_empty();
    let find = question.find.as_deref();
    if let Some(text) = find.filter(|text| !text.trim().is_empty()) {
        if is_asked {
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
    let open_window = window_with(faction);
    // Without a deal in the call, the question is about the one on the table.
    let asked_window = open_window.filter(|_| !is_asked);
    let deal = match asked_window {
        Some(window) => on_the_table(s, window, seen)?,
        None => Deal::of(s, faction, &question.give, &question.get, seen)?,
    };
    match (market(faction), asked_window) {
        (Ok(market), _) => Ok(answer_for(
            &market,
            &deal,
            asked_window,
            open_window,
            answers,
        )),
        // The game's own words need no estimate.
        (Err(why), Some(window)) => Ok(json!({
            "faction": faction.name,
            "window": words(window),
            "estimate": format!("none: {why}"),
        })),
        (Err(why), None) => Err(why),
    }
}

/// Answers for a deal or, without one, for the faction.
///
/// `open_window` is the trade window with the faction, if it is open. `asked_window` is the same
/// window, but only if `deal` is the one on its table: then the answer has the game's own words.
fn answer_for(
    market: &Market,
    deal: &Deal,
    asked_window: Option<&Trade>,
    open_window: Option<&Trade>,
    answers: &Answers,
) -> Value {
    let mut answer = if let Some(answer) = market.not_priced(deal) {
        answer
    } else {
        match (deal.gives(), deal.takes()) {
            (true, true) => market.judge(deal),
            (false, true) => market.what_to_pay(deal),
            (true, false) => market.what_to_ask(deal),
            (false, false) => market.overview(),
        }
    };
    answer["faction"] = json!(market.them.name);
    answer["how"] = json!(HOW);
    if let Some(note) = market.least_certain(deal, &answer) {
        answer["least_certain"] = json!(note);
    }
    if let Some(window) = asked_window {
        answer["window"] = words(window);
    }
    if !deal.not_counted.is_empty() {
        answer["not_estimated"] = json!(format!(
            "{}: its worth is not known here, which does not mean 0. The estimate is for the rest.",
            deal.not_counted.join(", ")
        ));
    }
    let mut warnings = texts(&market.warnings(deal));
    warnings.extend(market.lost_by_count(deal));
    if !warnings.is_empty() {
        answer["warnings"] = json!(warnings);
    }
    answer["assumed"] = json!(market.assumed);
    let nothing_now = open_window.and_then(|window| match window.their_offer {
        Some(false) => None,
        Some(true) => Some(THEIR_OWN),
        None => Some(WHOSE_IS_NOT_KNOWN),
    });
    let learned = [
        market.learned.as_deref(),
        nothing_now,
        answers.problem.as_deref(),
    ];
    let learned: Vec<&str> = learned.into_iter().flatten().collect();
    if !learned.is_empty() {
        answer["learned"] = json!(learned.join(" "));
    }
    // "Not seen with them" is no fact then.
    if let Some(problem) = &market.seen.problem
        && deal.their_orgs.iter().any(|org| org.seen.is_none())
    {
        answer["missing"] = json!(problem);
    }
    answer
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

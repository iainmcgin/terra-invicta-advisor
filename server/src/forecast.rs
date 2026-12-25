//! When the player's stocks cover a cost, and which of them run out first.
//!
//! How the game moves stocks, from its bytecode (`tools/il.py dis`):
//!
//! - `TIFactionState.Daily0000FactionUpdate` runs once a day at midnight and adds
//!   `GetDailyIncome` of each resource to its stock. That is the yearly income /
//!   365.2421875. `GetMonthlyIncome`, which the snapshot has, is the yearly / 12.
//! - `TIFactionState.AddToCurrentResource` puts a stock below zero back to zero,
//!   except those in `TIResourcesCost.resourcesAllowedToGoNegative`: only Money.
//! - `TIFactionState.DailySpaceResourceShortage` adds up, for the space resources,
//!   how far stock + one day's income is below zero. `GetYearlyIncomeFromHabs`
//!   takes that from the income of Boost, one for one. `CheckForResourceShortages`,
//!   at the end of each daily update, has the Boost income worked out again while
//!   there is a shortage.
//! - `TIResourcesCost.CanAfford` asks for a stock of at least the cost.
//!
//! Real saves agree on two points. Stocks change by the sum of the daily incomes that
//! the saves record. Water and Volatiles stay at zero with a negative income.
//! The rest comes only from the bytecode: Money below zero, and what Boost pays.

use std::collections::BTreeMap;

use chrono::{Datelike, Days, Month, NaiveDate};
use rmcp::model::JsonObject;
use serde_json::{Value, json};

use crate::campaign::{find_faction, player};
use crate::contract::{Faction, Snapshot};
use crate::names::{close_names, fold};
use crate::rounding::round4;

const DAYS_PER_YEAR: f64 = 365.242_187_5;

/// A constant income means little after ten years.
const MAX_MONTHS: f64 = 120.0;
const MAX_COUNT: u64 = 1_000_000;
const MAX_AMOUNT: f64 = 1e12;

const RESOURCES: [&str; 11] = [
    "Money",
    "Influence",
    "Operations",
    "Boost",
    "Water",
    "Volatiles",
    "Metals",
    "NobleMetals",
    "Fissiles",
    "Antimatter",
    "Exotics",
];
const MONEY: usize = 0;
const INFLUENCE: usize = 1;
const BOOST: usize = 3;
/// `TIResourcesCost.spaceResources`: from Water to the end.
const FIRST_SPACE: usize = 4;
/// The game keeps these secret at first, so nothing here names them until the
/// snapshot has them or the question names them.
const FIRST_GATED: usize = 9;

const NOT_KNOWN: &str = "hidden or not ready yet";

const ASSUMES: &str = "Only if income stays exactly as it is now: control points, nations' economies, \
    councilors, orgs, projects and habs change it. Near dates are right to about a day. One-time gains, and the costs \
    of missions and building, are not in it: pass them in `monthly` or `one_time`.";

/// Goes beside each answer about a time after `EXACT_DAYS`.
const FAR: &str = "Income rarely stays the same this long.";

/// About 3 months. A later date is given as a month: an exact one reads as a fact.
const EXACT_DAYS: usize = 91;

/// Income per day below this is a rounding error.
const NO_INCOME: f64 = 1e-9;

pub(crate) const DESCRIPTION: &str = "When your stocks will cover a cost, and what runs out first. Pass `costs` for the date you \
    can pay, `months` for the stocks then, or neither to see only what runs out. `need` is \
    `costs` x `count` + `keep`. `when` is \"never\" if a resource is short without income, or if \
    a stock that falls is gone before another is ready; `blocked_by` names what you wait for. At \
    today's income, with the Boost that pays for missing space resources: give changes you \
    expect in `monthly` and `one_time`; what it shows includes them. `unknown` values are never \
    counted as 0. Mission control and Research are not stocks.";

pub(crate) fn schema() -> JsonObject {
    let amounts = |description: &str| {
        json!({
            "type": "object",
            "additionalProperties": { "type": "number" },
            "description": description,
        })
    };
    let schema = json!({
        "type": "object",
        "properties": {
            "faction": {
                "type": "string",
                "description": "Another faction, as far as you see it. You if left out.",
            },
            "costs": amounts(
                "What one costs, by resource, such as {\"Money\": 500, \"Influence\": 40}. Names as in `get_resources`."
            ),
            "count": {
                "type": "integer",
                "minimum": 1,
                "maximum": MAX_COUNT,
                "description": "How many. Default 1.",
            },
            "keep": amounts("Amounts that must be left after paying."),
            "months": {
                "type": "number",
                "exclusiveMinimum": 0,
                "maximum": MAX_MONTHS,
                "description": "For the stocks then, before `costs`.",
            },
            "one_time": amounts(
                "Gains or losses to assume right now, such as {\"Boost\": -10}."
            ),
            "monthly": amounts(
                "Changes of income per month to assume, such as {\"Influence\": -20}."
            ),
        },
        "required": [],
        "additionalProperties": false,
    });
    schema.as_object().cloned().unwrap_or_default()
}

type Amounts = [Option<f64>; RESOURCES.len()];

struct Question {
    costs: Option<Amounts>,
    count: u64,
    keep: Amounts,
    months: Option<f64>,
    one_time: Amounts,
    monthly: Amounts,
}

/// The stocks and monthly incomes of a faction. `None` is hidden or not ready.
struct Holdings {
    stock: Amounts,
    income: Amounts,
}

/// The stocks on each day from today, after that day's income. A resource whose
/// stock or income is not known has no days.
struct Forecast {
    stocks: Vec<Vec<f64>>,
    /// The income of the day after each day.
    boost_income: Vec<f64>,
    /// The daily incomes of the others.
    income: Amounts,
}

/// Answers from what is visible of one faction. The caller adds dates and errors.
pub(crate) fn forecast(s: &Snapshot, given: &JsonObject) -> Result<Value, String> {
    let other = match given.get("faction") {
        None | Some(Value::Null) => None,
        Some(Value::String(name)) => Some(find_faction(s, name)?),
        Some(_) => return Err("`faction` must be a name.".to_string()),
    };
    let other = other.filter(|faction| faction.id != s.player_faction.id);
    let me = || player(s);
    let faction = other.or_else(me);
    let faction = faction.ok_or("Your own faction is missing from the snapshot.")?;
    let mut holdings = Holdings::of(faction);
    if other.is_some() && !(0..RESOURCES.len()).any(|i| holdings.is_seen(i)) {
        return Err(format!(
            "The stocks and incomes of {} are not visible to you now.",
            faction.name
        ));
    }
    let question = Question::parse(given, &holdings)?;
    let boost_paid_today = missing(&holdings.stock, &holdings.income.map(daily));
    let owner = if other.is_some() {
        "it has"
    } else {
        "you have"
    };
    holdings.change(&question, owner)?;
    let run = Forecast::new(&holdings, boost_paid_today);
    let date = |day| date(s.game_date, day);

    let mut notes: Vec<String> = Vec::new();
    let mut answer = json!({ "assumes": ASSUMES, "inputs": given });
    if let Some(other) = other {
        answer["faction"] = json!(other.name);
        notes.push(
            "The game shows stocks and incomes of another faction rounded, so dates are rough. \
             For Boost whose income is not known, `rivals` can have a measured one."
                .to_string(),
        );
    }
    if let Some(costs) = &question.costs {
        answer["afford"] = afford(&question, costs, &holdings, &run, &date);
        notes.extend(cost_notes(&question, costs, &holdings));
    }
    if let Some(months) = question.months {
        answer["stocks_then"] = stocks_then(&question, days(months), &holdings, &run, &date);
    }
    answer["runs_out"] = json!(runs_out(&run, &holdings, &date));

    if (FIRST_SPACE..FIRST_GATED).any(|i| run.stocks[i].is_empty()) {
        notes.push(
            "Boost pays for missing space resources, so it can be lower than forecast if one of \
             those in `unknown` runs out."
                .to_string(),
        );
    }
    answer["unknown"] = json!(unknown(&question, &holdings));
    if !notes.is_empty() {
        answer["notes"] = json!(notes);
    }
    Ok(answer)
}

fn cost_notes(question: &Question, costs: &Amounts, holdings: &Holdings) -> Vec<String> {
    let mut notes = Vec::new();
    for (i, name) in RESOURCES.iter().enumerate() {
        if question.keep[i].is_some() && costs[i].is_none() {
            notes.push(format!(
                "`keep` for {name} has no effect: `costs` does not use it."
            ));
        }
    }
    // `TIHabModuleTemplate.CostFromSpace` and
    // `TISpaceShipTemplate.MixedResourceConstructionCost` call
    // `TIResourcesCost.GetBoostSubstitutedCost`, not for
    // `irreplaceableSpaceResources`.
    let replaceable = FIRST_SPACE..FIRST_GATED;
    if replaceable.clone().any(|i| {
        costs[i].is_some_and(|_| holdings.stock[i].is_none_or(|s| s < question.need(costs, i)))
    }) {
        notes.push(
            "For some hab modules and ships the game accepts Boost and Money in place of a \
                 missing space resource. This is not counted."
                .to_string(),
        );
    }
    notes
}

/// The stocks on `day`, and how many of `costs` they pay for.
fn stocks_then(
    question: &Question,
    day: usize,
    holdings: &Holdings,
    run: &Forecast,
    date: &impl Fn(usize) -> Value,
) -> Value {
    let stocks: serde_json::Map<_, _> = (0..RESOURCES.len())
        .filter_map(|i| {
            let mut row = run.shown(i, holdings, date);
            row["then"] = json!(round4(run.stock(i, day)?));
            Some((RESOURCES[i].to_string(), row))
        })
        .collect();
    let mut then = json!({ "date": date(day), "stocks": stocks });
    if day > EXACT_DAYS {
        then["note"] = json!(FAR);
    }
    if let Some(costs) = &question.costs {
        let stocks = std::array::from_fn(|i| run.stock(i, day));
        then["count_affordable"] = question.count_affordable(costs, &stocks);
    }
    then
}

/// The resources whose stock or income is not known, among those that an answer can name.
fn unknown(question: &Question, holdings: &Holdings) -> Vec<String> {
    let asked = |i: usize| {
        [&question.keep, &question.one_time, &question.monthly]
            .into_iter()
            .chain(&question.costs)
            .any(|amounts| amounts[i].is_some())
    };
    (0..RESOURCES.len())
        .filter(|&i| i < FIRST_GATED || holdings.is_seen(i) || asked(i))
        .filter_map(|i| {
            let part = match (holdings.stock[i], holdings.income[i]) {
                (Some(_), Some(_)) => return None,
                (None, None) => "stock and income are",
                (None, _) => "stock is",
                (_, None) => "income is",
            };
            Some(format!("{}: its {part} {NOT_KNOWN}", RESOURCES[i]))
        })
        .collect()
}

impl Holdings {
    fn of(me: &Faction) -> Self {
        let read = |section: &str, map: Option<&BTreeMap<String, f64>>| {
            std::array::from_fn(|i| {
                let hidden = |f: &String| {
                    f == section || f.strip_prefix(section) == Some(&format!(".{}", RESOURCES[i]))
                };
                map.filter(|_| !me.unknown.iter().any(hidden))
                    .and_then(|m| m.get(RESOURCES[i]).copied())
            })
        };
        Self {
            stock: read("resources", me.resources.as_ref()),
            income: read("monthly_income", me.monthly_income.as_ref()),
        }
    }

    /// Applies `one_time` and `monthly`. `owner` is "you have" or "it has", for the error.
    fn change(&mut self, question: &Question, owner: &str) -> Result<(), String> {
        for i in 0..RESOURCES.len() {
            if let (Some(stock), Some(change)) = (&mut self.stock[i], question.one_time[i]) {
                *stock += change;
                if *stock < 0.0 && i != MONEY {
                    return Err(format!(
                        "`one_time` takes more {} than {owner} ({}).",
                        RESOURCES[i],
                        round4(*stock - change)
                    ));
                }
            }
            if let (Some(income), Some(change)) = (&mut self.income[i], question.monthly[i]) {
                *income += change;
            }
        }
        Ok(())
    }

    fn is_seen(&self, i: usize) -> bool {
        self.stock[i].is_some() || self.income[i].is_some()
    }

    /// The resources that a message may name.
    fn names(&self) -> Vec<&'static str> {
        (0..RESOURCES.len())
            .filter(|&i| i < FIRST_GATED || self.is_seen(i))
            .map(|i| RESOURCES[i])
            .collect()
    }
}

impl Question {
    fn parse(given: &JsonObject, holdings: &Holdings) -> Result<Self, String> {
        const ARGUMENTS: [&str; 7] = [
            "costs", "count", "keep", "months", "one_time", "monthly", "faction",
        ];
        if let Some(name) = given.keys().find(|k| !ARGUMENTS.contains(&k.as_str())) {
            return Err(format!(
                "forecast_resources takes no `{name}` argument. It takes {}.",
                ARGUMENTS.join(", ")
            ));
        }
        let value = |name: &str| given.get(name).filter(|v| !v.is_null());
        let amounts = |name: &str| {
            value(name)
                .map(|v| parse_amounts(name, v, holdings))
                .transpose()
        };

        // `lookup_template` also lists resources that cost 0, so they are dropped
        // below.
        let costs = amounts("costs")?;
        let keep = amounts("keep")?;
        if let Some(costs) = &costs {
            if value("costs") == Some(&json!({})) {
                return Err("`costs` is empty. Give at least one resource.".to_string());
            }
            if costs.iter().flatten().any(|c| *c < 0.0) {
                return Err("Each amount in `costs` must be 0 or more.".to_string());
            }
        } else if let Some(name) = ["count", "keep"].into_iter().find(|n| value(n).is_some()) {
            return Err(format!("`{name}` needs `costs`."));
        }
        if keep.iter().flatten().flatten().any(|k| *k < 0.0) {
            return Err("Each amount in `keep` must be 0 or more.".to_string());
        }
        let count = match value("count") {
            None => 1,
            Some(v) => whole_number(v)
                .filter(|n| (1..=MAX_COUNT).contains(n))
                .ok_or_else(|| format!("`count` must be a whole number from 1 to {MAX_COUNT}."))?,
        };
        let months = match value("months") {
            None => None,
            Some(v) => Some(
                v.as_f64()
                    .filter(|m| *m > 0.0 && *m <= MAX_MONTHS)
                    .ok_or_else(|| {
                        format!("`months` must be a number above 0 and at most {MAX_MONTHS}.")
                    })?,
            ),
        };
        Ok(Self {
            costs: costs.map(|costs| costs.map(|c| c.filter(|c| *c > 0.0))),
            count,
            keep: keep.unwrap_or_default(),
            months,
            one_time: amounts("one_time")?.unwrap_or_default(),
            monthly: amounts("monthly")?.unwrap_or_default(),
        })
    }

    #[expect(clippy::cast_precision_loss, reason = "at most MAX_COUNT")]
    fn need(&self, costs: &Amounts, i: usize) -> f64 {
        costs[i].unwrap_or(0.0) * self.count as f64 + self.keep[i].unwrap_or(0.0)
    }

    /// How many `stocks` pay for while leaving `keep`. Null if a stock that is
    /// needed is not known.
    fn count_affordable(&self, costs: &Amounts, stocks: &Amounts) -> Value {
        let mut most = f64::INFINITY;
        for i in 0..RESOURCES.len() {
            if let Some(cost) = costs[i] {
                let Some(stock) = stocks[i] else {
                    return Value::Null;
                };
                let free = stock - self.keep[i].unwrap_or(0.0);
                most = most.min((free / cost + 1e-9).floor().max(0.0));
            }
        }
        match to_count(most) {
            Some(count) => json!(count),
            None => json!(format!("more than {MAX_COUNT}")),
        }
    }
}

/// Also from 3.0 and "3", which some clients send for 3.
fn whole_number(value: &Value) -> Option<u64> {
    let number = match value {
        Value::String(text) => text.trim().parse().ok(),
        value => value.as_f64(),
    };
    number.filter(|n: &f64| n.fract() == 0.0).and_then(to_count)
}

/// `None` if it is not from 0 to `MAX_COUNT`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "within the range, which is checked first"
)]
fn to_count(number: f64) -> Option<u64> {
    (0.0..=MAX_COUNT as f64)
        .contains(&number)
        .then_some(number as u64)
}

fn parse_amounts(argument: &str, value: &Value, holdings: &Holdings) -> Result<Amounts, String> {
    let Value::Object(given) = value else {
        return Err(format!(
            "`{argument}` must be an object of amounts by resource, such as {{\"Money\": 500}}."
        ));
    };
    let mut amounts = Amounts::default();
    for (name, amount) in given {
        let i = match resource(argument, name, holdings) {
            Ok(i) => i,
            // A cost of 0 is no cost, also of what is not a stock.
            Err(_) if argument == "costs" && not_a_stock(name).is_some() && is_zero(amount) => {
                continue;
            }
            Err(message) => return Err(message),
        };
        let amount = amount
            .as_f64()
            .filter(|a| a.abs() <= MAX_AMOUNT)
            .ok_or_else(|| {
                format!("`{argument}`: the amount of {name} must be a number up to {MAX_AMOUNT}.")
            })?;
        if amounts[i].replace(amount).is_some() {
            return Err(format!("`{argument}` has {} twice.", RESOURCES[i]));
        }
    }
    Ok(amounts)
}

fn is_zero(amount: &Value) -> bool {
    amount.as_f64() == Some(0.0)
}

/// A resource's name without the ways to write it, such as "noble metals".
fn plain(name: &str) -> String {
    fold(name).replace([' ', '_', '-'], "")
}

/// Why the resource `name` cannot be forecast.
fn not_a_stock(name: &str) -> Option<&'static str> {
    // `TIResourcesCost.unAccumulatableResources`; `AddToCurrentResource` sends
    // Research straight to the projects.
    match plain(name).as_str() {
        "missioncontrol" | "mc" => Some(
            "Mission control is a limit, not a stock: nothing is saved up, so waiting does not \
             help. Compare used with capacity in `get_resources`",
        ),
        "research" => Some(
            "Research is not a stock: the game spends it on techs and projects the day it is \
             made. See `get_research`",
        ),
        "projects" => Some("Projects are not a stock"),
        _ => None,
    }
}

/// The index of the resource called `name`, also if written "noble metals".
fn resource(argument: &str, name: &str, holdings: &Holdings) -> Result<usize, String> {
    let wanted = plain(name);
    if let Some(i) = RESOURCES.iter().position(|r| plain(r) == wanted) {
        return Ok(i);
    }
    let allowed = holdings.names();
    let Some(reason) = not_a_stock(name) else {
        let close = close_names(allowed.iter().copied(), &fold(name));
        let close = if close.is_empty() {
            String::new()
        } else {
            format!(" Close names: {}.", close.join(", "))
        };
        return Err(format!(
            "`{argument}`: there is no resource \"{name}\".{close} Resources: {}.",
            allowed.join(", ")
        ));
    };
    Err(format!(
        "`{argument}` cannot have {name}. {reason}. Resources: {}.",
        allowed.join(", ")
    ))
}

impl Forecast {
    /// `boost_paid_today` is what the income of Boost in `holdings` already lost to
    /// missing space resources, per day.
    fn new(holdings: &Holdings, boost_paid_today: f64) -> Self {
        let income = holdings.income.map(daily);
        let boost_before_shortage = income[BOOST].map(|boost| boost + boost_paid_today);
        let mut now = holdings.stock;
        for i in 0..RESOURCES.len() {
            now[i] = now[i].filter(|_| income[i].is_some());
        }
        let mut stocks = vec![Vec::new(); RESOURCES.len()];
        let mut boost_income = Vec::new();
        for _ in 0..=days(MAX_MONTHS) {
            for (days, stock) in stocks.iter_mut().zip(now) {
                days.extend(stock);
            }
            // Before the stocks change: the game works out the Boost income at the
            // end of the update of the day before.
            let boost = boost_before_shortage.map(|boost| boost - missing(&now, &income));
            boost_income.extend(boost);
            for i in 0..RESOURCES.len() {
                let income = if i == BOOST { boost } else { income[i] };
                if let (Some(stock), Some(income)) = (&mut now[i], income) {
                    *stock += income;
                    if i != MONEY {
                        *stock = stock.max(0.0);
                    }
                }
            }
        }
        Self {
            stocks,
            boost_income,
            income,
        }
    }

    fn stock(&self, i: usize, day: usize) -> Option<f64> {
        self.stocks[i].get(day).copied()
    }

    /// What the stock gains in the day after `day`.
    fn income_after(&self, i: usize, day: usize) -> Option<f64> {
        if i == BOOST {
            self.boost_income.get(day).copied()
        } else {
            self.income[i]
        }
    }

    /// The stock now and the income that the forecast starts with. For Boost, that income
    /// differs from the snapshot's if `monthly` changes a space resource.
    fn shown(&self, i: usize, holdings: &Holdings, date: &impl Fn(usize) -> Value) -> Value {
        let mut row = json!({
            "stock": holdings.stock[i].map(round4),
            "income_per_month": self.income_after(i, 0).map(monthly),
        });
        let later: Vec<Value> = self
            .boost_changes()
            .into_iter()
            .filter(|_| i == BOOST)
            .map(|(day, spaces)| {
                json!({
                    "from": date(day),
                    "income_per_month": self.income_after(BOOST, day).map(monthly),
                    "runs_out": spaces,
                })
            })
            .collect();
        if !later.is_empty() {
            row["income_later"] = json!(later);
        }
        row
    }

    /// The later days when space resources run out, with their names, in order.
    /// From then on Boost pays for them.
    fn boost_changes(&self) -> BTreeMap<usize, Vec<&'static str>> {
        let mut changes = BTreeMap::<_, Vec<_>>::new();
        for (i, name) in RESOURCES.iter().enumerate().skip(FIRST_SPACE) {
            if let Some(day) = self.empty_from(i).filter(|day| *day > 0) {
                changes.entry(day).or_default().push(*name);
            }
        }
        changes
    }

    fn falls(&self, i: usize, day: usize) -> bool {
        self.income_after(i, day)
            .is_some_and(|income| income < -NO_INCOME)
    }

    /// The first day when the stock is gone and its income is negative.
    fn empty_from(&self, i: usize) -> Option<usize> {
        let empty = |day: usize| self.stock(i, day).is_some_and(|s| s <= tolerance(0.0));
        (0..=self.last_day()).find(|&day| empty(day) && self.falls(i, day))
    }

    fn covers(&self, i: usize, need: f64, day: usize) -> bool {
        self.stock(i, day).is_some_and(|stock| covers(stock, need))
    }

    fn first_covers(&self, i: usize, need: f64) -> Option<usize> {
        (0..=self.last_day()).find(|&day| self.covers(i, need, day))
    }

    fn last_day(&self) -> usize {
        days(MAX_MONTHS)
    }

    /// Whether the stock of `i` can no longer rise. Incomes only fall in a
    /// forecast, so the last day decides.
    fn stops_rising(&self, i: usize) -> bool {
        self.income_after(i, self.last_day())
            .is_some_and(|income| income <= NO_INCOME)
    }
}

/// `DailySpaceResourceShortage`, of the space resources that are known.
fn missing(stock: &Amounts, daily_income: &Amounts) -> f64 {
    (FIRST_SPACE..RESOURCES.len())
        .filter_map(|i| Some((-(stock[i]? + daily_income[i]?)).max(0.0)))
        .sum()
}

/// The answer to "when can I pay this".
fn afford(
    question: &Question,
    costs: &Amounts,
    holdings: &Holdings,
    run: &Forecast,
    date: &impl Fn(usize) -> Value,
) -> Value {
    let needed: Vec<usize> = (0..RESOURCES.len())
        .filter(|&i| costs[i].is_some())
        .collect();
    let need = |i| question.need(costs, i);
    let enough = |i, day| run.covers(i, need(i), day);
    let enough_now = |i: usize| holdings.stock[i].is_some_and(|s| covers(s, need(i)));
    let first = |i: usize| run.first_covers(i, need(i));

    let mut answer = json!({});
    let (mut unknown, mut known) = (Vec::new(), Vec::new());
    let mut rows = Vec::new();
    for &i in &needed {
        if run.stocks[i].is_empty() {
            unknown.push(i);
        } else {
            known.push(i);
        }
        rows.push(cost_row(i, need(i), holdings, run, date));
    }

    let names = |list: &[usize]| list.iter().map(|&i| RESOURCES[i]).collect::<Vec<_>>();
    let together = (0..=run.last_day()).find(|&day| known.iter().all(|&i| enough(i, day)));
    let short = |day: usize| known.iter().copied().filter(move |&i| !enough(i, day));
    // Short on the last day and no longer rising, so short for ever.
    let lost: Vec<usize> = match together {
        Some(_) => Vec::new(),
        None => short(run.last_day())
            .filter(|&i| run.stops_rising(i))
            .collect(),
    };
    if needed.iter().all(|&i| enough_now(i)) {
        when(&mut answer, Some(0), false, date);
    } else if !lost.is_empty() {
        answer["when"] = json!("never");
        answer["blocked_by"] = json!(names(&lost));
        let never = |i: &&usize| first(**i).is_none();
        let falls_later = |i: &usize| run.income_after(*i, 0).is_some_and(|x| x > NO_INCOME);
        answer["because"] = json!(if lost.iter().filter(never).any(falls_later) {
            // Only Boost has an income that changes.
            "Boost is short, and its income drops to 0 or less once it pays for the space \
             resources in `income_later`."
        } else if lost.iter().any(|i| never(&i)) {
            "Too little in stock, and an income of 0 or less."
        } else {
            "Never all at once: a stock that falls is too low before the others are ready."
        });
    } else if !unknown.is_empty() {
        answer["when"] = json!("unknown");
        answer["blocked_by"] = json!(names(&unknown));
        answer["because"] = json!(format!("A stock or income is {NOT_KNOWN}."));
        if let Some(day) = together.filter(|_| !known.is_empty()) {
            answer["the_others_are_enough_from"] = date(day);
        }
    } else {
        when(&mut answer, together, false, date);
        // The day before the last of them is enough.
        let waiting = short(together.map_or(run.last_day(), |day| day - 1)).collect::<Vec<_>>();
        answer["blocked_by"] = json!(names(&waiting));
    }
    answer["count_affordable_now"] = question.count_affordable(costs, &holdings.stock);
    answer["resources"] = json!(rows);
    answer
}

/// When the stock of one resource covers `need`.
fn cost_row(
    i: usize,
    need: f64,
    holdings: &Holdings,
    run: &Forecast,
    date: &impl Fn(usize) -> Value,
) -> Value {
    let mut row = run.shown(i, holdings, date);
    row["resource"] = json!(RESOURCES[i]);
    row["need"] = json!(round4(need));
    if run.stocks[i].is_empty() {
        let is_enough_now = holdings.stock[i].is_some_and(|stock| covers(stock, need));
        row["when"] = json!(if is_enough_now {
            "now; later is unknown"
        } else {
            "unknown"
        });
        return row;
    }
    let first = run.first_covers(i, need);
    when(&mut row, first, run.stops_rising(i), date);
    if first == Some(0)
        && let Some(day) = (1..=run.last_day()).find(|&day| !run.covers(i, need, day))
    {
        row["enough_until"] = date(day - 1);
    }
    row
}

/// Writes when something happens into `to`.
fn when(to: &mut Value, day: Option<usize>, never: bool, date: &impl Fn(usize) -> Value) {
    to["when"] = json!(match day {
        Some(0) => "now".to_string(),
        Some(1) => "in about 1 day".to_string(),
        Some(day) if day < 60 => format!("in about {day} days"),
        Some(day) if day <= EXACT_DAYS => format!("in about {:.1} months", months(day)),
        Some(day) => format!("in about {:.0} months", months(day)),
        None if never => "never".to_string(),
        None => format!("not within {MAX_MONTHS} months"),
    });
    if let Some(day) = day.filter(|day| *day > 0) {
        to["date"] = date(day);
    }
    if day.map_or(!never, |day| day > EXACT_DAYS) {
        to["note"] = json!(FAR);
    }
}

/// The resources that fall, the first to reach zero first.
fn runs_out(run: &Forecast, holdings: &Holdings, date: &impl Fn(usize) -> Value) -> Vec<Value> {
    let mut falling: Vec<(usize, Value)> = (0..RESOURCES.len())
        .filter(|&i| !run.stocks[i].is_empty())
        .filter_map(|i| {
            let day = run.empty_from(i);
            if day.is_none() && !run.falls(i, run.last_day()) {
                return None;
            }
            let mut row = run.shown(i, holdings, date);
            row["resource"] = json!(RESOURCES[i]);
            when(&mut row, day, false, date);
            if let Some(day) = day {
                row["then"] = json!(at_zero(i, -monthly(run.income_after(i, day)?)));
            }
            Some((day.unwrap_or(usize::MAX), row))
        })
        .collect();
    falling.sort_by_key(|(day, _)| *day);
    falling.into_iter().map(|(_, row)| row).collect()
}

/// What the game does while a stock is at zero and its income is negative.
fn at_zero(i: usize, monthly_loss: f64) -> String {
    match i {
        // `TIResourcesCost.CanAfford`. `TIFactionState.get_Insolvent` in
        // `TIHabState.ModifiedDefenseCombatValue` and
        // `TIMissionModifier_SpaceSupportShortage`.
        // `TIMissionModifier_TargetBroke`: 6, in `TIMissionTemplate.json` for the
        // attacker of these two missions.
        MONEY => "Goes below 0. Until it is above 0 again you can buy nothing that costs Money, \
             and while its income is also negative your habs are easier to take and Hostile \
             Takeover and Steal Project against you get +6 on the attack."
            .to_string(),
        // `TIMissionModifier_TargetNegativeInfluence`: 6, for this mission only.
        INFLUENCE => "Stays at 0. Meanwhile Control Space Asset against your habs gets +6 on the \
             attack."
            .into(),
        // `DailyHabBoostShortage` in the same two methods as `get_Insolvent`.
        BOOST => "Stays at 0. Meanwhile your habs lack supplies and are easier to take.".into(),
        FIRST_SPACE.. => format!(
            "Stays at 0. Boost pays the missing {} per month, one for one.",
            monthly_loss
        ),
        _ => "Stays at 0.".to_string(),
    }
}

/// Adding up thousands of days leaves small errors.
fn tolerance(amount: f64) -> f64 {
    1e-9 * amount.abs().max(1.0)
}

fn covers(stock: f64, need: f64) -> bool {
    stock >= need - tolerance(need)
}

fn daily(monthly: Option<f64>) -> Option<f64> {
    monthly.map(|m| m * 12.0 / DAYS_PER_YEAR)
}

/// Rounded, for an answer.
fn monthly(daily: f64) -> f64 {
    round4(daily * DAYS_PER_YEAR / 12.0)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "from 0 to MAX_MONTHS"
)]
fn days(months: f64) -> usize {
    (months * DAYS_PER_YEAR / 12.0).round() as usize
}

#[expect(clippy::cast_precision_loss, reason = "a few thousand days")]
fn months(days: usize) -> f64 {
    days as f64 * 12.0 / DAYS_PER_YEAR
}

/// The date, or only its month if it is far away.
fn date(today: NaiveDate, day: usize) -> Value {
    let date = today.checked_add_days(Days::new(day as u64));
    json!(date.map(|date| {
        let month = u8::try_from(date.month()).ok();
        match month.and_then(|month| Month::try_from(month).ok()) {
            Some(month) if day > EXACT_DAYS => format!("about {} {}", month.name(), date.year()),
            _ => date.to_string(),
        }
    }))
}

#[cfg(test)]
mod tests;

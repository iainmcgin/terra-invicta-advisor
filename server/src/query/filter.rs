//! The conditions of a call: how they are read, and whether a row meets them.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use super::FEW;
use super::records::{Cell, Field, Kind, Records};
use super::request::{Condition, Op, Table};
use super::values::as_number;
use crate::campaign::find_faction;
use crate::names::{close_names, fold};
use crate::target;

/// What a condition compares with.
pub(super) enum Wanted {
    Unknown(bool),
    Nothing,
    Numbers(Vec<f64>),
    Flag(bool),
    /// Folded.
    Texts(Vec<String>),
}

pub(super) struct Filter {
    pub field: Field,
    pub op: Op,
    pub wanted: Wanted,
    /// For a list: compare whole items, because some record has exactly this one.
    whole_items: bool,
    pub echo: String,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Verdict {
    Yes,
    No,
    /// No, because there is no value to put in order.
    NothingToCompare,
    Unknown,
}

/// What a condition compares with, once its value is read.
struct Operand {
    wanted: Wanted,
    /// The value as the answer repeats it.
    echo: String,
    whole_items: bool,
}

fn refuse<T>(field: &Field, why: &str) -> Result<T, String> {
    Err(format!("Condition on `{}`: {why}", field.label))
}

fn unknown_filter(field: Field, value: Option<&Value>) -> Result<Filter, String> {
    let asked = match value {
        None | Some(Value::Null | Value::Bool(true)) => true,
        Some(Value::Bool(false)) => false,
        _ => {
            let why = "`is_unknown` takes no value, or false for known ones.";
            return refuse(&field, why);
        }
    };
    let state = match (field.kind, asked) {
        (Kind::List | Kind::Map, true) => "unknown, at least in part",
        (_, true) => "unknown",
        (_, false) => "known",
    };
    Ok(Filter {
        echo: format!("{} is {state}", field.label),
        field,
        op: Op::IsUnknown,
        wanted: Wanted::Unknown(asked),
        whole_items: false,
    })
}

/// The comparisons that work with a value other than null.
fn allowed(kind: Kind) -> &'static [Op] {
    match kind {
        Kind::Number => &[
            Op::Equal,
            Op::NotEqual,
            Op::Less,
            Op::AtMost,
            Op::More,
            Op::AtLeast,
        ],
        Kind::Flag => &[Op::Equal, Op::NotEqual],
        Kind::Text | Kind::Faction => &[Op::Equal, Op::NotEqual, Op::Contains],
        Kind::List | Kind::Map => &[Op::Contains],
    }
}

fn numbers(field: &Field, values: &[Value]) -> Result<Vec<f64>, String> {
    let numbers: Option<Vec<f64>> = values.iter().map(as_number).collect();
    let Some(numbers) = numbers else {
        return refuse(field, "the value must be a number.");
    };
    if field.base == "public_opinion" && numbers.iter().any(|n| *n > 1.0) {
        let why = "public opinion runs from 0 to 1, so 30% is 0.3.";
        return refuse(field, why);
    }
    Ok(numbers.into_iter().map(|n| field.as_shown(n)).collect())
}

impl<'a> Records<'a> {
    /// Checks a condition before any row is judged. A mistake in it is an error, and a value
    /// that no row has is a note. Otherwise both look like "there are none".
    pub fn filter(&self, condition: &Condition, notes: &mut Vec<String>) -> Result<Filter, String> {
        let field = self.field(&condition.field)?;
        let op = condition.op;
        if op == Op::IsUnknown {
            return unknown_filter(field, condition.value.as_ref());
        }
        let Some(value) = &condition.value else {
            return refuse(&field, "it needs a `value`. Use null to ask for none.");
        };
        if field.kind == Kind::Map {
            let why = format!("it holds several values. Use {}.", field.narrower());
            return refuse(&field, &why);
        }
        let operand = if value.is_null() {
            if !op.is_equality() {
                let why = "null, which asks for none, works only with = and !=.";
                return refuse(&field, why);
            }
            Operand {
                wanted: Wanted::Nothing,
                echo: "none".to_string(),
                whole_items: false,
            }
        } else {
            self.operand(&field, op, value, notes)?
        };
        Ok(Filter {
            echo: format!("{} {} {}", field.label, op.text(), operand.echo),
            field,
            op,
            wanted: operand.wanted,
            whole_items: operand.whole_items,
        })
    }

    /// Reads a value that is not null.
    fn operand(
        &self,
        field: &Field,
        op: Op,
        value: &Value,
        notes: &mut Vec<String>,
    ) -> Result<Operand, String> {
        let allowed = allowed(field.kind);
        if !allowed.contains(&op) {
            let allowed: Vec<_> = allowed.iter().map(|op| op.text()).collect();
            let counted = match field.kind {
                Kind::List => format!(
                    ", = or != with null, and all comparisons with `{}.count`",
                    field.label
                ),
                _ => String::new(),
            };
            let why = format!(
                "`{}` does not work here. Allowed: {}{counted}.",
                op.text(),
                allowed.join(", ")
            );
            return refuse(field, &why);
        }
        let values = match value {
            Value::Array(values) if op.is_equality() && !values.is_empty() => &values[..],
            Value::Array(_) => {
                let why = "a list of values works only with = and !=, and not empty.";
                return refuse(field, why);
            }
            value => std::slice::from_ref(value),
        };
        let wanted = match field.kind {
            Kind::Number => Wanted::Numbers(numbers(field, values)?),
            Kind::Flag => Wanted::Flag(match value {
                Value::Bool(flag) => *flag,
                Value::String(text) if text == "true" => true,
                Value::String(text) if text == "false" => false,
                _ => return refuse(field, "the value must be true or false."),
            }),
            _ => return self.texts(field, op, values, value.to_string(), notes),
        };
        Ok(Operand {
            wanted,
            echo: value.to_string(),
            whole_items: false,
        })
    }

    /// Reads the values of a condition on a text, a faction or a list. `echo` is for values that
    /// are used as given.
    fn texts(
        &self,
        field: &Field,
        op: Op,
        values: &[Value],
        echo: String,
        notes: &mut Vec<String>,
    ) -> Result<Operand, String> {
        let mut texts = Vec::new();
        let mut is_named = false;
        for value in values {
            let text = match value {
                Value::String(text) if !text.trim().is_empty() => text.trim(),
                Value::Number(id) => &id.to_string(),
                _ => return refuse(field, "the value must be a text."),
            };
            let name = self.name_for(field, op, text)?;
            is_named |= name.is_some();
            texts.push(name.unwrap_or_else(|| text.to_string()));
        }
        let echo = match &texts[..] {
            _ if !is_named => echo,
            [one] => json!(one).to_string(),
            all => json!(all).to_string(),
        };
        Ok(Operand {
            whole_items: self.check_texts(field, op, &texts, notes),
            wanted: Wanted::Texts(texts.iter().map(|text| fold(text)).collect()),
            echo,
        })
    }

    /// The name to search for in place of `text`, if the field has names that are looked up.
    fn name_for(&self, field: &Field, op: Op, text: &str) -> Result<Option<String>, String> {
        if field.kind == Kind::Faction && op.is_equality() {
            let faction = find_faction(self.snapshot, text)
                .map_err(|e| format!("{e} Use null for nobody."))?;
            return Ok(Some(faction.name.clone()));
        }
        if self.table == Table::Nations && field.base == "name" {
            let nation = target::nation(self.snapshot, text);
            if nation.is_none() {
                target::not_a_federation(self.snapshot, text).map_err(|e| {
                    let label = &field.label;
                    format!("`{label}`: {e} For all: `federation` = its full name.")
                })?;
            }
            return Ok(Some(nation.map_or(text, |n| &n.name).to_string()));
        }
        Ok(self.full_name(field, text))
    }

    /// The name of a nation or federation for a short one such as "USA", in a field that has them.
    fn full_name(&self, field: &Field, text: &str) -> Option<String> {
        let name = match field.base.as_str() {
            "federation" => &target::federation(self.snapshot, text)?.name,
            "allies" | "rivals" | "wars" | "location" | "mission_target" => {
                &target::nation(self.snapshot, text)?.name
            }
            _ => return None,
        };
        (fold(name) != fold(text)).then(|| name.clone())
    }

    /// Notes a value that no row has, and how `contains` read a part of an item.
    /// Returns whether a list is to be searched for the whole item: otherwise
    /// "Niger" would also find the allies of Nigeria.
    fn check_texts(
        &self,
        field: &Field,
        op: Op,
        texts: &[String],
        notes: &mut Vec<String>,
    ) -> bool {
        let mut values = BTreeSet::new();
        for row in &self.rows {
            match self.cell(field, row) {
                Cell::Text(text) => {
                    values.insert(text);
                }
                Cell::List { items, .. } => values.extend(items),
                _ => {}
            }
        }
        // A control point's text is made here and has several parts, so a search
        // for one part must not stop at the points that have nothing else.
        let is_list = field.kind == Kind::List && field.base != "control_points";
        let is_whole = |wanted: &str| values.iter().any(|value| fold(value) == wanted);
        let mut whole_items = false;
        for text in texts {
            let wanted = fold(text);
            let containing: Vec<&str> = values
                .iter()
                .filter(|value| fold(value).contains(&wanted))
                .map(String::as_str)
                .collect();
            let found = match op {
                Op::Contains => !containing.is_empty(),
                // A faction that exists but holds nothing is a plain answer.
                _ => field.kind == Kind::Faction || is_whole(&wanted),
            };
            if !found {
                notes.push(self.not_found(field, text, &values, &containing));
            } else if is_list && is_whole(&wanted) {
                whole_items = true;
                let others: Vec<&str> = containing
                    .into_iter()
                    .filter(|value| fold(value) != wanted)
                    .collect();
                if !others.is_empty() {
                    notes.push(format!(
                        "\"{text}\" matched only items of exactly that name, so not: {}.",
                        some_of(&others)
                    ));
                }
            } else if is_list {
                notes.push(format!(
                    "\"{text}\" matched as part of: {}.",
                    some_of(&containing)
                ));
            }
        }
        whole_items
    }

    /// Says that no row has `text`, and which of the `values` are like it.
    fn not_found(
        &self,
        field: &Field,
        text: &str,
        values: &BTreeSet<String>,
        containing: &[&str],
    ) -> String {
        let close = if containing.is_empty() {
            close_names(values.iter().map(String::as_str), &fold(text))
        } else {
            containing.iter().take(5).map(|s| s.to_string()).collect()
        };
        let close = if close.is_empty() {
            String::new()
        } else {
            format!(" Close values: {}.", close.join(", "))
        };
        let is_nation = field.base == "location" && target::nation(self.snapshot, text).is_some();
        let why = if is_nation {
            "a place on Earth is given without its nation. Ask by city or region."
        } else {
            "check the spelling."
        };
        format!(
            "No row is known to have \"{text}\" in `{}`: {why}{close}",
            field.label
        )
    }

    pub fn judge(&self, filter: &Filter, row: &Value) -> Verdict {
        let yes = |holds: bool| if holds { Verdict::Yes } else { Verdict::No };
        let cell = self.comparable(&filter.field, row);
        let negated = filter.op == Op::NotEqual;
        match (&filter.wanted, &cell) {
            (
                Wanted::Unknown(asked),
                Cell::Unknown | Cell::List { partial: true, .. } | Cell::Map { partial: true, .. },
            ) => yes(*asked),
            (Wanted::Unknown(asked), _) => yes(!asked),
            (_, Cell::Unknown) => Verdict::Unknown,
            // An empty list that may be incomplete does not mean none.
            (Wanted::Nothing, Cell::List { items, partial }) => match items.is_empty() {
                true if *partial => Verdict::Unknown,
                is_empty => yes(is_empty != negated),
            },
            (Wanted::Nothing, cell) => yes(matches!(cell, Cell::Nothing) != negated),
            (_, Cell::Nothing) => match filter.op {
                Op::Less | Op::AtMost | Op::More | Op::AtLeast => Verdict::NothingToCompare,
                _ => yes(negated),
            },
            (Wanted::Numbers(wanted), Cell::Number(n)) => yes(match filter.op {
                Op::Less => *n < wanted[0],
                Op::AtMost => *n <= wanted[0],
                Op::More => *n > wanted[0],
                Op::AtLeast => *n >= wanted[0],
                _ => wanted.contains(n) != negated,
            }),
            (Wanted::Flag(wanted), Cell::Flag(flag)) => yes((wanted == flag) != negated),
            (Wanted::Texts(wanted), Cell::Text(text)) => {
                let text = fold(text);
                yes(match filter.op {
                    Op::Contains => text.contains(&wanted[0]),
                    _ => wanted.contains(&text) != negated,
                })
            }
            (Wanted::Texts(wanted), Cell::List { items, partial }) => {
                let holds = items.iter().any(|item| match filter.whole_items {
                    true => fold(item) == wanted[0],
                    false => fold(item).contains(&wanted[0]),
                });
                match holds {
                    false if *partial => Verdict::Unknown,
                    holds => yes(holds),
                }
            }
            // `filter` accepts only values of the field's kind.
            _ => Verdict::Unknown,
        }
    }
}

/// The first few, saying how many more there are.
fn some_of(values: &[&str]) -> String {
    let few = values.iter().take(FEW).copied().collect::<Vec<_>>();
    match values.len() - few.len() {
        0 => few.join(", "),
        more => format!("{}, and {more} more", few.join(", ")),
    }
}

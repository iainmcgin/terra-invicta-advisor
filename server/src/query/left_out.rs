//! The rows that an answer leaves out, and why.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::FEW;
use super::values::{called, is_temporary};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Why {
    MayMatch,
    NothingToCompare,
    RankUnknown,
    NothingToRank,
}

/// The rows an answer leaves out for a reason other than a plain mismatch.
#[derive(Default)]
pub(super) struct LeftOut {
    groups: BTreeMap<(Why, String), Vec<String>>,
    pub has_temporary_id: bool,
}

impl LeftOut {
    pub fn add(&mut self, why: Why, fields: &BTreeSet<&str>, row: &Value) {
        let fields: Vec<String> = fields.iter().map(|field| format!("`{field}`")).collect();
        let rows = self.groups.entry((why, fields.join(" and "))).or_default();
        rows.push(called(row));
        self.has_temporary_id |= is_temporary(row);
    }

    pub fn count(&self, why: Why) -> usize {
        let of_kind = self.groups.iter().filter(|((reason, _), _)| *reason == why);
        of_kind.map(|(_, rows)| rows.len()).sum()
    }

    pub fn show(&self) -> Value {
        let groups = self.groups.iter().map(|((why, fields), rows)| {
            let why = match why {
                Why::MayMatch => format!("May match: {fields} unknown."),
                Why::NothingToCompare => {
                    format!("No match: {fields} is none, so there is nothing to compare.")
                }
                Why::RankUnknown => format!("Matched, but not ranked or listed: {fields} unknown."),
                Why::NothingToRank => {
                    format!("Matched, but not ranked or listed: {fields} is none.")
                }
            };
            let mut group = json!({ "why": why, "count": rows.len() });
            if rows.len() <= FEW {
                group["names"] = json!(rows);
            }
            group
        });
        groups.collect()
    }
}

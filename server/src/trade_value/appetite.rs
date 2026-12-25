//! What each faction wants, from the game's files.
//!
//! A faction has three sets of these numbers. `TIFactionState.CompleteObjective` changes from one
//! to the next with the story. The player cannot see that of another faction, so all three are
//! used.

use std::path::Path;

use serde_json::Value;

use super::model::Appetite;
use crate::names::fold;
use crate::rules::records;
use crate::templates::{Record, text};

const FACTIONS: &str = "TIFactionTemplate.json";
const IDEOLOGIES: &str = "TIFactionIdeologyTemplate.json";

#[derive(Debug)]
pub(super) struct Wants {
    /// The different sets, in the order of the file: a faction begins with the first.
    pub sets: Vec<Appetite>,
    /// The place of the ideology, for [`Wants::distance`].
    place: [f64; 3],
}

impl Wants {
    /// `TINationState.GetIdeologicalDistance`.
    pub fn distance(&self, other: &Self) -> f64 {
        let squares = self.place.iter().zip(other.place);
        squares.map(|(a, b)| (a - b).powi(2)).sum::<f64>().sqrt()
    }
}

pub(super) struct Files {
    factions: Vec<Record>,
    ideologies: Vec<Record>,
}

impl Files {
    pub fn read(templates: &Path) -> Result<Self, String> {
        Ok(Self {
            factions: records(&templates.join(FACTIONS))?,
            ideologies: records(&templates.join(IDEOLOGIES))?,
        })
    }

    /// Returns the wants of a faction, by the English name that the game shows.
    pub fn of(&self, faction: &str) -> Result<Wants, String> {
        let not_there = || format!("What {faction} wants is not in the game's {FACTIONS}.");
        let named = |f: &&Record| fold(text(f, "friendlyName")) == fold(faction);
        let record = self.factions.iter().find(named).ok_or_else(not_there)?;
        let ideology = text(record, "ideologyName");
        let ideology = self
            .ideologies
            .iter()
            .find(|i| text(i, "dataName") == ideology);
        let place = ideology.and_then(|i| i.get("ideologyCoordinates"));
        let place = place.ok_or_else(not_there)?;
        let place = ["x", "y", "z"].map(|axis| place[axis].as_f64().unwrap_or(0.0));
        let listed = record.get("AIValues").and_then(Value::as_array);
        let listed: Vec<&Value> = listed.into_iter().flatten().collect();
        let mut sets: Vec<Appetite> = Vec::new();
        for values in listed {
            let set = read(values, place[1] < 0.0).ok_or_else(not_there)?;
            if !sets.contains(&set) {
                sets.push(set);
            }
        }
        match sets.is_empty() {
            true => Err(not_there()),
            false => Ok(Wants { sets, place }),
        }
    }
}

fn read(values: &Value, cynical: bool) -> Option<Appetite> {
    let number = |name: &str| values[name].as_f64();
    Some(Appetite {
        money: number("gatherMoney")?,
        influence: number("gatherInfluence")?,
        operations: number("gatherOps")?,
        science: number("gatherScience")?,
        facilities: number("wantSpaceFacilities")?,
        space_war: number("wantSpaceWarCapability")?,
        councilors: number("protectCouncilors")?,
        human_life: number("protectHumanLife")?,
        popularity: number("wantPopularity")?,
        earth_war: number("wantEarthWarCapability")?,
        cynical,
    })
}

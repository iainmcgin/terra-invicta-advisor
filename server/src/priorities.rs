//! What a national priority costs and gives, from the installed game's files.

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;

use crate::contract::Nation;
use crate::rules::records;
use crate::templates::Record;

/// The name of each cost in the game's file, by the name of the priority on the screen.
const COSTS: [(&str, &str); 8] = [
    ("Boost", "priority_BOO"),
    ("Mission Control", "priority_MC"),
    ("Funding", "priority_DEV"),
    ("Found Space Program", "priority_FLI"),
    ("Knowledge", "priority_KNO"),
    ("Build Army", "priority_ARM"),
    ("Build Navy", "priority_NAV"),
    ("Found Military", "priority_FMI"),
];

/// The Boost a month that a new space program gives at once: 0.1 a year
/// (`TINationState.GrantSpaceFlightProgram`).
pub(crate) const FROM_A_NEW_PROGRAM: f64 = 0.1 / 12.0;

pub(crate) struct Priorities {
    config: Record,
    /// The Boost latitude by the `dataName` of a region, or why the files with them cannot be read.
    latitudes: Result<HashMap<String, f64>, String>,
}

/// What one completed Boost priority adds to a nation's Boost a month.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Gain {
    /// The gain in the region nearest the equator.
    pub high: f64,
    /// The gain in the region furthest from the equator.
    pub low: f64,
    /// Whether this server worked it out, because the file does not have what the game shows.
    pub worked_out: bool,
}

impl Priorities {
    pub fn read(templates: &Path) -> Result<Self, String> {
        let config = records(&templates.join("TIGlobalConfig.json"))?;
        let config = config
            .into_iter()
            .next()
            .ok_or("TIGlobalConfig.json is empty.")?;
        // Only some nations need them, so the rest works without.
        let latitudes = latitudes(templates);
        Ok(Self { config, latitudes })
    }

    pub fn cost(&self, priority: &str) -> Option<f64> {
        let (_, name) = COSTS.iter().find(|(shown, _)| *shown == priority)?;
        let set = self.config.get(*name).and_then(Value::as_f64);
        // Only this one is missing from the installed file: the constructor of
        // `TIGlobalConfig` sets it.
        let set = set.or((priority == "Found Military").then_some(40.0));
        set.filter(|cost| *cost > 0.0)
    }

    /// Returns a constant of the game. The file can set what the code has as a default.
    fn constant(&self, name: &str, default: f64) -> f64 {
        let set = self.config.get(name).and_then(Value::as_f64);
        set.unwrap_or(default)
    }

    /// `TINationState.OnBoostPriorityComplete`: (4 - |latitude| / 25) x 0.1 a year. The
    /// changes of 12 nations from 1 to 16 February 2027 agree.
    fn at_latitude(&self, latitude: f64) -> f64 {
        let equator = self.constant("boostPriorityIncreaseAtEquator", 4.0);
        let divisor = self.constant("boostLatitudeDivisor", 25.0);
        let tons = self.constant("spaceResourceToTons", 0.1);
        (equator - latitude.abs() / divisor) * tons / 12.0
    }

    /// Returns the gain as the game shows it, or worked out from the regions. `None` if neither is
    /// known.
    pub fn boost_gain(&self, nation: &Nation) -> Option<Gain> {
        if let Some(high) = nation.boost_per_completion {
            return Some(Gain {
                high,
                low: nation.boost_per_completion_low.unwrap_or(high),
                worked_out: false,
            });
        }
        self.boost_from_regions(nation)
    }

    /// Returns why the Boost that one completion gives is not known for some of `nations`: the
    /// error of a file that they need.
    pub fn boost_problem(&self, nations: &[&Nation]) -> Option<String> {
        let why = self.latitudes.as_ref().err()?;
        let needs = |n: &&Nation| n.boost_per_completion.is_none() && n.regions.is_some();
        nations
            .iter()
            .any(needs)
            .then(|| format!("How much Boost one priority gives in some nations: {why}"))
    }

    pub fn boost_from_regions(&self, nation: &Nation) -> Option<Gain> {
        let regions = nation.regions.as_ref().filter(|list| !list.is_empty())?;
        let latitudes = self.latitudes.as_ref().ok()?;
        let gains = regions.iter().map(|region| {
            let latitude = latitudes.get(region)?;
            Some(self.at_latitude(*latitude))
        });
        // A gain that is not known can be the best.
        let gains: Vec<f64> = gains.collect::<Option<_>>()?;
        Some(Gain {
            high: gains.iter().copied().fold(f64::MIN, f64::max),
            low: gains.iter().copied().fold(f64::MAX, f64::min),
            worked_out: true,
        })
    }

    /// Returns the Money a month of one completed Funding priority:
    /// `TINationState.spaceFundingPriorityIncomeChange`. In the changes of 14 nations from 1 to 16
    /// February 2027, each is a whole number of these.
    pub fn funding_gain(&self, nation: &Nation) -> f64 {
        let base = self.constant("fundingPriorityBaseIncomeIncrease", 10.0);
        (base + nation.control_points.len() as f64) / 12.0
    }

    /// Returns the education that one completed Knowledge priority adds:
    /// `TINationState.knowledgePriorityEducationChange`.
    pub fn education_gain(&self, population: f64, education: f64) -> f64 {
        let step = self.constant("knowledgePriorityEducationIncrease", 0.005);
        let power = self.constant("populationBasedIPEffectScaling", -0.35);
        let by_size = (population / 50e6).powf(power);
        let from = match education {
            e if e < 8.5 => 8.5,
            e if e >= 12.0 => 12.0,
            _ => return step * by_size,
        };
        step * by_size * from / education.max(1.0)
    }
}

/// Returns the research a month that a nation makes, before the bonus of an adviser.
///
/// With the numbers of all 174 nations on 1 and on 16 February 2027 this is within 1% of the
/// exported research.
pub(crate) fn research_by_rule(nation: &Nation, education: f64, cohesion: f64, unrest: f64) -> f64 {
    let people = nation.population;
    let wealth = nation.per_capita_gdp / 15_000.0;
    let wealth = match wealth <= 2.0 {
        true => wealth.max(0.0).powf(0.6),
        false => 2f64.powf(0.6) * (1.0 + 0.6 * (wealth / 2.0).ln()),
    };
    let taught = people / 1e6 * wealth * education * education.min(12.0);
    let taught = taught * nation.democracy.max(1.0).powf(1.0 / 6.0) * 0.0075;
    let basic = nation.control_points.len() as f64 + education + nation.democracy / 2.0;
    let all = taught + basic.min(people / 5_000.0);
    all * (1.25 - (cohesion - 5.0).abs() / 10.0) * (1.0 - unrest * unrest * 0.01)
}

/// Returns the most that Funding priorities can reach: as exported, or
/// `TINationState.maxFunding_year`.
pub(crate) fn funding_limit_month(nation: &Nation) -> f64 {
    let limit = nation.funding_limit_month;
    limit.unwrap_or(0.005 * nation.gdp / 1e6 / 12.0)
}

/// Returns the points gathered for the next completion of an open priority, or `None` if they are
/// not known.
pub(crate) fn progress(nation: &Nation, priority: &str) -> Option<f64> {
    let progress = nation.priority_progress.as_ref()?;
    match progress.get(priority) {
        Some(points) => Some(*points),
        // It can have points that the screen hides while there is no space program.
        None if priority == "Boost" && nation.space_program != Some(true) => None,
        None => Some(0.0),
    }
}

fn latitudes(templates: &Path) -> Result<HashMap<String, f64>, String> {
    let text = |record: &Record, field: &str| {
        let text = record.get(field).and_then(Value::as_str);
        text.map(str::to_string)
    };
    let map = records(&templates.join("TIMapRegionTemplate.json"))?;
    let of_map: HashMap<String, f64> = map
        .iter()
        .filter_map(|r| Some((text(r, "dataName")?, r.get("boostLatitude")?.as_f64()?)))
        .collect();
    let regions = records(&templates.join("TIRegionTemplate.json"))?;
    let latitudes = regions.iter().filter_map(|r| {
        let latitude = of_map.get(&text(r, "mapRegionName")?)?;
        Some((text(r, "dataName")?, *latitude))
    });
    Ok(latitudes.collect())
}

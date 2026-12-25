//! The texts that the game shows for the effects of techs and projects.
//!
//! `TITechTemplate.BenefitsDescription` and `TIProjectTemplate.BenefitsDescription`
//! print `TIEffectTemplate.description(player's faction, null)` for every effect,
//! without a condition. So whoever is shown the tech or project is shown these texts. Pass only an
//! effect of a shown record to this module.
//!
//! All of it comes from the disassembly of game version 1.0.65. The one text compared
//! with the running game is Effect_SpaceTugs, "11%".

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use crate::rules::{MISSING_TEXT, NOT_AVAILABLE, fill, plain, records, text_lines};
use crate::templates::{Record, text, unusable};

const EFFECT_FILE: &str = "TIEffectTemplate";
const REGION_FILE: &str = "TIRegionTemplate";
const TRAIT_FILE: &str = "TITraitTemplate";

/// Icons that stand for a word: `produce 15% more <icon>`.
const RESOURCE_ICONS: [(&str, &str); 5] = [
    ("water", "Water"),
    ("volatiles", "Volatiles"),
    ("metal", "Metals"),
    ("metal_noble", "Noble Metals"),
    ("radioactive", "Fissiles"),
];

/// `TIEffectTemplate.description` fills the placeholders 0 to 29.
const PLACEHOLDERS: usize = 30;

/// Replaces each effect in `answer`, the answer for one shown record, by its id and
/// text. `faction` is the player's.
pub(crate) fn add_texts(templates: &Path, answer: &mut Value, faction: Option<&str>) {
    let Some(effects) = answer.get("effects").and_then(Value::as_array) else {
        return;
    };
    if effects.is_empty() {
        return;
    }
    let ids = effects.iter().map(|id| id.as_str().unwrap_or_default());
    match Files::read(templates) {
        Ok(files) => {
            let described = ids.map(|id| {
                let mut effect = json!({ "id": id, "text": files.describe(id, faction) });
                if let Some(exact) = files.exact(id) {
                    effect["exact"] = json!(exact);
                }
                effect
            });
            answer["effects"] = described.collect();
        }
        Err(error) => {
            answer["effects"] = ids.map(|id| json!({ "id": id })).collect();
            answer["effects_note"] = json!(format!("The effects have no texts here. {error}"));
        }
    }
}

pub(crate) struct Files<'a> {
    templates: &'a Path,
    records: Vec<Record>,
    texts: HashMap<String, String>,
}

impl<'a> Files<'a> {
    pub(crate) fn read(templates: &'a Path) -> Result<Self, String> {
        Ok(Self {
            templates,
            records: records(&templates.join(format!("{EFFECT_FILE}.json")))?,
            texts: texts(templates, EFFECT_FILE)?,
        })
    }

    /// Returns the effect's line on the game's screen, or `None` if the game leaves the line out.
    /// Some texts are only `<skip/>`, which `LocalizationManager.ProcessLocEntry` empties.
    fn describe(&self, id: &str, faction: Option<&str>) -> Option<String> {
        let effect = self.records.iter().find(|r| text(r, "dataName") == id);
        let raw = self.texts.get(&format!("{EFFECT_FILE}.description.{id}"));
        let (Some(effect), Some(raw)) = (effect, raw) else {
            return Some(MISSING_TEXT.to_string());
        };
        let mut line = fill(raw, &self.placeholders(effect, raw, faction));
        for (icon, word) in RESOURCE_ICONS {
            line = line.replace(&format!("<sprite name=\"{icon}\">"), word);
        }
        let line = plain(&line);
        // The game starts each line with a dash as a bullet.
        let line = line.strip_prefix('-').unwrap_or(&line).trim();
        (!line.is_empty()).then(|| line.to_string())
    }

    /// Returns the effect's line, with the exact value if the game rounds it a lot.
    pub(crate) fn line(&self, id: &str, faction: Option<&str>) -> Option<String> {
        let line = self.describe(id, faction)?;
        Some(match self.exact(id) {
            Some(exact) => format!("{line} (exactly {exact})"),
            None => line,
        })
    }

    /// Returns the percentage in the effect's line before the game rounds it, if rounding changes
    /// it by more than a tenth: the game shows 0.5% as 1%.
    fn exact(&self, id: &str) -> Option<String> {
        let effect = self.records.iter().find(|r| text(r, "dataName") == id)?;
        let raw = self.texts.get(&format!("{EFFECT_FILE}.description.{id}"))?;
        let value = effect.get("value").and_then(Value::as_f64)? as f32;
        let used = (0..PLACEHOLDERS).filter(|i| raw.contains(&format!("{{{i}}}")));
        let exact = used.filter_map(|i| fraction(i, value)).find(|fraction| {
            let exact = seven_digits(*fraction) * 100.0;
            fraction.is_finite() && (half_away(exact) - exact).abs() > exact.abs() / 10.0
        })?;
        let exact = format!("{:.3}", seven_digits(exact) * 100.0);
        Some(format!(
            "{}%",
            exact.trim_end_matches('0').trim_end_matches('.')
        ))
    }

    /// Returns what `TIEffectTemplate.description` puts in each placeholder.
    ///
    /// One that needs a nation, a councilor or a second target has no value here, and says so.
    /// Those are for narrative events: no tech or project uses one.
    fn placeholders(&self, effect: &Record, raw: &str, faction: Option<&str>) -> Vec<String> {
        // The game keeps both as 32-bit numbers, which can decide how one is rounded.
        let field = |name| effect.get(name).and_then(Value::as_f64).map(|n| n as f32);
        let value = field("value");
        let of = |show: fn(f32) -> Option<String>| value.and_then(show);
        (0..PLACEHOLDERS)
            .map(|i| match i {
                0 => of(number),
                7 => field("duration_months").and_then(number),
                13 if raw.contains("{13}") => self.name(text(effect, "strValue")),
                14 => faction.map(str::to_string),
                19 => of(|v| number(-v)),
                28 | 29 => value.and_then(|v| signed_percent(fraction(i, v)?)),
                _ => value.and_then(|v| percent(fraction(i, v)?)),
            })
            .map(|value| value.unwrap_or_else(|| NOT_AVAILABLE.to_string()))
            .collect()
    }

    /// Returns the on-screen name of the region or trait that an effect names. A map region is
    /// called what the region on it is: `TIMapRegionTemplate.get_displayName`,
    /// `GameStateManager.MapRegionLookup`, `TIRegionState.InitWithTemplate`.
    fn name(&self, id: &str) -> Option<String> {
        if !id.starts_with("map_") {
            let traits = texts(self.templates, TRAIT_FILE).ok()?;
            return traits
                .get(&format!("{TRAIT_FILE}.displayName.{id}"))
                .cloned();
        }
        let regions = records(&self.templates.join(format!("{REGION_FILE}.json"))).ok()?;
        let names = texts(self.templates, REGION_FILE).ok()?;
        // Starting scenarios have regions of their own on the same map region.
        let mut found = regions
            .iter()
            .filter(|region| text(region, "mapRegionName") == id)
            .map(|region| {
                let alias = text(region, "localizationAlias");
                let key = if alias.is_empty() {
                    text(region, "dataName")
                } else {
                    alias
                };
                names.get(&format!("{REGION_FILE}.displayName.{key}"))
            });
        let name = found.next()??;
        found.all(|other| other == Some(name)).then(|| name.clone())
    }
}

/// Returns what a placeholder for a percentage shows, as a fraction.
fn fraction(placeholder: usize, value: f32) -> Option<f32> {
    match placeholder {
        3 | 29 => Some(value),
        4 => Some(1.0 - value),
        8 | 28 => Some(value - 1.0),
        18 => Some(1.0 / value - 1.0),
        25 => Some(value.abs()),
        27 => Some(1.0 - 1.0 / value),
        _ => None,
    }
}

/// Returns the English texts of one file, by key.
pub(crate) fn texts(templates: &Path, file: &str) -> Result<HashMap<String, String>, String> {
    let path = templates.join(format!("../Localization/en/{file}.en"));
    let bytes = fs::read(&path).map_err(|e| unusable(&path, &e.to_string()))?;
    let mut texts = HashMap::new();
    for (key, value) in text_lines(&String::from_utf8_lossy(&bytes)) {
        texts.entry(key.to_string()).or_insert(value);
    }
    Ok(texts)
}

/// `TIUtilities.FormatBigOrSmallNumber(value, 1, 7, 0, false, false)`. `None` from 1,000
/// up, which the game shortens in a way that no tech or project needs.
fn number(value: f32) -> Option<String> {
    if !value.is_finite() || value.abs() >= 1000.0 {
        return None;
    }
    // `Utilities.VariableTruncate`, then `TIUtilities.DecimalPlaces`.
    let value = (1e7 * value).trunc() / 1e7;
    let size = f64::from(value.abs());
    let places = if size == size.trunc() {
        0
    } else {
        let limits = [1.0, 0.1_f32, 0.01, 0.001, 0.0001, 0.000_01].map(f64::from);
        let places = limits.iter().position(|limit| size > *limit);
        1 + places.unwrap_or(limits.len())
    };
    let shown = rounded(value, places);
    Some(if shown.contains('.') {
        shown
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    } else {
        shown
    })
}

/// `FloatExtensions.ToPercent` with the format `P0`, without the space that it removes.
fn percent(value: f32) -> Option<String> {
    // From 1,000% up there would be a separator.
    (value.is_finite() && value.abs() < 9.99).then(|| format!("{}%", hundredths(value)))
}

/// The same with the format `+0%;-0%;0%`.
fn signed_percent(value: f32) -> Option<String> {
    let shown = percent(value)?;
    let plus = !shown.starts_with(['-', '0']);
    Some(if plus { format!("+{shown}") } else { shown })
}

fn hundredths(value: f32) -> String {
    let percent = seven_digits(value) * 100.0;
    without_minus_zero(half_away(percent)).to_string()
}

fn rounded(value: f32, places: usize) -> String {
    let scale = 10_f64.powi(places as i32);
    let value = half_away(seven_digits(value) * scale) / scale;
    format!("{:.places$}", without_minus_zero(value))
}

/// Returns the number that .NET prints for a 32-bit number, from its first seven digits: 0.35 and
/// not 0.3499999.
fn seven_digits(value: f32) -> f64 {
    format!("{value:.6e}").parse().unwrap_or_default()
}

/// Rounds to a whole number, halves away from 0. The first step takes off what the multiplication
/// by a power of ten added.
fn half_away(value: f64) -> f64 {
    ((value * 1e6).round() / 1e6).round()
}

fn without_minus_zero(value: f64) -> f64 {
    if value == 0.0 { 0.0 } else { value }
}

#[cfg(test)]
mod tests;

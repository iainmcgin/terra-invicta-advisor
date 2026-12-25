//! What a councilor's trait does, with the parts that
//! `TITraitTemplate.fullTraitSummary` puts on the screen.

use std::collections::HashMap;

use serde_json::Value;

use crate::templates::{Record, text};

/// Adds the parts that need the game's text files or are lists of objects.
/// `rules` has the text of each special rule. The screen omits a rule whose text is
/// `<skip/>`, so this leaves it out too.
pub(crate) fn explain(record: &mut Record, description: &str, rules: &HashMap<String, String>) {
    let list = |field: &str, words: fn(&Record) -> Option<String>| -> Value {
        let items = record.get(field).and_then(Value::as_array);
        let items = items.into_iter().flatten().filter_map(Value::as_object);
        items.filter_map(words).collect::<Vec<_>>().into()
    };
    let parts = [
        ("description", description.into()),
        ("attribute_changes", list("statMods", attribute_change)),
        ("priority_bonuses", list("priorityBonuses", priority_bonus)),
        ("detection", detection(record, rules).into()),
        ("cannot_go", cannot_go(record, rules).into()),
        ("special_rule", special_rule(record, rules).into()),
        (
            "augmentation_xp_cost",
            record.get("XPModifier").and_then(percent).into(),
        ),
    ];
    for (field, value) in parts {
        let is_empty = value.is_null() || value.as_array().is_some_and(Vec::is_empty);
        if !is_empty {
            record.insert(field.to_string(), value);
        }
    }
}

/// `TIGlobalConfig.HighUnrestDefinition`, from its constructor. The file does not set it.
pub(crate) const HIGH_UNREST: &str = "6.0";

/// Returns the Investigation of the councilor when looking for others, and the Espionage when
/// others look.
fn detection(record: &Record, rules: &HashMap<String, String>) -> Vec<String> {
    let words = |field: &str, above: &str, below: &str| {
        let value = record.get(field).and_then(Value::as_f64)?;
        let text = match value {
            v if v > 0.0 => rules.get(above)?,
            v if v < 0.0 => rules.get(below)?,
            _ => return None,
        };
        Some(text.replace("{0}", &value.to_string()))
    };
    let own = words("detectionInvBonus", "DetectionBonus", "DetectionMalus");
    // The game's names are from the other side: a councilor who hides well is their malus.
    let others = words(
        "detectionEspBonus",
        "EnemyDetectionMalus",
        "EnemyDetectionBonus",
    );
    own.into_iter().chain(others).collect()
}

/// `TITraitTemplate.RestrictedLocationString`.
fn cannot_go(record: &Record, rules: &HashMap<String, String>) -> Option<String> {
    let text = rules.get(text(record, "restrictedLocations"))?;
    Some(text.replace("{0}", HIGH_UNREST).replace("{1}", "unrest"))
}

fn percent(fraction: &Value) -> Option<String> {
    let percent = (fraction.as_f64()? * 100.0).round();
    Some(format!("{percent:+}%"))
}

fn priority_bonus(bonus: &Record) -> Option<String> {
    let percent = percent(bonus.get("bonus")?)?;
    Some(format!("{} {percent}", text(bonus, "priority")))
}

fn special_rule(record: &Record, rules: &HashMap<String, String>) -> Option<String> {
    let rule = rules.get(text(record, "specialTraitRule"))?;
    let value = record
        .get("specialTraitRuleValue")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    let rule = rule
        .replace("{0}", &value.to_string())
        .replace("{1}", &format!("{value}%"));
    let rule = rule.trim_start_matches('-').trim();
    (rule != "<skip/>").then(|| rule.to_string())
}

/// Writes an entry such as "+2 Persuasion if the nation's democracy >= 6". The game's file has
/// entries without an attribute, which the screen skips.
fn attribute_change(change: &Record) -> Option<String> {
    let attribute = Some(text(change, "stat")).filter(|stat| !stat.is_empty())?;
    let value = text(change, "strValue");
    let mut words = match text(change, "operation") {
        "Additive" if value.starts_with('-') => format!("{value} {attribute}"),
        "Additive" => format!("+{value} {attribute}"),
        "SetToFixedValue" | "SetToAnotherAttribute" => format!("{attribute} is set to {value}"),
        other => format!("{attribute}: {other} {value}"),
    };
    if let Some(condition) = change.get("condition").and_then(Value::as_object) {
        words.push_str(" if ");
        words.push_str(&in_words(condition));
    }
    Some(words)
}

fn in_words(condition: &Record) -> String {
    let value = text(condition, "strValue");
    let sign = match text(condition, "sign") {
        "LessThan" => "<",
        "LessThanOrEqualTo" => "<=",
        "EqualTo" => "=",
        "GreaterThanOrEqualTo" => ">=",
        "GreaterThan" => ">",
        _ => return UNKNOWN_CONDITION.to_string(),
    };
    let kind = text(condition, "$type");
    if let Some(measure) = kind.strip_prefix("TINationCondition_f") {
        return format!("the nation's {} {sign} {value}", measure.to_lowercase());
    }
    let is_true = sign == "=" && value.eq_ignore_ascii_case("true");
    match kind {
        "TICouncilorCondition_bInHomeNation" if is_true => "in the home nation".to_string(),
        "TIGlobalCondition_bNuclearWeaponsUsed" if is_true => {
            "nuclear weapons have been used".to_string()
        }
        "TIFactionCondition_efResourceValue" => {
            format!("the faction's {} {sign} {value}", text(condition, "strIdx"))
        }
        _ => UNKNOWN_CONDITION.to_string(),
    }
}

const UNKNOWN_CONDITION: &str = "a condition holds that this server cannot put into words";

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn explained(record: Value) -> Record {
        let Value::Object(mut record) = record else {
            panic!("not a record")
        };
        let rules = HashMap::from([
            ("Quiet".to_string(), "<skip/>".to_string()),
            ("Mourns".to_string(), "-Suffers {0} Loyalty.  ".to_string()),
            ("Lucky".to_string(), "-More by {1}.".to_string()),
        ]);
        explain(&mut record, "Words.", &rules);
        record
    }

    #[test]
    fn attribute_changes_say_when_they_apply() {
        let condition = |kind: &str, sign: &str, value: &str| json!({ "$type": kind, "sign": sign, "strIdx": "Money", "strValue": value });
        let change = |operation: &str, value: &str, condition: Value| {
            json!({ "stat": "Security", "operation": operation, "strValue": value,
                    "condition": condition })
        };
        let changes = json!([
            { "stat": "Science", "operation": "Additive", "strValue": "2" },
            {},
            { "condition": { "strValue": "1" } },
            change("Additive", "-1", condition("TINationCondition_fUnrest", "LessThanOrEqualTo", "1")),
            change("Additive", "1", condition("TICouncilorCondition_bInHomeNation", "EqualTo", "TRUE")),
            change("Additive", "-4", condition("TIFactionCondition_efResourceValue", "LessThanOrEqualTo", "0")),
            change("SetToFixedValue", "12", Value::Null),
            change("Additive", "1", condition("TINewCondition", "EqualTo", "TRUE")),
        ]);
        assert_eq!(
            explained(json!({ "statMods": changes }))["attribute_changes"],
            json!([
                "+2 Science",
                "-1 Security if the nation's unrest <= 1",
                "+1 Security if in the home nation",
                "-4 Security if the faction's Money <= 0",
                "Security is set to 12",
                format!("+1 Security if {UNKNOWN_CONDITION}"),
            ])
        );
    }

    #[test]
    fn a_rule_has_the_text_of_the_screen_or_is_left_out() {
        let rule = |name: &str, value: i64| {
            let record = json!({ "specialTraitRule": name, "specialTraitRuleValue": value });
            explained(record).get("special_rule").cloned()
        };
        assert_eq!(rule("Mourns", -2), Some(json!("Suffers -2 Loyalty.")));
        assert_eq!(rule("Lucky", 10), Some(json!("More by 10%.")));
        assert_eq!(rule("Quiet", 1), None);
        assert_eq!(rule("Added by an update", 1), None);
    }

    #[test]
    fn detection_and_places_have_the_text_of_the_screen() {
        let rules = [
            ("DetectionMalus", "{0} when detecting"),
            ("EnemyDetectionMalus", "+{0} when being detected"),
            (
                "HighUnrestNations",
                "Not in nations with {1} of {0} or higher",
            ),
        ];
        let rules = rules.map(|(key, text)| (key.to_string(), text.to_string()));
        let Value::Object(mut record) = json!({
            "detectionInvBonus": -2, "detectionEspBonus": 3, "restrictedLocations": "HighUnrestNations",
        }) else {
            panic!("not a record")
        };
        explain(&mut record, "", &HashMap::from(rules));
        assert_eq!(
            record["detection"],
            json!(["-2 when detecting", "+3 when being detected"])
        );
        assert_eq!(
            record["cannot_go"],
            "Not in nations with unrest of 6.0 or higher"
        );
    }

    #[test]
    fn bonuses_have_a_sign() {
        let record = explained(json!({
            "priorityBonuses": [{ "priority": "Unity", "bonus": -0.02 }], "XPModifier": 0.1,
        }));
        assert_eq!(record["priority_bonuses"], json!(["Unity -2%"]));
        assert_eq!(record["augmentation_xp_cost"], "+10%");
        assert_eq!(record["description"], "Words.");
    }
}

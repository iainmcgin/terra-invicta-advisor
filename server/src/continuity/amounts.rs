//! The present amounts that a condition names, such as "the Boost stock reaches 25". The reader
//! judges whether it is met, because the wording can leave doubt.

use crate::campaign::player;
use crate::changes::mentions;
use crate::contract::Snapshot;
use crate::control_points;
use crate::missions::known_stock;
use crate::rounding::round1;

/// The resources as the game calls them, and as people write them.
const RESOURCES: [(&str, &str); 10] = [
    ("Money", "money"),
    ("Influence", "influence"),
    ("Operations", "operations"),
    ("Boost", "boost"),
    ("Water", "water"),
    ("Volatiles", "volatiles"),
    ("Metals", "metals"),
    ("NobleMetals", "noble metals"),
    ("Fissiles", "fissiles"),
    ("Research", "research"),
];

/// Returns the amounts of the resources that stand with a number in one part of the sentence.
/// `None` if there is none.
pub(super) fn now(s: &Snapshot, revisit: &str) -> Option<String> {
    let me = player(s)?;
    let stock = known_stock(s);
    let mut found: Vec<String> = Vec::new();
    let mut add = |text: String| {
        if !found.contains(&text) {
            found.push(text);
        }
    };
    for part in parts(s, revisit) {
        let words = format!(" {} ", words(&part).join(" "));
        let has = |name: &str| words.contains(&format!(" {name} "));
        let mission_control = has("mission control");
        if mission_control {
            let used = me.mission_control_used.zip(me.mission_control_capacity);
            add(
                used.map_or("mission control not known".into(), |(used, all)| {
                    format!("mission control: {} of {} used", round1(used), round1(all))
                }),
            );
        }
        if !mission_control && (has("capacity") || has("control points") || has("control point")) {
            let budget = control_points::budget(s);
            let number = |field: &str| budget[field].as_f64();
            add(match number("use").zip(number("capacity")) {
                Some((used, capacity)) => {
                    let (off, side) = match used - capacity {
                        over if over > 0.0 => (over, "over"),
                        under => (-under, "free"),
                    };
                    format!(
                        "control points: use {} of capacity {}, {} {side}",
                        round1(used),
                        round1(capacity),
                        round1(off)
                    )
                }
                None => "control point capacity not known".into(),
            });
        }
        for (name, written) in RESOURCES {
            // "Noble metals" are not "metals".
            if !has(written) || (name == "Metals" && has("noble metals")) {
                continue;
            }
            let income = me.monthly_income.as_ref().and_then(|all| all.get(name));
            let income = income.map(|x| format!("{} a month", round1(*x)));
            let income = income.unwrap_or("income not known".into());
            add(match stock.get(name) {
                // It is not stored.
                _ if name == "Research" => format!("{written}: {income}"),
                Some(stock) => format!("{written}: stock {}, {income}", round1(*stock)),
                None => format!("{written}: stock not known, {income}"),
            });
        }
    }
    (!found.is_empty()).then(|| format!("yours: {}", found.join("; ")))
}

/// Returns the parts of a condition, in lower case, that have a number other than a date.
///
/// The amounts here are the player's. So a part on a nation or another faction is left out, and
/// also what "and" or a comma adds to it.
fn parts(s: &Snapshot, text: &str) -> Vec<String> {
    let has_number = |part: &str| {
        let mut words = part.split_whitespace();
        words.any(|word| {
            let is_date = word.matches('-').count() == 2;
            !is_date && word.contains(|c: char| c.is_ascii_digit())
        })
    };
    let mut found = Vec::new();
    let alone = text
        .replace(". ", ";")
        .replace(" or ", ";")
        .replace(" OR ", ";");
    for sentence in alone.split([';', ':']) {
        let mut of_others = false;
        for part in sentence.replace(", ", ";").replace(" and ", ";").split(';') {
            of_others |= is_of_others(s, part);
            if !of_others && has_number(part) {
                found.push(part.to_lowercase());
            }
        }
    }
    found
}

fn is_of_others(s: &Snapshot, part: &str) -> bool {
    const OTHERS: [&str; 10] = [
        "rival", "rivals", "enemy", "enemies", "alien", "aliens", "faction", "factions", "they",
        "their",
    ];
    let me = s.player_faction.id;
    let factions = s.factions.iter().filter(|f| f.id != me);
    // Also "Academy", without the article.
    let factions = factions.map(|f| f.name.strip_prefix("The ").unwrap_or(&f.name));
    let nations = s.nations.iter().map(|n| n.name.as_str());
    let small = part.to_lowercase();
    words(&small).iter().any(|word| OTHERS.contains(word))
        || factions.chain(nations).any(|name| mentions(part, name))
}

fn words(text: &str) -> Vec<&str> {
    let words = text.split(|c: char| !c.is_alphanumeric());
    words.filter(|word| !word.is_empty()).collect()
}

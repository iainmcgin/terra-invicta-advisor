//! The table of signs: a visible fact, what it often means, how strong that is, and what else
//! it could be. Worked out by hand from nine snapshots of one campaign and the game's rules.
//!
//! Left out, since the snapshot or the history does not have what they need: a rising public
//! opinion of a rival, Influence saved over several phases, and a slower rise of Boost.

use serde_json::{Value, json};

use super::{Rival, on, tenths};
use crate::changes::{list, owner, section, text};
use crate::contract::Snapshot;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum About {
    Space,
    Earth,
    Both,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Strength {
    Strong,
    Medium,
    Weak,
}

pub(super) struct Sign {
    pub about: About,
    strength: Strength,
    fact: String,
    means: &'static str,
    or: &'static str,
}

impl Sign {
    pub fn show(&self) -> Value {
        json!({
            "fact": self.fact,
            "means": self.means,
            "strength": match self.strength {
                Strength::Strong => "strong",
                Strength::Medium => "medium",
                Strength::Weak => "weak",
            },
            "or": self.or,
        })
    }
}

pub(super) struct MissionControl {
    pub used: f64,
    pub capacity: f64,
}

impl MissionControl {
    pub fn free(&self) -> f64 {
        self.capacity - self.used
    }
}

/// Influence that counts as nothing.
const HARDLY_ANY: f64 = 5.0;
/// Money in a few days.
const LARGE_PURCHASE: f64 = 200.0;
/// The part of a tech after which its leader is likely to stay.
const NEARLY_DONE: f64 = 0.8;

const SPACE_RESOURCES: [&str; 5] = ["Water", "Volatiles", "Metals", "NobleMetals", "Fissiles"];

/// The strongest first.
pub(super) fn of(s: &Snapshot, rival: &Rival) -> Vec<Sign> {
    let mut signs = Vec::new();
    space(rival, &mut signs);
    earth(s, rival, &mut signs);
    research(rival, &mut signs);
    signs.sort_by_key(|sign| sign.strength);
    signs
}

fn space(rival: &Rival, signs: &mut Vec<Sign>) {
    use Strength::{Medium, Strong};
    let (name, watched) = (rival.name(), rival.watched);
    let mut push = |strength, fact, means, or| {
        signs.push(Sign {
            about: About::Space,
            strength,
            fact,
            means,
            or,
        });
    };
    let paid = watched.paid(name);
    if let Some(base) = paid.last() {
        let fact = format!(
            "{} appeared {}, when its Boost fell by about {} and its mission control in use rose \
             by 2",
            base.name,
            on(base.by),
            tenths(base.boost)
        );
        push(
            Strong,
            fact,
            "It founded an outpost.",
            "No other explanation is known.",
        );
    }
    if let (Some(price), Some(boost), Some(mc)) =
        (&rival.price, rival.boost(), &rival.mission_control)
    {
        if mc.free() < super::CREWED_CORE {
            let fact = format!("{} of {} mission control in use", mc.used, mc.capacity);
            push(
                Strong,
                fact,
                "It cannot found a crewed hab now.",
                "An automated core needs only 1, with a project of its own. Capacity can come back.",
            );
        } else if boost >= price.boost {
            let fact = format!(
                "It has {} Boost for a price of about {}, and {} mission control free",
                tenths(boost),
                tenths(price.boost),
                mc.free()
            );
            let projects = rival.faction.completed_projects.as_ref();
            let or = match projects.map(|all| all.iter().any(|p| p == "Project_OutpostCore")) {
                None => "It may lack the project or the survey. Both are hidden.",
                Some(true) => {
                    "It has the project for an outpost. Whether it has the survey is hidden."
                }
                Some(false) => "It lacks the project for an outpost. Its surveys are hidden.",
            };
            push(
                Strong,
                fact,
                "It can pay for a base at once. Weak as a sign that it will.",
                or,
            );
        }
    }
    // A fall that belongs to no base.
    let falls = watched.falls(name, "Boost");
    let used_changed = |after, by| {
        let mut steps = watched.steps(name, "mission_control_used");
        steps.any(|(a, from, b, to)| (a, b) == (after, by) && from != to)
    };
    if let Some(fall) = falls
        .iter()
        .rev()
        .find(|fall| !used_changed(fall.after, fall.by))
    {
        let fact = format!(
            "Boost fell by about {} {}, with the same mission control in use",
            tenths(fall.amount),
            on(fall.by)
        );
        push(
            Medium,
            fact,
            "It added a module, launched a probe, or sent a councilor to orbit.",
            "Several small launches. A new module is in the list of modules, see `changes`.",
        );
    }
    let mut capacity = watched
        .steps(name, "mission_control_capacity")
        .collect::<Vec<_>>();
    capacity.reverse();
    if let Some((after, a, by, b)) = capacity.into_iter().find(|(_, a, _, b)| b < a) {
        let lost = watched.mission_control_lost.iter();
        let explained = lost
            .into_iter()
            .any(|(date, owner)| owner == name && *date >= after && *date <= by);
        push(
            if explained { Strong } else { Medium },
            format!("Mission control capacity fell from {a} to {b} {}", on(by)),
            "It lost a control point with mission control, or one was disabled.",
            "An org changed hands.",
        );
    }
    let no_mine = |resource: &str| watched.stayed_at_zero(name, resource, 14);
    if SPACE_RESOURCES.into_iter().all(no_mine) {
        push(
            Strong,
            "Its stocks of all five space resources stayed at 0".to_string(),
            "It has no mine that runs.",
            "It uses all that it digs up, which is unlikely early in a campaign.",
        );
    }
    for (key, hab) in section(rival.now, "habs") {
        let Some(old) = section(&watched.first, "habs").get(key) else {
            continue;
        };
        let is_same = text(hab, "faction") == name && text(old, "faction") == name;
        let (before, now) = (list(old, "modules").len(), list(hab, "modules").len());
        if is_same && text(hab, "type") == "Station" && old["modules"].is_array() && now > before {
            push(
                Strong,
                format!("{} went from {before} to {now} modules", text(hab, "name")),
                "It invests in space for the long term.",
                "No other explanation is known.",
            );
        }
    }
}

fn earth(s: &Snapshot, rival: &Rival, signs: &mut Vec<Sign>) {
    use Strength::{Medium, Strong, Weak};
    let (name, watched) = (rival.name(), rival.watched);
    let mut push = |about, strength, fact, means, or| {
        signs.push(Sign {
            about,
            strength,
            fact,
            means,
            or,
        });
    };
    let influence = rival.stocks["Influence"].as_f64();
    if let Some(influence) = influence.filter(|n| s.mission_phase_active && *n < HARDLY_ANY) {
        push(
            About::Earth,
            Medium,
            format!("{} Influence in the mission phase", tenths(influence)),
            "It has just spent it on missions, and can hardly afford Defend Interests next time.",
            "It pays for control points above its capacity.",
        );
    }
    let purchases = watched.falls(name, "Money");
    if let Some(fall) = purchases
        .iter()
        .rev()
        .find(|fall| fall.amount >= LARGE_PURCHASE)
    {
        push(
            About::Both,
            Weak,
            format!("Money fell by {} {}", tenths(fall.amount), on(fall.by)),
            "A large purchase.",
            "An org, a councilor, an investment in a nation or a trade: nothing visible tells them apart.",
        );
    }
    let earth = &rival.earth;
    if earth.points > 0 && earth.defended == 0 && earth.disabled * 2 >= earth.points {
        push(
            About::Earth,
            Medium,
            format!(
                "{} of its {} control points are disabled, none is defended",
                earth.disabled, earth.points
            ),
            "It cannot protect what it holds.",
            "It spends its Influence on attacks.",
        );
    }
    for (from, count) in watched.taken_from(name) {
        if from == "nobody" {
            push(
                About::Earth,
                Strong,
                format!("It took {count} control points that nobody held"),
                "It grows where there is no resistance.",
                "No other explanation is known.",
            );
        } else if count >= 2 {
            push(
                About::Earth,
                if count >= 3 { Strong } else { Medium },
                format!("It took {count} control points from {from}"),
                "These two are in conflict.",
                "Chance: everybody takes the weakest points first.",
            );
        }
    }
    let executives: Vec<&str> = watched
        .taken
        .iter()
        .filter(|taken| taken.executive && taken.to == name)
        .map(|taken| taken.nation.as_str())
        .collect();
    if !executives.is_empty() {
        push(
            About::Earth,
            Strong,
            format!("It took the executive of {}", some(&executives)),
            "It can set policy there: wars, alliances and federations can follow. Weak as a sign \
             that they will.",
            "It may have lost it again since.",
        );
    }
    let (mut attacked, mut guarded) = (Vec::new(), Vec::new());
    for nation in section(rival.now, "nations").values() {
        let points = nation["points"].as_array().into_iter().flatten();
        let held: Vec<&Value> = points.filter(|point| owner(point) == name).collect();
        let all = |flag: &str| held.iter().filter(|point| point[flag] == true).count();
        if all("benefits_disabled") >= 2 {
            attacked.push(text(nation, "name"));
        }
        if held.len() >= 2 && all("defended") == held.len() {
            guarded.push(text(nation, "name"));
        }
    }
    if !attacked.is_empty() {
        push(
            About::Earth,
            Medium,
            format!("Several of its points are disabled in {}", some(&attacked)),
            "Somebody prepares a Purge there, usually in the next phase or two.",
            "Who did it is visible only if the game's log says so.",
        );
    }
    if !guarded.is_empty() {
        push(
            About::Earth,
            Medium,
            format!("All its points are defended in {}", some(&guarded)),
            "It thinks that these are worth the Influence.",
            "Routine. The defence expires.",
        );
    }
    let councilors = section(rival.now, "councilors").values();
    let seen: Vec<String> = councilors
        .filter(|c| text(c, "faction") == name && !text(c, "location").is_empty())
        .map(|c| format!("{} in {}", text(c, "name"), text(c, "location")))
        .collect();
    if !seen.is_empty() {
        let seen: Vec<&str> = seen.iter().map(String::as_str).collect();
        push(
            About::Earth,
            Medium,
            format!("You see {}", some(&seen)),
            "A mission there in this phase.",
            "Travel, or hiding.",
        );
    }
}

fn research(rival: &Rival, signs: &mut Vec<Sign>) {
    let name = rival.name();
    let before = section(&rival.watched.first, "techs");
    for (key, tech) in section(rival.now, "techs") {
        let Some(old) = before.get(key) else { continue };
        let number = |tech: &Value, field: &str| tech[field].as_f64().unwrap_or_default();
        if text(tech, "leader") == name && text(old, "leader") != name {
            let part = number(tech, "progress") / number(tech, "cost").max(1.0);
            signs.push(Sign {
                about: About::Both,
                strength: if part >= NEARLY_DONE {
                    Strength::Strong
                } else {
                    Strength::Weak
                },
                fact: format!(
                    "It leads {} now, which is {:.0}% done",
                    text(tech, "name"),
                    part * 100.0
                ),
                means: "It picks the next tech in that slot if it stays ahead.",
                or: "The lead can change until the tech is done.",
            });
            continue;
        }
        let rise = |faction: &str| {
            number(&tech["contributions"], faction) - number(&old["contributions"], faction)
        };
        let factions = tech["contributions"].as_object();
        let most = factions
            .into_iter()
            .flatten()
            .map(|(faction, _)| rise(faction));
        let most = most.fold(0.0, f64::max);
        if old["contributions"].is_object() && rise(name) > 0.0 && rise(name) >= most {
            signs.push(Sign {
                about: About::Both,
                strength: Strength::Medium,
                fact: format!(
                    "It gave the most points to {} since {}: {}",
                    text(tech, "name"),
                    rival
                        .watched
                        .compared_from
                        .map(|d| d.to_string())
                        .unwrap_or_default(),
                    tenths(rise(name))
                ),
                means: "It wants this tech, or wants to choose the next one.",
                or: "The default weights, which are equal for all three slots.",
            });
        }
    }
}

/// The first few, and how many more.
fn some(names: &[&str]) -> String {
    const MOST: usize = 3;
    let shown = names[..names.len().min(MOST)].join(", ");
    match names.len().saturating_sub(MOST) {
        0 => shown,
        more => format!("{shown} and {more} more"),
    }
}

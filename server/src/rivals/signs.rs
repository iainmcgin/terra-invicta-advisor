//! The table of signs: a visible fact, what it often means, how strong that is, and what else
//! it could be. Worked out by hand from nine snapshots of one campaign and the game's rules.
//!
//! Three signs are left out, because the snapshot or the history lacks what they need: a rising
//! public opinion of a rival, Influence saved over several phases, and a slower rise of Boost.

use serde_json::{Value, json};

use super::{CREWED_CORE, Rival, on, tenths};
use crate::changes::{list, owner, section, text};
use crate::contract::Snapshot;

use About::{Both, Earth, Space};
use Strength::{Medium, Strong, Weak};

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
                Strong => "strong",
                Medium => "medium",
                Weak => "weak",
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

/// The Influence below which a rival has hardly any.
const HARDLY_ANY: f64 = 5.0;
/// The fall of Money in a few days that counts as a large purchase.
const LARGE_PURCHASE: f64 = 200.0;
/// The part of a tech after which its leader is likely to stay.
const NEARLY_DONE: f64 = 0.8;

const SPACE_RESOURCES: [&str; 5] = ["Water", "Volatiles", "Metals", "NobleMetals", "Fissiles"];

/// Returns the signs of a rival, the strongest first.
pub(super) fn of(s: &Snapshot, rival: &Rival) -> Vec<Sign> {
    let mut signs = Vec::new();
    signs.extend(founded_outpost(rival));
    signs.extend(can_or_cannot_found(rival));
    signs.extend(boost_fell(rival));
    signs.extend(capacity_fell(rival));
    signs.extend(no_mine(rival));
    signs.extend(stations_grew(rival));
    signs.extend(no_influence(s, rival));
    signs.extend(large_purchase(rival));
    signs.extend(many_disabled(rival));
    signs.extend(took_points(rival));
    signs.extend(took_executives(rival));
    signs.extend(attacked_and_guarded(rival));
    signs.extend(visible_councilors(rival));
    signs.extend(techs(rival));
    signs.sort_by_key(|sign| sign.strength);
    signs
}

fn founded_outpost(rival: &Rival) -> Option<Sign> {
    let paid = rival.watched.paid(rival.name());
    let base = paid.last()?;
    let fact = format!(
        "{} appeared {}, when its Boost fell by about {} and its mission control in use rose by 2",
        base.name,
        on(base.by),
        tenths(base.boost)
    );
    Some(Sign {
        about: Space,
        strength: Strong,
        fact,
        means: "It founded an outpost.",
        or: "No other explanation is known.",
    })
}

fn can_or_cannot_found(rival: &Rival) -> Option<Sign> {
    let price = rival.price.as_ref()?;
    let boost = rival.boost()?;
    let mc = rival.mission_control.as_ref()?;
    if mc.free() < CREWED_CORE {
        return Some(Sign {
            about: Space,
            strength: Strong,
            fact: format!("{} of {} mission control in use", mc.used, mc.capacity),
            means: "It cannot found a crewed hab now.",
            or: "An automated core needs only 1, with a project of its own. Capacity can come back.",
        });
    }
    if boost < price.boost {
        return None;
    }
    let fact = format!(
        "It has {} Boost for a price of about {}, and {} mission control free",
        tenths(boost),
        tenths(price.boost),
        mc.free()
    );
    let projects = rival.faction.completed_projects.as_ref();
    let or = match projects.map(|all| all.iter().any(|p| p == "Project_OutpostCore")) {
        None => "It may lack the project or the survey. Both are hidden.",
        Some(true) => "It has the project for an outpost. Whether it has the survey is hidden.",
        Some(false) => "It lacks the project for an outpost. Its surveys are hidden.",
    };
    Some(Sign {
        about: Space,
        strength: Strong,
        fact,
        means: "It can pay for a base at once. Weak as a sign that it will.",
        or,
    })
}

/// Returns a sign for the last fall of Boost that belongs to no base.
fn boost_fell(rival: &Rival) -> Option<Sign> {
    let (name, watched) = (rival.name(), rival.watched);
    let used_changed = |after, by| {
        let mut steps = watched.steps(name, "mission_control_used");
        steps.any(|(a, from, b, to)| (a, b) == (after, by) && from != to)
    };
    let falls = watched.falls(name, "Boost");
    let mut newest_first = falls.iter().rev();
    let fall = newest_first.find(|fall| !used_changed(fall.after, fall.by))?;
    let fact = format!(
        "Boost fell by about {} {}, with the same mission control in use",
        tenths(fall.amount),
        on(fall.by)
    );
    Some(Sign {
        about: Space,
        strength: Medium,
        fact,
        means: "It added a module, launched a probe, or sent a councilor to orbit.",
        or: "Several small launches. A new module is in the list of modules, see `changes`.",
    })
}

fn capacity_fell(rival: &Rival) -> Option<Sign> {
    let (name, watched) = (rival.name(), rival.watched);
    let steps = watched.steps(name, "mission_control_capacity");
    let falls = steps.filter(|(_, from, _, to)| to < from);
    let (after, from, by, to) = falls.last()?;
    let mut lost = watched.mission_control_lost.iter();
    let is_explained = lost.any(|(date, owner)| owner == name && *date >= after && *date <= by);
    Some(Sign {
        about: Space,
        strength: if is_explained { Strong } else { Medium },
        fact: format!(
            "Mission control capacity fell from {from} to {to} {}",
            on(by)
        ),
        means: "It lost a control point with mission control, or one was disabled.",
        or: "An org changed hands.",
    })
}

fn no_mine(rival: &Rival) -> Option<Sign> {
    let is_empty = |resource: &str| {
        let watched = rival.watched;
        watched.stayed_at_zero(rival.name(), resource, 14)
    };
    SPACE_RESOURCES.into_iter().all(is_empty).then(|| Sign {
        about: Space,
        strength: Strong,
        fact: "Its stocks of all five space resources stayed at 0".to_string(),
        means: "It has no mine that runs.",
        or: "It uses all that it digs up, which is unlikely early in a campaign.",
    })
}

fn stations_grew(rival: &Rival) -> Vec<Sign> {
    let name = rival.name();
    let mut signs = Vec::new();
    for (key, hab) in section(rival.now, "habs") {
        let Some(old) = section(&rival.watched.first, "habs").get(key) else {
            continue;
        };
        let is_same = text(hab, "faction") == name && text(old, "faction") == name;
        let (before, now) = (list(old, "modules").len(), list(hab, "modules").len());
        if is_same && text(hab, "type") == "Station" && old["modules"].is_array() && now > before {
            signs.push(Sign {
                about: Space,
                strength: Strong,
                fact: format!("{} went from {before} to {now} modules", text(hab, "name")),
                means: "It invests in space for the long term.",
                or: "No other explanation is known.",
            });
        }
    }
    signs
}

fn no_influence(s: &Snapshot, rival: &Rival) -> Option<Sign> {
    let influence = rival.stocks["Influence"].as_f64()?;
    (s.mission_phase_active && influence < HARDLY_ANY).then(|| {
        Sign {about: Earth,
strength: Medium,
fact: format!("{} Influence in the mission phase", tenths(influence)),
means: "It has just spent it on missions, and can hardly afford Defend Interests next time.",
or: "It pays for control points above its capacity.",
}
    })
}

fn large_purchase(rival: &Rival) -> Option<Sign> {
    let falls = rival.watched.falls(rival.name(), "Money");
    let mut newest_first = falls.iter().rev();
    let fall = newest_first.find(|fall| fall.amount >= LARGE_PURCHASE)?;
    Some(Sign {
        about: Both,
        strength: Weak,
        fact: format!("Money fell by {} {}", tenths(fall.amount), on(fall.by)),
        means: "A large purchase.",
        or: "An org, a councilor, an investment in a nation or a trade: nothing visible tells them \
         apart.",
    })
}

fn many_disabled(rival: &Rival) -> Option<Sign> {
    let earth = &rival.earth;
    let is_weak = earth.points > 0 && earth.defended == 0 && earth.disabled * 2 >= earth.points;
    is_weak.then(|| {
        let fact = format!(
            "{} of its {} control points are disabled, none is defended",
            earth.disabled, earth.points
        );
        Sign {
            about: Earth,
            strength: Medium,
            fact,
            means: "It cannot protect what it holds.",
            or: "It spends its Influence on attacks.",
        }
    })
}

fn took_points(rival: &Rival) -> Vec<Sign> {
    let mut signs = Vec::new();
    for (from, count) in rival.watched.taken_from(rival.name()) {
        if from == "nobody" {
            signs.push(Sign {
                about: Earth,
                strength: Strong,
                fact: format!("It took {count} control points that nobody held"),
                means: "It grows where there is no resistance.",
                or: "No other explanation is known.",
            });
        } else if count >= 2 {
            signs.push(Sign {
                about: Earth,
                strength: if count >= 3 { Strong } else { Medium },
                fact: format!("It took {count} control points from {from}"),
                means: "These two are in conflict.",
                or: "Chance: everybody takes the weakest points first.",
            });
        }
    }
    signs
}

fn took_executives(rival: &Rival) -> Option<Sign> {
    let taken = rival.watched.taken.iter();
    let executives = taken.filter(|taken| taken.executive && taken.to == rival.name());
    let nations: Vec<&str> = executives.map(|taken| taken.nation.as_str()).collect();
    (!nations.is_empty()).then(|| {
        Sign {about: Earth,
strength: Strong,
fact: format!("It took the executive of {}", some(&nations)),
means: "It can set policy there: wars, alliances and federations can follow. Weak as a sign \
             that they will.",
or: "It may have lost it again since.",
}
    })
}

/// Returns signs for the nations where somebody disabled its points, and where it defends them all.
fn attacked_and_guarded(rival: &Rival) -> Vec<Sign> {
    let (mut attacked, mut guarded) = (Vec::new(), Vec::new());
    for nation in section(rival.now, "nations").values() {
        let points = nation["points"].as_array().into_iter().flatten();
        let held: Vec<&Value> = points
            .filter(|point| owner(point) == rival.name())
            .collect();
        let count = |flag: &str| held.iter().filter(|point| point[flag] == true).count();
        if count("benefits_disabled") >= 2 {
            attacked.push(text(nation, "name"));
        }
        if held.len() >= 2 && count("defended") == held.len() {
            guarded.push(text(nation, "name"));
        }
    }
    let mut signs = Vec::new();
    if !attacked.is_empty() {
        signs.push(Sign {
            about: Earth,
            strength: Medium,
            fact: format!("Several of its points are disabled in {}", some(&attacked)),
            means: "Somebody prepares a Purge there, usually in the next phase or two.",
            or: "Who did it is visible only if the game's log says so.",
        });
    }
    if !guarded.is_empty() {
        signs.push(Sign {
            about: Earth,
            strength: Medium,
            fact: format!("All its points are defended in {}", some(&guarded)),
            means: "It thinks that these are worth the Influence.",
            or: "Routine. The defence expires.",
        });
    }
    signs
}

fn visible_councilors(rival: &Rival) -> Option<Sign> {
    let councilors = section(rival.now, "councilors").values();
    let theirs = councilors.filter(|c| text(c, "faction") == rival.name());
    let seen: Vec<String> = theirs
        .filter(|c| !text(c, "location").is_empty())
        .map(|c| format!("{} in {}", text(c, "name"), text(c, "location")))
        .collect();
    let seen: Vec<&str> = seen.iter().map(String::as_str).collect();
    (!seen.is_empty()).then(|| Sign {
        about: Earth,
        strength: Medium,
        fact: format!("You see {}", some(&seen)),
        means: "A mission there in this phase.",
        or: "Travel, or hiding.",
    })
}

/// Returns a sign for a lead that it took, or else for the tech to which it gave more than the
/// others.
fn techs(rival: &Rival) -> Vec<Sign> {
    let name = rival.name();
    let number = |tech: &Value, field: &str| tech[field].as_f64().unwrap_or_default();
    let mut signs = Vec::new();
    let before = section(&rival.watched.first, "techs");
    for (key, tech) in section(rival.now, "techs") {
        let Some(old) = before.get(key) else { continue };
        if text(tech, "leader") == name && text(old, "leader") != name {
            let part = number(tech, "progress") / number(tech, "cost").max(1.0);
            let fact = format!(
                "It leads {} now, which is {:.0}% done",
                text(tech, "name"),
                part * 100.0
            );
            signs.push(Sign {
                about: Both,
                strength: if part >= NEARLY_DONE { Strong } else { Weak },
                fact,
                means: "It picks the next tech in that slot if it stays ahead.",
                or: "The lead can change until the tech is done.",
            });
            continue;
        }
        let rise = |faction: &str| {
            number(&tech["contributions"], faction) - number(&old["contributions"], faction)
        };
        let factions = tech["contributions"].as_object().into_iter().flatten();
        let most = factions.map(|(faction, _)| rise(faction));
        let most = most.fold(0.0, f64::max);
        if old["contributions"].is_object() && rise(name) > 0.0 && rise(name) >= most {
            let from = rival.watched.compared_from;
            let fact = format!(
                "It gave the most points to {} since {}: {}",
                text(tech, "name"),
                from.map(|date| date.to_string()).unwrap_or_default(),
                tenths(rise(name))
            );
            signs.push(Sign {
                about: Both,
                strength: Medium,
                fact,
                means: "It wants this tech, or wants to choose the next one.",
                or: "The default weights, which are equal for all three slots.",
            });
        }
    }
    signs
}

/// Names the first few, and says how many more there are.
fn some(names: &[&str]) -> String {
    const MOST: usize = 3;
    let shown = names[..names.len().min(MOST)].join(", ");
    match names.len().saturating_sub(MOST) {
        0 => shown,
        more => format!("{shown} and {more} more"),
    }
}

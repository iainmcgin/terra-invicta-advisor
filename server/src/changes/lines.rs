//! The lines of an answer: which come first, and how many fit.

use std::collections::BTreeSet;

use serde_json::{Map, Value, json};

use crate::contract::{Nation, Snapshot};
use crate::control_points::is_mine;
use crate::names::fold;

/// The room for the lines, in characters of JSON. With the rest, an answer stays under 6,000.
pub(super) const LENGTH: usize = 5200;

/// The part of `LENGTH` that is kept for opinion: the largest falls. More of it takes what is left.
const OPINION_FIRST: usize = 600;

/// The groups of an answer in the order in which they get room, each with its kind.
const GROUPS: [(&str, &str); 17] = [
    ("you_lost", "points"),
    ("you_gained", "points"),
    ("your_missions", "missions"),
    ("space", "space"),
    ("executives", "points"),
    ("newly_disabled", "points"),
    ("points", "points"),
    ("stocks", "stocks"),
    ("opinion", "opinion"),
    ("wars_and_nations", "points"),
    ("research", "research"),
    ("councilors", "councilors"),
    ("aliens", "space"),
    ("game_log", "missions"),
    ("payments", "stocks"),
    ("defended", "points"),
    ("details", "points"),
];

/// Returns which of the `kinds` in a call has the group.
pub(super) fn kind_of(group: &str) -> &'static str {
    let found = GROUPS.iter().find(|(name, _)| *name == group);
    found.map_or("", |(_, kind)| kind)
}

/// One change, with the factions that it concerns.
pub(super) struct Line {
    pub(super) group: &'static str,
    pub(super) factions: Vec<String>,
    /// The one nation that it is about.
    pub(super) nation: Option<String>,
    /// How large the change is, to put the largest first among equals.
    pub(super) size: i64,
    pub(super) text: String,
}

#[derive(Default)]
pub(super) struct Lines {
    pub(super) all: Vec<Line>,
    /// The nation that the next lines are about.
    pub(super) nation: Option<String>,
}

impl Lines {
    pub(super) fn add(&mut self, group: &'static str, factions: &[&str], text: String) {
        let factions = factions.iter().map(|name| (*name).to_string()).collect();
        self.all.push(Line {
            group,
            factions,
            nation: self.nation.clone(),
            size: 0,
            text,
        });
    }
}

/// Which nations matter most to the player: those of open goals, then those where they hold a
/// point or have a mission.
pub(super) struct Order {
    points: BTreeSet<String>,
    goals: BTreeSet<String>,
    held: BTreeSet<String>,
}

impl Order {
    pub(super) const ELSEWHERE: u8 = 2;

    pub(super) fn new(s: &Snapshot, goals: &[String]) -> Self {
        let names = |of: &dyn Fn(&Nation) -> bool| -> BTreeSet<String> {
            let nations = s.nations.iter().filter(|n| of(n));
            nations.map(|n| n.name.clone()).collect()
        };
        let mine = s.councilors.iter().filter(|c| c.is_mine);
        let targets: Vec<&str> = mine.filter_map(|c| c.mission_target.as_deref()).collect();
        Self {
            points: names(&|n| n.control_points.iter().any(|p| is_mine(s, p))),
            goals: names(&|n| goals.iter().any(|goal| mentions(goal, &n.name))),
            held: names(&|n| {
                n.control_points.iter().any(|p| is_mine(s, p))
                    || targets.iter().any(|target| mentions(target, &n.name))
            }),
        }
    }

    pub(super) fn of(&self, nation: &str) -> u8 {
        match () {
            () if self.goals.contains(nation) => 0,
            () if self.held.contains(nation) => 1,
            () => Self::ELSEWHERE,
        }
    }

    pub(super) fn of_line(&self, line: &Line) -> u8 {
        line.nation.as_deref().map_or(0, |nation| match line.group {
            "opinion" => self.of_opinion(nation),
            _ => self.of(nation),
        })
    }

    /// Returns the rank of a nation among the lines on opinion. The nations where the player has
    /// points come first: where they lose opinion, they lose their points next.
    fn of_opinion(&self, nation: &str) -> u8 {
        match self.points.contains(nation) {
            true => 0,
            false => self.of(nation) + 1,
        }
    }
}

/// Returns whether `text` has the name of a nation as whole words, or its initials, such as "USA".
pub(crate) fn mentions(text: &str, name: &str) -> bool {
    let whole = |text: &str, part: &str| {
        text.match_indices(part).any(|(i, _)| {
            let before = text[..i].chars().next_back();
            let after = text[i + part.len()..].chars().next();
            ![before, after]
                .iter()
                .flatten()
                .any(|c| c.is_alphanumeric())
        })
    };
    let initials: String = name.chars().filter(|c| c.is_uppercase()).collect();
    whole(&fold(text), &fold(name)) || initials.chars().count() > 1 && whole(text, &initials)
}

/// A test for whether a text is about a nation. It is not fooled by another one of `all` whose name
/// contains that name.
pub(crate) struct About<'a> {
    pub(super) name: &'a str,
    longer: Vec<&'a str>,
}

impl<'a> About<'a> {
    pub fn new(name: &'a str, all: &[&'a str]) -> Self {
        let longer = all.iter().copied();
        let longer = longer.filter(|other| *other != name && mentions(other, name));
        Self {
            name,
            longer: longer.collect(),
        }
    }

    pub fn is_in(&self, text: &str) -> bool {
        let longer = self.longer.iter();
        let text = longer.fold(text.to_string(), |text, other| text.replace(other, ""));
        mentions(&text, self.name)
    }
}

/// Puts the lines in their groups while there is room, and counts the rest. `elsewhere` is the
/// number of nations whose opinion is not among the lines.
pub(super) fn write(answer: &mut Value, lines: &[Line], elsewhere: usize, order: &Order) {
    let length = |line: &Line| json!(line.text).to_string().chars().count() + 1;
    // After months, the points alone can fill an answer. The stocks of all factions are a few
    // lines, and the largest falls of opinion where the player has points must be seen.
    let stocks = lines.iter().filter(|line| line.group == "stocks");
    let mut for_stocks = stocks.map(length).sum::<usize>().min(LENGTH / 4);
    let first = lines.iter().filter(|line| {
        let name = line.nation.as_deref().unwrap_or_default();
        line.group == "opinion" && order.points.contains(name)
    });
    let mut for_opinion = first.map(length).sum::<usize>().min(OPINION_FIRST);
    let mut left = LENGTH - for_stocks - for_opinion;
    let mut not_shown = Map::new();
    for (group, _) in GROUPS {
        let all: Vec<&Line> = lines.iter().filter(|line| line.group == group).collect();
        let mut shown = Vec::new();
        match group {
            "stocks" => left += std::mem::take(&mut for_stocks),
            "opinion" => left += std::mem::take(&mut for_opinion),
            _ => {}
        }
        for line in &all {
            let length = length(line);
            if length > left {
                break;
            }
            left -= length;
            shown.push(line.text.as_str());
        }
        let more = all.len() - shown.len() + if group == "opinion" { elsewhere } else { 0 };
        if !shown.is_empty() {
            answer[group] = json!(shown);
        }
        if more > 0 {
            not_shown.insert(group.to_string(), json!(more));
        }
    }
    if lines.is_empty() {
        answer["changes"] = json!("None that were asked for.");
    }
    if !not_shown.is_empty() {
        answer["not_shown"] = not_shown.into();
        answer["to_see_them"] = json!(
            "Ask with `nation`, `kinds` or `faction`, with `detail` for opinion everywhere, or for a later `since`."
        );
    }
}

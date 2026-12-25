//! The missions that the recorded strategy or a decision names for a councilor, such as "Rand
//! investigates councilors of Project Exodus". `briefing` lists them among the options: a reader
//! takes a mission that is missing there for impossible.

use std::ops::Range;

use crate::changes::mentions;
use crate::continuity::Plan;
use crate::missions::Member;

/// One mission of one councilor.
pub(super) struct Named {
    pub note: u64,
    /// The name of the mission on the game's screen.
    pub mission: String,
    /// The part of the text that names the mission. It can also name the target.
    pub part: String,
}

/// Returns the missions that `plans` name for `team[who]`, limited to `missions`.
pub(super) fn of(plans: &[Plan], team: &[Member], who: usize, missions: &[&str]) -> Vec<Named> {
    let mut found: Vec<Named> = Vec::new();
    for plan in plans {
        for part in plan.text.split([';', '.', '\n']) {
            let Some((part, planned)) = about(part, team, who) else {
                continue;
            };
            for mission in missions {
                let is_new = found.iter().all(|named| named.mission != *mission);
                if is_new && says(&planned, mission) {
                    found.push(Named {
                        note: plan.number,
                        mission: (*mission).to_string(),
                        part: part.to_string(),
                    });
                }
            }
        }
    }
    found
}

/// Returns what `part` says of this councilor, and the same without what it rules out.
///
/// That is all of `part`, or what follows the name if `part` names others too. `None` if it does
/// not plan for them. A denial before the name counts whomever it is about: a mission that is left
/// out costs less than one that the player ruled out.
fn about<'a>(part: &'a str, team: &[Member], who: usize) -> Option<(&'a str, String)> {
    let words = |who: usize| -> Vec<&str> { team[who].name().split_whitespace().collect() };
    let places = |of: usize| {
        let others: Vec<&str> = (0..team.len())
            .filter(|i| *i != of)
            .flat_map(words)
            .collect();
        let own = words(of).into_iter().filter(|word| !others.contains(word));
        let places = own.flat_map(|word| whole_words(part, word));
        places.collect::<Vec<usize>>()
    };
    let own = places(who);
    let start = own.iter().copied().min()?;
    let others: Vec<usize> = (0..team.len())
        .filter(|i| *i != who)
        .flat_map(places)
        .collect();
    let (from, to) = match others.is_empty() {
        true => (0, part.len()),
        false => {
            let end = others.into_iter().filter(|other| *other > start).min();
            (start, end.unwrap_or(part.len()))
        }
    };
    let text = &part[..to];
    if denies(text) {
        return None;
    }
    let ruled_out = ruled_out(text, &own)?;
    let kept = text.char_indices().filter(|(i, _)| {
        let is_in = |range: &Range<usize>| range.contains(i);
        *i >= from && !ruled_out.iter().any(is_in)
    });
    Some((&part[from..to], kept.map(|(_, c)| c).collect()))
}

/// Returns each word in lower case, with its place. An apostrophe is part of a word.
fn words_of(text: &str) -> Vec<(usize, String)> {
    let is_in_word = |c: char| c.is_alphanumeric() || matches!(c, '\'' | '’');
    let words = text.split(|c: char| !is_in_word(c));
    let words = words.filter(|word| !word.is_empty());
    // Each word is a slice of `text`.
    let place = |word: &str| word.as_ptr() as usize - text.as_ptr() as usize;
    words
        .map(|word| (place(word), word.to_lowercase().replace('’', "'")))
        .collect()
}

/// Returns whether a text rules something out, wherever the word for it is, also as "don't".
fn denies(text: &str) -> bool {
    const NOT: [&str; 18] = [
        "no", "not", "never", "without", "instead", "cannot", "nobody", "neither", "nor", "none",
        "dont", "doesnt", "wont", "cant", "shouldnt", "mustnt", "avoided", "skipped",
    ];
    const STEMS: [&str; 5] = ["refrain", "refus", "forbid", "forbad", "prohibit"];
    const PAIRS: [(&str, &str); 3] = [("rul", "out"), ("rather", "than"), ("away", "from")];
    let words = words_of(text);
    let is_not = |(_, word): &(usize, String)| {
        NOT.contains(&word.as_str())
            || word.ends_with("n't")
            || STEMS.iter().any(|stem| word.starts_with(stem))
    };
    let is_pair = |two: &[(usize, String)]| {
        let mut pairs = PAIRS.iter();
        pairs.any(|(first, second)| two[0].1.starts_with(first) && two[1].1 == *second)
    };
    words.iter().any(is_not) || words.windows(2).any(is_pair)
}

/// Returns the places of what a text rules out after "stop", "avoid" or "skip". `own` is where the
/// councilor is named.
///
/// Only what follows the word counts, because a plan can also give it as a reason: "Crackdown to
/// stop their Coup" rules out only the Coup. `None` if the word is about what comes before it, as
/// in "the Purge stops now".
fn ruled_out(text: &str, own: &[usize]) -> Option<Vec<Range<usize>>> {
    const STEMS: [&str; 3] = ["stop", "avoid", "skip"];
    const NO_OBJECT: [&str; 6] = ["now", "here", "for", "until", "at", "after"];
    let words = words_of(text);
    let mut ranges = Vec::new();
    for (i, (place, word)) in words.iter().enumerate() {
        if !STEMS.iter().any(|stem| word.starts_with(stem)) {
            continue;
        }
        let next = words.get(i + 1).map(|(_, next)| next.as_str());
        if next.is_none_or(|next| NO_OBJECT.contains(&next)) {
            return None;
        }
        let is_reason = i > 0 && words[i - 1].1 == "to";
        let starts_a_plan = |name: &usize| {
            let between = text.get(*place..*name);
            between.is_some_and(|between| is_complete(between, is_reason))
        };
        let end = own.iter().copied().filter(starts_a_plan).min();
        ranges.push(*place..end.unwrap_or(text.len()));
    }
    Some(ranges)
}

/// Returns whether what is ruled out ends before a councilor's name, so that a plan starts there.
/// `between` is the text from "stop", "avoid" or "skip" to the name.
///
/// That is so in "Stop the Servants: Lind Purges", which has an object with a name before the
/// colon, and in "To avoid a loss, Lind Purges", which is a reason. It is not so in "Avoid the
/// following: Lind to Purge".
fn is_complete(between: &str, is_reason: bool) -> bool {
    let is_name = |word: &str| word.starts_with(char::is_uppercase);
    let before_colon = between.split_once(':').map(|(object, _)| object);
    let has_a_name =
        before_colon.is_some_and(|object| object.split_whitespace().skip(1).any(is_name));
    has_a_name || (is_reason && between.contains([',', ':']))
}

/// Returns each place where `word` stands as a whole word.
fn whole_words<'a>(text: &'a str, word: &'a str) -> impl Iterator<Item = usize> + 'a {
    let is_free = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    let places = text.match_indices(word).map(|(i, _)| i);
    places.filter(move |i| {
        is_free(text[..*i].chars().next_back()) && is_free(text[i + word.len()..].chars().next())
    })
}

/// Returns whether a text names a mission, also as "investigates councilors" or "purging".
fn says(text: &str, mission: &str) -> bool {
    let words = |text: &str| -> Vec<String> {
        let words = text.split(|c: char| !c.is_alphanumeric());
        let words = words.filter(|word| !word.is_empty());
        words.map(str::to_lowercase).collect()
    };
    let (text, mission) = (words(text), words(mission));
    let is_it = |(said, name): (&String, &String)| {
        let stem = name.strip_suffix('e').unwrap_or(name);
        said.starts_with(stem) && said.chars().count() <= stem.chars().count() + 3
    };
    !mission.is_empty()
        && text
            .windows(mission.len())
            .any(|said| said.iter().zip(&mission).all(is_it))
}

impl Named {
    /// Returns whether the text names this target, or the faction or nation that it belongs to.
    pub fn is_about(&self, names: &[&str]) -> bool {
        names.iter().any(|name| mentions(&self.part, name))
    }
}

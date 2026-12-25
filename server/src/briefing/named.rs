//! The missions that the recorded strategy or a decision names for a councilor, such as "Rand
//! investigates councilors of Project Exodus". `briefing` has them among the options, since a
//! reader otherwise takes them for not possible.

use std::ops::Range;

use crate::changes::mentions;
use crate::continuity::Plan;
use crate::missions::Member;

/// One mission of one councilor.
pub(super) struct Named {
    pub note: u64,
    /// As the game shows it.
    pub mission: String,
    /// The part of the text that names it, which can also name the target.
    pub part: String,
}

/// Those of `team[who]`, among `missions`.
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

/// What `part` says of this councilor: all of it, or if it names others too, what follows the
/// name. Then the same without what they should not do. `None`: nothing, or only that. A denial
/// before the name counts whomever it is about: a mission that is left out costs less than one
/// that the player ruled out.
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

/// Each word in lower case, with its place. An apostrophe is a part of it.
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

/// Whether a text rules something out, wherever the word for it is, also as "don't".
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

/// What follows "stop", "avoid" or "skip", since a plan can also have them as its reason: in
/// "Crackdown to stop their Coup", only the Coup is ruled out. `None`: they are about what
/// comes before, as in "the Purge stops now". `own`: where the councilor is named.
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
        // "Stop the Servants: Lind Purges" and "To avoid a loss, Lind Purges" are plans again
        // from the name on. "Avoid the following: Lind to Purge" is not.
        let is_plan_again = |name: &usize| {
            text.get(*place..*name).is_some_and(|before| {
                let object = before.split_once(':').map(|(object, _)| object);
                let names_one = |object: &str| {
                    let mut words = object.split_whitespace().skip(1);
                    words.any(|word| word.starts_with(char::is_uppercase))
                };
                object.is_some_and(names_one) || (is_reason && before.contains([',', ':']))
            })
        };
        let end = own.iter().copied().filter(is_plan_again).min();
        ranges.push(*place..end.unwrap_or(text.len()));
    }
    Some(ranges)
}

/// Where `word` is, not as a part of another one.
fn whole_words<'a>(text: &'a str, word: &'a str) -> impl Iterator<Item = usize> + 'a {
    let is_free = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    let places = text.match_indices(word).map(|(i, _)| i);
    places.filter(move |i| {
        is_free(text[..*i].chars().next_back()) && is_free(text[i + word.len()..].chars().next())
    })
}

/// Whether a text names a mission, also as "investigates councilors" or "purging".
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
    /// Whether the text names this target, or whose it is.
    pub fn is_about(&self, names: &[&str]) -> bool {
        names.iter().any(|name| mentions(&self.part, name))
    }
}

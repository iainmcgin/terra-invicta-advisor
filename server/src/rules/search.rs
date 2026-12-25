//! Finds the topics, and the sentences in them, that a question is about.

use std::collections::BTreeMap;

use super::{TRADE_SOURCE, Topic};
use crate::names::fold;

/// Words, or their beginnings, of a question about trade. For others the topic, which names
/// every resource, would push out what the game says of one ("how is boost produced").
const ABOUT_TRADE: [&str; 12] = [
    "trad", "pric", "sell", "sold", "buy", "worth", "valu", "contact", "exchang", "offer", "deal",
    "pay",
];

/// Words that do not tell the topic of a question.
const STOP_WORDS: &str = " a about am an and any are as at be been best being by calculate calculated \
    can could did do does doing done explain first for from game get gets getting give go had happen \
    happens has have how i if in into is it its just let like many me mean means more most much my \
    need needs next no not of on one or our please rule rules should so some start tell than that the \
    their them then there these they this to too us was way we were what when where which who why \
    will with work works would you your ";

/// Short forms that players use, and words that the game's text has another word for.
const ALIASES: [(&str, &str); 9] = [
    ("ip", "investment points"),
    ("ips", "investment points"),
    ("cp", "control points"),
    ("cps", "control points"),
    ("mc", "mission control"),
    ("xp", "experience"),
    ("dv", "delta v"),
    ("country", "nation"),
    ("odds", "chance"),
];

/// A word of a query.
pub(super) struct Word {
    stem: String,
    /// Whether longer words that start with the stem match too: "reduc" is in
    /// "reduction", but "power" must not match "powerful".
    is_prefix: bool,
}

impl Word {
    pub fn new(word: &str) -> Self {
        let stem = stem(word);
        let length = stem.chars().count();
        Self {
            is_prefix: length >= 5 && stem.len() < word.len() || length >= 7,
            stem,
        }
    }

    pub fn stem(&self) -> &str {
        &self.stem
    }

    fn matches(&self, token: &Token) -> bool {
        token.stem == self.stem || self.is_prefix && token.word.starts_with(&self.stem)
    }

    pub fn count(&self, tokens: &[Token]) -> usize {
        tokens.iter().filter(|token| self.matches(token)).count()
    }
}

pub(super) struct Token {
    word: String,
    stem: String,
}

/// The words of `text`, in any case and with accents.
pub(super) fn tokens(text: &str) -> Vec<Token> {
    split(&fold(text))
        .map(|word| Token {
            word: word.to_string(),
            stem: stem(word),
        })
        .collect()
}

pub(super) fn split(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
}

fn is_stop_word(word: &str) -> bool {
    STOP_WORDS.contains(&format!(" {word} "))
}

pub(super) fn title_words(title: &[Token]) -> impl Iterator<Item = &str> {
    title
        .iter()
        .filter(|token| !is_stop_word(&token.word))
        .map(|token| token.stem.as_str())
}

/// `word` without a common ending, so that "reduces" and "reducing" are one word.
pub(super) fn stem(word: &str) -> String {
    if let Some(stem) = word.strip_suffix("ies")
        && stem.chars().count() >= 2
    {
        return format!("{stem}y");
    }
    for ending in ["ing", "ed", "es", "s", "e"] {
        if let Some(stem) = word.strip_suffix(ending)
            && stem.chars().count() >= 3
            // "less" is no plural, and "speed" no past tense.
            && !(ending == "s" && stem.ends_with('s') || ending == "ed" && stem.ends_with('e'))
        {
            return stem.to_string();
        }
    }
    word.to_string()
}

/// The words of the folded query that matter, without repeats, and the misspelt
/// ones with what each was read as. The spelling comes from shown topics only.
pub(super) fn query_words(
    wanted: &str,
    topics: &[Indexed],
) -> (Vec<Word>, BTreeMap<String, String>) {
    let mut words: Vec<Word> = Vec::new();
    let mut read_as = BTreeMap::new();
    let all = || topics.iter().flat_map(|t| t.title.iter().chain(&t.text));
    for given in split(wanted).filter(|word| !is_stop_word(word)) {
        let alias = ALIASES.iter().find(|(short, _)| *short == given);
        for given in split(alias.map_or(given, |(_, meaning)| *meaning)) {
            let mut word = Word::new(given);
            if !all().any(|token| word.matches(token))
                && let Some(known) = closest(given, all().map(|token| token.word.as_str()))
            {
                read_as.insert(given.to_string(), known.to_string());
                word = Word::new(known);
            }
            if !words.iter().any(|w| w.stem == word.stem) {
                words.push(word);
            }
        }
    }
    (words, read_as)
}

/// The word most like `given`, if it differs only by a slip: one letter, or two in a
/// long word. Swapped neighbours count as one. The first letter must be right.
fn closest<'a>(given: &str, known: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let slips = match given.chars().count() {
        0..=4 => return None,
        5..=7 => 1,
        _ => 2,
    };
    known
        .filter(|word| word.chars().next() == given.chars().next())
        .map(|word| (strsim::osa_distance(given, word), word))
        .filter(|(distance, _)| *distance <= slips)
        .min()
        .map(|(_, word)| word)
}

/// A topic with its words, for searching.
pub(super) struct Indexed<'a> {
    pub topic: &'a Topic,
    pub title: Vec<Token>,
    text: Vec<Token>,
}

impl<'a> Indexed<'a> {
    pub fn new(topic: &'a Topic) -> Self {
        Self {
            topic,
            title: tokens(&topic.title),
            text: tokens(&topic.text),
        }
    }

    fn has(&self, word: &Word) -> bool {
        word.count(&self.title) + word.count(&self.text) > 0
    }
}

/// Whether `words` stand side by side in `tokens`, in this order.
fn has_phrase(tokens: &[Token], words: &[Word]) -> bool {
    !words.is_empty()
        && tokens.windows(words.len()).any(|run| {
            words
                .iter()
                .zip(run)
                .all(|(word, token)| word.matches(token))
        })
}

const MAX_WEIGHT: f64 = 2.5;

/// About one paragraph, in words.
const NEAR: usize = 50;

/// The topics with any of `words`, best first. Those with the whole query in their
/// title come before the others.
pub(super) fn search<'a>(topics: &[Indexed<'a>], wanted: &str, words: &[Word]) -> Vec<&'a Topic> {
    let is_partial_title = |t: &Indexed| {
        // A shorter query is a whole word or nothing: "ip" is in "ship".
        wanted.chars().count() >= 4 && fold(&t.topic.title).contains(wanted)
            || has_phrase(&t.title, words)
    };
    // A rare word counts for more than a common one, but only up to a point: "exceed"
    // is rare and says little. A word in some title is what a question is about.
    // The topic about trade does not change what a word counts for in the others.
    let of_the_game = || topics.iter().filter(|t| t.topic.source != TRADE_SOURCE);
    let weights: Vec<f64> = words
        .iter()
        .map(|word| {
            let matching = of_the_game().filter(|t| t.has(word)).count();
            let weight = (of_the_game().count() as f64 / matching.max(1) as f64).ln() + 0.1;
            let is_topic = of_the_game().any(|t| word.count(&t.title) > 0);
            weight.min(MAX_WEIGHT) * if is_topic { 2.0 } else { 1.0 }
        })
        .collect();
    let weighed = |has: &dyn Fn(&Word) -> bool| -> f64 {
        let found = words.iter().zip(&weights).filter(|(word, _)| has(word));
        found.map(|(_, weight)| weight).sum()
    };
    let is_about_trade = wanted
        .split_whitespace()
        .any(|word| ABOUT_TRADE.iter().any(|start| word.starts_with(start)));
    let score = |t: &Indexed| {
        // How many of the words it has decides first, then whether they are in the
        // title, and whether they are together. Repeats only break ties.
        let any = weighed(&|word| t.has(word));
        let title = weighed(&|word| word.count(&t.title) > 0);
        let near = t
            .text
            .chunks(NEAR / 2)
            .enumerate()
            .map(|(n, _)| {
                let start = n * NEAR / 2;
                let end = t.text.len().min(start + NEAR);
                weighed(&|word| word.count(&t.text[start..end]) > 0)
            })
            .fold(0.0, f64::max);
        let pairs = words.windows(2).zip(weights.windows(2));
        let pairs =
            pairs.filter(|(pair, _)| has_phrase(&t.title, pair) || has_phrase(&t.text, pair));
        let pairs: f64 = pairs.map(|(_, weights)| weights.iter().sum::<f64>()).sum();
        let repeats = words.iter().zip(&weights);
        let repeats = repeats.map(|(word, weight)| weight * (word.count(&t.text) as f64).ln_1p());
        let passes = is_about_trade || t.topic.source != TRADE_SOURCE;
        let score = 2.0 * any + 1.5 * title + near + 0.5 * pairs + 0.2 * repeats.sum::<f64>();
        score * if passes { 1.0 } else { 0.5 }
    };
    let mut found: Vec<(bool, f64, &Topic)> = topics
        .iter()
        .map(|t| (is_partial_title(t), score(t), t.topic))
        .filter(|(is_title, score, _)| *is_title || *score > 0.0)
        .collect();
    // A stable sort: equal scores stay in the codex's order.
    found.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.total_cmp(&a.1)));
    found.into_iter().map(|(_, _, topic)| topic).collect()
}

/// The sentences of `text`, in a row and at most `limit` characters long, that have
/// the most of `words`. Dots mark where text is left out.
pub(super) fn extract(text: &str, words: &[Word], limit: usize) -> String {
    let sentences: Vec<&str> = text
        .split_inclusive('\n')
        .flat_map(|line| line.split_inclusive(". "))
        .collect();
    let length = |sentence: &str| sentence.chars().count();
    let mut best = (0, 0, 0..0);
    for start in 0..sentences.len() {
        // At least one sentence, however long.
        let mut end = start + 1;
        let mut total = length(sentences[start]);
        while end < sentences.len() && total + length(sentences[end]) <= limit {
            total += length(sentences[end]);
            end += 1;
        }
        let tokens = tokens(&sentences[start..end].concat());
        let counts = words.iter().map(|word| word.count(&tokens));
        let counts: Vec<usize> = counts.filter(|count| *count > 0).collect();
        let hits = (counts.len(), counts.iter().sum());
        if best.2.is_empty() || hits > (best.0, best.1) {
            best = (hits.0, hits.1, start..end);
        }
    }
    let range = best.2;
    let start = if range.start > 0 { "... " } else { "" };
    let end = if range.end < sentences.len() {
        " ..."
    } else {
        ""
    };
    format!("{start}{}{end}", sentences[range].concat().trim())
}

//! Looks up the game's own explanation of a rule, in the player's game files:
//! the codex, chosen tooltips and chosen constants.
//!
//! The codex shows some entries only after certain research. Those are removed
//! before anything else is done with a query. So they are missing from every list and
//! search, and a query for one gets the same answer as a query for a made-up topic.

mod advice;
mod chosen;
mod files;
mod markup;
mod search;
#[cfg(test)]
mod tests;

use std::path::Path;

use serde_json::{Value, json};

use crate::contract::Snapshot;
use crate::names::{close_names, fold};
use files::Files;
pub(crate) use markup::{fill, plain, records, text_lines};
use search::{Indexed, Word, extract, query_words, search, title_words};

const TRADE_TOPIC: &str = "Trade with other factions";
const TRADE_SOURCE: &str = "this server, from the game's code";
/// A player who asks for one of these means a trade.
const TRADE_WORDS: [&str; 17] = [
    "trade",
    "trades",
    "trading",
    "trade value",
    "trade price",
    "trade prices",
    "price",
    "prices",
    "sell",
    "selling",
    "buy",
    "buying",
    "exchange",
    "org value",
    "org values",
    "org price",
    "value of orgs",
];

const PRIMER: &str = include_str!("primer.md");

const CODEX: &str = "the game's codex";
const TOOLTIP: &str = "tooltips in the game";
const CONSTANTS_FILE: &str = "the game's rule constants";

pub(crate) const NOT_AVAILABLE: &str = "(value not available)";
pub(crate) const MISSING_TEXT: &str = "(this text is missing from the game's files)";

/// Tooltips are written for the thing the player points at, and here nothing is.
const TOOLTIPS_ARE_GENERAL: &str = "Tooltips say \"this nation\", \"this hab\" or \"our\". Read \
    them as general rules: they say nothing about the state of this campaign.";

/// The most characters of text in one answer.
const MAX_CHARS: usize = 8000;
/// The most characters of titles in the list of topics. The real list has about 3,000.
const MAX_LIST_CHARS: usize = 12000;
const MAX_RESULTS: usize = 6;
const MAX_OTHER_MATCHES: usize = 10;
/// How many characters of a search result to quote, unless one sentence has more.
const EXTRACT_CHARS: usize = 350;
/// The same for the best result, which is most often the answer.
const BEST_EXTRACT_CHARS: usize = 2000;

/// The answer to `query`, or without one, the primer and the list of topics. The
/// error is written for the advisor.
///
/// The files are read every time, so that a game update is never missed.
pub fn lookup(
    templates: &Path,
    query: Option<&str>,
    part: Option<&str>,
    s: Option<&Snapshot>,
) -> Result<Value, String> {
    let part = part.map(str::trim).filter(|part| !part.is_empty());
    let query = query.map(str::trim).filter(|query| !query.is_empty());
    let query = query.map(|query| match TRADE_WORDS.contains(&fold(query).as_str()) {
        true => TRADE_TOPIC,
        false => query,
    });
    if let Some(advice) = query.and_then(advice::find) {
        // It needs no file, and it is never cut.
        return match part {
            None | Some("1") => Ok(advice.answer()),
            Some(_) => Err(format!(
                "\"{}\" has no parts: leave out `part`.",
                advice.topic
            )),
        };
    }
    let topics = match Files::read(templates).and_then(|files| files.topics(s)) {
        Ok(topics) => topics,
        // The primer needs no file.
        Err(error) if query.is_none() && part.is_none() => {
            return Ok(json!({
                "primer": PRIMER,
                "strategy_topics": advice::list(),
                "topics_error": error,
            }));
        }
        Err(error) => return Err(error),
    };
    let found = query.map(|query| find(&topics, query)).transpose()?;
    match found {
        Some(Found::Topic(topic)) => topic.answer(part, &topics),
        _ if part.is_some() => Err(
            "`part` is only for a topic whose text was cut. Pass the topic's title as `query`."
                .to_string(),
        ),
        Some(Found::Results(results)) => Ok(results),
        None => Ok(list(&topics)),
    }
}

/// One thing to look up.
struct Topic {
    title: String,
    /// The title, with where it is from if another topic has the same one.
    name: String,
    source: &'static str,
    /// The title of the main codex topic it is under.
    section: String,
    is_main: bool,
    text: String,
    list_not_shown: Option<String>,
}

impl Topic {
    fn new(title: &str, source: &'static str, text: String) -> Self {
        Self {
            title: title.to_string(),
            name: title.to_string(),
            source,
            section: String::new(),
            is_main: false,
            text,
            list_not_shown: None,
        }
    }

    fn answer(&self, part: Option<&str>, topics: &[Self]) -> Result<Value, String> {
        let parts = parts(&self.text);
        let number = match part {
            None => 1,
            Some(part) => part
                .parse()
                .ok()
                .filter(|part| (1..=parts.len()).contains(part))
                .ok_or_else(|| {
                    format!(
                        "`part` must be a number from 1 to {}: \"{}\" has no other parts.",
                        parts.len(),
                        self.name
                    )
                })?,
        };
        let mut answer = json!({
            "title": self.name,
            "source": self.source,
            "text": parts[number - 1],
        });
        if parts.len() > 1 {
            answer["part"] = json!(format!("{number} of {}", parts.len()));
            answer["cut"] = json!(
                "This is not the whole text. Call `lookup_rules` again with this title and \
                 another number as `part`."
            );
        }
        if self.source == TOOLTIP {
            answer["how_to_read"] = json!(TOOLTIPS_ARE_GENERAL);
        }
        if let Some(note) = &self.list_not_shown {
            answer["list_not_shown"] = json!(note);
        }
        if self.is_main {
            let subtopics = subtopics(self, topics);
            if !subtopics.is_empty() {
                answer["subtopics"] = json!(subtopics);
            }
        }
        Ok(answer)
    }
}

fn subtopics<'a>(main: &Topic, topics: &'a [Topic]) -> Vec<&'a str> {
    topics
        .iter()
        .filter(|t| t.source == CODEX && !t.is_main && t.section == main.title)
        .map(|t| t.name.as_str())
        .collect()
}

/// `text` in pieces of at most `MAX_CHARS` characters, cut at the end of a line, or
/// else between words.
fn parts(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut rest = text;
    while let Some((limit, _)) = rest.char_indices().nth(MAX_CHARS) {
        let head = &rest[..limit];
        let cut = head.rfind('\n').or_else(|| head.rfind(' '));
        let cut = cut.filter(|cut| *cut > 0).unwrap_or(limit);
        parts.push(&rest[..cut]);
        rest = rest[cut..].trim_start();
    }
    parts.push(rest);
    parts
}

fn list(topics: &[Topic]) -> Value {
    let mut length = 0;
    let fits = topics.iter().take_while(|topic| {
        length += topic.name.chars().count();
        length <= MAX_LIST_CHARS
    });
    let listed = &topics[..fits.count()];
    let codex: Vec<Value> = listed
        .iter()
        .filter(|t| t.is_main)
        .map(|main| json!({"topic": main.name, "subtopics": subtopics(main, listed)}))
        .collect();
    let from = |source: &str| -> Vec<&str> {
        let topics = listed.iter().filter(|t| t.source == source);
        topics.map(|t| t.name.as_str()).collect()
    };
    let mut answer = json!({
        "primer": PRIMER,
        "strategy_topics": advice::list(),
        "topics": {
            "codex": codex,
            "tooltips": from(TOOLTIP),
            "constants": from(CONSTANTS_FILE),
            "by_this_server": from(TRADE_SOURCE),
        },
        "topics_note": "Pass any of these as `query`. The game shows some topics only after \
            certain research, and those are left out until then.",
    });
    if listed.len() < topics.len() {
        answer["topics_not_listed"] = json!(topics.len() - listed.len());
    }
    answer
}

enum Found<'a> {
    Topic(&'a Topic),
    Results(Value),
}

/// The topic that `query` names in full, or those it may mean.
fn find<'a>(topics: &'a [Topic], query: &str) -> Result<Found<'a>, String> {
    let wanted = fold(query);
    let indexed: Vec<Indexed> = topics.iter().map(Indexed::new).collect();
    let (words, read_as) = query_words(&wanted, &indexed);
    let by_name = |t: &Indexed| fold(&t.topic.name) == wanted;
    let by_title = |t: &Indexed| {
        fold(&t.topic.title) == wanted
            || !words.is_empty() && title_words(&t.title).eq(words.iter().map(Word::stem))
    };
    // Only a full title: part of one can be the wrong topic, and the answer would
    // not say that there are better ones.
    let tests: [&dyn Fn(&Indexed) -> bool; 2] = [&by_name, &by_title];
    let mut found = Vec::new();
    for test in tests {
        found = indexed
            .iter()
            .filter(|t| test(t))
            .map(|t| t.topic)
            .collect();
        match found[..] {
            [] => {}
            // A corrected spelling is a guess, which only results can state.
            [topic] if read_as.is_empty() => return Ok(Found::Topic(topic)),
            _ => break,
        }
    }
    if found.is_empty() {
        found = search(&indexed, &wanted, &words);
    }
    if !found.is_empty() {
        let mut answer = results(&found, &words);
        if !read_as.is_empty() {
            answer["unknown_words_read_as"] = json!(read_as);
        }
        return Ok(Found::Results(answer));
    }
    let close = close_names(topics.iter().map(|t| t.name.as_str()), &wanted);
    let close = if close.is_empty() {
        String::new()
    } else {
        format!(" Close titles: {}.", close.join(", "))
    };
    Err(format!(
        "Nothing about \"{query}\" is in the rules the game shows.{close} Try other words, or \
         call `lookup_rules` without a query for the list of topics. The game shows some topics \
         only after certain research."
    ))
}

fn results(found: &[&Topic], words: &[Word]) -> Value {
    let (first, rest) = found.split_at(found.len().min(MAX_RESULTS));
    let results: Vec<Value> = first
        .iter()
        .enumerate()
        .map(|(n, topic)| {
            let limit = if n == 0 {
                BEST_EXTRACT_CHARS
            } else {
                EXTRACT_CHARS
            };
            json!({"title": topic.name, "extract": extract(&topic.text, words, limit)})
        })
        .collect();
    let mut answer = json!({
        "results": results,
        "note": "Best match first. \"...\" marks where an extract leaves text out: pass a title as \
            `query` for all of it.",
    });
    if first.iter().any(|topic| topic.source == TOOLTIP) {
        answer["how_to_read"] = json!(TOOLTIPS_ARE_GENERAL);
    }
    let (others, unlisted) = rest.split_at(rest.len().min(MAX_OTHER_MATCHES));
    if !others.is_empty() {
        let others: Vec<&str> = others.iter().map(|t| t.name.as_str()).collect();
        answer["other_matches"] = json!(others);
    }
    if !unlisted.is_empty() {
        answer["weaker_matches_not_listed"] = json!(unlisted.len());
    }
    answer
}

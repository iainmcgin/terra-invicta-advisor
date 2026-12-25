//! Looks up the game's own explanation of a rule, in the player's game files:
//! the codex, chosen tooltips and chosen constants.
//!
//! The codex shows some entries only after certain research. Those are removed
//! before anything else is done with a query, so that they get the answer that a
//! topic that does not exist gets, and are missing from every list and search.

mod advice;
mod chosen;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use crate::contract::Snapshot;
use crate::names::{close_names, fold};
use crate::templates::{Record, text, unusable};
use chosen::{CONSTANTS, Param, TOOLTIPS};

/// Words, or their beginnings, of a question about trade. For others the topic, which names
/// every resource, would push out what the game says of one ("how is boost produced").
const ABOUT_TRADE: [&str; 12] = [
    "trad", "pric", "sell", "sold", "buy", "worth", "valu", "contact", "exchang", "offer", "deal",
    "pay",
];

/// Not from the game's texts, which say nothing of prices.
const TRADE: &str = include_str!("trade.md");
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

const CODEX_FILE: &str = "TICodexEntryTemplate.json";
const CONFIG_FILE: &str = "TIGlobalConfig.json";

/// The English texts read: the codex, the files of the chosen tooltips, and one
/// more that the codex refers to.
const TEXT_FILES: [&str; 7] = [
    "UICodex.en",
    "UINation.en",
    "UICouncilor.en",
    "UIHabs.en",
    "UIFleets.en",
    "UIScience.en",
    "UIGeneralControls.en",
];

const CODEX: &str = "the game's codex";
const TOOLTIP: &str = "tooltips in the game";
const CONSTANTS_FILE: &str = "the game's rule constants";

const DEPENDS_ON_NATION: &str = "(value depends on the nation)";
pub(crate) const NOT_AVAILABLE: &str = "(value not available)";
pub(crate) const MISSING_TEXT: &str = "(this text is missing from the game's files)";

/// Tooltips are written for the thing the player points at, and here nothing is.
const TOOLTIPS_ARE_GENERAL: &str = "Tooltips say \"this nation\", \"this hab\" or \"our\". Read \
    them as general rules: they say nothing about the state of this campaign.";

/// The most characters of text in one answer.
const MAX_CHARS: usize = 8000;
const MAX_TITLE_CHARS: usize = 120;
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

/// The game's files, read but not filtered. It must not leave this module.
struct Files {
    /// In the order that the codex lists them.
    codex: Vec<Record>,
    texts: HashMap<String, String>,
    config: Record,
}

impl Files {
    /// Errors never quote a file, which could reveal a secret name.
    fn read(templates: &Path) -> Result<Self, String> {
        let codex_path = templates.join(CODEX_FILE);
        let error = |reason: &str| unusable(&codex_path, reason);
        let mut codex = records(&codex_path)?;
        for entry in &codex {
            if text(entry, "dataName").is_empty() || text(entry, "locPath").is_empty() {
                return Err(error("an entry in it has no dataName or locPath"));
            }
            if entry.get("index").and_then(Value::as_f64).is_none() {
                return Err(error("an entry in it has no index"));
            }
        }
        // Without this field nothing says which entries are secret.
        if !codex.iter().any(|e| !text(e, "unlockTech").is_empty()) {
            return Err(error("no entry in it says which research unlocks it"));
        }
        codex.sort_by(|a, b| index(a).total_cmp(&index(b)));

        let config_path = templates.join(CONFIG_FILE);
        let config = records(&config_path)?
            .into_iter()
            .next()
            .ok_or_else(|| unusable(&config_path, "it is empty"))?;

        let mut texts = HashMap::new();
        for name in TEXT_FILES {
            let path = templates.join("../Localization/en").join(name);
            let bytes = fs::read(&path).map_err(|e| unusable(&path, &e.to_string()))?;
            let mut has_texts = false;
            for (key, value) in text_lines(&String::from_utf8_lossy(&bytes)) {
                has_texts |= key.starts_with("UI.");
                // The first of two equal keys counts.
                texts.entry(key.to_string()).or_insert(value);
            }
            if !has_texts {
                return Err(unusable(&path, "it has no texts that this server can read"));
            }
        }
        Ok(Self {
            codex,
            texts,
            config,
        })
    }

    /// Every topic that the game shows a player with this snapshot. The error is for
    /// a shown entry without a usable title, and does not say which one.
    fn topics(&self, s: Option<&Snapshot>) -> Result<Vec<Topic>, String> {
        let mut topics: Vec<Topic> = Vec::new();
        let mut shown = HashSet::new();
        let mut section = String::new();
        for entry in self.codex.iter().filter(|entry| is_unlocked(entry, s)) {
            let loc_path = text(entry, "locPath");
            let title = self.text(&format!("{loc_path}.Title"));
            let title = title.map(plain).unwrap_or_default();
            if title.is_empty() || title.chars().count() > MAX_TITLE_CHARS {
                let path = Path::new(TEXT_FILES[0]);
                return Err(unusable(path, "a codex entry has no usable title in it"));
            }
            let is_main = entry.get("mainTopic") == Some(&Value::Bool(true));
            if is_main {
                section.clone_from(&title);
            }
            let params = entry.get("textParams").and_then(Value::as_array);
            let params: Vec<String> = params
                .into_iter()
                .flatten()
                .map(|name| self.constant(name.as_str().unwrap_or_default()))
                .collect();
            shown.insert(text(entry, "dataName"));
            topics.push(Topic {
                name: title.clone(),
                title,
                source: CODEX,
                section: section.clone(),
                is_main,
                text: self.codex_text(loc_path, &params),
                list_not_shown: list_not_shown(text(entry, "templateToPull")),
            });
        }
        for tooltip in TOOLTIPS {
            let lines = tooltip.lines.iter().map(|line| {
                let params: Vec<String> = line.params.iter().map(|p| self.param(p)).collect();
                let text = self.text(line.key).map_or_else(
                    || MISSING_TEXT.to_string(),
                    |text| plain(&fill(&self.resolve(text), &params)),
                );
                match line.label {
                    "" => text,
                    label => format!("{label}: {}", text.trim_start_matches(['-', ' '])),
                }
            });
            let text = lines.collect::<Vec<_>>().join("\n");
            topics.push(Topic::new(tooltip.title, TOOLTIP, text));
        }
        for constants in CONSTANTS {
            let mut text = constants.meaning.to_string();
            for item in constants.items {
                if item.codex_entry.is_none_or(|entry| shown.contains(entry)) {
                    let value = self.constant(item.name);
                    text.push_str(&format!("\n{}: {value} ({})", item.label, item.name));
                }
            }
            topics.push(Topic::new(constants.title, CONSTANTS_FILE, text));
        }

        topics.push(Topic::new(TRADE_TOPIC, TRADE_SOURCE, TRADE.to_string()));

        // Only among the shown topics: otherwise a longer name would tell that a
        // hidden topic shares it.
        let mut uses: HashMap<String, usize> = HashMap::new();
        for topic in &topics {
            *uses.entry(fold(&topic.title)).or_default() += 1;
        }
        for topic in &mut topics {
            if uses[&fold(&topic.title)] > 1 {
                let place = match topic.source {
                    CODEX if topic.is_main => "main topic",
                    CODEX => &topic.section,
                    source => source,
                };
                topic.name = format!("{} ({place})", topic.title);
            }
        }
        Ok(topics)
    }

    fn text(&self, key: &str) -> Option<&str> {
        self.texts.get(key).map(String::as_str)
    }

    /// The numbered lines of an entry, up to the first number that is missing, as
    /// `CodexController.SelectTopicIE` counts them.
    fn codex_text(&self, loc_path: &str, params: &[String]) -> String {
        let mut lines = Vec::new();
        while let Some(line) = self.text(&format!("{loc_path}{}", lines.len())) {
            lines.push(plain(&fill(&self.resolve(line), params)));
        }
        if lines.is_empty() {
            return MISSING_TEXT.to_string();
        }
        lines.join("\n")
    }

    /// `line` with each `<LOC,Some.Key>` replaced by the text it refers to.
    fn resolve(&self, line: &str) -> String {
        const START: &str = "<LOC,";
        let mut resolved = String::new();
        let mut rest = line;
        while let Some((before, after)) = rest.split_once(START) {
            let (key, after) = after.split_once('>').unwrap_or((after, ""));
            resolved.push_str(before);
            // A text that refers to another one would need a second round. None does.
            let text = self.text(key.trim()).filter(|text| !text.contains(START));
            resolved.push_str(text.unwrap_or(MISSING_TEXT));
            rest = after;
        }
        resolved + rest
    }

    fn constant(&self, name: &str) -> String {
        let value = self.config.get(name).and_then(Value::as_f64);
        value.map_or_else(|| NOT_AVAILABLE.to_string(), |value| value.to_string())
    }

    fn param(&self, param: &Param) -> String {
        match param {
            Param::Config(name) => self.constant(name),
            Param::Points(name) => match self.constant(name).as_str() {
                "1" => "1 Investment Point".to_string(),
                value => format!("{value} Investment Points"),
            },
            Param::Nation => DEPENDS_ON_NATION.to_string(),
            Param::Word(word) => (*word).to_string(),
        }
    }
}

/// The keys and texts of an English text file, as `LocalizationManager.ProcessLocEntry`
/// reads them: tabs go, and `//` starts a comment.
pub(crate) fn text_lines(file: &str) -> impl Iterator<Item = (&str, String)> {
    file.lines().filter_map(|line| {
        let (key, value) = line.trim_start_matches('\u{feff}').split_once('=')?;
        let value = value.split("//").next().unwrap_or_default();
        Some((key, value.replace('\t', "").trim_end().to_string()))
    })
}

fn index(entry: &Record) -> f64 {
    entry.get("index").and_then(Value::as_f64).unwrap_or(0.0)
}

/// The records of a JSON file that may have comments.
pub(crate) fn records(path: &Path) -> Result<Vec<Record>, String> {
    let bytes = fs::read(path).map_err(|e| unusable(path, &e.to_string()))?;
    let json = String::from_utf8_lossy(&bytes);
    // Into `Value`, because its syntax errors give only a position. Those for a
    // wrong type quote the value.
    let json: Value = serde_json::from_str(&without_comments(json.trim_start_matches('\u{feff}')))
        .map_err(|e| unusable(path, &format!("it is not valid JSON ({e})")))?;
    let Value::Array(items) = json else {
        return Err(unusable(path, "it is not a list of records"));
    };
    items
        .into_iter()
        .map(|item| match item {
            Value::Object(record) => Ok(record),
            _ => Err(unusable(path, "an entry in it is not a record")),
        })
        .collect()
}

/// `json` with `//` and `/* */` comments outside strings blanked out. Line breaks
/// stay, so that an error still gives the right line.
fn without_comments(json: &str) -> String {
    let mut clean = String::with_capacity(json.len());
    let mut chars = json.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        match c {
            '\\' if in_string => {
                clean.push(c);
                clean.extend(chars.next());
                continue;
            }
            '"' => in_string = !in_string,
            '/' if !in_string && chars.peek() == Some(&'/') => {
                while chars.next_if(|c| *c != '\n').is_some() {}
                continue;
            }
            '/' if !in_string && chars.peek() == Some(&'*') => {
                chars.next();
                let mut last = ' ';
                for c in chars.by_ref() {
                    if c == '\n' {
                        clean.push(c);
                    }
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
                clean.push(' ');
                continue;
            }
            _ => {}
        }
        clean.push(c);
    }
    clean
}

/// Whether the codex shows this entry. `CodexTopicListItemController.UpdateListItem`
/// hides it unless `unlockTech` is empty, one of the world's finished techs or one
/// of the player's finished projects. A stale snapshot does no harm, because
/// finished research stays finished.
fn is_unlocked(entry: &Record, s: Option<&Snapshot>) -> bool {
    match entry.get("unlockTech") {
        None | Some(Value::Null) => true,
        Some(Value::String(name)) if name.is_empty() => true,
        Some(Value::String(name)) => s.is_some_and(|s| {
            let research = &s.research;
            research.finished_techs.contains(name) || research.completed_projects.contains(name)
        }),
        Some(_) => false,
    }
}

/// What to say about the list that the game adds to an entry's text.
fn list_not_shown(template: &str) -> Option<String> {
    let what = match template {
        "" => return None,
        "TIMissionTemplate" => {
            return Some(
                "The game lists the missions here. `lookup_template` with type `mission` has \
                 those it may show, one at a time and by name."
                    .to_string(),
            );
        }
        "TITraitTemplate" => {
            return Some(
                "The game lists the traits here. `lookup_template` with type `trait` has those \
                 that a councilor you can see has or can get, one at a time and by name."
                    .to_string(),
            );
        }
        "TMissionTemplate_Alien" => "missions",
        "TICouncilorTypeTemplate" => "professions",
        "TIPolicyTemplate" => "policies",
        "TIArmyOperationTemplate" => "army operations",
        "TIFleetOperationTemplate" => "fleet operations",
        "TIOfficerTemplate" => "officers",
        "TechCategory" => "research categories",
        _ => "details",
    };
    Some(format!(
        "The game adds a list of {what} here. No tool has that list."
    ))
}

/// `text` with `{0}` and the like replaced. One without a value is never left bare.
pub(crate) fn fill(text: &str, params: &[String]) -> String {
    let mut filled = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        filled.push_str(before);
        let inside = after.split_once('}');
        // The number can have a format after it: `{0:N1}`.
        let number = inside.and_then(|(inside, _)| inside.split(':').next()?.parse().ok());
        if let (Some(number), Some((_, after))) = (number, inside) {
            let value: Option<&String> = params.get::<usize>(number);
            filled.push_str(value.map_or(NOT_AVAILABLE, String::as_str));
            rest = after;
        } else {
            filled.push('{');
            rest = after;
        }
    }
    filled + rest
}

/// `raw` without the game's markup.
pub(crate) fn plain(raw: &str) -> String {
    let mut out = String::new();
    let mut rest = raw;
    while let Some((before, after)) = rest.split_once('<') {
        out.push_str(before);
        rest = after;
        // "x < 3" is text.
        let is_tag = after.starts_with(|c: char| c.is_ascii_alphabetic() || c == '/');
        let Some((tag, after)) = after.split_once('>').filter(|_| is_tag) else {
            out.push('<');
            continue;
        };
        rest = after;
        match tag.trim_end_matches('/').trim() {
            "br" => out.push('\n'),
            "sp" | "rcol" => out.push(' '),
            tag => {
                if let Some(icon) = tag.strip_prefix("sprite") {
                    out.push_str(&icon_word(icon, &out, rest));
                }
            }
        }
    }
    out.push_str(rest);

    let lines = out.replace("\\n", "\n");
    let lines = lines
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "));
    let lines: Vec<String> = lines.filter(|line| !line.is_empty()).collect();
    lines.join("\n")
}

/// The word for an icon, since a sentence can use one as a noun. Empty if the icon
/// only decorates the word beside it, or a line's start.
fn icon_word(tag: &str, before: &str, after: &str) -> String {
    let name = tag
        .trim_start_matches([' ', '='])
        .trim_start_matches("name=");
    let name = name.trim_matches('"').trim_start_matches("attribute_");
    let (word, is_noun) = match name {
        "mission_control" => ("Mission Control".to_string(), true),
        "currency" => ("Money".to_string(), true),
        "influence" => ("Influence".to_string(), true),
        "research" => ("research".to_string(), true),
        "investments" => ("Investment Points".to_string(), true),
        "administration" => ("Administration".to_string(), true),
        _ => (name.replace('_', " "), false),
    };
    let folded = word.to_lowercase();
    let before = before.rsplit('\n').next().unwrap_or_default().trim_end();
    let mut next = after.trim_start();
    while let Some((_, after)) = next.strip_prefix('<').and_then(|tag| tag.split_once('>')) {
        next = after.trim_start();
    }
    if before.to_lowercase().ends_with(&folded) || next.to_lowercase().starts_with(&folded) {
        String::new()
    } else if is_noun {
        word
    } else if before.is_empty() {
        String::new()
    } else {
        format!("({word})")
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

/// Words that say nothing about the topic of a question.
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
struct Word {
    stem: String,
    /// Whether longer words that start with the stem match too: "reduc" is in
    /// "reduction", but "power" must not match "powerful".
    is_prefix: bool,
}

impl Word {
    fn new(word: &str) -> Self {
        let stem = stem(word);
        let length = stem.chars().count();
        Self {
            is_prefix: length >= 5 && stem.len() < word.len() || length >= 7,
            stem,
        }
    }

    fn stem(&self) -> &str {
        &self.stem
    }

    fn matches(&self, token: &Token) -> bool {
        token.stem == self.stem || self.is_prefix && token.word.starts_with(&self.stem)
    }

    fn count(&self, tokens: &[Token]) -> usize {
        tokens.iter().filter(|token| self.matches(token)).count()
    }
}

struct Token {
    word: String,
    stem: String,
}

/// The words of `text`, in any case and with accents.
fn tokens(text: &str) -> Vec<Token> {
    split(&fold(text))
        .map(|word| Token {
            word: word.to_string(),
            stem: stem(word),
        })
        .collect()
}

fn split(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
}

fn is_stop_word(word: &str) -> bool {
    STOP_WORDS.contains(&format!(" {word} "))
}

fn title_words(title: &[Token]) -> impl Iterator<Item = &str> {
    title
        .iter()
        .filter(|token| !is_stop_word(&token.word))
        .map(|token| token.stem.as_str())
}

/// `word` without a common ending, so that "reduces" and "reducing" are one word.
fn stem(word: &str) -> String {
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
fn query_words(wanted: &str, topics: &[Indexed]) -> (Vec<Word>, BTreeMap<String, String>) {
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
struct Indexed<'a> {
    topic: &'a Topic,
    title: Vec<Token>,
    text: Vec<Token>,
}

impl<'a> Indexed<'a> {
    fn new(topic: &'a Topic) -> Self {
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
fn search<'a>(topics: &[Indexed<'a>], wanted: &str, words: &[Word]) -> Vec<&'a Topic> {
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

/// The sentences of `text`, in a row and at most `limit` characters long, that have
/// the most of `words`. Dots mark where text is left out.
fn extract(text: &str, words: &[Word], limit: usize) -> String {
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

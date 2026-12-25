//! The player's game files, and the topics made from them.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use serde_json::Value;

use super::chosen::{CONSTANTS, Param, TOOLTIPS, Tooltip};
use super::markup::{fill, plain, records, text_lines};
use super::{
    CODEX, CONSTANTS_FILE, MISSING_TEXT, NOT_AVAILABLE, TOOLTIP, TRADE_SOURCE, TRADE_TOPIC, Topic,
};
use crate::contract::Snapshot;
use crate::names::fold;
use crate::templates::{Record, text, unusable};

/// Not from the game's texts, which do not explain prices.
pub(super) const TRADE: &str = include_str!("../trade.md");

pub(super) const DEPENDS_ON_NATION: &str = "(value depends on the nation)";

pub(super) const MAX_TITLE_CHARS: usize = 120;

pub(super) const CODEX_FILE: &str = "TICodexEntryTemplate.json";

pub(super) const CONFIG_FILE: &str = "TIGlobalConfig.json";

/// The English texts read: the codex, the files of the chosen tooltips, and one
/// more that the codex refers to.
pub(super) const TEXT_FILES: [&str; 7] = [
    "UICodex.en",
    "UINation.en",
    "UICouncilor.en",
    "UIHabs.en",
    "UIFleets.en",
    "UIScience.en",
    "UIGeneralControls.en",
];

/// The game's files, read but not filtered: they name what the player must not see. It must not
/// leave `rules`.
pub(super) struct Files {
    /// In the order that the codex lists them.
    pub codex: Vec<Record>,
    texts: HashMap<String, String>,
    config: Record,
}

impl Files {
    /// Errors never quote a file, which could reveal a secret name.
    pub fn read(templates: &Path) -> Result<Self, String> {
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
    pub fn topics(&self, s: Option<&Snapshot>) -> Result<Vec<Topic>, String> {
        let codex: Vec<&Record> = self.codex.iter().filter(|e| is_unlocked(e, s)).collect();
        let mut topics = self.codex_topics(&codex)?;
        for tooltip in TOOLTIPS {
            topics.push(Topic::new(
                tooltip.title,
                TOOLTIP,
                self.tooltip_text(tooltip),
            ));
        }
        for constants in CONSTANTS {
            let mut lines = constants.meaning.to_string();
            for item in constants.items {
                let is_shown = |entry| codex.iter().any(|e| text(e, "dataName") == entry);
                if item.codex_entry.is_none_or(is_shown) {
                    let value = self.constant(item.name);
                    lines.push_str(&format!("\n{}: {value} ({})", item.label, item.name));
                }
            }
            topics.push(Topic::new(constants.title, CONSTANTS_FILE, lines));
        }

        topics.push(Topic::new(TRADE_TOPIC, TRADE_SOURCE, TRADE.to_string()));

        name_apart(&mut topics);
        Ok(topics)
    }

    fn codex_topics(&self, entries: &[&Record]) -> Result<Vec<Topic>, String> {
        let mut topics: Vec<Topic> = Vec::new();
        let mut section = String::new();
        for entry in entries {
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
        Ok(topics)
    }

    fn tooltip_text(&self, tooltip: &Tooltip) -> String {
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
        lines.collect::<Vec<_>>().join("\n")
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

/// Adds the place to the names of topics that have the same title.
fn name_apart(topics: &mut [Topic]) {
    // Only among the shown topics: otherwise a longer name would tell that a
    // hidden topic shares it.
    let mut uses: HashMap<String, usize> = HashMap::new();
    for topic in topics.iter() {
        *uses.entry(fold(&topic.title)).or_default() += 1;
    }
    for topic in topics {
        if uses[&fold(&topic.title)] > 1 {
            let place = match topic.source {
                CODEX if topic.is_main => "main topic",
                CODEX => &topic.section,
                source => source,
            };
            topic.name = format!("{} ({place})", topic.title);
        }
    }
}

fn index(entry: &Record) -> f64 {
    entry.get("index").and_then(Value::as_f64).unwrap_or(0.0)
}

/// Whether the codex shows this entry. `CodexTopicListItemController.UpdateListItem`
/// hides it unless `unlockTech` is empty, one of the world's finished techs or one
/// of the player's finished projects. A stale snapshot is safe here, because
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
pub(super) fn list_not_shown(template: &str) -> Option<String> {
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

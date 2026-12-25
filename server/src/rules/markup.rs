//! The form of the game's files: comments, placeholders and markup.

use std::fs;
use std::path::Path;

use serde_json::Value;

use super::NOT_AVAILABLE;
use crate::templates::{Record, unusable};

/// The keys and texts of an English text file, as `LocalizationManager.ProcessLocEntry`
/// reads them: tabs go, and `//` starts a comment.
pub(crate) fn text_lines(file: &str) -> impl Iterator<Item = (&str, String)> {
    file.lines().filter_map(|line| {
        let (key, value) = line.trim_start_matches('\u{feff}').split_once('=')?;
        let value = value.split("//").next().unwrap_or_default();
        Some((key, value.replace('\t', "").trim_end().to_string()))
    })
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

/// The word for an icon, because a sentence can use one as a noun. Empty if the icon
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

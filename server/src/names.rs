//! Finds a record by the id or name a question used for it.

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

const MAX_SUGGESTIONS: usize = 5;

/// The most matches that are named. More would hide the rest of the answer.
const MAX_MATCHES: usize = 8;

/// The lowest Jaro-Winkler similarity worth suggesting. It keeps a slip such as
/// two swapped letters and drops names that only share a few letters.
const CLOSE_ENOUGH: f64 = 0.7;

/// What a query matched.
#[derive(Debug)]
pub enum Match<'a, T> {
    One(&'a T),
    /// Several records. Each entry is a name and its ID, so the caller can ask again. If there are
    /// very many, the last entry says how many more.
    Many(Vec<String>),
    /// No record. Has up to five names close to the query.
    None(Vec<String>),
}

/// Finds `query` as an exact ID, then an exact name, then part of a name from the start of a word,
/// ignoring case and accents.
///
/// The first of these that matches anything decides. A match in the middle of a word does not
/// count: there, "USA" found Lusaka and "EU" Zeus Instruments.
pub fn find<'a, T>(
    items: &'a [T],
    query: &str,
    id: impl Fn(&T) -> i64,
    name: impl Fn(&T) -> &str,
) -> Match<'a, T> {
    let query = query.trim();
    let wanted = fold(query);
    if wanted.is_empty() {
        return Match::None(Vec::new());
    }
    let wanted_id = query.parse::<i64>().ok();

    let mut found: Vec<&T> = items.iter().filter(|i| Some(id(i)) == wanted_id).collect();
    if found.is_empty() {
        found = items.iter().filter(|i| fold(name(i)) == wanted).collect();
    }
    let long = long_name(&wanted);
    if found.is_empty()
        && let Some(long) = long
    {
        found = items.iter().filter(|i| is_nation(name(i), long)).collect();
    }
    if found.is_empty() {
        let wanted = long.unwrap_or(&wanted);
        found = items
            .iter()
            .filter(|i| has_from_a_word(name(i), wanted))
            .collect();
    }
    if found.is_empty() {
        return Match::None(close_names(items.iter().map(name), &wanted));
    }
    matched(&found, id, name)
}

/// Returns the match for all that fit.
pub(crate) fn matched<'a, T>(
    found: &[&'a T],
    id: impl Fn(&T) -> i64,
    name: impl Fn(&T) -> &str,
) -> Match<'a, T> {
    match *found {
        [] => Match::None(Vec::new()),
        [item] => Match::One(item),
        _ => {
            let shown = found.iter().take(MAX_MATCHES);
            let mut names: Vec<String> = shown
                .map(|i| format!("{} (id {})", name(i), id(i)))
                .collect();
            if found.len() > MAX_MATCHES {
                names.push(format!("and {} more", found.len() - MAX_MATCHES));
            }
            Match::Many(names)
        }
    }
}

/// Returns how the name of a nation begins that has a usual short form.
pub(crate) fn long_name(folded: &str) -> Option<&'static str> {
    match folded {
        "usa" | "us" | "u.s." | "u.s.a." => Some("united states"),
        "uk" | "u.k." => Some("united kingdom"),
        _ => None,
    }
}

/// Returns whether `query` is in `name` from the start of a word.
pub(crate) fn is_part_of(name: &str, query: &str) -> bool {
    let query = fold(query.trim());
    !query.is_empty() && has_from_a_word(name, &query)
}

fn is_nation(name: &str, long: &str) -> bool {
    let name = fold(name);
    name == long || name.strip_prefix(long) == Some(" of america")
}

/// Returns whether `wanted`, which is folded, is in `name` from the start of a word. A capital
/// after a small letter starts one too, as in "GainInfluence".
fn has_from_a_word(name: &str, wanted: &str) -> bool {
    let mut folded = String::new();
    let mut starts = Vec::new();
    let mut before = ' ';
    for c in name.nfd().filter(|c| !is_combining_mark(*c)) {
        if !before.is_alphanumeric()
            || !c.is_alphanumeric()
            || (before.is_lowercase() && c.is_uppercase())
        {
            starts.push(folded.len());
        }
        folded.extend(c.to_lowercase());
        before = c;
    }
    starts.iter().any(|at| folded[*at..].starts_with(wanted))
}

/// Returns the text in lower case without accents, so that "sao tome" finds "São Tomé".
pub(crate) fn fold(text: &str) -> String {
    text.nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

/// Returns whether two names are of one target. The snapshot says "Berlin" where the odds and the
/// open screen say "Berlin, Germany" (`TargetName` in OddsTargets.cs), and leaves out the orbit of
/// a station in the same way.
pub(crate) fn same_target(a: &str, b: &str) -> bool {
    let (a, b) = (fold(a), fold(b));
    let with_place = |long: &str, short: &str| {
        let rest = long.strip_prefix(short);
        !short.is_empty() && rest.is_some_and(|rest| rest.starts_with(", "))
    };
    a == b || with_place(&a, &b) || with_place(&b, &a)
}

/// Returns the names most like `wanted`, which is already folded, nearest first.
pub(crate) fn close_names<'a>(names: impl Iterator<Item = &'a str>, wanted: &str) -> Vec<String> {
    let mut scored: Vec<(f64, &str)> = names
        .map(|name| (strsim::jaro_winkler(wanted, &fold(name)), name))
        .filter(|(score, _)| *score >= CLOSE_ENOUGH)
        .collect();
    // Equal names score equally, so sorting by name too puts them side by side.
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(b.1)));
    scored.dedup_by_key(|(_, name)| *name);
    scored
        .into_iter()
        .take(MAX_SUGGESTIONS)
        .map(|(_, name)| name.to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_is_the_same_with_and_without_its_place() {
        for (a, b, same) in [
            ("Berlin", "berlin, Germany", true),
            ("Berlin, Germany", "Berlin", true),
            ("São Paulo, Brazil", "Sao Paulo", true),
            ("Berlin, Germany", "Berlin, Chad", false),
            ("Berlin", "Berlin West, Germany", false),
            ("Germany", "Berlin, Germany", false),
            ("Niger", "Nigeria", false),
            ("", ", Germany", false),
        ] {
            assert_eq!(same_target(a, b), same, "{a:?}, {b:?}");
        }
    }

    type Item = (i64, &'static str);

    fn search<'a>(items: &'a [Item], query: &str) -> Match<'a, Item> {
        find(items, query, |i| i.0, |i| i.1)
    }

    fn one(items: &[Item], query: &str) -> i64 {
        match search(items, query) {
            Match::One(item) => item.0,
            other => panic!("`{query}` should match one item, got {other:?}"),
        }
    }

    fn many(items: &[Item], query: &str) -> Vec<String> {
        match search(items, query) {
            Match::Many(candidates) => candidates,
            other => panic!("`{query}` should match several items, got {other:?}"),
        }
    }

    fn none(items: &[Item], query: &str) -> Vec<String> {
        match search(items, query) {
            Match::None(close) => close,
            other => panic!("`{query}` should match nothing, got {other:?}"),
        }
    }

    const PLACES: &[Item] = &[(1, "Korea"), (2, "South Korea"), (3, "Åland")];

    #[test]
    fn an_exact_name_wins_over_longer_names_containing_it() {
        assert_eq!(one(PLACES, "korea"), 1);
    }

    #[test]
    fn an_exact_id_matches() {
        assert_eq!(one(PLACES, " 2 "), 2);
    }

    #[test]
    fn a_unique_part_of_a_name_matches() {
        assert_eq!(one(PLACES, "south"), 2);
    }

    #[test]
    fn case_and_accents_are_ignored_on_both_sides() {
        assert_eq!(one(PLACES, "ALAND"), 3);
        assert_eq!(one(PLACES, "kóréa"), 1);
    }

    #[test]
    fn items_sharing_a_name_are_told_apart_by_id() {
        let fleets = [(8, "Unknown"), (9, "Unknown")];
        assert_eq!(
            many(&fleets, "unknown"),
            ["Unknown (id 8)", "Unknown (id 9)"]
        );
    }

    #[test]
    fn a_blank_query_matches_nothing_even_when_there_is_one_item() {
        for query in ["", "   "] {
            assert_eq!(none(&PLACES[..1], query), Vec::<String>::new());
        }
    }

    #[test]
    fn suggestions_are_close_names_nearest_first_and_at_most_five() {
        let items = [
            (1, "Fleet Alpha 1"),
            (2, "Fleet Alpha 2"),
            (3, "Fleet Alpha 3"),
            (4, "Fleet Alpha 4"),
            (5, "Fleet Alpha 5"),
            (6, "Fleet Alpha"),
            (7, "Zzz"),
        ];
        let close = none(&items, "Fleet Alhpa");
        assert_eq!(close.len(), 5, "{close:?}");
        assert_eq!(close[0], "Fleet Alpha");
        assert!(!close.contains(&"Zzz".to_string()), "{close:?}");
    }

    #[test]
    fn a_name_is_suggested_once() {
        let fleets = [(8, "Unknown"), (9, "Unknown")];
        assert_eq!(none(&fleets, "Unknwon"), ["Unknown"]);
    }

    #[test]
    fn a_part_of_a_name_counts_only_from_the_start_of_a_word() {
        let items = [
            (1, "Lusaka, Zambia"),
            (2, "Zeus Instruments"),
            (3, "United Kingdom"),
            (4, "Ukraine"),
            (5, "Washington, United States of America"),
            (6, "Saint-Denis"),
        ];
        assert!(matches!(search(&items, "EU"), Match::None(_)));
        assert!(matches!(search(&items, "usak"), Match::None(_)));
        assert_eq!(one(&items, "UK"), 3);
        assert_eq!(one(&items, "USA"), 5);
        assert_eq!(one(&items, "denis"), 6);
        let nation = [
            (5, "Washington, United States of America"),
            (7, "United States of America"),
        ];
        assert_eq!(one(&nation, "US"), 7, "the exact name before a part");
    }
}

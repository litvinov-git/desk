//! Fuzzy search over the text of a list's items.
//!
//! A word of the query is found in a text as written (a piece of it), or as an abbreviation: it starts where a word
//! starts, and each further letter follows the one before it, starts a word, or comes a little later in the same word
//! (`ffx` is Firefox). Letters strewn over a text are not a match.

use nucleo_matcher::{
    Config, Matcher, Utf32Str,
    chars::{normalize, to_lower_case},
    pattern::{AtomKind, CaseMatching, Normalization, Pattern},
};

/// How many letters of a word an abbreviation may pass over at a time.
const GAP: usize = 3;

/// A letter as it is compared: without its accent and, unless `cased`, small.
fn fold(c: char, cased: bool) -> char {
    if cased { normalize(c) } else { to_lower_case(normalize(c)) }
}

/// Whether `word` is in `text` as written.
fn contains(text: &[char], word: &[char]) -> bool {
    text.windows(word.len()).any(|piece| piece == word)
}

/// Whether `word` abbreviates `text`; `starts` says where its words do.
fn abbreviates(text: &[char], starts: &[bool], word: &[char]) -> bool {
    // Where the letters so far can end.
    let mut ends: Vec<usize> = (0..text.len()).filter(|&i| starts[i] && text[i] == word[0]).collect();
    for &letter in &word[1..] {
        let follows = |at: usize, end: usize| {
            end < at && (at == end + 1 || starts[at] || (at - end - 1 <= GAP && !starts[end + 1..=at].contains(&true)))
        };
        ends = (0..text.len()).filter(|&at| text[at] == letter && ends.iter().any(|&end| follows(at, end))).collect();
    }
    !ends.is_empty()
}

/// Whether every word of `query` is in `text`, as written or, with `short`, as an abbreviation.
fn admits(text: &str, query: &str, short: bool) -> bool {
    let original: Vec<char> = text.chars().collect();
    let starts: Vec<bool> = original
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let before = i.checked_sub(1).map(|i| original[i]);
            c.is_alphanumeric() && before.is_none_or(|b| !b.is_alphanumeric() || (b.is_lowercase() && c.is_uppercase()))
        })
        .collect();
    query.split_whitespace().all(|word| {
        // A capital in the query asks for that case.
        let cased = word.chars().any(char::is_uppercase);
        let text: Vec<char> = original.iter().map(|&c| fold(c, cased)).collect();
        let word: Vec<char> = word.chars().map(|c| fold(c, cased)).collect();
        contains(&text, &word) || (short && abbreviates(&text, &starts, &word))
    })
}

fn pattern(query: &str) -> Pattern {
    Pattern::new(query, CaseMatching::Smart, Normalization::Smart, AtomKind::Fuzzy)
}

/// The indices of the items matching `query`, best match first.
pub fn fuzzy<S: AsRef<str>>(items: impl Iterator<Item = S>, query: &str) -> Vec<usize> {
    let mut matcher = Matcher::new(Config::DEFAULT);
    let pattern = pattern(query);
    let mut buf = Vec::new();
    let mut scored: Vec<(u32, usize)> = items
        .enumerate()
        .filter_map(|(i, item)| {
            let text = item.as_ref();
            admits(text, query, true)
                .then(|| pattern.score(Utf32Str::new(text, &mut buf), &mut matcher))
                .flatten()
                .map(|score| (score, i))
        })
        .collect();
    scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    scored.into_iter().map(|(_, i)| i).collect()
}

/// `fuzzy` over items with several texts, each with a weight (a name counts more than a description): an item scores
/// its best weighted match. Only the texts of the greatest weight can be abbreviated; the others match as written. Best
/// first, equal ones in their order; without a query, all of them.
pub fn weighted<'a, const N: usize>(items: impl Iterator<Item = [(&'a str, u32); N]>, query: &str) -> Vec<usize> {
    let query = query.trim();
    if query.is_empty() {
        return (0..items.count()).collect();
    }
    let mut matcher = Matcher::new(Config::DEFAULT);
    let pattern = pattern(query);
    let mut buf = Vec::new();
    let mut scored: Vec<(u32, usize)> = items
        .enumerate()
        .filter_map(|(i, texts)| {
            let greatest = texts.iter().map(|t| t.1).max().unwrap_or(0);
            let score = |(text, weight): (&str, u32)| {
                if !admits(text, query, weight == greatest) {
                    return 0;
                }
                pattern.score(Utf32Str::new(text, &mut buf), &mut matcher).unwrap_or(0) * weight
            };
            texts.into_iter().map(score).max().filter(|&best| best > 0).map(|best| (best, i))
        })
        .collect();
    scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    scored.into_iter().map(|(_, i)| i).collect()
}

/// The fewest letters that a slip is looked for in: fewer are a slip away from nearly anything.
const SLIP: usize = 3;

/// Whether `a` and `b` are the same but for one slip of the fingers: a letter wrong, missing or extra, or two next to
/// each other the wrong way round.
fn slipped(a: &[char], b: &[char]) -> bool {
    let same = a.iter().zip(b).take_while(|(a, b)| a == b).count();
    let (a, b) = (&a[same..], &b[same..]);
    let swapped = a.len() > 1 && b.len() > 1 && a[0] == b[1] && a[1] == b[0] && a[2..] == b[2..];
    a.is_empty() && b.len() <= 1
        || b.is_empty() && a.len() <= 1
        || !a.is_empty() && !b.is_empty() && (a[1..] == b[1..] || a[1..] == b[..] || a[..] == b[1..])
        || swapped
}

/// The items with a word that starts as `query` would without one slip, in their order: what to list when nothing
/// matches. Only for a single word of three letters or more.
pub fn typos<S: AsRef<str>>(items: impl Iterator<Item = S>, query: &str) -> Vec<usize> {
    let query: Vec<char> = query.trim().chars().map(|c| fold(c, false)).collect();
    if query.len() < SLIP || query.iter().any(|c| c.is_whitespace()) {
        return Vec::new();
    }
    let close = |text: &str| {
        text.split(|c: char| !c.is_alphanumeric()).any(|word| {
            let word: Vec<char> = word.chars().map(|c| fold(c, false)).collect();
            (query.len() - 1..=query.len() + 1).any(|n| n <= word.len() && slipped(&word[..n], &query))
        })
    };
    items.enumerate().filter(|(_, item)| close(item.as_ref())).map(|(i, _)| i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_best_match_comes_first() {
        let items = ["Massive Attack", "Mezzanine", "Portishead"];
        assert_eq!(fuzzy(items.iter(), "mzz"), vec![1]);
        assert_eq!(fuzzy(items.iter(), "ma")[0], 0);
        assert!(fuzzy(items.iter(), "zzzq").is_empty());
    }

    #[test]
    fn one_slip_is_forgiven() {
        let names = ["Firefox", "Files", "audio", "screen", "Disk Usage"];
        for (query, found) in
            [("frefox", 0), ("fierfox", 0), ("firrfox", 0), ("fireefox", 0), ("auido", 2), ("sreen", 3), ("usgae", 4)]
        {
            assert_eq!(typos(names.iter(), query), [found], "{query}");
        }
        for query in ["au", "xyz", "frfx", "fire fox"] {
            assert!(typos(names.iter(), query).is_empty(), "{query}");
        }
    }

    #[test]
    fn a_word_is_a_piece_or_an_abbreviation() {
        let admits = |text, query| super::admits(text, query, true);
        for (text, query) in [
            ("Firefox", "ffx"),
            ("Firefox", "fox"),
            ("File Browser", "fb"),
            ("LibreOffice Writer", "low"),
            ("Beyoncé", "beyonce"),
            ("Massive Attack", "att mas"),
        ] {
            assert!(admits(text, query), "{query} in {text}");
        }
        for (text, query) in
            [("Files", "le x"), ("Calculator", "ccr"), ("Disk Usage Analyzer", "kaz"), ("Firefox", "Fox")]
        {
            assert!(!admits(text, query), "{query} in {text}");
        }
        // The lesser texts only as written.
        let texts = [[("Name", 2), ("web browser", 1)]];
        assert_eq!(weighted(texts.into_iter(), "brow"), vec![0]);
        assert!(weighted(texts.into_iter(), "wbr").is_empty());
    }
}

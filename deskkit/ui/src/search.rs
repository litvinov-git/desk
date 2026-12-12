//! Fuzzy search over the text of a list's items.

use nucleo_matcher::{
    Config, Matcher, Utf32Str,
    pattern::{CaseMatching, Normalization, Pattern},
};

/// The indices of the items matching `query` loosely (its letters in order, as in a fuzzy finder), best match first.
pub fn fuzzy<S: AsRef<str>>(items: impl Iterator<Item = S>, query: &str) -> Vec<usize> {
    let mut matcher = Matcher::new(Config::DEFAULT);
    let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
    let mut buf = Vec::new();
    let mut scored: Vec<(u32, usize)> = items
        .enumerate()
        .filter_map(|(i, item)| {
            pattern.score(Utf32Str::new(item.as_ref(), &mut buf), &mut matcher).map(|score| (score, i))
        })
        .collect();
    scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    scored.into_iter().map(|(_, i)| i).collect()
}

/// `fuzzy` over items with several texts, each with a weight (a name counts more than a description): an item scores
/// its best weighted match. Best first, equal ones in their order; without a query, all of them.
pub fn weighted<'a, const N: usize>(items: impl Iterator<Item = [(&'a str, u32); N]>, query: &str) -> Vec<usize> {
    let query = query.trim();
    if query.is_empty() {
        return (0..items.count()).collect();
    }
    let mut matcher = Matcher::new(Config::DEFAULT);
    let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
    let mut buf = Vec::new();
    let mut scored: Vec<(u32, usize)> = items
        .enumerate()
        .filter_map(|(i, texts)| {
            let score = |(text, weight): (&str, u32)| {
                pattern.score(Utf32Str::new(text, &mut buf), &mut matcher).unwrap_or(0) * weight
            };
            texts.into_iter().map(score).max().filter(|&best| best > 0).map(|best| (best, i))
        })
        .collect();
    scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    scored.into_iter().map(|(_, i)| i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_in_order_match_and_the_best_comes_first() {
        let items = ["Massive Attack", "Mezzanine", "Portishead"];
        assert_eq!(fuzzy(items.iter(), "mzz"), vec![1]);
        assert_eq!(fuzzy(items.iter(), "ma")[0], 0);
        assert!(fuzzy(items.iter(), "zzzq").is_empty());
    }
}

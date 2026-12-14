//! Filtering the list by typing, as broot does: the letters in order anywhere in the name, without case.

use std::ffi::OsStr;

use nucleo_matcher::{
    Config, Matcher, Utf32Str,
    pattern::{Atom, AtomKind, CaseMatching, Normalization},
};

use crate::listing::Entry;

/// The places (in characters) of the letters of `name` that `filter` matched.
pub fn positions(name: &str, filter: &str) -> Vec<u32> {
    let mut indices = Vec::new();
    if !filter.is_empty() {
        let atom = Atom::new(filter, CaseMatching::Ignore, Normalization::Smart, AtomKind::Fuzzy, false);
        let mut buf = Vec::new();
        atom.indices(Utf32Str::new(name, &mut buf), &mut Matcher::new(Config::DEFAULT), &mut indices);
    }
    indices
}

/// The entries matching `filter`, in list order, and which of them matches best (an index into those).
pub fn apply(entries: &[Entry], filter: &str) -> (Vec<usize>, usize) {
    if filter.is_empty() {
        return ((0..entries.len()).collect(), 0);
    }
    let atom = Atom::new(filter, CaseMatching::Ignore, Normalization::Smart, AtomKind::Fuzzy, false);
    let mut matcher = Matcher::new(Config::DEFAULT);
    let mut buf = Vec::new();
    let mut shown = Vec::new();
    let mut best = (0, 0);
    for (i, entry) in entries.iter().enumerate() {
        let name = OsStr::to_string_lossy(&entry.name);
        if let Some(score) = atom.score(Utf32Str::new(&name, &mut buf), &mut matcher) {
            if shown.is_empty() || score > best.0 {
                best = (score, shown.len());
            }
            shown.push(i);
        }
    }
    (shown, best.1)
}

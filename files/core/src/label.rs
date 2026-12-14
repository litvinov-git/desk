//! The labels of a list's entries and the selection typed with them.
//!
//! The alphabet goes first: the first 26 entries are `a` to `z`, the next 26 `a1` to `z1`, then `a2` to `z2`, and so
//! on. So an entry's label does not change with how long the list is. A selection is a list of tokens, each one label or
//! two labels written together (a range, both ends in it). A label begins at a letter and takes the digits after it, so
//! a token reads one way only.

use std::{collections::BTreeSet, fmt, ops::RangeInclusive};

const LETTERS: usize = 26;

/// The label of the entry at `index`.
pub fn label(index: usize) -> String {
    let letter = char::from(b'a' + (index % LETTERS) as u8);
    match index / LETTERS {
        0 => letter.to_string(),
        round => format!("{letter}{round}"),
    }
}

/// How wide the labels of a list of `count` entries are at their widest.
pub fn width(count: usize) -> usize {
    label(count.saturating_sub(1)).len()
}

/// Why a token selects nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Not one or two labels.
    Malformed(String),
    /// A label of no entry.
    Unknown(String),
    /// A range whose end is before its start.
    Reversed(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed(t) => write!(f, "`{t}` is not a label or a range of two (a verb starts with `:`)"),
            Self::Unknown(t) => write!(f, "no entry is labelled `{t}`"),
            Self::Reversed(t) => write!(f, "`{t}` runs backwards"),
        }
    }
}

/// The labels of a token: each a letter's place and the number after it (0 without one).
fn split(token: &str) -> Option<Vec<(usize, usize)>> {
    let mut labels: Vec<(usize, usize)> = Vec::new();
    for c in token.chars() {
        if c.is_ascii_alphabetic() {
            labels.push(((c.to_ascii_lowercase() as u8 - b'a') as usize, 0));
        } else {
            let digit = c.to_digit(10)? as usize;
            let number = &mut labels.last_mut()?.1;
            // No label is written with a leading zero.
            if *number == 0 && digit == 0 {
                return None;
            }
            *number = number.checked_mul(10)?.checked_add(digit)?;
        }
    }
    matches!(labels.len(), 1 | 2).then_some(labels)
}

/// The entries one token names, in a list of `count`.
pub fn range(token: &str, count: usize) -> Result<RangeInclusive<usize>, Error> {
    let unknown = || Error::Unknown(token.to_owned());
    let labels = split(token).ok_or_else(|| Error::Malformed(token.to_owned()))?;
    let one = |&(letter, round): &(usize, usize)| {
        let index = round.checked_mul(LETTERS).and_then(|i| i.checked_add(letter));
        index.filter(|&i| i < count).ok_or_else(unknown)
    };
    let from = one(&labels[0])?;
    let to = match labels.get(1) {
        Some(second) => one(second)?,
        None => from,
    };
    if to < from {
        return Err(Error::Reversed(token.to_owned()));
    }
    Ok(from..=to)
}

/// The entries the tokens name, only those `shown` (a filter hides the others without relabelling). A range skips the
/// hidden ones; a token that names nothing shown is an error, like any other mistake, so that no verb runs on a part of
/// what was meant.
pub fn select<'a>(
    tokens: impl IntoIterator<Item = &'a str>,
    count: usize,
    shown: impl Fn(usize) -> bool,
) -> (BTreeSet<usize>, Option<Error>) {
    let mut selected = BTreeSet::new();
    let mut error = None;
    for token in tokens {
        match range(token, count) {
            Ok(range) => {
                let mut any = false;
                for i in range.filter(|&i| shown(i)) {
                    selected.insert(i);
                    any = true;
                }
                if !any {
                    error.get_or_insert(Error::Unknown(token.to_owned()));
                }
            }
            Err(e) => {
                error.get_or_insert(e);
            }
        }
    }
    (selected, error)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pick(line: &str, count: usize) -> Vec<usize> {
        let (selected, error) = select(line.split_whitespace(), count, |_| true);
        assert_eq!(error, None, "{line}");
        selected.into_iter().collect()
    }

    #[test]
    fn letters() {
        assert_eq!(pick("ag m k xz", 26), [0, 1, 2, 3, 4, 5, 6, 10, 12, 23, 24, 25]);
        assert_eq!(pick("A aa", 3), [0]);
        assert_eq!(range("ca", 5), Err(Error::Reversed("ca".into())));
        assert_eq!(range("f", 5), Err(Error::Unknown("f".into())));
        assert_eq!(range("af", 5), Err(Error::Unknown("af".into())));
        assert_eq!(range("abc", 5), Err(Error::Malformed("abc".into())));
        assert_eq!(range("a1", 5), Err(Error::Unknown("a1".into())));
        assert_eq!(range("1a", 5), Err(Error::Malformed("1a".into())));
        assert_eq!(range("ф", 5), Err(Error::Malformed("ф".into())));
        assert_eq!(range("a", 0), Err(Error::Unknown("a".into())));
    }

    #[test]
    fn the_alphabet_goes_first_and_then_again_with_a_number() {
        assert_eq!([0, 25, 26, 51, 52, 286].map(label), ["a", "z", "a1", "z1", "a2", "a11"]);
        assert_eq!([26, 27, 52, 53, 287].map(width), [1, 2, 2, 2, 3]);
        // A letter is that entry alone, however long the list.
        assert_eq!(pick("a", 80), [0]);
        assert_eq!(pick("ac", 80), [0, 1, 2]);
        assert_eq!(pick("za1", 80), [25, 26]);
        assert_eq!(pick("a1c1 b2", 80), [26, 27, 28, 53]);
        assert_eq!(pick("ya1", 30), [24, 25, 26]);
        assert_eq!(range("a1a", 80), Err(Error::Reversed("a1a".into())));
        assert_eq!(range("c3", 80), Err(Error::Unknown("c3".into())));
        assert_eq!(range("a0", 80), Err(Error::Malformed("a0".into())));
        assert_eq!(range("a01", 80), Err(Error::Malformed("a01".into())));
        assert_eq!(range("a99999999999999999999999", 80), Err(Error::Malformed("a99999999999999999999999".into())));
    }

    #[test]
    fn every_label_names_its_entry() {
        for count in [1, 26, 27, 52, 53, 3000] {
            for i in 0..count {
                assert_eq!(range(&label(i), count), Ok(i..=i), "{i} of {count}");
            }
        }
    }

    #[test]
    fn hidden_entries_are_not_selected() {
        let (selected, error) = select(["ad"], 5, |i| i % 2 == 0);
        assert_eq!((selected.into_iter().collect::<Vec<_>>(), error), (vec![0, 2], None));
        let (selected, error) = select(["a", "b"], 5, |i| i % 2 == 0);
        assert_eq!((selected.into_iter().collect::<Vec<_>>(), error), (vec![0], Some(Error::Unknown("b".into()))));
    }
}

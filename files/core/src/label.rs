//! The labels of a list's entries and the selection typed with them.
//!
//! Up to 26 entries are `a` to `z`. With more, **every** label is a letter and a number of a fixed width: `a1` to `a9`,
//! `b1` to `b9`, … (234 entries), then `a01` to `a99` (2574), and so on. A selection is a list of tokens, each one
//! label or two labels written together (a range, both ends in it). A label begins at a letter and takes the digits
//! after it, so a token reads one way only. With numbered labels a bare letter is all of that letter's entries, so
//! `ac` is from the first of `a` to the last of `c`, and `a3b` from `a3` to the last of `b`.

use std::{collections::BTreeSet, fmt, ops::RangeInclusive};

const LETTERS: usize = 26;

/// How many digits the labels of a list of `count` entries have; 0 is letters alone.
pub fn digits(count: usize) -> u32 {
    if count <= LETTERS {
        return 0;
    }
    let mut digits = 1;
    while LETTERS * group(digits) < count {
        digits += 1;
    }
    digits
}

/// How many entries share a letter.
fn group(digits: u32) -> usize {
    match digits {
        0 => 1,
        n => 10usize.pow(n) - 1,
    }
}

/// The label of the entry at `index` in a list of `count`.
pub fn label(index: usize, count: usize) -> String {
    let digits = digits(count);
    let size = group(digits);
    let letter = char::from(b'a' + (index / size) as u8);
    match digits {
        0 => letter.to_string(),
        n => format!("{letter}{:0width$}", index % size + 1, width = n as usize),
    }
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

/// The labels of a token: each a letter's place and the number after it.
fn split(token: &str) -> Option<Vec<(usize, Option<usize>)>> {
    let mut labels: Vec<(usize, Option<usize>)> = Vec::new();
    for c in token.chars() {
        if c.is_ascii_alphabetic() {
            labels.push(((c.to_ascii_lowercase() as u8 - b'a') as usize, None));
        } else {
            let digit = c.to_digit(10)? as usize;
            let number = &mut labels.last_mut()?.1;
            *number = Some(number.unwrap_or(0).checked_mul(10)?.checked_add(digit)?);
        }
    }
    matches!(labels.len(), 1 | 2).then_some(labels)
}

/// The entries one token names, in a list of `count`.
pub fn range(token: &str, count: usize) -> Result<RangeInclusive<usize>, Error> {
    let malformed = || Error::Malformed(token.to_owned());
    let unknown = || Error::Unknown(token.to_owned());
    let labels = split(token).ok_or_else(malformed)?;
    let digits = digits(count);
    let size = group(digits);
    let one = |&(letter, number): &(usize, Option<usize>)| {
        let first = letter * size;
        let (from, to) = match number {
            None => (first, first + size - 1),
            Some(_) if digits == 0 => return Err(unknown()),
            Some(n) if n == 0 || n > size => return Err(unknown()),
            Some(n) => (first + n - 1, first + n - 1),
        };
        if from >= count { Err(unknown()) } else { Ok((from, to.min(count - 1))) }
    };
    let (from, mut to) = one(&labels[0])?;
    if let Some(second) = labels.get(1) {
        let (start, end) = one(second)?;
        if start < from {
            return Err(Error::Reversed(token.to_owned()));
        }
        to = end;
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
    fn numbers() {
        assert_eq!((digits(26), digits(27), digits(234), digits(235), digits(2575)), (0, 1, 1, 2, 3));
        assert_eq!(
            (label(0, 40), label(8, 40), label(9, 40), label(39, 40)),
            ("a1".into(), "a9".into(), "b1".into(), "e4".into())
        );
        assert_eq!(label(99, 300), "b01");
        assert_eq!(pick("a1", 40), [0]);
        assert_eq!(pick("a8b2", 40), [7, 8, 9, 10]);
        assert_eq!(pick("e", 40), [36, 37, 38, 39]);
        assert_eq!(pick("de", 40), (27..40).collect::<Vec<_>>());
        assert_eq!(pick("d9e", 40), (35..40).collect::<Vec<_>>());
        assert_eq!(pick("b1 b01", 300), [99]);
        assert_eq!(range("e5", 40), Err(Error::Unknown("e5".into())));
        assert_eq!(range("a0", 40), Err(Error::Unknown("a0".into())));
        assert_eq!(range("a10", 40), Err(Error::Unknown("a10".into())));
        assert_eq!(range("a99999999999999999999999", 40), Err(Error::Malformed("a99999999999999999999999".into())));
    }

    #[test]
    fn every_label_names_its_entry() {
        for count in [1, 26, 27, 234, 235, 3000] {
            for i in 0..count {
                assert_eq!(range(&label(i, count), count), Ok(i..=i), "{i} of {count}");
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

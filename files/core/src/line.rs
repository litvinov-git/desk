//! The input line: `filter /labels :verb arguments`, every part optional.
//!
//! - The filter ends at the first space, `:` or `/` (none of which a filter needs: names hold no `/`, and `\ `, `\:`
//!   and `\\` write the others).
//! - `/` starts a selection by labels, tokens parted by spaces; only `:` ends it.
//! - `:`, or a space where no selection was started, starts the verb; the rest after its name is its arguments.

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Line {
    pub filter: String,
    /// The tokens after `/`; `Some` and empty right after the `/`.
    pub labels: Option<Vec<String>>,
    /// `Some` as soon as the verb is started, with an empty name before anything is typed.
    pub verb: Option<Invocation>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Invocation {
    pub name: String,
    /// `Some` once a space follows the name.
    pub args: Option<String>,
}

/// Where the parts of a line begin, in bytes: the `/` of the selection, and the separator of the verb (with the
/// spaces before it). Removing from there to the end takes that part away.
#[derive(Debug, Default, Clone, Copy)]
pub struct Starts {
    pub labels: Option<usize>,
    pub verb: Option<usize>,
}

pub fn parse(line: &str) -> Line {
    scan(line).0
}

pub fn starts(line: &str) -> Starts {
    scan(line).1
}

fn scan(line: &str) -> (Line, Starts) {
    let mut parsed = Line::default();
    let mut starts = Starts::default();
    let mut chars = line.char_indices().peekable();
    let mut end = line.len();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => match chars.peek() {
                Some(&(_, next @ (' ' | ':' | '\\' | '/'))) => {
                    parsed.filter.push(next);
                    chars.next();
                }
                _ => parsed.filter.push('\\'),
            },
            ' ' | ':' | '/' => {
                end = i;
                break;
            }
            c => parsed.filter.push(c),
        }
    }
    let mut rest = &line[end..];
    let at = |rest: &str| line.len() - rest.len();
    if rest.trim_start().starts_with('/') {
        starts.labels = Some(end);
        rest = &rest.trim_start()[1..];
        let colon = rest.find(':');
        parsed.labels = Some(rest[..colon.unwrap_or(rest.len())].split_whitespace().map(str::to_owned).collect());
        match colon {
            Some(colon) => rest = &rest[colon..],
            None => return (parsed, starts),
        }
    }
    if rest.is_empty() {
        return (parsed, starts);
    }
    starts.verb = Some(at(rest));
    // The separator: spaces, a colon, or both.
    let after = rest.trim_start();
    let after = after.strip_prefix(':').unwrap_or(after).trim_start();
    let (name, args) = match after.split_once(' ') {
        Some((name, args)) => (name, Some(args.trim().to_owned())),
        None => (after, None),
    };
    parsed.verb = Some(Invocation { name: name.to_owned(), args });
    (parsed, starts)
}

/// The line without its last part (verb, then selection, then filter): one step of Esc.
pub fn unwind(line: &str) -> String {
    let starts = starts(line);
    let cut = starts.verb.or(starts.labels).unwrap_or(0);
    line[..cut].trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verb(name: &str, args: Option<&str>) -> Option<Invocation> {
        Some(Invocation { name: name.into(), args: args.map(Into::into) })
    }

    fn labels(tokens: &[&str]) -> Option<Vec<String>> {
        Some(tokens.iter().map(|&t| t.to_owned()).collect())
    }

    #[test]
    fn parts() {
        let line = |filter: &str, labels, verb| Line { filter: filter.into(), labels, verb };
        assert_eq!(parse(""), line("", None, None));
        assert_eq!(parse("abc"), line("abc", None, None));
        assert_eq!(parse(":rm"), line("", None, verb("rm", None)));
        assert_eq!(parse(" rm"), line("", None, verb("rm", None)));
        assert_eq!(parse("ab cp  a b "), line("ab", None, verb("cp", Some("a b"))));
        assert_eq!(parse("ab :mv ../x:y/z"), line("ab", None, verb("mv", Some("../x:y/z"))));
        assert_eq!(parse("/ag m k xz"), line("", labels(&["ag", "m", "k", "xz"]), None));
        assert_eq!(parse("/"), line("", labels(&[]), None));
        assert_eq!(parse("foo /a b:rm"), line("foo", labels(&["a", "b"]), verb("rm", None)));
        assert_eq!(parse("foo/a :cp /tmp/x"), line("foo", labels(&["a"]), verb("cp", Some("/tmp/x"))));
        assert_eq!(parse(r"a\ b\:c"), line("a b:c", None, None));
        assert_eq!(parse(":"), line("", None, verb("", None)));
        assert_eq!(parse("x "), line("x", None, verb("", None)));
    }

    #[test]
    fn unwinding_takes_one_part() {
        assert_eq!(unwind("foo /ab :mv x"), "foo /ab");
        assert_eq!(unwind("foo /ab"), "foo");
        assert_eq!(unwind("foo"), "");
        assert_eq!(unwind(":rm"), "");
        assert_eq!(unwind("/a b"), "");
        assert_eq!(unwind("foo :rm"), "foo");
    }
}

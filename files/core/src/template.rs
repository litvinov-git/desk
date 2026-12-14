//! The command of a user's verb with broot's placeholders, filled with bytes: names that are not UTF-8 arrive whole,
//! and no shell reads what is filled in.

use std::{
    ffi::{OsStr, OsString},
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
};

/// The placeholders that stand for something of one selected entry.
const OF_ENTRY: [&str; 8] = [
    "file",
    "directory",
    "parent",
    "file-name",
    "file-stem",
    "file-extension",
    "file-dot-extension",
    "file-root-relative",
];
const OF_PLACE: [&str; 2] = ["root", "git-root"];

#[derive(Debug, Clone, PartialEq, Eq)]
enum Piece {
    Text(String),
    Place { name: String, flag: Option<String> },
}

/// Cut `text` at its `{name}` and `{name:flag}` places. Braces around anything else (`{}`, `${HOME}`) are text.
fn pieces(text: &str) -> Vec<Piece> {
    let word = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    let mut pieces = Vec::new();
    let mut plain = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let place = after.find('}').and_then(|close| {
            let (name, flag) = match after[..close].split_once(':') {
                Some((name, flag)) => (name, Some(flag)),
                None => (&after[..close], None),
            };
            (word(name) && flag.is_none_or(word) && !rest[..open].ends_with('$')).then_some((close, name, flag))
        });
        match place {
            Some((close, name, flag)) => {
                plain.push_str(&rest[..open]);
                if !plain.is_empty() {
                    pieces.push(Piece::Text(std::mem::take(&mut plain)));
                }
                pieces.push(Piece::Place { name: name.into(), flag: flag.map(Into::into) });
                rest = &after[close + 1..];
            }
            None => {
                plain.push_str(&rest[..=open]);
                rest = after;
            }
        }
    }
    plain.push_str(rest);
    if !plain.is_empty() {
        pieces.push(Piece::Text(plain));
    }
    pieces
}

/// Split a command written as one string into its arguments: spaces part them, quotes keep them together.
pub fn words(command: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    for c in command.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => word.get_or_insert_default().push(c),
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            None if c.is_whitespace() => words.extend(word.take()),
            None => word.get_or_insert_default().push(c),
        }
    }
    if quote.is_some() {
        return Err(format!("a quote is not closed in `{command}`"));
    }
    words.extend(word);
    Ok(words)
}

/// What the places of a command are filled from.
#[derive(Debug)]
pub struct Values<'a> {
    /// The directory shown.
    pub root: &'a Path,
    /// What was typed after the verb, by the names of its invocation.
    pub args: &'a [(String, String)],
    /// The command is a line for a shell: what is filled in is quoted.
    pub shell: bool,
}

/// Whether the command needs one run per entry: it names a part of an entry without saying how several are joined.
pub fn per_entry(command: &[String], args: &[String]) -> bool {
    command.iter().flat_map(|w| pieces(w)).any(|piece| match piece {
        Piece::Place { name, flag } => {
            !args.contains(&name)
                && OF_ENTRY.contains(&name.as_str())
                && !flag.is_some_and(|f| f == "space-separated" || f == "comma-separated")
        }
        Piece::Text(_) => false,
    })
}

/// Refuse places that nothing fills, when the config is read.
pub fn check(command: &[String], args: &[String]) -> Result<(), String> {
    for piece in command.iter().flat_map(|w| pieces(w)) {
        let Piece::Place { name, flag } = piece else { continue };
        let known = args.contains(&name) || OF_ENTRY.contains(&name.as_str()) || OF_PLACE.contains(&name.as_str());
        if !known {
            return Err(format!("nothing fills `{{{name}}}`"));
        }
        let flags = ["space-separated", "comma-separated", "path-from-directory", "path-from-parent"];
        if let Some(flag) = flag.filter(|f| !flags.contains(&f.as_str())) {
            return Err(format!("unknown flag `{{{name}:{flag}}}`"));
        }
    }
    Ok(())
}

/// Refuse a shell line with a place inside quotes: the quoting of what fills it would not hold there.
pub fn check_shell(line: &str) -> Result<(), String> {
    let mut quote = None;
    let mut before = String::new();
    for piece in pieces(line) {
        match piece {
            Piece::Text(text) => {
                for c in text.chars() {
                    let escaped = before.chars().rev().take_while(|&b| b == '\\').count() % 2 == 1;
                    match quote {
                        Some(q) if c == q && !(q == '"' && escaped) => quote = None,
                        None if (c == '"' || c == '\'') && !escaped => quote = Some(c),
                        _ => {}
                    }
                    before.push(c);
                }
            }
            Piece::Place { name, .. } if quote.is_some() || before.ends_with('\\') => {
                return Err(format!("`{{{name}}}` is quoted by itself: write it outside quotes"));
            }
            Piece::Place { .. } => {}
        }
    }
    Ok(())
}

/// The directory of an entry: itself if it is one.
fn directory(entry: &Path) -> &Path {
    if entry.is_dir() { entry } else { entry.parent().unwrap_or(entry) }
}

/// A path typed by the user: `~` is home, a relative one starts at `base`.
pub fn typed_path(typed: &str, base: &Path) -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    match (typed.strip_prefix('~'), home) {
        (Some(""), Some(home)) => home,
        (Some(rest), Some(home)) if rest.starts_with('/') => home.join(rest.trim_start_matches('/')),
        _ => base.join(typed),
    }
}

/// The value of one place for one entry, or for none.
fn value(name: &str, entry: Option<&Path>, values: &Values) -> Result<OsString, String> {
    let os = |s: &OsStr| s.to_owned();
    match name {
        "root" => return Ok(values.root.into()),
        "git-root" => {
            let from = entry.map_or(values.root, directory);
            let repository = from.ancestors().find(|d| d.join(".git").exists());
            return repository.map(Into::into).ok_or_else(|| "not in a git repository".into());
        }
        "directory" => return Ok(entry.map_or(values.root, directory).into()),
        _ => {}
    }
    let entry = entry.ok_or("nothing is selected")?;
    Ok(match name {
        "file" => entry.into(),
        "parent" => entry.parent().unwrap_or(entry).into(),
        "file-name" => entry.file_name().map(os).unwrap_or_default(),
        "file-stem" => entry.file_stem().map(os).unwrap_or_default(),
        "file-extension" => entry.extension().map(os).unwrap_or_default(),
        "file-dot-extension" => entry.extension().map_or_else(OsString::new, |e| {
            let mut dotted = OsString::from(".");
            dotted.push(e);
            dotted
        }),
        "file-root-relative" => {
            let relative = entry.strip_prefix(values.root).unwrap_or(entry);
            // `-x` would be read as an option.
            if relative.as_os_str().as_bytes().starts_with(b"-") {
                Path::new(".").join(relative).into()
            } else {
                relative.into()
            }
        }
        _ => return Err(format!("nothing fills `{{{name}}}`")),
    })
}

/// The command's arguments for these entries: one, several joined by the command's flags, or none. With
/// [`per_entry`] commands give one at a time. A word that is only `{…:space-separated}` becomes one argument for each.
pub fn expand(command: &[String], entries: &[&Path], values: &Values) -> Result<Vec<OsString>, String> {
    let mut argv = Vec::new();
    let each = |name: &str| -> Result<Vec<OsString>, String> {
        if entries.is_empty() {
            Ok(vec![value(name, None, values)?])
        } else {
            entries.iter().map(|e| value(name, Some(e), values)).collect()
        }
    };
    for word in command {
        let pieces = pieces(word);
        if let [Piece::Place { name, flag: Some(flag) }] = &pieces[..]
            && flag == "space-separated"
            && OF_ENTRY.contains(&name.as_str())
            && !values.args.iter().any(|(n, _)| n == name)
        {
            argv.extend(each(name)?);
            continue;
        }
        let mut out: Vec<u8> = Vec::new();
        let fill = |out: &mut Vec<u8>, value: &OsStr| match values.shell {
            true => out.extend(quote(value)),
            false => out.extend_from_slice(value.as_bytes()),
        };
        for piece in &pieces {
            match piece {
                Piece::Text(text) => out.extend_from_slice(text.as_bytes()),
                Piece::Place { name, flag } => {
                    if let Some((_, typed)) = values.args.iter().find(|(n, _)| n == name) {
                        let base = match flag.as_deref() {
                            Some("path-from-parent") => entries.first().and_then(|e| e.parent()),
                            Some("path-from-directory") => entries.first().map(|e| directory(e)),
                            _ => None,
                        };
                        match flag.as_deref().filter(|f| f.starts_with("path-from")) {
                            Some(_) => fill(&mut out, typed_path(typed, base.unwrap_or(values.root)).as_os_str()),
                            None => fill(&mut out, OsStr::new(typed)),
                        }
                        continue;
                    }
                    let separator = if flag.as_deref() == Some("comma-separated") { b',' } else { b' ' };
                    let found = if OF_ENTRY.contains(&name.as_str()) {
                        each(name)?
                    } else {
                        vec![value(name, entries.first().copied(), values)?]
                    };
                    for (i, v) in found.into_iter().enumerate() {
                        if i > 0 {
                            out.push(separator);
                        }
                        fill(&mut out, &v);
                    }
                }
            }
        }
        argv.push(OsString::from_vec(out));
    }
    Ok(argv)
}

/// Words taken from an environment variable, as broot does for `$EDITOR` and `$SHELL`.
pub fn resolve_variables(command: Vec<OsString>, lookup: impl Fn(&str) -> Option<String>) -> Vec<OsString> {
    let mut resolved = Vec::new();
    for (i, word) in command.into_iter().enumerate() {
        // Only the program's own word: an entry is never read as a variable.
        let name = word.to_str().filter(|_| i == 0).and_then(|w| w.strip_prefix('$'));
        let Some(name) = name else {
            resolved.push(word);
            continue;
        };
        let fallback = match name {
            "EDITOR" => "vi",
            "SHELL" => "sh",
            _ => "",
        };
        let value = lookup(name).filter(|v| !v.trim().is_empty()).unwrap_or_else(|| fallback.into());
        resolved.extend(value.split_whitespace().map(OsString::from));
    }
    resolved
}

/// One argument as a POSIX shell reads it back byte for byte.
pub fn quote(word: &OsStr) -> Vec<u8> {
    let mut out = vec![b'\''];
    for &b in word.as_bytes() {
        match b {
            b'\'' => out.extend_from_slice(b"'\\''"),
            b => out.push(b),
        }
    }
    out.push(b'\'');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(command: &str, entries: &[&str], args: &[(&str, &str)]) -> Vec<String> {
        let command = words(command).unwrap();
        let entries: Vec<&Path> = entries.iter().map(Path::new).collect();
        let args: Vec<(String, String)> = args.iter().map(|&(a, b)| (a.into(), b.into())).collect();
        let values = Values { root: Path::new("/r"), args: &args, shell: false };
        let argv = expand(&command, &entries, &values).unwrap();
        argv.into_iter().map(|a| a.into_string().unwrap()).collect()
    }

    #[test]
    fn brootish_places() {
        assert_eq!(
            run("cp -r {file} {parent}/{file-stem}-{version}{file-dot-extension}", &["/d/a.tar"], &[("version", "2")]),
            ["cp", "-r", "/d/a.tar", "/d/a-2.tar"]
        );
        assert_eq!(
            run("zip -r {name}.zip {file:space-separated}", &["/d/a b", "/d/c"], &[("name", "x y")]),
            ["zip", "-r", "x y.zip", "/d/a b", "/d/c"]
        );
        assert_eq!(run("$EDITOR {directory}/{subpath}", &[], &[("subpath", "n/f")]), ["$EDITOR", "/r/n/f"]);
        assert_eq!(run("mv {file} {to:path-from-parent}", &["/d/a"], &[("to", "../b")]), ["mv", "/d/a", "/d/../b"]);
        assert_eq!(run("find {} ${X} '{ a }'", &[], &[]), ["find", "{}", "${X}", "{ a }"]);
        assert_eq!(run("x {file:comma-separated}", &["/a", "/b"], &[]), ["x", "/a,/b"]);
        assert_eq!(run("x {file-root-relative:space-separated}", &["/r/-a", "/r/b"], &[]), ["x", "./-a", "b"]);
    }

    #[test]
    fn what_runs_once_and_what_each() {
        let of = |c: &str| per_entry(&words(c).unwrap(), &["name".into()]);
        assert!(!of("zip {name} {file:space-separated}"));
        assert!(of("cp {file} /x"));
        assert!(!of("$SHELL"));
        assert!(of("x {file:space-separated} {parent}"));
        assert!(check(&words("x {nope}").unwrap(), &[]).is_err());
        assert!(check(&words("x {file:nope}").unwrap(), &[]).is_err());
        let values = Values { root: Path::new("/r"), args: &[], shell: false };
        assert!(expand(&words("x {file}").unwrap(), &[], &values).is_err());
    }

    #[test]
    fn bytes_survive_and_variables_are_only_the_program() {
        let name = OsStr::from_bytes(b"/d/a'\xff\n$EDITOR");
        let values = Values { root: Path::new("/"), args: &[], shell: false };
        let argv = expand(&["x".into(), "{file}".into()], &[Path::new(name)], &values);
        assert_eq!(argv.unwrap()[1], name);
        assert_eq!(quote(OsStr::from_bytes(b"a'b\xff")), b"'a'\\''b\xff'");
        let argv = resolve_variables(vec!["$EDITOR".into(), "$EDITOR".into()], |_| Some("nvim -p".into()));
        assert_eq!(argv, ["nvim", "-p", "$EDITOR"]);
    }

    #[test]
    fn a_shell_line_quotes_what_it_is_filled_with() {
        let values = Values { root: Path::new("/r"), args: &[("d".into(), "$(x)".into())], shell: true };
        let line = expand(&["cp {file} {d} | cat".into()], &[Path::new("/a b;c")], &values).unwrap();
        assert_eq!(line, ["cp '/a b;c' '$(x)' | cat"]);
        assert!(check_shell("cp {file} \"x\" 'y' {parent}").is_ok());
        for bad in ["echo \"{file}\"", "echo '{file}'", "echo \\{file}"] {
            assert!(check_shell(bad).is_err(), "{bad}");
        }
    }
}

//! Turns the compositor's request into the prompt's rows. What a process says about itself (its arguments, the command
//! it claims) is escaped, so that it cannot break out of its row or pass for something else.

use std::fmt::Write;

use protocol::{PromptProcess, PromptRequest, Scope};

/// The most of one row's value that is shown.
const MAX_SHOWN: usize = 400;

/// Printable ASCII as it is, everything else as `\u{…}`.
fn escape(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ' '..='~' => out.push(c),
            // Writing to a string cannot fail.
            _ => _ = write!(out, "\\u{{{:x}}}", u32::from(c)),
        }
    }
    out
}

/// Cuts a long value, and says how much is left out, so that nothing is hidden unnoticed.
fn cut(text: String) -> String {
    let length = text.chars().count();
    if length <= MAX_SHOWN {
        return text;
    }
    let shown: String = text.chars().take(MAX_SHOWN).collect();
    format!("{shown} … ({} more characters)", length - MAX_SHOWN)
}

/// A command line, with arguments holding spaces (or nothing) in quotes.
fn line(args: &[String]) -> String {
    let words: Vec<String> = args
        .iter()
        .map(|arg| {
            let escaped = escape(arg).replace('"', "\\\"");
            if arg.is_empty() || arg.contains(' ') {
                format!("\"{escaped}\"")
            } else {
                escaped
            }
        })
        .collect();
    cut(words.join(" "))
}

fn process(process: &PromptProcess) -> String {
    format!("{} (process {})", cut(escape(&process.exe)), process.pid)
}

fn access(scope: Scope) -> &'static str {
    match scope {
        Scope::Inspect => "see the windows",
        Scope::Capture => "take screenshots",
        Scope::Input => "press keys",
        Scope::Windows => "manage windows",
        Scope::Spawn => "start programs",
    }
}

fn lasts(request: &PromptRequest) -> String {
    let time = match request.ttl {
        None => "until it exits or is revoked".into(),
        Some(s) if s % 3600 == 0 => format!("{} h", s / 3600),
        Some(s) if s % 60 == 0 => format!("{} min", s / 60),
        Some(s) => format!("{s} s"),
    };
    let reach = if request.descendants {
        "covers everything it starts"
    } else {
        "that process alone"
    };
    format!("{time}, {reach}")
}

/// The rows of label and value.
pub fn rows(request: &PromptRequest) -> Vec<(String, String)> {
    let mut rows = vec![("Asked by", process(&request.asker))];
    if !request.command.is_empty() {
        rows.push(("Says it runs", line(&request.command)));
    }
    // With a claimed command and a subject that is only the asker's own child,
    // about to run it, the subject says nothing new.
    if request.command.is_empty() || request.subject.exe != request.asker.exe {
        rows.push(("For", process(&request.subject)));
        rows.push(("Running", line(&request.subject.args)));
    }
    let access: Vec<&str> = request.scopes.iter().copied().map(access).collect();
    rows.push(("Access", access.join(", ")));
    rows.push(("Lasts", lasts(request)));
    rows.into_iter()
        .map(|(label, value)| (label.into(), value))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process_of(exe: &str) -> PromptProcess {
        PromptProcess {
            pid: 7,
            exe: exe.into(),
            args: vec![exe.into()],
        }
    }

    fn request() -> PromptRequest {
        PromptRequest {
            asker: process_of("/usr/bin/cctl"),
            subject: process_of("/usr/bin/cctl"),
            command: vec!["/usr/bin/claude".into(), "a b".into()],
            scopes: vec![Scope::Inspect, Scope::Input],
            ttl: Some(1800),
            descendants: true,
        }
    }

    fn labels(request: &PromptRequest) -> Vec<String> {
        rows(request).into_iter().map(|(label, _)| label).collect()
    }

    #[test]
    fn nothing_breaks_out_of_a_row() {
        assert_eq!(escape("a\nb\u{202e}c\\"), "a\\u{a}b\\u{202e}c\\\\");
        assert_eq!(
            line(&["x y".into(), "".into(), "q\"".into()]),
            "\"x y\" \"\" q\\\""
        );
    }

    #[test]
    fn a_long_value_says_what_is_left_out() {
        let text = cut("a".repeat(MAX_SHOWN + 5));
        assert!(text.ends_with("… (5 more characters)"));
    }

    #[test]
    fn the_subject_shows_unless_it_is_the_askers_child() {
        assert_eq!(
            labels(&request()),
            ["Asked by", "Says it runs", "Access", "Lasts"]
        );
        let mut other = request();
        other.subject = process_of("/usr/bin/zsh");
        assert_eq!(
            labels(&other),
            [
                "Asked by",
                "Says it runs",
                "For",
                "Running",
                "Access",
                "Lasts"
            ]
        );
        let mut grant = request();
        grant.command.clear();
        assert_eq!(
            labels(&grant),
            ["Asked by", "For", "Running", "Access", "Lasts"]
        );
        assert_eq!(lasts(&request()), "30 min, covers everything it starts");
    }
}

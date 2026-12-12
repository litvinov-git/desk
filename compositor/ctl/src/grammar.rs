//! The words of `allow` and `grant`: `docs/control.md` has the grammar.

use protocol::Ring;

/// What the keywords before the colon (or before the name) said.
#[derive(Debug, PartialEq, Eq)]
pub struct Terms {
    pub ring: Ring,
    pub ttl: Option<u64>,
    /// Without `alone` a grant covers what the process starts too.
    pub descendants: bool,
    /// `pid N` of `grant`.
    pub pid: Option<u32>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Allow {
    pub terms: Terms,
    pub command: Vec<String>,
}

/// `30m`, `2h`, `45s`, `1d`. Not `1:30`.
pub fn duration(word: &str) -> Option<u64> {
    let unit = word.chars().last()?;
    let number: u64 = word[..word.len() - unit.len_utf8()].parse().ok()?;
    let factor = match unit {
        's' => 1,
        'm' => 60,
        'h' => 3600,
        'd' => 86400,
        _ => return None,
    };
    number.checked_mul(factor).filter(|&secs| secs > 0)
}

/// Reads the keywords. `grant` also takes `pid N`, which is two words.
fn terms(words: &[String], allow_pid: bool) -> Result<Terms, String> {
    let mut ring = None;
    let mut ttl = None;
    let mut descendants = true;
    let mut pid = None;
    let mut words = words.iter();
    while let Some(word) = words.next() {
        if let Some(r) = Ring::parse(word) {
            if ring.replace(r).is_some() {
                return Err("two rings".into());
            }
        } else if word == "alone" {
            descendants = false;
        } else if allow_pid && word == "pid" {
            let number = words.next().and_then(|n| n.parse().ok());
            pid = Some(number.ok_or("`pid` needs a process number")?);
        } else if let Some(secs) = duration(word) {
            if ttl.replace(secs).is_some() {
                return Err("two durations".into());
            }
        } else {
            return Err(format!(
                "unknown keyword \"{word}\" (rings: observe, interact, control; alone; a duration such as 30m)"
            ));
        }
    }
    Ok(Terms {
        ring: ring.ok_or("name a ring: observe, interact or control")?,
        ttl,
        descendants,
        pid,
    })
}

/// `<ring> [keywords…]: <command> [args…]`. The first word that ends in a
/// colon closes the keywords; everything after it is the command, untouched.
pub fn allow(args: &[String]) -> Result<Allow, String> {
    let Some(at) = args.iter().position(|a| a.ends_with(':')) else {
        return Err("no colon: write `cctl allow control: <command>`, with the colon right after the last keyword".into());
    };
    if args[at] == ":" {
        return Err(
            "the colon must be attached to the last keyword (`control:`, not `control :`)".into(),
        );
    }
    let mut keywords = args[..at].to_vec();
    keywords.push(args[at].trim_end_matches(':').to_string());
    let command = args[at + 1..].to_vec();
    if command.is_empty() {
        return Err("no command after the colon".into());
    }
    let terms = terms(&keywords, false)?;
    Ok(Allow { terms, command })
}

/// What `grant` was asked to attach to.
#[derive(Debug, PartialEq, Eq)]
pub struct Grant {
    pub terms: Terms,
    /// The name of an ancestor's program, if `pid` was not given.
    pub name: Option<String>,
}

/// `<ring> [keywords…] <name | pid N>`.
pub fn grant(args: &[String]) -> Result<Grant, String> {
    // The name is the last word, unless the last two are `pid N`.
    let pid_at = args.iter().rposition(|a| a == "pid");
    let (keywords, name) = match pid_at {
        Some(at) if at + 2 == args.len() => (args, None),
        _ => match args.split_last() {
            Some((name, keywords)) => (keywords, Some(name.clone())),
            None => return Err("usage: cctl grant <ring> [keywords] <name | pid N>".into()),
        },
    };
    if name.as_deref() == Some("pid") {
        return Err("`pid` needs a process number".into());
    }
    let terms = terms(keywords, true)?;
    if name.is_none() && terms.pid.is_none() {
        return Err("name a program or `pid N`".into());
    }
    Ok(Grant { terms, name })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split(' ').map(String::from).collect()
    }

    #[test]
    fn the_colon_closes_the_keywords() {
        let a = allow(&words("control: claude --resume")).unwrap();
        assert_eq!(a.terms.ring, Ring::Control);
        assert!(a.terms.descendants);
        assert_eq!(a.command, ["claude", "--resume"]);

        let a = allow(&words("interact alone 30m: foo -x bar:")).unwrap();
        assert_eq!(a.terms.ring, Ring::Interact);
        assert!(!a.terms.descendants);
        assert_eq!(a.terms.ttl, Some(1800));
        assert_eq!(
            a.command,
            ["foo", "-x", "bar:"],
            "later colons are the program's"
        );
    }

    #[test]
    fn programs_may_be_named_like_keywords() {
        let a = allow(&words("observe: alone control")).unwrap();
        assert_eq!(a.command, ["alone", "control"]);
        assert!(a.terms.descendants);
    }

    #[test]
    fn mistakes_start_nothing() {
        for bad in [
            "control claude",
            "control : claude",
            ":",
            "control:",
            "claude:",
            "control claude: x",
            "control 1:30: x",
            "control observe: x",
            "30m: x",
            "control 0m: x",
            "control pid: x",
        ] {
            assert!(allow(&words(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn durations() {
        assert_eq!(duration("45s"), Some(45));
        assert_eq!(duration("2h"), Some(7200));
        assert_eq!(duration("1:30"), None);
        assert_eq!(duration("m"), None);
        assert_eq!(duration("-5m"), None);
    }

    #[test]
    fn grant_takes_a_name_or_a_pid() {
        let g = grant(&words("control claude")).unwrap();
        assert_eq!(g.name.as_deref(), Some("claude"));
        assert!(g.terms.descendants);
        let g = grant(&words("observe 10m alone pid 42")).unwrap();
        assert_eq!(g.terms.pid, Some(42));
        assert_eq!(g.name, None);
        assert!(!g.terms.descendants);
        assert!(
            grant(&words("control")).is_err(),
            "the ring is taken for the name"
        );
        assert!(grant(&words("claude")).is_err());
        assert!(grant(&words("control pid")).is_err());
        assert!(grant(&[]).is_err());
    }
}

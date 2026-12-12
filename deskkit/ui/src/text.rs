//! Small text helpers every app needs.

/// A label with a capital first letter, for the names of the sorts, the options and the details.
pub fn capitalized(label: &str) -> String {
    let mut label = label.to_string();
    if let Some(first) = label.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    label
}

/// A time or a length: `3:07`, or `1:12:30` from an hour on.
pub fn fmt_time(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    let (hours, minutes, seconds) = (s / 3600, s / 60 % 60, s % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

/// The layout names of an xkb keymap in text form, in order: `name[1]="English (US)";` (older versions wrote
/// `name[Group1]=`).
pub fn layout_names(keymap: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in keymap.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("name[")
            && let Some((index, rest)) = rest.split_once("]=\"")
            && index.trim_start_matches("Group").trim_start_matches("group").parse::<usize>().is_ok()
            && let Some((name, _)) = rest.split_once('"')
        {
            names.push(name.to_string());
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_show_from_an_hour_on() {
        assert_eq!((fmt_time(187.9), fmt_time(3599.0)), ("3:07".into(), "59:59".into()));
        assert_eq!((fmt_time(3600.0), fmt_time(-3.0)), ("1:00:00".into(), "0:00".into()));
    }

    #[test]
    fn the_first_letter_is_capitalized() {
        assert_eq!(capitalized("add to"), "Add to");
        assert_eq!(capitalized(""), "");
    }

    #[test]
    fn layout_names_come_in_order() {
        let keymap = r#"xkb_symbols "pc+us+ru:2" {
            name[1]="English (US)";
            name[Group2]="Russian";
        };"#;
        assert_eq!(layout_names(keymap), ["English (US)", "Russian"]);
    }
}

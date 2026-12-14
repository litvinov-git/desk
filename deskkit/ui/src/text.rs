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

/// A size as ("5.1", "GB"), ("3.5", "MB"), ("640", "MB"), ("38", "KB") or ("512", "B").
pub fn size_parts(bytes: u64) -> (String, &'static str) {
    let kb = bytes as f64 / 1024.0;
    let (mb, gb) = (kb / 1024.0, kb / (1024.0 * 1024.0));
    if gb >= 1.0 {
        (format!("{gb:.1}"), "GB")
    } else if mb >= 10.0 {
        (format!("{mb:.0}"), "MB")
    } else if mb >= 1.0 {
        (format!("{mb:.1}"), "MB")
    } else if bytes >= 1024 {
        (format!("{kb:.0}"), "KB")
    } else {
        (bytes.to_string(), "B")
    }
}

/// A size as "5.1 GB".
pub fn size(bytes: u64) -> String {
    let (value, scale) = size_parts(bytes);
    format!("{value} {scale}")
}

/// Bytes a second as ("1.2", "MB/s") or ("38", "KB/s"): nothing smaller than kilobytes.
pub fn rate_parts(bytes: u64) -> (String, String) {
    let (value, scale) = size_parts(bytes);
    let (value, scale) = if scale == "B" { ((bytes / 1024).to_string(), "KB") } else { (value, scale) };
    (value, format!("{scale}/s"))
}

/// Bytes a second as "1.2 MB/s".
pub fn rate(bytes: u64) -> String {
    let (value, scale) = rate_parts(bytes);
    format!("{value} {scale}")
}

/// A frequency in MHz as "5.2 GHz".
pub fn ghz(mhz: u32) -> String {
    format!("{:.1} GHz", mhz as f32 / 1000.0)
}

/// "3 d 4 h", "4 h 10 m" or "12 m".
pub fn duration(secs: u64) -> String {
    let (d, h, m) = (secs / 86400, secs / 3600 % 24, secs / 60 % 60);
    match (d, h) {
        (0, 0) => format!("{m} m"),
        (0, _) => format!("{h} h {m} m"),
        _ => format!("{d} d {h} h"),
    }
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

    #[test]
    fn sizes_rates_and_durations_read_naturally() {
        assert_eq!(
            [size(38 << 10), size(5 << 30), size(640 << 20), size(3 << 19), size(12)],
            ["38 KB", "5.0 GB", "640 MB", "1.5 MB", "12 B"]
        );
        assert_eq!([rate(2_500_000), rate(39_000), rate(0)], ["2.4 MB/s", "38 KB/s", "0 KB/s"]);
        assert_eq!([duration(90), duration(15_000), duration(273_600)], ["1 m", "4 h 10 m", "3 d 4 h"]);
        assert_eq!(ghz(5180), "5.2 GHz");
    }
}

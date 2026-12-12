//! Key names to Linux evdev codes, for `key` and `type`. What the codes mean
//! is up to the user's layout: names here are those of a US keyboard.

const LETTERS: &str = "qwertyuiop"; // 16..=25
const HOME_ROW: &str = "asdfghjkl"; // 30..=38
const BOTTOM_ROW: &str = "zxcvbnm"; // 44..=50

/// One key's code from its name: `a`, `7`, `return`, `ctrl`, `f5`…
pub fn code(name: &str) -> Option<u32> {
    let name = name.to_ascii_lowercase();
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if let Some(i) = LETTERS.find(c) {
            return Some(16 + i as u32);
        }
        if let Some(i) = HOME_ROW.find(c) {
            return Some(30 + i as u32);
        }
        if let Some(i) = BOTTOM_ROW.find(c) {
            return Some(44 + i as u32);
        }
        match c {
            '1'..='9' => return Some(2 + (c as u32 - '1' as u32)),
            '0' => return Some(11),
            '-' => return Some(12),
            '=' => return Some(13),
            ';' => return Some(39),
            '\'' => return Some(40),
            ',' => return Some(51),
            '.' => return Some(52),
            '/' => return Some(53),
            ' ' => return Some(57),
            _ => {}
        }
    }
    if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()) {
        return match n {
            1..=10 => Some(58 + n),
            11 => Some(87),
            12 => Some(88),
            _ => None,
        };
    }
    Some(match name.as_str() {
        "escape" | "esc" => 1,
        "backspace" => 14,
        "tab" => 15,
        "return" | "enter" => 28,
        "ctrl" | "control" => 29,
        "shift" => 42,
        "alt" => 56,
        "space" => 57,
        "super" | "logo" | "meta" => 125,
        "home" => 102,
        "up" => 103,
        "pageup" => 104,
        "left" => 105,
        "right" => 106,
        "end" => 107,
        "down" => 108,
        "pagedown" => 109,
        "delete" | "del" => 111,
        _ => return None,
    })
}

/// A chord such as `ctrl+shift+t`, in the order to press.
pub fn chord(text: &str) -> Result<Vec<u32>, String> {
    // A lone `+` is the plus key's own name in nobody's layout; spell it out.
    text.split('+')
        .map(|part| code(part).ok_or_else(|| format!("unknown key \"{part}\"")))
        .collect()
}

/// The keys that type one character: the code and whether Shift is held.
pub fn character(c: char) -> Option<(u32, bool)> {
    if c.is_ascii_uppercase() {
        return code(&c.to_string()).map(|k| (k, true));
    }
    match c {
        '_' => Some((12, true)),
        '+' => Some((13, true)),
        ':' => Some((39, true)),
        '"' => Some((40, true)),
        '<' => Some((51, true)),
        '>' => Some((52, true)),
        '?' => Some((53, true)),
        '!' => Some((2, true)),
        '@' => Some((3, true)),
        '#' => Some((4, true)),
        '$' => Some((5, true)),
        '%' => Some((6, true)),
        '\n' => Some((28, false)),
        '\t' => Some((15, false)),
        c if c.is_ascii() => code(&c.to_string()).map(|k| (k, false)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(code("a"), Some(30));
        assert_eq!(code("Q"), Some(16));
        assert_eq!(code("m"), Some(50));
        assert_eq!(code("1"), Some(2));
        assert_eq!(code("0"), Some(11));
        assert_eq!(code("f1"), Some(59));
        assert_eq!(code("f12"), Some(88));
        assert_eq!(code("f13"), None);
        assert_eq!(code("return"), Some(28));
        assert_eq!(chord("ctrl+shift+t"), Ok(vec![29, 42, 20]));
        assert!(chord("ctrl+nope").is_err());
    }

    #[test]
    fn characters() {
        assert_eq!(character('a'), Some((30, false)));
        assert_eq!(character('A'), Some((30, true)));
        assert_eq!(character('?'), Some((53, true)));
        assert_eq!(character('é'), None);
    }
}

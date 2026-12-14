//! Key names as broot's config writes them (`ctrl-e`, `alt-enter`, `f2`).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Code {
    Char(char),
    F(u8),
    Enter,
    Esc,
    Tab,
    Backspace,
    Delete,
    Insert,
    Home,
    End,
    PageUp,
    PageDown,
    Up,
    Down,
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub code: Code,
}

impl Key {
    pub fn parse(name: &str) -> Result<Self, String> {
        let mut key = Self { ctrl: false, alt: false, shift: false, code: Code::Esc };
        let mut rest = name.trim().to_ascii_lowercase();
        while let Some((modifier, tail)) = rest.split_once('-').filter(|(_, tail)| !tail.is_empty()) {
            match modifier {
                "ctrl" => key.ctrl = true,
                "alt" => key.alt = true,
                "shift" => key.shift = true,
                _ => return Err(format!("unknown key `{name}`")),
            }
            rest = tail.to_owned();
        }
        let mut chars = rest.chars();
        key.code = match (rest.as_str(), chars.next(), chars.next()) {
            ("enter", ..) => Code::Enter,
            ("esc", ..) => Code::Esc,
            ("tab", ..) => Code::Tab,
            ("backspace", ..) => Code::Backspace,
            ("delete" | "del", ..) => Code::Delete,
            ("insert" | "ins", ..) => Code::Insert,
            ("home", ..) => Code::Home,
            ("end", ..) => Code::End,
            ("pageup", ..) => Code::PageUp,
            ("pagedown", ..) => Code::PageDown,
            ("up", ..) => Code::Up,
            ("down", ..) => Code::Down,
            ("left", ..) => Code::Left,
            ("right", ..) => Code::Right,
            ("space", ..) => Code::Char(' '),
            (_, Some(c), None) => Code::Char(c),
            (f, Some('f'), Some(_)) => match f[1..].parse() {
                Ok(n @ 1..=12) => Code::F(n),
                _ => return Err(format!("unknown key `{name}`")),
            },
            _ => return Err(format!("unknown key `{name}`")),
        };
        Ok(key)
    }

    /// Whether a verb may not take it: it types, or the input line and Esc need it.
    pub fn reserved(self) -> bool {
        let bare = !self.ctrl && !self.alt;
        match self.code {
            Code::Char(_) => bare,
            Code::Esc | Code::Enter => bare && !self.shift,
            _ => false,
        }
    }

    /// The name, as [`Key::parse`] reads it.
    pub fn name(self) -> String {
        let code = match self.code {
            Code::Char(' ') => "space".into(),
            Code::Char(c) => c.to_string(),
            Code::F(n) => format!("f{n}"),
            other => format!("{other:?}").to_lowercase(),
        };
        let on = |held, name| if held { name } else { "" };
        format!("{}{}{}{code}", on(self.ctrl, "ctrl-"), on(self.alt, "alt-"), on(self.shift, "shift-"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_go_both_ways() {
        for name in ["ctrl-e", "alt-enter", "f2", "f12", "ctrl-backspace", "alt-pagedown", "ctrl--", "shift-tab", "x"] {
            assert_eq!(Key::parse(name).unwrap().name(), name);
        }
        assert!(Key::parse("hyper-x").is_err());
        assert!(Key::parse("f13").is_err());
        assert!(Key::parse("x").unwrap().reserved());
        assert!(Key::parse("enter").unwrap().reserved());
        assert!(!Key::parse("alt-enter").unwrap().reserved());
    }
}

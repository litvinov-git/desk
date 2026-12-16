//! The font and colours, from `~/.config/desk/`: the `[terminal]` section of `theme.toml` has them for
//! the desktop, and `term.toml` overrides it key by key. Every key is optional, and the colours are named
//! as rio names them.
//!
//! ```toml
//! [terminal]                       # in term.toml, without this line
//! font = "JetBrainsMono Nerd Font"
//! size = 19                        # logical pixels
//! cursor-shape = "beam"            # or "block", "underline"
//! foreground = "#cecece"
//! background = "#0a0a0b"
//! cursor = "#cd974b"
//! selection-background = "#293334"
//! selection-foreground = "#cecece"
//! black = "#000000"                # red green yellow blue magenta cyan white
//! light-black = "#777777"          # and so on to light-white
//! ```

use std::{io::ErrorKind, path::Path};

use term_core::{CursorStyle, Look, RgbColor};
use toml::{Table, Value};

const FAMILY: &str = "JetBrainsMono Nerd Font";
const SIZE: f64 = 19.0;
pub const SMALLEST: f64 = 6.0;
pub const LARGEST: f64 = 72.0;
const COLOURS: [&str; 8] = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"];

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub font: String,
    /// Logical pixels.
    pub size: f64,
    pub look: Look,
}

impl Default for Settings {
    fn default() -> Self {
        Self { font: FAMILY.into(), size: SIZE, look: Look::default() }
    }
}

/// What the files say now. A file or a key that is wrong is told of and passed over.
pub fn load() -> Settings {
    let Some(directory) = base::config_home().map(|d| d.join("desk")) else { return Settings::default() };
    let mut table = match read(&directory.join("theme.toml")).and_then(|mut t| t.remove("terminal")) {
        Some(Value::Table(section)) => section,
        _ => Table::new(),
    };
    table.extend(read(&directory.join("term.toml")).unwrap_or_default());
    from(&table, |key, wrong| eprintln!("desk-term: the config's {key}: {wrong}"))
}

fn read(path: &Path) -> Option<Table> {
    // Only a plain file is read: a pipe would be waited on.
    if std::fs::metadata(path).is_ok_and(|file| !file.is_file()) {
        return None;
    }
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return None,
        Err(error) => {
            eprintln!("desk-term: {}: {error}", path.display());
            return None;
        }
    };
    text.parse().inspect_err(|error| eprintln!("desk-term: {}: {error}", path.display())).ok()
}

fn colour(value: &Value) -> Option<RgbColor> {
    let hex = value.as_str()?.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let part = |at| u8::from_str_radix(&hex[at..at + 2], 16).ok();
    Some(RgbColor { r: part(0)?, g: part(2)?, b: part(4)? })
}

fn from(table: &Table, mut wrong: impl FnMut(&str, &str)) -> Settings {
    let mut settings = Settings::default();
    for (key, value) in table {
        let look = &mut settings.look;
        // The place in the palette of a colour's name.
        let (name, light) = key.strip_prefix("light-").map_or((key.as_str(), 0), |name| (name, 8));
        let named = COLOURS.iter().position(|&c| c == name).map(|at| at + light);
        let taken = match key.as_str() {
            "font" => value.as_str().map(|font| settings.font = font.into()),
            "size" => {
                let number = value.as_float().or_else(|| value.as_integer().map(|n| n as f64));
                number.filter(|n| (SMALLEST..=LARGEST).contains(n)).map(|size| settings.size = size)
            }
            "cursor-shape" => match value.as_str() {
                Some("block") => Some(CursorStyle::Block),
                Some("beam") => Some(CursorStyle::Bar),
                Some("underline") => Some(CursorStyle::Underline),
                _ => None,
            }
            .map(|shape| look.cursor_shape = shape),
            "foreground" => colour(value).map(|c| look.foreground = c),
            "background" => colour(value).map(|c| look.background = c),
            "cursor" => colour(value).map(|c| look.cursor = Some(c)),
            "selection-background" => colour(value).map(|c| look.selection_background = Some(c)),
            "selection-foreground" => colour(value).map(|c| look.selection_foreground = Some(c)),
            _ => match named {
                Some(at) => colour(value).map(|c| look.palette[at] = Some(c)),
                None => {
                    wrong(key, "there is no such key");
                    continue;
                }
            },
        };
        if taken.is_none() {
            wrong(key, "not a value it takes");
        }
    }
    settings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_right_is_taken_and_the_rest_told_of() {
        let table: Table = r##"
            font = "Hack"
            size = 14
            cursor-shape = "beam"
            red = "#e25d56"
            light-white = "#ffffff"
            blue = "blue"
            colour = "#000000"
        "##
        .parse()
        .unwrap();
        let mut told = Vec::new();
        let settings = from(&table, |key, _| told.push(key.to_owned()));
        assert_eq!((settings.font.as_str(), settings.size), ("Hack", 14.0));
        assert_eq!(settings.look.cursor_shape, CursorStyle::Bar);
        assert_eq!(settings.look.palette[1], Some(RgbColor { r: 0xe2, g: 0x5d, b: 0x56 }));
        assert_eq!(settings.look.palette[15], Some(RgbColor { r: 255, g: 255, b: 255 }));
        assert_eq!(settings.look.palette[4], None);
        told.sort();
        assert_eq!(told, ["blue", "colour"]);
    }
}

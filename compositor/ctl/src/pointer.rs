//! The arguments of the pointer commands: plain words, no flags.

use protocol::{Button, Command};

/// The command for `pointer`, `click`, `scroll` or `drag`.
pub fn request(verb: &str, args: &[String]) -> Result<Command, String> {
    let number = |text: &String| {
        text.parse::<i32>()
            .map_err(|_| format!("\"{text}\" is not a number"))
    };
    let mut args = args;
    let (mut window, mut button, mut count) = (None, Button::Left, 1);
    if args.first().is_some_and(|a| a == "in") {
        let id = args.get(1).and_then(|a| a.parse::<u64>().ok());
        window = Some(id.ok_or("`in` takes a window id")?);
        args = &args[2..];
    }
    let mut numbers = Vec::new();
    for word in args {
        match word.as_str() {
            "right" | "middle" | "left" if verb == "click" || verb == "drag" => {
                button = match word.as_str() {
                    "right" => Button::Right,
                    "middle" => Button::Middle,
                    _ => Button::Left,
                };
            }
            "double" | "triple" if verb == "click" => {
                count = if word == "double" { 2 } else { 3 };
            }
            _ => numbers.push(number(word)?),
        }
    }
    let usage = |text: &str| Err(format!("usage: cctl {verb} [in ID] {text}"));
    Ok(match (verb, numbers.as_slice()) {
        ("pointer", &[x, y]) => Command::PointerMove { x, y, window },
        ("click", &[x, y]) => Command::Click {
            x,
            y,
            button,
            count,
            window,
        },
        ("scroll", &[x, y, dy, ref dx @ ..]) if dx.len() <= 1 => Command::Scroll {
            x,
            y,
            dx: dx.first().copied().unwrap_or(0),
            dy,
            window,
        },
        ("drag", all) if all.len() >= 4 && all.len() % 2 == 0 => Command::Drag {
            points: all.chunks(2).map(|p| [p[0], p[1]]).collect(),
            button,
            window,
        },
        ("pointer", _) => return usage("X Y"),
        ("click", _) => return usage("X Y [right|middle] [double|triple]"),
        ("scroll", _) => return usage("X Y DOWN [RIGHT]"),
        _ => return usage("X Y X Y... [right|middle]"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Command, String> {
        let words: Vec<String> = line.split(' ').map(String::from).collect();
        request(&words[0], &words[1..])
    }

    #[test]
    fn words() {
        assert_eq!(
            parse("click in 7 10 20 right double"),
            Ok(Command::Click {
                x: 10,
                y: 20,
                button: Button::Right,
                count: 2,
                window: Some(7)
            })
        );
        assert_eq!(
            parse("scroll 1 2 -3"),
            Ok(Command::Scroll {
                x: 1,
                y: 2,
                dx: 0,
                dy: -3,
                window: None
            })
        );
        assert_eq!(
            parse("drag 1 2 3 4 5 6"),
            Ok(Command::Drag {
                points: vec![[1, 2], [3, 4], [5, 6]],
                button: Button::Left,
                window: None
            })
        );
    }

    #[test]
    fn mistakes() {
        for line in [
            "pointer 1",
            "click 1 2 sideways",
            "scroll 1 2",
            "drag 1 2",
            "drag 1 2 3",
            "click in x 1 2",
            "pointer 1 2 right",
        ] {
            assert!(parse(line).is_err(), "{line}");
        }
    }
}

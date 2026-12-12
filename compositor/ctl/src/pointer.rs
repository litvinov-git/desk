//! The arguments of the pointer commands: plain words, no flags.

use serde_json::{Value, json};

/// The compositor command and its fields for `pointer`, `click`, `scroll` or `drag`.
pub fn request(verb: &str, args: &[String]) -> Result<(&'static str, Value), String> {
    let number = |text: &String| {
        text.parse::<i32>()
            .map_err(|_| format!("\"{text}\" is not a number"))
    };
    let mut args = args;
    let mut fields = serde_json::Map::new();
    if args.first().is_some_and(|a| a == "in") {
        let id = args.get(1).and_then(|a| a.parse::<u64>().ok());
        fields.insert("window".into(), id.ok_or("`in` takes a window id")?.into());
        args = &args[2..];
    }
    let mut numbers = Vec::new();
    for word in args {
        match word.as_str() {
            "right" | "middle" | "left" if verb == "click" || verb == "drag" => {
                fields.insert("button".into(), json!(word));
            }
            "double" | "triple" if verb == "click" => {
                let count = if word == "double" { 2 } else { 3 };
                fields.insert("count".into(), json!(count));
            }
            _ => numbers.push(number(word)?),
        }
    }
    let usage = |text: &str| Err(format!("usage: cctl {verb} [in ID] {text}"));
    let cmd = match (verb, numbers.as_slice()) {
        ("pointer", [_, _]) => "pointer-move",
        ("click", [_, _]) => "click",
        ("scroll", &[_, _, dy, ref dx @ ..]) if dx.len() <= 1 => {
            fields.insert("dy".into(), dy.into());
            fields.insert("dx".into(), dx.first().copied().unwrap_or(0).into());
            "scroll"
        }
        ("drag", all) if all.len() >= 4 && all.len() % 2 == 0 => {
            let points: Vec<[i32; 2]> = all.chunks(2).map(|p| [p[0], p[1]]).collect();
            fields.insert("points".into(), json!(points));
            return Ok(("drag", Value::Object(fields)));
        }
        ("pointer", _) => return usage("X Y"),
        ("click", _) => return usage("X Y [right|middle] [double|triple]"),
        ("scroll", _) => return usage("X Y DOWN [RIGHT]"),
        _ => return usage("X Y X Y... [right|middle]"),
    };
    fields.insert("x".into(), numbers[0].into());
    fields.insert("y".into(), numbers[1].into());
    Ok((cmd, Value::Object(fields)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<(&'static str, Value), String> {
        let words: Vec<String> = line.split(' ').map(String::from).collect();
        request(&words[0], &words[1..])
    }

    #[test]
    fn words() {
        assert_eq!(
            parse("click in 7 10 20 right double"),
            Ok((
                "click",
                json!({"window": 7, "x": 10, "y": 20, "button": "right", "count": 2})
            ))
        );
        assert_eq!(
            parse("scroll 1 2 -3"),
            Ok(("scroll", json!({"x": 1, "y": 2, "dy": -3, "dx": 0})))
        );
        assert_eq!(
            parse("drag 1 2 3 4 5 6"),
            Ok(("drag", json!({"points": [[1, 2], [3, 4], [5, 6]]})))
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

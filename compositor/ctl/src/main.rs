//! `cctl`: talks to the compositor's socket. Text for people, `--json` for
//! programs. `docs/control.md` has the grants; `docs/ipc.md` the protocol.

mod allow;
mod conn;
mod grammar;
mod keys;
mod pointer;

use std::process::{Command, ExitCode};

use protocol::{Action, Command as C, Scope};
use serde_json::{Value, json};

use conn::{Conn, Failure};

const USAGE: &str = "usage: cctl [--json] <command>

 queries     monitors | workspaces | focused | locked | windows | grants
 workspaces  show NAME | move-to NAME | layout (toggle monocle) | split
 windows     focus ID | close ID | move ID WORKSPACE
 input       key CHORD... (e.g. ctrl+shift+t) | type TEXT
 pointer     pointer [in ID] X Y | click [in ID] X Y [right|middle] [double|triple]
             scroll [in ID] X Y DOWN [RIGHT] | drag [in ID] X Y X Y... [right|middle]
 other       spawn PROGRAM [ARGS...] | screenshot [FILE] | lock | can SCOPE
 grants      allow RING [KEYWORDS]: COMMAND... | grant RING [KEYWORDS] NAME|pid N | revoke [ID]
 raw         raw CMD [JSON-OBJECT]";

fn fail(msg: impl std::fmt::Display) -> ExitCode {
    eprintln!("cctl: {msg}");
    ExitCode::from(1)
}

fn failure(f: Failure) -> String {
    format!("{}: {}", f.code, f.msg)
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let json_out = args.first().is_some_and(|a| a == "--json");
    if json_out {
        args.remove(0);
    }
    if args.is_empty() || args[0] == "--help" || args[0] == "help" {
        println!("{USAGE}");
        return ExitCode::from(u8::from(args.is_empty()));
    }
    let mut conn = match Conn::open() {
        Ok(conn) => conn,
        Err(why) => return fail(why),
    };
    match run(&mut conn, &args, json_out) {
        Ok(code) => ExitCode::from(code.clamp(0, 255) as u8),
        Err(why) => fail(why),
    }
}

fn word(args: &[String], at: usize, what: &str) -> Result<String, String> {
    args.get(at)
        .cloned()
        .ok_or_else(|| format!("missing {what}"))
}

fn number(args: &[String], at: usize, what: &str) -> Result<u64, String> {
    word(args, at, what)?
        .parse()
        .map_err(|_| format!("{what} must be a number"))
}

fn run(conn: &mut Conn, args: &[String], json_out: bool) -> Result<i32, String> {
    let rest = &args[1..];
    let call = |conn: &mut Conn, command| conn.call(command).map_err(failure);
    let print = |value: &Value, text: &dyn Fn(&Value) -> String| {
        if json_out {
            println!("{value}");
        } else {
            let text = text(value);
            if !text.is_empty() {
                println!("{text}");
            }
        }
    };
    match args[0].as_str() {
        "monitors" => print(&call(conn, C::Monitors)?, &monitors),
        "workspaces" => print(&call(conn, C::Workspaces)?, &workspaces),
        "focused" => print(&call(conn, C::Focused)?, &|v| {
            if v.is_null() {
                "no window".into()
            } else {
                format!(
                    "{} on {}",
                    v["app_id"].as_str().unwrap_or("?"),
                    v["workspace"].as_str().unwrap_or("?")
                )
            }
        }),
        "locked" => print(&call(conn, C::Locked)?, &|v| v.to_string()),
        "windows" => print(&call(conn, C::Windows)?, &windows),
        "grants" => print(&call(conn, C::Grants)?, &grants),
        "lock" => {
            call(conn, C::Lock)?;
        }
        "can" => {
            let scope = word(rest, 0, "a scope")?;
            let known = Scope::parse(&scope).ok_or_else(|| format!("unknown scope \"{scope}\""))?;
            call(conn, C::Can { scope: known })?;
            print(&json!(true), &|_| format!("yes, \"{scope}\" is granted"));
        }
        "show" => {
            let action = Action::Show(word(rest, 0, "a workspace name")?);
            call(conn, C::Run { action })?;
        }
        "move-to" => {
            let action = Action::MoveTo(word(rest, 0, "a workspace name")?);
            call(conn, C::Run { action })?;
        }
        "layout" => {
            let action = Action::ToggleMonocle;
            call(conn, C::Run { action })?;
        }
        "split" => {
            let action = Action::ToggleSplit;
            call(conn, C::Run { action })?;
        }
        "focus" => {
            let window = number(rest, 0, "a window id")?;
            call(conn, C::FocusWindow { window })?;
        }
        "close" => {
            let window = number(rest, 0, "a window id")?;
            call(conn, C::CloseWindow { window })?;
        }
        "move" => {
            let window = number(rest, 0, "a window id")?;
            let workspace = word(rest, 1, "a workspace name")?;
            call(conn, C::MoveWindow { window, workspace })?;
        }
        "spawn" => {
            if rest.is_empty() {
                return Err("missing a program".into());
            }
            let argv = rest.to_vec();
            call(conn, C::Spawn { argv })?;
        }
        "key" => {
            if rest.is_empty() {
                return Err("missing a key or chord, e.g. `ctrl+l`".into());
            }
            let chords = rest
                .iter()
                .map(|c| keys::chord(c))
                .collect::<Result<Vec<_>, _>>()?;
            for keys in chords {
                call(conn, C::Key { keys })?;
            }
        }
        "type" => {
            let text = rest.join(" ");
            for c in text.chars() {
                let (key, shift) =
                    keys::character(c).ok_or_else(|| format!("cannot type {c:?}"))?;
                let keys = if shift { vec![42, key] } else { vec![key] };
                call(conn, C::Key { keys })?;
            }
        }
        "pointer" | "click" | "scroll" | "drag" => {
            call(conn, pointer::request(&args[0], rest)?)?;
        }
        "screenshot" => return screenshot(conn, rest.first().map(String::as_str), json_out),
        "allow" => return allow::allow(conn, rest),
        "grant" => allow::grant(conn, rest)?,
        "revoke" => {
            let grant = match rest.first() {
                Some(id) => Some(id.parse::<u64>().map_err(|_| "a grant id is a number")?),
                None => None,
            };
            let gone = call(conn, C::Revoke { grant })?;
            print(&gone, &|n| format!("revoked {n}"));
        }
        "raw" => {
            let fields = match rest.get(1) {
                Some(text) => serde_json::from_str(text).map_err(|e| e.to_string())?,
                None => json!({}),
            };
            let Value::Object(mut fields) = fields else {
                return Err("the fields are a JSON object".into());
            };
            fields.insert("cmd".into(), word(rest, 0, "a command")?.into());
            let value = conn.call_fields(fields).map_err(failure)?;
            println!("{value}");
        }
        other => return Err(format!("unknown command \"{other}\"\n{USAGE}")),
    }
    Ok(0)
}

/// Needs the `capture` scope; the picture is made by `desk-screenshot` (the whole
/// screen, no clipboard, no notification). The compositor has no screenshot
/// command of its own yet, so the scope is checked here and not enforced.
fn screenshot(conn: &mut Conn, file: Option<&str>, json_out: bool) -> Result<i32, String> {
    let scope = Scope::Capture;
    conn.call(C::Can { scope }).map_err(failure)?;
    let path = match file {
        Some(file) => std::path::PathBuf::from(file),
        None => {
            let dir = std::env::var_os("XDG_RUNTIME_DIR").ok_or("no XDG_RUNTIME_DIR")?;
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis());
            std::path::PathBuf::from(dir).join(format!("cctl-screenshot-{stamp}.png"))
        }
    };
    let status = Command::new("desk-screenshot")
        .args(["screen", "--no-copy", "--no-notify", "--file"])
        .arg(&path)
        .status()
        .map_err(|e| format!("cannot run desk-screenshot: {e}"))?;
    if !status.success() {
        return Err("desk-screenshot failed".into());
    }
    if json_out {
        println!("{}", json!({"path": path}));
    } else {
        println!("{}", path.display());
    }
    Ok(0)
}

fn monitors(v: &Value) -> String {
    list(v, |m| {
        format!(
            "{}{} shows {}{}",
            m["name"].as_str().unwrap_or("?"),
            if m["active"] == true { " (active)" } else { "" },
            m["workspace"].as_str().unwrap_or("-"),
            if m["enabled"] == false {
                ", disabled"
            } else {
                ""
            },
        )
    })
}

fn workspaces(v: &Value) -> String {
    list(v, |w| {
        format!(
            "{} {} {} windows{}",
            w["name"].as_str().unwrap_or("?"),
            w["mode"].as_str().unwrap_or("?"),
            w["windows"],
            w["monitor"]
                .as_str()
                .map_or(String::new(), |m| format!(", on {m}")),
        )
    })
}

fn windows(v: &Value) -> String {
    list(v, |w| {
        let geometry = w["geometry"].as_object().map_or(String::new(), |g| {
            format!(" {}x{}+{}+{}", g["w"], g["h"], g["x"], g["y"])
        });
        format!(
            "{}{} {} \"{}\" on {}{}{}",
            w["id"],
            if w["focused"] == true { "*" } else { "" },
            w["app_id"].as_str().unwrap_or("?"),
            w["title"].as_str().unwrap_or(""),
            w["workspace"].as_str().unwrap_or("?"),
            if w["shown"] == true { "" } else { " (hidden)" },
            geometry,
        )
    })
}

fn grants(v: &Value) -> String {
    list(v, |g| {
        let scopes: Vec<&str> = g["scopes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        format!(
            "{} pid {} {} [{}]{}{}{}",
            g["id"],
            g["pid"],
            g["exe"].as_str().unwrap_or("?"),
            scopes.join(" "),
            g["parent"]
                .as_u64()
                .map_or(String::new(), |p| format!(", from {p}")),
            if g["descendants"] == true {
                ", with descendants"
            } else {
                ""
            },
            g["expires_in"]
                .as_u64()
                .map_or(String::new(), |s| format!(", {s} s left")),
        )
    })
}

fn list(v: &Value, line: impl Fn(&Value) -> String) -> String {
    let items = v
        .as_array()
        .map(|a| a.iter().map(line).collect::<Vec<_>>())
        .unwrap_or_default();
    if items.is_empty() {
        "(none)".into()
    } else {
        items.join("\n")
    }
}

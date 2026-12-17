//! `~/.config/desk/compositor.toml`: what of the configuration is the user's to change, read when the compositor
//! starts, when it is written (an inotify watch on its directory) and on `SIGHUP`. It is the look and the basic keys; whatever needs code (hooks, the workspaces, the
//! devices) and whatever is about security (the tools, the prompt) stays in `config.rs`. Every key is optional. The
//! wallpaper's keys (`wallpaper`, `blur`, `dim`) are in the same file and are read by the `wallpaper` crate.
//!
//! ```toml
//! gap = 8                  # pixels between tiles; 0 for none
//! smart_gaps = true        # a lone window has no gap, no border and square corners
//! smart_gaps_monocle = true # the same for monocle
//! corner_radius = 8        # 0 keeps corners square
//! background = "#000000"   # under the wallpaper; "#rrggbb" or "#rrggbbaa"
//! resize_step = 200        # pixels a divider moves per resize
//!
//! [border]
//! width = 2
//! focused = "#eecd88"
//! unfocused = "#4a4a4a"
//!
//! # Over the configuration's keys: the same keys take the new action, "none" frees a key.
//! [binds]
//! "super+t" = "spawn foot"
//! "super+ctrl+Left" = "none"
//! "super+shift+h" = "focus left"
//! ```
//!
//! Actions: `close`, `monocle`, `split`, `lock`, `hub`, `full-hub`, `card`, `quit`, `none`; `focus`, `swap` and
//! `resize` with `left`, `right`, `up` or `down`; `spawn COMMAND`, and `open COMMAND` for a program that takes the
//! keyboard. Modifiers are `super`, `ctrl`, `alt` and `shift`; the key is an XKB name of the Latin layout.

use std::{
    collections::BTreeMap,
    ffi::CString,
    io::{ErrorKind, Read},
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    path::PathBuf,
};

use serde::Deserialize;
use smithay::{
    input::keyboard::xkb,
    reexports::calloop::{Interest, LoopHandle, Mode, PostAction, generic::Generic},
};

use crate::{
    model::layout::Direction,
    settings::{Action, Bind, Look, Mods},
    state::State,
};

/// The file as written.
#[derive(Default, Deserialize)]
#[serde(default)]
struct File {
    gap: Option<i32>,
    smart_gaps: Option<bool>,
    smart_gaps_monocle: Option<bool>,
    corner_radius: Option<i32>,
    background: Option<String>,
    resize_step: Option<i32>,
    border: BorderFile,
    binds: BTreeMap<String, String>,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct BorderFile {
    width: Option<i32>,
    focused: Option<String>,
    unfocused: Option<String>,
}

/// One bind of the file: its keys, and what it does, `None` to free them.
pub type UserBind = (Mods, u32, Option<Action>);

/// What the file asks for.
pub struct User {
    pub look: Look,
    pub binds: Vec<UserBind>,
}

pub fn path() -> Option<PathBuf> {
    Some(base::config_home()?.join("desk/compositor.toml"))
}

/// The file laid over `defaults`. Without a file it is `defaults` and no binds; a mistake is an error, and the caller
/// keeps what it has.
pub fn load(defaults: Look) -> Result<User, String> {
    let nothing = User {
        look: defaults,
        binds: Vec::new(),
    };
    let Some(path) = path() else {
        return Ok(nothing);
    };
    let named = |err: String| format!("{}: {err}", path.display());
    // Only a plain file is read: a pipe would be waited on.
    match std::fs::metadata(&path) {
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(nothing),
        Ok(file) if !file.is_file() => return Err(named("not a file".into())),
        _ => {}
    }
    let text = std::fs::read_to_string(&path).map_err(|err| named(err.to_string()))?;
    parse(&text, defaults).map_err(named)
}

fn parse(text: &str, defaults: Look) -> Result<User, String> {
    let file: File = toml::from_str(text).map_err(|err| err.to_string())?;
    let mut look = defaults;
    let number = |name: &str, value: Option<i32>, to: &mut i32, least: i32, most: i32| match value {
        Some(n) if !(least..=most).contains(&n) => Err(format!("{name} is from {least} to {most}")),
        Some(n) => {
            *to = n;
            Ok(())
        }
        None => Ok(()),
    };
    number("gap", file.gap, &mut look.gap, 0, 500)?;
    number(
        "corner_radius",
        file.corner_radius,
        &mut look.corner_radius,
        0,
        200,
    )?;
    number(
        "resize_step",
        file.resize_step,
        &mut look.resize_step,
        1,
        5000,
    )?;
    number(
        "border.width",
        file.border.width,
        &mut look.border.width,
        0,
        100,
    )?;
    look.smart_gaps = file.smart_gaps.unwrap_or(look.smart_gaps);
    look.smart_gaps_monocle = file.smart_gaps_monocle.unwrap_or(look.smart_gaps_monocle);
    for (name, text, to) in [
        ("background", &file.background, &mut look.background),
        (
            "border.focused",
            &file.border.focused,
            &mut look.border.focused,
        ),
        (
            "border.unfocused",
            &file.border.unfocused,
            &mut look.border.unfocused,
        ),
    ] {
        if let Some(text) = text {
            *to = color(text).map_err(|err| format!("{name}: {err}"))?;
        }
    }
    let mut binds = Vec::new();
    for (keys, action) in &file.binds {
        let (mods, key) = keys_of(keys).map_err(|err| format!("binds \"{keys}\": {err}"))?;
        let action = self::action(action).map_err(|err| format!("binds \"{keys}\": {err}"))?;
        binds.push((mods, key, action));
    }
    Ok(User { look, binds })
}

/// `"#rrggbb"` or `"#rrggbbaa"` as 0xRRGGBBAA.
fn color(text: &str) -> Result<u32, String> {
    let wrong = || "a colour is \"#rrggbb\" or \"#rrggbbaa\"".to_string();
    let digits = text
        .strip_prefix('#')
        .filter(|d| d.is_ascii())
        .ok_or_else(wrong)?;
    let value = u32::from_str_radix(digits, 16).map_err(|_| wrong())?;
    match digits.len() {
        6 => Ok(value << 8 | 0xff),
        8 => Ok(value),
        _ => Err(wrong()),
    }
}

/// `"super+ctrl+Left"`: the modifiers, then the key.
fn keys_of(text: &str) -> Result<(Mods, u32), String> {
    let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
    let name = parts
        .pop()
        .filter(|name| !name.is_empty())
        .ok_or("no key")?;
    let mut mods = Mods {
        logo: false,
        ctrl: false,
        alt: false,
        shift: false,
    };
    for part in parts {
        let flag = match part.to_ascii_lowercase().as_str() {
            "super" | "logo" => &mut mods.logo,
            "ctrl" | "control" => &mut mods.ctrl,
            "alt" => &mut mods.alt,
            "shift" => &mut mods.shift,
            _ => {
                return Err(format!(
                    "\"{part}\" is not a modifier (super, ctrl, alt, shift)"
                ));
            }
        };
        *flag = true;
    }
    // The Latin layout's letters are lower case, whatever is written.
    let lower = name.to_ascii_lowercase();
    let name = if name.len() == 1 {
        lower.as_str()
    } else {
        name
    };
    let key = xkb::keysym_from_name(name, xkb::KEYSYM_NO_FLAGS);
    let key = if key.raw() == 0 {
        xkb::keysym_from_name(name, xkb::KEYSYM_CASE_INSENSITIVE)
    } else {
        key
    };
    if key.raw() == 0 {
        return Err(format!("\"{name}\" is not a key"));
    }
    Ok((mods, key.raw()))
}

/// What a key does; `None` frees it.
fn action(text: &str) -> Result<Option<Action>, String> {
    let text = text.trim();
    let (word, rest) = text
        .split_once(char::is_whitespace)
        .map_or((text, ""), |(word, rest)| (word, rest.trim()));
    let direction = || match rest {
        "left" => Ok(Direction::Left),
        "right" => Ok(Direction::Right),
        "up" => Ok(Direction::Up),
        "down" => Ok(Direction::Down),
        _ => Err(format!("{word} takes left, right, up or down")),
    };
    // Held by the binds for as long as the compositor runs; a reload leaves a few short texts behind.
    let command = || match rest {
        "" => Err(format!("{word} takes a command")),
        _ => Ok(&*Box::leak(rest.to_string().into_boxed_str())),
    };
    let alone = |action: Option<Action>| {
        if rest.is_empty() {
            Ok(action)
        } else {
            Err(format!("{word} takes nothing"))
        }
    };
    match word {
        "none" => alone(None),
        "close" => alone(Some(Action::Close)),
        "monocle" => alone(Some(Action::ToggleMonocle)),
        "split" => alone(Some(Action::ToggleSplit)),
        "lock" => alone(Some(Action::Lock)),
        "hub" => alone(Some(Action::ToggleHub)),
        "full-hub" => alone(Some(Action::ToggleFullHub)),
        "card" => alone(Some(Action::ToggleCard)),
        "quit" => alone(Some(Action::Quit)),
        "focus" => Ok(Some(Action::Focus(direction()?))),
        "swap" => Ok(Some(Action::Swap(direction()?))),
        "resize" => Ok(Some(Action::Resize(direction()?))),
        "spawn" => Ok(Some(Action::Spawn(command()?))),
        "open" => Ok(Some(Action::Open(command()?))),
        _ => Err(format!("\"{word}\" is not an action")),
    }
}

/// Calls `reload_user` whenever `compositor.toml` is written or moved into place. The directory is watched, not the
/// file, because editors replace a file by renaming a new one over it.
pub fn watch(handle: &LoopHandle<'static, State>) -> Result<(), String> {
    let path = path().ok_or("no config directory")?;
    let dir = path.parent().ok_or("no directory")?;
    let name = path
        .file_name()
        .ok_or("no name")?
        .as_encoded_bytes()
        .to_vec();
    let dir = CString::new(dir.as_os_str().as_encoded_bytes()).map_err(|err| err.to_string())?;
    let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    // Owned from here, so that it is closed on every way out.
    let file = std::fs::File::from(unsafe { OwnedFd::from_raw_fd(fd) });
    let mask = libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO;
    if unsafe { libc::inotify_add_watch(file.as_raw_fd(), dir.as_ptr(), mask) } < 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    handle
        .insert_source(
            Generic::new(file, Interest::READ, Mode::Level),
            move |_, file, state| {
                let mut buffer = [0u8; 4096];
                let mut changed = false;
                // Whatever is queued: events of a header and a name padded with zeros.
                loop {
                    let n = match (&**file).read(&mut buffer) {
                        Ok(0) => break,
                        Ok(n) => n,
                        Err(err) if err.kind() == ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    };
                    let header = std::mem::size_of::<libc::inotify_event>();
                    let mut at = 0;
                    while at + header <= n {
                        let len = u32::from_ne_bytes(buffer[at + 12..at + 16].try_into().unwrap())
                            as usize;
                        let end = (at + header + len).min(n);
                        let text = buffer[at + header..end]
                            .split(|&b| b == 0)
                            .next()
                            .unwrap_or_default();
                        changed |= text == name.as_slice();
                        at = end;
                    }
                }
                if changed {
                    state.reload_user();
                }
                Ok(PostAction::Continue)
            },
        )
        .map_err(|err| err.to_string())?;
    Ok(())
}

impl State {
    /// Reads `compositor.toml` and applies it: at startup, when the file changes and on `SIGHUP`. A mistake in it is logged and changes
    /// nothing, so a file that is being edited cannot take the keys away.
    pub fn reload_user(&mut self) {
        match load(Look::of(self.config)) {
            Ok(user) => {
                self.look = user.look;
                self.input.set_binds(self.config, &user.binds);
                self.paper.forget();
                self.arrange();
                self.needs_redraw = true;
                tracing::info!("compositor.toml read");
            }
            Err(err) => tracing::warn!(%err, "compositor.toml not applied"),
        }
    }
}

/// The configuration's binds with the user's over them: a user bind replaces the configuration's on the same keys.
pub fn binds(config: &[Bind], user: &[UserBind]) -> Vec<Bind> {
    let taken = |bind: &Bind| {
        user.iter()
            .any(|(mods, key, _)| *mods == bind.mods && *key == bind.key)
    };
    let own = user.iter().filter_map(|&(mods, key, action)| {
        Some(Bind {
            mods,
            key,
            action: action?,
            locked: false,
            repeat: false,
        })
    });
    own.chain(config.iter().filter(|bind| !taken(bind)).copied())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithay::input::keyboard::keysyms;

    fn defaults() -> Look {
        Look {
            border: crate::settings::Border {
                width: 2,
                focused: 1,
                unfocused: 2,
            },
            gap: 8,
            smart_gaps: true,
            smart_gaps_monocle: true,
            corner_radius: 8,
            background: 0,
            resize_step: 200,
        }
    }

    #[test]
    fn colours_are_read() {
        assert_eq!(color("#ff0000"), Ok(0xff0000ff));
        assert_eq!(color("#11223344"), Ok(0x11223344));
        for wrong in ["ff0000", "#fff", "#gg0000", "#ééé", ""] {
            assert!(color(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn keys_are_read() {
        let (mods, key) = keys_of("super+Ctrl+Left").unwrap();
        assert!(mods.logo && mods.ctrl && !mods.alt && !mods.shift);
        assert_eq!(key, keysyms::KEY_Left);
        assert_eq!(keys_of("super+R").unwrap().1, keysyms::KEY_r);
        assert!(keys_of("hyper+r").is_err());
        assert!(keys_of("super+").is_err());
        assert!(keys_of("super+nokey").is_err());
    }

    #[test]
    fn actions_are_read() {
        assert!(matches!(action("close"), Ok(Some(Action::Close))));
        assert!(matches!(action("none"), Ok(None)));
        assert!(matches!(
            action("focus left"),
            Ok(Some(Action::Focus(Direction::Left)))
        ));
        assert!(matches!(
            action("spawn foot -e htop"),
            Ok(Some(Action::Spawn("foot -e htop")))
        ));
        for wrong in ["spawn", "focus", "focus sideways", "close now", "dance"] {
            assert!(action(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn the_file_lies_over_the_defaults() {
        let user = parse("", defaults()).unwrap();
        assert_eq!(
            (user.look.gap, user.look.border.width, user.binds.len()),
            (8, 2, 0)
        );
        let text = "wallpaper = \"x.jpg\"\ngap = 0\n[border]\nfocused = \"#ffffff\"\n[binds]\n\"super+t\" = \"spawn foot\"";
        let user = parse(text, defaults()).unwrap();
        assert_eq!(
            (
                user.look.gap,
                user.look.border.width,
                user.look.border.focused
            ),
            (0, 2, 0xffffffff)
        );
        assert_eq!(user.binds.len(), 1);
        for wrong in [
            "gap = -1",
            "gap = \"a\"",
            "[border]\nwidht = 1",
            "background = \"red\"",
            "[binds]\n\"x\" = \"y\"",
        ] {
            assert!(parse(wrong, defaults()).is_err(), "{wrong}");
        }
    }

    #[test]
    fn user_binds_replace_and_free_the_configurations() {
        let none = Mods {
            logo: false,
            ctrl: false,
            alt: false,
            shift: false,
        };
        let bind = |key, action| Bind {
            mods: none,
            key,
            action,
            locked: false,
            repeat: false,
        };
        let config = [bind(1, Action::Close), bind(2, Action::Lock)];
        let made = binds(&config, &[(none, 1, Some(Action::Quit)), (none, 2, None)]);
        assert_eq!(made.len(), 1);
        assert!(matches!(made[0].action, Action::Quit));
    }
}

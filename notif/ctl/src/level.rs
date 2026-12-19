//! `notifctl level`: what the volume, mute and brightness keys run. It makes the change with the system's own tool, reads
//! the level that results, and hands it to the daemon (`ui level`), which shows the slider and tells its subscribers (the
//! hub), so nobody has to read the level back.
//!
//! The tools are the only part that belongs to a system. They are tried in this order, the first one installed is used:
//! sound `wpctl` (WirePlumber), then `pactl` (PulseAudio, which PipeWire answers too); brightness `brightnessctl`.

use std::process::{Command, Stdio};

use notif_core::wire::{Level, LevelKind};

/// How much one key press moves a sound level, in per cent.
const SOUND_STEP: u8 = 2;
/// How much one key press moves the brightness, in per cent.
const BRIGHTNESS_STEP: u8 = 5;

/// What is done to a level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Up,
    Down,
    /// Mutes, or unmutes; not for the brightness.
    Mute,
}

/// `KIND CHANGE [STEP]`.
pub fn parse(args: &[String]) -> Result<(LevelKind, Change, Option<u8>), String> {
    let [kind, change, rest @ ..] = args else { return Err("level needs a kind and a change".into()) };
    let kind = match kind.as_str() {
        "volume" => LevelKind::Volume,
        "input" => LevelKind::Input,
        "brightness" => LevelKind::Brightness,
        other => return Err(format!("\"{other}\" is not volume, input or brightness")),
    };
    let change = match change.as_str() {
        "up" => Change::Up,
        "down" => Change::Down,
        "mute" if kind != LevelKind::Brightness => Change::Mute,
        other => return Err(format!("\"{other}\" is not up, down or (not for the brightness) mute")),
    };
    let step = match rest {
        [] => None,
        [step] => match step.trim_end_matches('%').parse::<u8>() {
            Ok(step @ 1..=100) => Some(step),
            _ => return Err(format!("\"{step}\" is not a step from 1 to 100")),
        },
        _ => return Err("only a step may follow the change".into()),
    };
    Ok((kind, change, step))
}

/// Makes the change and reads the level it left.
pub fn apply(kind: LevelKind, change: Change, step: Option<u8>) -> Result<Level, String> {
    match kind {
        LevelKind::Brightness => brightness(change, step.unwrap_or(BRIGHTNESS_STEP)),
        LevelKind::Volume => sound("@DEFAULT_AUDIO_SINK@", "@DEFAULT_SINK@", "sink", kind, change, step),
        LevelKind::Input => sound("@DEFAULT_AUDIO_SOURCE@", "@DEFAULT_SOURCE@", "source", kind, change, step),
    }
}

/// The standard output of a program that succeeded, or what went wrong. `None` when there is no such program.
fn run(program: &str, args: &[&str]) -> Option<Result<String, String>> {
    let out = match Command::new(program).args(args).env("LC_ALL", "C").stdin(Stdio::null()).output() {
        Ok(out) => out,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => return Some(Err(format!("{program}: {e}"))),
    };
    Some(if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let said = String::from_utf8_lossy(&out.stderr);
        Err(format!("{program}: {}", said.lines().next().unwrap_or("failed").trim()))
    })
}

fn sound(
    wp: &str,
    pa: &str,
    pa_kind: &str,
    kind: LevelKind,
    change: Change,
    step: Option<u8>,
) -> Result<Level, String> {
    let step = step.unwrap_or(SOUND_STEP);
    // WirePlumber.
    let set = match change {
        Change::Up => run("wpctl", &["set-volume", "-l", "1", wp, &format!("{step}%+")]),
        Change::Down => run("wpctl", &["set-volume", wp, &format!("{step}%-")]),
        Change::Mute => run("wpctl", &["set-mute", wp, "toggle"]),
    };
    if let Some(done) = set {
        done?;
        let said = run("wpctl", &["get-volume", wp]).ok_or("wpctl vanished")??;
        return parse_wpctl(&said, kind).ok_or_else(|| format!("wpctl: cannot read \"{}\"", said.trim()));
    }
    // PulseAudio's tools.
    let get_volume = format!("get-{pa_kind}-volume");
    let set_volume = format!("set-{pa_kind}-volume");
    let set_mute = format!("set-{pa_kind}-mute");
    let volume_of = || -> Result<u8, String> {
        let said = run("pactl", &[&get_volume, pa]).ok_or("neither wpctl nor pactl is installed")??;
        parse_pactl_volume(&said).ok_or_else(|| format!("pactl: cannot read \"{}\"", said.trim()))
    };
    match change {
        Change::Mute => run("pactl", &[&set_mute, pa, "toggle"]),
        Change::Up | Change::Down => {
            let now = volume_of()?;
            let to = if change == Change::Up { now.saturating_add(step).min(100) } else { now.saturating_sub(step) };
            run("pactl", &[&set_volume, pa, &format!("{to}%")])
        }
    }
    .ok_or("neither wpctl nor pactl is installed")??;
    let percent = volume_of()?;
    let muted = run("pactl", &[&format!("get-{pa_kind}-mute"), pa])
        .and_then(Result::ok)
        .is_some_and(|said| said.contains("yes"));
    Ok(Level { kind, percent, muted })
}

/// `Volume: 0.42` or `Volume: 0.42 [MUTED]`.
fn parse_wpctl(said: &str, kind: LevelKind) -> Option<Level> {
    let volume: f32 = said.split_whitespace().nth(1)?.parse().ok()?;
    Some(Level { kind, percent: (volume * 100.0 + 0.5).clamp(0.0, 100.0) as u8, muted: said.contains("MUTED") })
}

/// The first per cent of `Volume: front-left: 27525 /  42% / -22.00 dB, front-right: ...`.
fn parse_pactl_volume(said: &str) -> Option<u8> {
    let at = said.find('%')?;
    let digits: String =
        said[..at].chars().rev().take_while(char::is_ascii_digit).collect::<Vec<_>>().into_iter().rev().collect();
    digits.parse::<u32>().ok().map(|p| p.min(100) as u8)
}

fn brightness(change: Change, step: u8) -> Result<Level, String> {
    let to = match change {
        Change::Up => format!("{step}%+"),
        _ => format!("{step}%-"),
    };
    // `-e4` is a curve that is gentle at the dark end, `-n2` never goes dark; `-m` is the machine's format:
    // `device,class,current,percent,max`.
    let said = run("brightnessctl", &["-e4", "-n2", "set", &to, "-m"]).ok_or("brightnessctl is not installed")??;
    let percent = said.trim().split(',').nth(3).and_then(|p| p.trim_end_matches('%').parse::<u8>().ok());
    let percent = percent.ok_or_else(|| format!("brightnessctl: cannot read \"{}\"", said.trim()))?;
    Ok(Level { kind: LevelKind::Brightness, percent: percent.min(100), muted: false })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_change_is_read() {
        assert_eq!(parse(&args(&["volume", "up"])), Ok((LevelKind::Volume, Change::Up, None)));
        assert_eq!(parse(&args(&["input", "mute"])), Ok((LevelKind::Input, Change::Mute, None)));
        assert_eq!(parse(&args(&["brightness", "down", "10%"])), Ok((LevelKind::Brightness, Change::Down, Some(10))));
        for bad in [
            &["brightness", "mute"][..],
            &["volume"],
            &["sound", "up"],
            &["volume", "up", "0"],
            &["volume", "up", "1", "2"],
        ] {
            assert!(parse(&args(bad)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_tools_answers_are_read() {
        let level = |percent, muted| Level { kind: LevelKind::Volume, percent, muted };
        assert_eq!(parse_wpctl("Volume: 0.42\n", LevelKind::Volume), Some(level(42, false)));
        assert_eq!(parse_wpctl("Volume: 1.00 [MUTED]\n", LevelKind::Volume), Some(level(100, true)));
        assert_eq!(parse_wpctl("nothing", LevelKind::Volume), None);
        let said = "Volume: front-left: 27525 /  42% / -22.00 dB,   front-right: 27525 /  42% / -22.00 dB\n";
        assert_eq!(parse_pactl_volume(said), Some(42));
        assert_eq!(parse_pactl_volume("Volume: mono: 0 / 0% / -inf dB"), Some(0));
        assert_eq!(parse_pactl_volume("nothing"), None);
    }
}

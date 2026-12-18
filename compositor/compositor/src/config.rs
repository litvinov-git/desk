//! User configuration: only values, edited by hand and compiled in.

use std::time::Duration;

use protocol::Scope;
use smithay::input::keyboard::keysyms as key;

use crate::{
    api::{Api, Event, Switch},
    model::layout::{Direction::*, Mode},
    settings::{Action::*, *},
};

/// A window of the terminal's daemon, or of a process of its own if there is none.
const TERMINAL: &str = "desk-term --client";
/// That daemon: started by the compositor so that the first window finds it ready. It asks nothing of the
/// compositor, so it has no grant.
const TERMINAL_DAEMON: Tool = Tool {
    path: "/usr/bin/desk-term",
    args: &["--server"],
    scopes: &[],
};
/// The hub, started by the compositor so that it may list the windows, go to them and close them (its `wrk`).
const HUB: Tool = Tool {
    path: "/usr/bin/hub",
    args: &[],
    scopes: &[Scope::Inspect, Scope::Windows],
};
/// The laptop's own screen.
const PANEL: &str = "eDP-1";

/// Shows a sound device's level as a slider (`notifctl ui level`, which is no notification: nothing is queued or kept).
macro_rules! show_sound {
    ($device:literal, $kind:literal) => {
        concat!(
            r#"v=$(wpctl get-volume "#,
            $device,
            r#"); p=$(echo "$v" | awk '{printf "%d", $2*100+0.5}'); "#,
            r#"case $v in *MUTED*) notifctl ui level "#,
            $kind,
            r#" "$p" muted;; *) notifctl ui level "#,
            $kind,
            r#" "$p";; esac"#
        )
    };
}
macro_rules! sound {
    ($change:literal, $device:literal, $kind:literal) => {
        concat!(
            "wpctl ",
            $change,
            " ",
            $device,
            " && { ",
            show_sound!($device, $kind),
            "; }"
        )
    };
}
const VOLUME_UP: &str = sound!(
    "set-volume -l 1 @DEFAULT_AUDIO_SINK@ 2%+",
    "@DEFAULT_AUDIO_SINK@",
    "volume"
);
const VOLUME_DOWN: &str = sound!(
    "set-volume @DEFAULT_AUDIO_SINK@ 2%-",
    "@DEFAULT_AUDIO_SINK@",
    "volume"
);
const MUTE: &str = sound!(
    "set-mute @DEFAULT_AUDIO_SINK@ toggle",
    "@DEFAULT_AUDIO_SINK@",
    "volume"
);
const MIC_MUTE: &str = sound!(
    "set-mute @DEFAULT_AUDIO_SOURCE@ toggle",
    "@DEFAULT_AUDIO_SOURCE@",
    "input"
);
const BRIGHTNESS_UP: &str = r#"brightnessctl -e4 -n2 set 5%+ -m | cut -d, -f4 | tr -d % | xargs -r notifctl ui level brightness"#;
const BRIGHTNESS_DOWN: &str = r#"brightnessctl -e4 -n2 set 5%- -m | cut -d, -f4 | tr -d % | xargs -r notifctl ui level brightness"#;

const SUPER: Mods = Mods {
    logo: true,
    ctrl: false,
    alt: false,
    shift: false,
};
const SUPER_CTRL: Mods = Mods {
    ctrl: true,
    ..SUPER
};
const NONE: Mods = Mods {
    logo: false,
    ctrl: false,
    alt: false,
    shift: false,
};
const SHIFT: Mods = Mods {
    shift: true,
    ..NONE
};
const CTRL: Mods = Mods { ctrl: true, ..NONE };
const CTRL_ALT: Mods = Mods {
    logo: false,
    ctrl: true,
    alt: true,
    shift: false,
};

pub const CONFIG: Config = Config {
    workspaces: &[
        workspace("A", key::KEY_a, None),
        workspace("S", key::KEY_s, None),
        workspace("D", key::KEY_d, None),
        workspace("Z", key::KEY_z, app("zapfast", "zapfast")),
        workspace("F", key::KEY_f, app("firefox", "firefox")),
        workspace(
            "C",
            key::KEY_c,
            app("com.anthropic.Claude", "claude-desktop"),
        ),
        workspace("V", key::KEY_v, app("mpdgrid", "$HOME/.local/bin/mpdgrid")),
        workspace("X", key::KEY_x, app("org.telegram.desktop", "Telegram")),
    ],
    show_mods: SUPER,
    move_mods: SUPER_CTRL,
    binds: &[
        bind(SUPER, key::KEY_r, Spawn(TERMINAL)),
        bind(SUPER, key::KEY_Return, Spawn(TERMINAL)),
        bind(SUPER, key::KEY_q, Close),
        bind(SUPER, key::KEY_u, ToggleMonocle),
        bind(SUPER, key::KEY_o, ToggleSplit),
        bind(SUPER, key::KEY_j, Focus(Left)),
        bind(SUPER, key::KEY_i, Focus(Up)),
        bind(SUPER, key::KEY_k, Focus(Down)),
        bind(SUPER, key::KEY_l, Focus(Right)),
        bind(SUPER_CTRL, key::KEY_j, Swap(Left)),
        bind(SUPER_CTRL, key::KEY_i, Swap(Up)),
        bind(SUPER_CTRL, key::KEY_k, Swap(Down)),
        bind(SUPER_CTRL, key::KEY_l, Swap(Right)),
        bind(SUPER, key::KEY_Left, Resize(Left)),
        bind(SUPER, key::KEY_Right, Resize(Right)),
        bind(SUPER, key::KEY_Up, Resize(Up)),
        bind(SUPER, key::KEY_Down, Resize(Down)),
        bind(CTRL_ALT, key::KEY_BackSpace, Quit),
        bind(SUPER, key::KEY_Escape, Spawn("notifctl dismiss -a")),
        bind(SUPER_CTRL, key::KEY_q, Spawn("hyprpicker -a")),
        // The lock screen is `lock/`; the screenshot tool is `screenshot/`. Its overlay (screen, window or region,
        // picked there), and straight to the whole screen or the active window.
        bind(SUPER_CTRL, key::KEY_Escape, Lock),
        bind(NONE, key::KEY_Print, Open("desk-screenshot")),
        bind(SHIFT, key::KEY_Print, Spawn("desk-screenshot screen")),
        bind(CTRL, key::KEY_Print, Spawn("desk-screenshot window")),
        bind(SUPER_CTRL, key::KEY_Right, Custom(rotate_clockwise)),
        bind(SUPER_CTRL, key::KEY_Left, Custom(rotate_counterclockwise)),
        bind(SUPER_CTRL, key::KEY_m, Custom(toggle_panel)),
        held(key::KEY_XF86AudioRaiseVolume, VOLUME_UP),
        held(key::KEY_XF86AudioLowerVolume, VOLUME_DOWN),
        held(key::KEY_XF86AudioMute, MUTE),
        held(key::KEY_XF86AudioMicMute, MIC_MUTE),
        held(key::KEY_XF86MonBrightnessUp, BRIGHTNESS_UP),
        held(key::KEY_XF86MonBrightnessDown, BRIGHTNESS_DOWN),
        media(key::KEY_XF86AudioPlay, "playerctl play-pause"),
        media(key::KEY_XF86AudioNext, "playerctl next"),
        media(key::KEY_XF86AudioPrev, "playerctl previous"),
    ],
    super_tap: Some(ToggleHub),
    on_event,
    autostart: &[],
    tools: &[HUB, TERMINAL_DAEMON],
    launch_cooldown: Duration::from_secs(5),
    typeahead_timeout: Duration::from_secs(1),
    border: Border {
        width: 2,
        focused: 0xffeecd88,
        unfocused: 0x4a4a4aff,
    },
    gap: 8,
    smart_gaps: true,
    smart_gaps_monocle: true,
    corner_radius: 8,
    // Under the wallpaper, which is set in `~/.config/desk/compositor.toml`.
    background: 0x000000ff,
    resize_step: 200,
    keyboard: Keyboard {
        keymap: Keymap {
            layout: "us,ru",
            options: "grp:ctrl_space_toggle",
        },
        repeat_delay: 600,
        repeat_rate: 25,
    },
    // The built in keyboard also has Caps Lock and Escape swapped.
    devices: &[Device {
        name: "AT Translated Set 2 keyboard",
        keymap: Some(Keymap {
            layout: "us,ru",
            options: "grp:ctrl_space_toggle,caps:swapescape",
        }),
        sensitivity: None,
    }],
    touchpad: Touchpad {
        tap: true,
        natural_scroll: true,
    },
    cursor: Cursor {
        size: 24,
        hide_after: Some(Duration::from_secs(10)),
        hide_on_key_press: true,
    },
    lock_command: "desk-lock",
    prompt_command: "/usr/bin/desk-prompt",
    hub: Hub {
        namespace: "hub",
        under_windows: false,
        // Super brings up the card over the windows; an empty workspace has the full hub.
        view: HubView::Mini,
        empty_view: HubView::Full,
        mini: MiniHub {
            namespace: "hub-mini",
            send: true,
            command: "hub mini",
        },
    },
    internal_output_prefix: "eDP",
};

const fn workspace(name: &'static str, key: u32, app: Option<App>) -> Workspace {
    Workspace {
        name,
        key,
        mode: Mode::Dwindle,
        app,
    }
}

const fn app(app_id: &'static str, command: &'static str) -> Option<App> {
    Some(App { app_id, command })
}

const fn bind(mods: Mods, key: u32, action: Action) -> Bind {
    Bind {
        mods,
        key,
        action,
        locked: false,
        repeat: false,
    }
}

/// A media key: no modifiers, and it works on the lock screen.
const fn media(key: u32, command: &'static str) -> Bind {
    Bind {
        locked: true,
        ..bind(NONE, key, Spawn(command))
    }
}

/// A media key that repeats while held.
const fn held(key: u32, command: &'static str) -> Bind {
    Bind {
        repeat: true,
        ..media(key, command)
    }
}

/// Locks when the lid closes, and turns the laptop panel off while an external
/// monitor is in use.
fn on_event(api: &mut dyn Api, event: &Event) {
    if let Event::Switch {
        switch: Switch::Lid,
        on: true,
    } = event
    {
        api.lock();
    }
    if let Event::MonitorAdded { name } | Event::MonitorRemoved { name } = event
        && name != PANEL
    {
        let external = api.monitors().iter().any(|m| m.name != PANEL && m.enabled);
        api.set_monitor_enabled(PANEL, !external);
    }
}

fn toggle_panel(api: &mut dyn Api) {
    if let Some(panel) = api.monitors().into_iter().find(|m| m.name == PANEL) {
        api.set_monitor_enabled(PANEL, !panel.enabled);
    }
}

fn rotate_clockwise(api: &mut dyn Api) {
    rotate(api, 1);
}

fn rotate_counterclockwise(api: &mut dyn Api) {
    rotate(api, 3);
}

/// Turns the focused monitor by quarter turns.
fn rotate(api: &mut dyn Api, quarters: u8) {
    if let Some(monitor) = api.monitors().into_iter().find(|m| m.active) {
        api.set_monitor_rotation(&monitor.name, monitor.rotation + quarters);
    }
}

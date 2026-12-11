//! User configuration: only values, edited by hand and compiled in.

use std::time::Duration;

use smithay::input::keyboard::keysyms as key;

use crate::{
    model::layout::{Direction::*, Mode},
    settings::{Action::*, *},
};

const TERMINAL: &str = "rio";
const MENU: &str = "pkill fuzzel || fuzzel";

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
        bind(SUPER, key::KEY_b, ToggleMonocle),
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
    ],
    super_tap: Some(Spawn(MENU)),
    autostart: &[],
    launch_cooldown: Duration::from_secs(5),
    border: Border {
        width: 2,
        focused: 0xffeecd88,
        unfocused: 0x111111aa,
    },
    background: 0x000000ff,
    resize_step: 200,
    keyboard: Keyboard {
        layout: "us,ru",
        options: "grp:ctrl_space_toggle,caps:swapescape",
        repeat_delay: 600,
        repeat_rate: 25,
    },
    touchpad: Touchpad {
        tap: true,
        natural_scroll: true,
    },
    cursor_size: 24,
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
    Bind { mods, key, action }
}

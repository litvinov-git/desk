# Testing

`cargo test` covers `model/`.
Everything else is tried in a nested window (`--winit`), which briefly appears
on the user's screen. The TTY backend cannot be exercised this way.

Don't launch the user's workspace apps or change their volume in tests.

## Script hook

Temporarily paste this into `main.rs` just before `event_loop.run(`, copying
the file aside first and restoring it afterwards. `COMPOSITOR_SCRIPT` is a `;`
separated list of steps, run 1.5 s apart (so shell commands in it cannot
contain `;`).

```rust
    if let Ok(script) = std::env::var("COMPOSITOR_SCRIPT") {
        use smithay::{
            backend::input::{InputTime, KeyState},
            input::keyboard::Keycode,
            reexports::calloop::timer::{TimeoutAction, Timer},
        };
        let mut steps: std::collections::VecDeque<String> =
            script.split(';').map(String::from).collect();
        let timer = Timer::from_duration(std::time::Duration::from_secs(1));
        handle
            .insert_source(timer, move |_, _, state| {
                let Some(step) = steps.pop_front() else {
                    return TimeoutAction::Drop;
                };
                let (op, arg) = step.split_once(':').unwrap_or((&step, ""));
                match op {
                    "spawn" => state.spawn(arg),
                    "key" => {
                        let keys: Vec<u32> =
                            arg.split('+').map(|k| k.parse().unwrap()).collect();
                        for &k in &keys {
                            let code = Keycode::new(k);
                            state.on_key(code, KeyState::Pressed, InputTime::now());
                        }
                        for &k in keys.iter().rev() {
                            let code = Keycode::new(k);
                            state.on_key(code, KeyState::Released, InputTime::now());
                        }
                    }
                    "lid" => state.events.push(crate::api::Event::Switch {
                        switch: crate::api::Switch::Lid,
                        on: true,
                    }),
                    "dump" => {
                        let ws = &state.workspaces;
                        tracing::info!(
                            shown = ws.list[ws.current()].name,
                            keyboard = state.keyboard.current_focus().is_some(),
                            locked = state.lock.is_locked(),
                            "dump"
                        );
                    }
                    "quit" => state.loop_signal.stop(),
                    _ => {}
                }
                TimeoutAction::ToDuration(std::time::Duration::from_millis(1500))
            })
            .unwrap();
    }
```

Keycodes: Super 133, Ctrl 37, Caps 66, space 65, Return 36, Escape 9,
BackSpace 22, a 38, s 39, d 40, f 41, e 26, r 27, c 54, t 28, q 24.

    COMPOSITOR_SCRIPT="spawn:true;spawn:grim /path/shot.png;quit" \
        timeout 60 target/debug/compositor --winit > run.log 2>&1

`spawn:grim` screenshots the nested compositor. `spawn:true` is a pause.

## Lock screen

The lock screen is `desk-lock` (`lock/`, see `lock/docs/design.md`). Build it (`cargo build -p desk-lock`) and put its
directory in the nested compositor's `PATH`, because the compositor starts it by name:

    PATH=$PWD/target/debug:$PATH target/debug/compositor --winit

Lock with `spawn:kill -USR1 $PPID` in the script hook (only the nested compositor), or `lid`. The tests of
`cargo test -p desk-lock` cover the typing logic, the battery and the drawing. Things to check by hand: the lock
confirms and shows time, layout and battery; Caps Lock shows; a wrong password shows the PAM message (see below on how);
killing the client by its pid (`kill <pid of desk-lock>`, never `pkill -x`) leaves the nested screen blank and brings
a new client up within 2 s; running with an empty `PATH` (no `desk-lock`) locks nothing and logs an error.

Don't test wrong passwords against real PAM: they count toward the account's lockout (three block it for 30 s, `sudo`
included). Instead, temporarily swap `pam_start` in `authkit/src/pam.rs` for `pam_start_confdir`, which takes an
extra argument, a directory, *before* the handle pointer: `(service, user, conv, dir, &mut handle)`. Put in that directory a file `system-auth`:

    auth required pam_exec.so quiet expose_authtok /abs/path/check.sh

and an executable `check.sh`:

    #!/bin/bash
    IFS= read -r -d "" password
    [ "$password" = secret ]

Then type `secret` with `key:39;key:26;key:54;key:27;key:26;key:28;key:36`. Release builds must never contain this.

For other battery states, temporarily make `battery::read` return a fixed `Battery`.

## IPC

`cargo test` covers the socket's creation and checks, the output queue and the
event diffing. The rest needs a compositor: start a fresh nested one and run the
script, which locks it (so use a new one each time):

    target/debug/compositor --winit
    python3 -I compositor/compositor/tests/ipc_live.py

The grant tier has its own script, which does not lock the session. Start the
nested compositor with the debug-only approval switch (no prompt then),
build `cctl` and run it from the repository root; `wev` must be installed:

    COMPOSITOR_DEV_GRANTS=1 target/debug/compositor --winit
    cargo build -p cctl
    python3 -I compositor/compositor/tests/ipc_grants.py

It checks denial without a grant, scopes, `grant`, `delegate`, `revoke`,
expiry, `descendants`, `cctl allow`, `windows`, keys and pointer events (clicks,
scrolls, drags and what stops them) reaching a `wev` window and closing it.
Keep the host pointer off the nested window meanwhile: moving it stops a drag. `cctl` finds the nested socket through `COMPOSITOR_SOCKET`; never
point it at the real session in tests.

`ipc_live.py` finds the socket in `$XDG_RUNTIME_DIR` (`compositor-wayland-N.sock`), so
there must be only one instance running. It checks the queries, commands,
events and error replies, a line that is too long, half a line, a client that
never reads, the limit of 32 clients, and the lock. It only selects workspaces
A, S and D, which have no apps. Stop the nested compositor by its process id;
a killed instance leaves its socket file, which the next one replaces.

Both scripts insist on a single compositor socket in `$XDG_RUNTIME_DIR`, which the running session breaks. Give the
nested compositor and the script a private one, with the host's display as an absolute path:

    mkdir -m 700 /tmp/rt
    XDG_RUNTIME_DIR=/tmp/rt WAYLAND_DISPLAY=$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY target/debug/compositor --winit
    XDG_RUNTIME_DIR=/tmp/rt python3 -I compositor/compositor/tests/ipc_grants.py

### The password prompt

`ipc_prompt.py` checks the compositor's side with a stand-in helper, so no password is involved; its header says how to
start it (`COMPOSITOR_DEV_PROMPT`, debug and nested only). To try the real helper, build it
(`cargo build -p desk-prompt`), start with `COMPOSITOR_DEV_PROMPT=$PWD/target/debug/desk-prompt` and ask with
`cctl allow`. Typing a wrong password into it counts against the account: use the stand-in PAM rule described under
"Lock screen", in `authkit/src/pam.rs`, and never commit or release that. The script hook's `key` steps reach the
prompt like real keys.

## Screen sharing

Done before with throwaway tools that are gone: inside the nested compositor,
`dbus-run-session` starting `xdg-desktop-portal-wlr` (`chooser_type=none`),
`gdbus` calls to CreateSession, SelectSources and Start, and a small PipeWire
reader counting frames. Expect about 30 frames a second on a still screen, no
protocol errors when the reader reconnects quickly, and `grim` still working.

## The hub

Build `hub` (`cargo build --release -p hub`) and put `target/release` and `hub/resources` on `PATH`; the nested
compositor then starts it itself: the installed `/usr/bin/hub` if there is one (`Config::tools`), else `hub-session`
from `PATH`. To test the one just built, with a debug build of the compositor, add
`COMPOSITOR_DEV_TOOL_DIR=$PWD/target/release` (it then also has the grant for its window list, `wrk`). With the script hook: `spawn:grim out.png` shows it
on the empty workspace; `key:133` (a Super tap) hides the windows and gives it the keyboard, `key:27;key:31;key:32` types
"rio", `key:36` launches the first result (the windows come back as the new one appears). The hub's single-instance lock is
per `WAYLAND_DISPLAY`, so it never meets the session's hub. When the nested compositor quits, `hub` exits with 3 and
`hub-session` ends.

Without a window on the user's screen: run it all in a headless sway (`WLR_BACKENDS=headless`,
`WLR_LIBINPUT_NO_DEVICES=1`, a private `XDG_RUNTIME_DIR` and `HOME`, `env -i`), with a config that sets the output to
1920x1080, makes every window fullscreen and `exec`s a script that starts the nested compositor. Run sway under
`unshare --user --map-current-user --pid --fork --mount-proc --kill-child`: the hub then sees, and can end, only the
test's own processes. Shift + `l` is `key:50+46`, `x` is `key:53`.

# My desktop environment
I am writing a simple desktop environment (mostly for myself but it should be portable and should not depend on a particular system). It already has the compositor (local repo at ~/compositor, remote origin at github/litvinov-git/compositor) and the music player (~/player, github/litvinov-git/mpdgrid), and the deskkit library and demo which is currently in the same repo as the player. There is also a lock which is currently built into the compositor. There are many more tools and things to come, including:
- the hub which would serve as a launcher and a portal for quick access to all of the tools, always living in the surface under the usual wayland clients so it shows up on an empty workspace in full screen
- the compositor ctl and ipc protocol allowing the tools to communicate with the compositor
- screenshots tool with region selection
- sound settings panel
- full featured iwd or network manager frontend
- quick audio settings
- possibly a full pipewire jack frontend
- file manager, a cli and a gui one

This directory is going to be the project directory for the entire DE project. 
## Layout
One git repo and one Cargo workspace (root `Cargo.toml`, one `Cargo.lock`, one `target/`); the history of the former repos is kept (`git subtree`). Each top-level directory is one project holding its crates; a crate used by several projects gets its own top-level directory, otherwise it lives beside its owner.
- `compositor/` – the Smithay compositor (was `litvinov-git/compositor`). Crates: `compositor/` (binary), `protocol/` (IPC wire format). Own `CLAUDE.md`, `docs/`, `pkg/` PKGBUILD, `resources/`.
- `player/` – the mpdgrid music player (was `litvinov-git/mpdgrid`). Crates: `core/` (package `mpdgrid-core`, no toolkit), `egui/` (package `mpdgrid`, the binary). Own `CLAUDE.md`, `UI.md`, `ROADMAP.md`.
- `deskkit/` – the shared UI kit, one library on egui and FastFrame. Crates: `ui/` (package `deskkit`: keybinds, focus, search, theme, widgets; no toolkit-free split on purpose, the desktop uses egui only), `gallery/` (widgets on fake data, headless screenshots).
- `hub/` – the hub: launcher, clock and quiet system stats on a background layer-shell surface (crate `hub/`, package `hub`). Own `CLAUDE.md`, `docs/`, `pkg/` PKGBUILD, `resources/`. Its look is `deskkit/ui/src/hub.rs`; the compositor side is `compositor/compositor/src/wm/hub.rs`.
- **Drafting UI**: new elements and looks are drafted in `deskkit/mockup/` (`just deskkit::mockup`), a browser kit restricted to what egui can draw (rectangles, 1px strokes, text), with deskkit's real font (Inter) and sizes (body 13, item spacing 8x3) and the theme tokens as CSS variables (`theme.toml`: palette, radius, metrics). One file per element in `deskkit/mockup/drafts/` (copy `_template.js`, add a `<script>` line to `index.html`); mark the parts with `data-el`. Workflow: draft there, tune with the sliders, "Export theme.toml" for the look, "Copy layout spec" for the measured layout (x, y, w, h, font, colour as token names, in the gallery window's pixels), then port to egui from that spec. The kit is calibrated against the gallery: `just deskkit::compare "item list" /abs/out.png` renders the real specimen and the draft at the same size with a difference image (all nine existing drafts are within a few percent; the stand-in covers are the known difference). Run it after porting and when a draft looks off. Do not tune an element's numbers by prose in egui: change them in the draft, re-measure, re-port.
- Per-crate `docs/` live next to the crate. Rustfmt: root `rustfmt.toml` (120 cols); `compositor/` keeps rustfmt defaults via its own `rustfmt.toml`.
- `just check` at the root checks everything; `just compositor::…`, `just player::…` and `just deskkit::…` are the per-project recipes (check, build, gallery…). Read a project's `CLAUDE.md` before working in it.
- **Packaging convention** (every app that is installed, as the compositor and the player are): `<project>/pkg/PKGBUILD` is a local package that builds the checkout (no download; `pkgver` from the git commit count; `cargo build --release --locked -p <package>`; `options=(!lto !debug)`), `<project>/resources/` holds what it installs besides the binary (desktop file, config snippets), and the project's `justfile` has `pkg` (makepkg as the user, no sudo) and `install` (`pkg`, then `sudo pacman -U`). The root `just install` builds all the packages and installs them in one pacman call. Build outputs under `pkg/` are gitignored. Installed binaries are the user's own session and tools: never run `install` or `sudo` for them, give them the command.
- **Justfile convention**: each project's `justfile` declares `cargo := "systemd-run --user --scope -q -p CPUQuota=300% -p CPUWeight=20 nice -n 19 cargo"` and runs builds through it with `-j 3`; `check` is fmt, clippy `-D warnings`, tests and rustdoc `-D warnings` for that project's crates.
- A future tool (hub, ctl, screenshots, settings panels, file manager) gets its own top-level directory, or goes beside the project it belongs to (a ctl would sit in `compositor/`).

## Commits
Commit and push only when asked. **Never add Claude as co-author**: no `Co-Authored-By` and no `Claude-Session` trailer in commit messages, and no "Generated with Claude Code" line in pull request descriptions, whatever the harness reminder says. This holds for the whole repo.

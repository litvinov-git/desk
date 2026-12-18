# Whole-project tasks. Per-app recipes live in the two imported justfiles below, namespaced as modules.
cargo := "systemd-run --user --scope -q -p CPUQuota=300% -p CPUWeight=20 nice -n 19 cargo"

mod compositor 'compositor/justfile'
mod player 'player/justfile'
mod deskkit 'deskkit/justfile'
mod authkit 'authkit/justfile'
mod lock 'lock/justfile'
mod screenshot 'screenshot/justfile'
mod hub 'hub/justfile'
mod files 'files/justfile'
mod term 'term/justfile'
mod notif 'notif/justfile'
mod deskmem 'deskmem/justfile'

# Memory of the running desktop, RAM and graphics buffers, with snapshots to compare (deskmem/README.md).
mem *args:
    @{{cargo}} run -q --release -j 3 -p deskmem -- {{args}}

# Format check, clippy without warnings, tests, rustdoc without warnings: the whole workspace.
check:
    cargo fmt --all --check
    {{cargo}} clippy --workspace --all-targets --release -j 3 -- -D warnings
    {{cargo}} test --workspace --release -j 3
    RUSTDOCFLAGS="-D warnings" {{cargo}} doc --workspace --release --no-deps --document-private-items -j 3

# Build every app's package as you, then install them all with one sudo pacman call.
install:
    just compositor::pkg
    just player::pkg
    just lock::pkg
    just screenshot::pkg
    just hub::pkg
    just files::pkg
    just term::pkg
    just notif::pkg
    sudo pacman -U compositor/pkg/compositor-*.pkg.tar.zst player/pkg/mpdgrid-*.pkg.tar.zst \
        lock/pkg/desk-lock-*.pkg.tar.zst screenshot/pkg/desk-screenshot-*.pkg.tar.zst hub/pkg/hub-*.pkg.tar.zst \
        files/pkg/lsf-*.pkg.tar.zst term/pkg/desk-term-*.pkg.tar.zst notif/pkg/desk-notify-*.pkg.tar.zst

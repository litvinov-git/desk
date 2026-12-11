# Whole-project tasks. Per-app recipes live in the two imported justfiles below, namespaced as modules.
cargo := "systemd-run --user --scope -q -p CPUQuota=300% -p CPUWeight=20 nice -n 19 cargo"

mod compositor 'compositor/justfile'
mod player 'player/justfile'
mod deskkit 'deskkit/justfile'

# Format check, clippy without warnings, tests, rustdoc without warnings: the whole workspace.
check:
    cargo fmt --all --check
    {{cargo}} clippy --workspace --all-targets --release -j 3 -- -D warnings
    {{cargo}} test --workspace --release -j 3
    RUSTDOCFLAGS="-D warnings" {{cargo}} doc --workspace --release --no-deps --document-private-items -j 3

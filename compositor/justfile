# Build the package as you, then install it (asks for sudo for pacman only).
install:
    cd pkg && rm -f compositor-*.pkg.tar.zst && makepkg -f
    sudo pacman -U pkg/compositor-*.pkg.tar.zst

# Open the compositor in a window inside the running session.
nested:
    cargo run --release -p compositor -- --winit

# fmt, clippy and tests.
check:
    cargo fmt --check && cargo clippy --all-targets && cargo test

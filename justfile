run:
    cargo run --release -p vassl-tools-desktop

build:
    cargo build --release -p vassl-tools-desktop

check:
    cargo check --workspace --all-targets

dev:
    cargo run -p vassl-tools-desktop

test:
    cargo test --workspace

# Release build wrapped as dist/VASSL Tools.app, plus the updater zip and a DMG.
bundle:
    cargo build --release -p vassl-tools-desktop
    script/bundle-macos.sh

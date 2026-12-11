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

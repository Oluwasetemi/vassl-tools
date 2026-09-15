run:
    cargo run --release -p vassl-tools-desktop

build:
    cargo build --release -p vassl-tools-desktop

check:
    cargo check -p vassl-tools-ui -p vassl-tools-desktop

dev:
    cargo run -p vassl-tools-desktop

test:
    cargo test --workspace

default:
    @just --list

fmt:
    cargo fmt --all

lint:
    cargo clippy --workspace --all-targets -- -D warnings

test:
    cargo nextest run --workspace

check: fmt lint test

gate:
    cargo run --bin aa -- lang gate --json

selftest:
    cargo run --bin aa -- selftest --json

pub const RUST_CLIPPY_TOML: &str = r#"# Drop-in clippy.toml for AI-assisted Rust projects (BeautifulRust)
max-fn-params-bools = 0
allow-unwrap-in-tests = true
allow-expect-in-tests = true
allow-print-in-tests = true
"#;

pub const RUST_DENY_TOML: &str = r#"[advisories]
version = 2
yanked = "warn"

[licenses]
version = 2
allow = [
  "MIT",
  "Apache-2.0",
  "Apache-2.0 WITH LLVM-exception",
  "BSD-2-Clause",
  "BSD-3-Clause",
  "ISC",
  "Unicode-3.0",
  "Zlib",
]
confidence-threshold = 0.8

[bans]
multiple-versions = "warn"
wildcards = "allow"

[sources]
unknown-registry = "deny"
unknown-git = "warn"
allow-registry = ["https://github.com/rust-lang/crates.io-index"]
"#;

pub const RUST_JUSTFILE: &str = r#"default:
    @just --list

fmt:
    cargo fmt --all

lint:
    cargo clippy --all-targets -- -D warnings

test:
    cargo nextest run

check: fmt lint test
"#;

pub const RUST_CI_YML: &str = r#"name: CI
on: [push, pull_request]
jobs:
  check:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@stable
        with:
          components: rustfmt, clippy
      - uses: Swatinem/rust-cache@v2
      - run: cargo fmt --all -- --check
      - run: cargo clippy --all-targets -- -D warnings
      - run: cargo test
"#;

pub const GO_GOLANGCI_YML: &str = r#"version: "2"

run:
  tests: true

linters:
  default: standard
  enable:
    - gosec
    - revive
    - errorlint
    - gocritic
    - nilerr
    - bodyclose
    - unconvert
    - unparam
    - misspell
    - errname

formatters:
  enable:
    - gofmt
"#;

pub const GO_JUSTFILE: &str = r#"default:
    @just --list

fmt:
    gofmt -w .

lint:
    golangci-lint run ./...

test:
    go test -race ./...

check: fmt lint test
"#;

pub const GO_CI_YML: &str = r#"name: CI
on: [push, pull_request]
jobs:
  check:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: actions/setup-go@v5
        with:
          go-version: stable
      - run: go vet ./...
      - run: go test -race ./...
"#;

#[must_use]
pub fn rust_cargo_toml(name: &str, kind: crate::ProjectKind) -> String {
    if kind == crate::ProjectKind::Workspace {
        format!(
            r#"[workspace]
resolver = "2"
members = ["crates/{name}"]

[workspace.package]
version = "0.1.0"
edition = "2024"
license = "MIT"

[workspace.lints.rust]
unsafe_code = "warn"
missing_debug_implementations = "warn"

[workspace.lints.clippy]
undocumented_unsafe_blocks = "deny"
allow_attributes_without_reason = "deny"
unwrap_used = "deny"
expect_used = "deny"
panic = "deny"
await_holding_lock = "deny"
fn_params_excessive_bools = "deny"
dbg_macro = "deny"
"#
        )
    } else {
        format!(
            r#"[package]
name = "{name}"
version = "0.1.0"
edition = "2024"
license = "MIT"

[dependencies]

[lints.rust]
unsafe_code = "warn"
missing_debug_implementations = "warn"

[lints.clippy]
undocumented_unsafe_blocks = "deny"
allow_attributes_without_reason = "deny"
unwrap_used = "deny"
expect_used = "deny"
panic = "deny"
await_holding_lock = "deny"
fn_params_excessive_bools = "deny"
dbg_macro = "deny"
"#
        )
    }
}

#[must_use]
pub fn go_mod(name: &str) -> String {
    format!("module example.com/{name}\n\ngo 1.22\n")
}

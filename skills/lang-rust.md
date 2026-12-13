# `aa lang --lang rust` (ohmyrust workflow)

1. Run `aa lang doctor --json` on entry; resolve any `RUSTC_WRAPPER` conflict (`exit_code: 2`) immediately.
2. Never stack `kache`, `sccache`, and `cargo-steward`.
3. Zero `.unwrap()`, `.expect()`, `panic!()`, or `dbg!()` in production code.
4. Every `unsafe` block needs `// SAFETY:`; every `#[allow(...)]` needs `reason = "..."`.
5. Run `aa lang gate --json` before finishing and report any `degraded` checks honestly.

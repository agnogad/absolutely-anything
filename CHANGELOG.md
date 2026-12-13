# Changelog

All notable changes to `absolutely-anything` (`aa`) are documented here.

## [0.4.0] - 2026-12-13

### Improved (Directly from Go→Rust Head-to-Head Benchmark Findings)
- **Type- & Unicode-Aware Perturbation Engine (`aa-port`)**: `generate_perturbations` now injects signed integer boundaries (`0`, `-1`, `1`, `i64::MAX`, `i64::MIN`, `100_000`), Unicode case-expansion traps (`"straße"`, `"İSTANBUL"`, `"   "`), empty objects `{}`, and unknown extra keys (`"__aa_unknown_field": null`) to catch subtle cross-language divergences automatically.
- **Batched Microsecond Benchmark (`aa port bench`)**: Streams `25×` batched JSONL calls into a single long-lived process per iteration (`invoke_unit_batch_stdio`), measuring true **`source_us_per_call`**, **`target_us_per_call`**, and **`speedup`** ratio without process-spawn noise, and explicitly warns in `limitations[]` when a port is slower than the original.
- **Smart `aa port bridge` & Resilient Rust Scaffold**: Auto-detects `source_cmd` (`go run ./cmd/<unit>`, `go run main.go`, `python3 main.py`, `node index.js`) instead of defaulting to `cat`; scaffolded Rust `src/main.rs` emits `{"error": ...}` on invalid JSON rather than aborting with `exit(1)`.
- **CLI Ergonomics (`aa lang audit [PATH]`)**: Accepts an optional positional target path alongside `--cwd`.

## [0.3.0] - 2026-12-13

### Added
- **`aa-arch` (13th workspace crate — Pure-Rust Architecture & Complexity Engine)**:
  - `aa arch graph [--out arch.mmd]`: Extracts Cargo workspace crate graphs and local Rust/TS/JS/Python import graphs, detects circular dependencies via deterministic DFS, and emits Mermaid `flowchart LR` diagrams with BLAKE3 digest.
  - `aa arch complexity [--max-loc 800] [--max-depth 7]`: Polyglot file LOC and brace-nesting maintainability gate across 18 source extensions with `path:line` SARIF-compatible findings.
  - `aa arch boundaries [--config .aa/arch.toml]`: Enforces architectural layer boundaries so agents cannot introduce forbidden cross-layer imports.
- **Shannon Entropy Secret Detection (`aa-sec`)**: Added `SEC_HIGH_ENTROPY_ASSIGNMENT` (`>=4.0` bits/char) catching unknown/custom high-entropy API keys and tokens assigned to sensitive identifiers while respecting `aa:allow` waivers.
- **Native Shell Completions (`aa completions <bash|zsh|fish|powershell>`)**: Instant completion generation via `clap_complete`.
- **Upgraded `aa report` + 38 MCP Tools + 24-Check Selftest**: `aa report` now runs `aa arch complexity` and `aa arch boundaries` alongside `lang` and `sec`; MCP exposes `aa_arch_graph`, `aa_arch_complexity`, and `aa_arch_boundaries` (38 tools total).

## [0.2.0] - 2026-12-13

### Added
- **`aa-sec` (12th workspace crate — Security & Supply-Chain Engine)**:
  - `aa sec scan [path]`: Pure-Rust secret & credential scanner (14 high-signal rules: AWS, GitHub PAT, Stripe, Slack, Google, Anthropic, OpenAI, PEM/RSA/EC/OpenSSH private keys, hardcoded DB credentials) with inline `aa:allow` waivers and SARIF 2.1.0 `physicalLocation`.
  - `aa sec sbom [--out <file>]`: Pure-Rust **CycloneDX 1.5 JSON SBOM** generator with `purl` support across `Cargo.lock`, `go.mod`, `package.json`, and `requirements.txt` + BLAKE3 evidence digest.
  - `aa sec license [--allow <csv>]`: Repository `LICENSE` & SPDX allowlist compliance gate.
- **`aa report [--report-format html|md] [--out <file>]`**: Unified multi-engine Engineering Health Report aggregating `lang audit`, `lang deps`, `sec scan`, `sec license`, and optional `web audit` into a letter grade (`A+`–`F`), PR-ready Markdown, or a self-contained dark-mode HTML dashboard.
- **`aa hooks <install|status|uninstall>`**: Deterministic local Git hook manager for `pre-commit` (`aa sec scan && aa lang audit`) and `pre-push` (`aa lang gate`) with safe `# managed-by: absolutely-anything` guards.
- **`aa lang deps` & `aa lang waive`**: Pure-Rust lockfile/manifest auditor (duplicate crates, `openssl-sys`, Go local `replace`, wildcard npm, unpinned Python) and anti-cheat `.aa/waivers.json` manager (`>=12`-char justification enforced).
- **Reusable GitHub Composite Action (`action.yml`)**: Single-line CI integration with `--format sarif` and `--strict`.
- **35 MCP Tools & 22-Check Selftest**: Expanded `aa mcp` (stdio + Streamable HTTP) to 35 tools and `aa selftest` to 22 fault-injected checks across all 8 engines.

## [0.1.0] - 2026-12-13

### Added
- Initial 11-crate pure-Rust workspace consolidating `ohmyrust` (12 languages), `ohmygo`, `fast-anything`, `rust-anything`, `go-anything` (23+ any-to-any porting), `REA`, `Game-Anything`, `sprite-stacking`, `Remotion`/`Hyperframes`, and `Astryx`/`Hallmark`/`Impeccable`/`UI-UX-Pro-Max`.
- Unified `EvidenceReceipt` JSON + SARIF 2.1.0 contract, `aa inspect --diff`, 6-agent `aa setup`, and `aa pipeline run`.

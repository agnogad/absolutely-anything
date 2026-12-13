# Changelog

All notable changes to `absolutely-anything` (`aa`) are documented here.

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

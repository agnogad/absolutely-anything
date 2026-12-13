---
name: absolutely-anything
description: Unified deterministic harness (`aa`) for Rust/Go hygiene, differential porting, evidence-backed reverse engineering, and verified browser games.
---

# absolutely-anything (`aa`)

Follow the universal control loop on every task:
**`aa doctor` -> `analyze`/`init` -> `record`/`inspect`/`serve` -> `gate`/`verify` -> `EvidenceReceipt` (`--json`).**

## Domain Routing

- **Rust / Go repos (`Cargo.toml`, `go.mod`)**: use `aa lang` (`doctor`, `init`, `new`, `audit`, `clean`, `gate`). See `lang-rust.md` and `lang-go.md`.
- **Porting TS/JS/Python to Rust or Go**: use `aa port` (`analyze`, `bridge`, `record`, `diff`, `gate`, `bench`, `front-door`). See `port-differential.md`.
- **Reverse engineering binaries / Electron / JS / HAR**: use `aa re` (`inspect`, `asar`, `decompile`, `expose-gate`, `env-build`). See `re-evidence.md`.
- **Playable browser games & AgentEnv**: use `aa game` (`new`, `serve`, `verify`, `env`). See `game-builder.md`.

## Exit Codes

- `0`: Pass
- `1`: Verification failed (inspect `checks[].findings`)
- `2`: Environment/config conflict (run `aa doctor`)
- `3`: Degraded pass blocked by `--strict` (never claim pass when degraded)

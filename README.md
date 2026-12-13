<p align="center">
  <img src="docs/logo.png" alt="absolutely-anything" width="520">
</p>

<p align="center">
  <strong>One deterministic 2.4ms pure-Rust binary, unified MCP server (stdio + HTTP), and embedded agent skill harness.</strong><br>
  Consolidates <code>ohmyrust</code> (expanded to <strong>12 popular languages</strong>), <code>ohmygo</code>, <code>fast-anything</code>, <code>rust-anything</code>, <code>go-anything</code>, <code>REA</code>, <code>Game-Anything</code>, <code>sprite-stacking</code>, <code>Remotion</code>/<code>Hyperframes</code>, and <code>Astryx</code>/<code>Hallmark</code>/<code>Impeccable</code>/<code>UI-UX-Pro-Max</code> under one verifiable <code>EvidenceReceipt</code> contract.<br>
  <a href="#why-absolutely-anything"><strong>Why <code>aa</code>?</strong></a> ·
  <a href="#install"><strong>Install</strong></a> ·
  <a href="#real-world-examples"><strong>Examples</strong></a> ·
  <a href="#benchmarks"><strong>Benchmarks</strong></a> ·
  <a href="#command-surface"><strong>CLI &amp; MCP</strong></a> ·
  <a href="#hard-invariants"><strong>Invariants</strong></a> ·
  <a href="#workspace-layout"><strong>Layout</strong></a>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/version-v0.3.0-d9532f" alt="v0.3.0">
  <img src="https://img.shields.io/badge/pure-Rust-d9532f" alt="Pure Rust">
  <img src="https://img.shields.io/badge/startup-2.4ms-161614" alt="2.4ms startup">
  <img src="https://img.shields.io/badge/porting-23%2B%20languages%20(any→any)-d9532f" alt="23+ languages any-to-any">
  <img src="https://img.shields.io/badge/lang%20harness-12%20languages-d9532f" alt="12-language harness">
  <img src="https://img.shields.io/badge/MCP%20tools-38%20(stdio%20%2B%20HTTP)-161614" alt="38 MCP tools">
  <img src="https://img.shields.io/badge/agents-6%20supported-d9532f" alt="6 coding agents">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-161614" alt="MIT license"></a>
  <img src="https://img.shields.io/badge/Made%20in-T%C3%BCrkiye%20%F0%9F%87%B9%F0%9F%87%B7-E30A17" alt="Made in Türkiye">
</p>

---

## Why `absolutely-anything`?

AI coding agents (Claude Code, Codex CLI, Cursor, Gemini CLI, OpenCode, Pi) fail in predictable, expensive ways across every engineering domain: they stack conflicting compiler wrappers, claim a port "matches the original" without testing boundary cases, hallucinate binary control flow without offsets, or ship browser apps that crash on first click.

Previously, preventing these failures meant juggling **10+ separate tools and multiple runtimes** (Node.js 22+, Go 1.22+, Python 3.10+, Playwright, custom MCP configs). `absolutely-anything` extracts their shared control loop into **one static Rust binary (`aa`)**:

> **Preflight (`doctor`) → Discover/Scaffold (`analyze` / `init`) → Capture/Probe (`record` / `inspect` / `scan` / `serve`) → Deterministic Gate (`gate` / `verify`) → Cryptographic `EvidenceReceipt` (`--json` / `--format sarif` + BLAKE3).**

| Failure Mode (Without `aa`) | Deterministic Guardrail (With `aa`) |
|---|---|
| Stacking `kache` + `sccache` + `cargo-steward` silently breaks builds | `aa lang doctor` detects `RUSTC_WRAPPER` conflicts upfront and exits `2` |
| Agent claims "tests pass" while skipping linters or shipping `.unwrap()`, bare `except:`, `!!`, `any`, or `catch unreachable` | `aa lang audit` &amp; `gate` enforce 0–100 static rules across **12 popular languages** and mark absent tools `degraded` (exit `3` under `--strict`) |
| Agent claims a "3× speedup" from noisy single-run timings or broken output | `aa fast verify` runs interleaved A/B benchmarks with BLAKE3 output parity and marks noisy gains `INCONCLUSIVE` |
| Language ports pass happy-path tests but fail on edge cases (`starts_with` vs `contains`, off-by-one) | `aa port gate` replays recorded JSONL + deterministic boundary perturbations across **any source → any target** |
| Agent quietly adds failing cases to an allowlist to fake a green build | `known-diffs.jsonl` is cryptographically locked with **BLAKE3**; any tamper fails immediately |
| Agent guesses binary symbols or misses leaked `.js.map` / Electron IPC handlers | `aa re inspect` / `strings` / `asar` / `expose-gate` parse ELF/PE/Mach-O/ASAR purely in Rust (read-only) with exact offsets &amp; `limitations[]` |
| Generated UIs ship purple neon AI slop, missing `alt`/`lang`, or unreadable contrast | `aa web audit` &amp; `tokens` catch AI slop + WCAG 2.2 a11y gaps and mathematically prove `>= 4.5:1` contrast (hex + `rgb()`) |
| Generated browser games or videos throw runtime errors or render blank frames | `aa game verify` &amp; `aa video render` drive headless Chromium via pure-Rust WebSocket CDP (`__AA_ENV__` / `__AA_VIDEO__`) |

---

## Ecosystem Consolidation Matrix

| Domain | Upstream Heritage | Unified `aa` Commands | Pure Rust Engine |
|---|---|---|---|
| **12-Language Harness** | `ohmyrust` + `ohmygo` → **12 languages** | `aa lang` (`doctor`, `init`, `new`, `audit`, `clean`, `gate`) | Auto-detect + 0–100 static audit + inline waivers + degraded gates for **Rust, Go, Python, TS, JS, C/C++, Java, Kotlin, C#, Zig, Ruby, PHP** |
| **Performance Lab** | `fast-anything` | `aa fast` (`scan`, `verify`, `plan`) | Loop hotspot scanner, interleaved A/B benchmarking, BLAKE3 output parity, noise-gated `WIN`/`INCONCLUSIVE`/`REGRESSION` verdicts |
| **Any-to-Any Porting** | `rust-anything` + `go-anything` + **Universal** | `aa port` (`langs`, `analyze`, `bridge`, `record`, `diff`, `gate`, `bench`, `front-door`, `selftest`) | `oxc_parser` + 23-language registry + custom `--to <any>` + BLAKE3 `known-diffs` + `axum` strangler-fig proxy |
| **Reverse Engineering** | `REA` | `aa re` (`inspect`, `strings`, `asar`, `decompile`, `expose-gate`, `env-build`) | `goblin` (ELF/PE/Mach-O), `zip` (APK), hex-offset ASCII strings, native `.asar` + `oxc` IPC tracer, HAR → `axum` mock server |
| **Playable Browser Games** | `Game-Anything` + `sprite-stacking` | `aa game` (`new`, `serve`, `verify`, `env`) | 5 templates (`simulation`, `puzzle`, `card`, `strategy`, **2.5D `sprite-stack`**), `axum` server, pure-Rust CDP verifier |
| **Programmatic Videos** | `remotion` + `hyperframes` | `aa video` (`new`, `preview`, `verify`, `render`) | Declarative `composition.json`, deterministic `window.__AA_VIDEO__.seek(frame)` API, `axum` scrubber preview, CDP+ffmpeg render pipeline |
| **Web Design &amp; A11y** | `astryx` + `hallmark` + `impeccable` + `ui-ux-pro-max` | `aa web` (`new`, `audit`, `tokens`) | Anti-slop UI/UX gate (purple-glow, emoji-icon &amp; cliché copy traps), WCAG 2.2 static a11y + exact relative-luminance contrast (`>= 4.5:1`) |
| **Security &amp; Supply Chain** | Pure-Rust Sec Engine | `aa sec` (`scan`, `sbom`, `license`) | 14-rule + **Shannon entropy** secret scanner, **CycloneDX 1.5 JSON SBOM**, SPDX license compliance |
| **Architecture &amp; Complexity** | Pure-Rust Arch Engine | `aa arch` (`graph`, `complexity`, `boundaries`) | Workspace/import **Mermaid graph + cycle detector**, polyglot LOC/nesting gate, `.aa/arch.toml` layer boundary enforcer |
| **Cross-Domain Factory** | Unified Kernel | `aa report`, `aa hooks`, `aa completions`, `aa pipeline run`, `aa inspect --diff`, `aa setup`, `aa mcp`, `aa selftest` | Self-contained HTML/MD health dashboard, managed Git hooks, shell completions, SARIF 2.1.0, GitHub Action (`action.yml`), **38-tool** stdio/HTTP MCP server |

```text
+-----------------------------------------------------------------------------+
|                       INTERFACES & AGENT ONBOARDING                         |
|  CLI (--json / --format sarif)  |  MCP (35 tools, stdio/HTTP)  |  aa setup  |
+-----------------------------------------------------------------------------+
                                       |
                                       v
+-----------------------------------------------------------------------------+
|                           SHARED KERNEL (aa-core)                           |
|  EvidenceReceipt (JSON/SARIF + BLAKE3) · Receipt Diff · Git Hooks · Sandbox |
+-----------------------------------------------------------------------------+
      |            |            |            |            |            |
      v            v            v            v            v            v
+----------+ +----------+ +----------+ +----------+ +----------+ +------------+
| aa-lang  | | aa-sec   | | aa-fast  | | aa-port  | |  aa-re   | | aa-game,   |
| 12 langs | | Secrets  | | Hotspots | | 23+ lang | | goblin   | | aa-video & |
| 0-100    | | CDX SBOM | | A/B IQR  | | Any->Any | | ASAR/IPC | | aa-web     |
| Deps/Wvr | | Licenses | | BLAKE3   | | Fuzz+Loc | | Strings  | | 2.5D/CDP   |
| Gates    | | HTML Rpt | | Planner  | | Proxy    | | HAR Mock | | WCAG 2.2   |
+----------+ +----------+ +----------+ +----------+ +----------+ +------------+
```

---

## Install

Build and install the single pure-Rust binary (`edition = "2024"`):

```bash
cargo install --git https://github.com/agnogad/absolutely-anything --bin aa
# or from a local clone:
cargo install --path crates/aa-cli
```

Auto-detect your installed AI coding agents, preview config diffs, register the `aa` MCP server, and install embedded skills:

```bash
aa setup --dry-run          # preview exact MCP config & skill changes (zero writes)
aa setup                    # backs up existing configs (*.bak), registers MCP + skills
aa doctor --json            # check host toolchains & detect RUSTC_WRAPPER conflicts
aa selftest --json          # run 20 fault-injected proofs across all 7 engines
```

| Agent | Auto-Detected Config | Skills Installed To |
|---|---|---|
| **Claude Code** | `~/.claude.json` | `~/.claude/skills/absolutely-anything` |
| **Codex CLI** | `~/.codex/mcp.json` | `~/.codex/skills/absolutely-anything` |
| **Cursor** | `~/.cursor/mcp.json` | `~/.cursor/skills/absolutely-anything` |
| **Gemini CLI / Antigravity** | `~/.gemini/settings.json` | `~/.gemini/skills/absolutely-anything` |
| **OpenCode** | `~/.config/opencode/mcp.json` | `~/.config/opencode/skills/absolutely-anything` |
| **Pi** | `~/.pi/mcp.json` | `~/.pi/skills/absolutely-anything` |

---

## Real-World Examples

### 1. Port ANY Language to ANY Language with Differential Proof

<p align="center">
  <img src="docs/port-flow.svg" alt="Any-Language to Any-Language Differential Porting Engine" width="820">
</p>

`aa port` ships with **23 built-in languages** (`rust`, `go`, `python`, `typescript`, `javascript`, `c`, `cpp`, `zig`, `java`, `kotlin`, `csharp`, `swift`, `ruby`, `php`, `elixir`, `lua`, `shell`, `dart`, `haskell`, `scala`, `ocaml`, `nim`, `umay`) plus a **custom language escape hatch** (`--to <any> --target-cmd "<cmd>"`).

```bash
# Discover available host runtimes across all 23 languages
aa port langs --json

# Rank complex porting candidates in any repo (zero LLM calls)
aa port analyze ./legacy-service --from php --json

# Scaffold a PHP -> Zig bridge (or Python -> Rust, Rust -> Python, COBOL -> Umay...)
aa port bridge pricing --from php --to zig \
  --source-cmd "php ./legacy/pricing.php"

# Record golden behavior with a pinned clock, then prove parity on recorded + 100 perturbed inputs
aa port record pricing --inputs ./cases.jsonl --pin-clock 2026-01-01T00:00:00Z
aa port gate pricing --fuzz 100 --json

# Strangler-fig rollout: route migrated prefixes to the new service, shadow legacy traffic
aa port front-door --listen 127.0.0.1:8088 \
  --upstream http://127.0.0.1:3000 \
  --port http://127.0.0.1:4000 \
  --routes ./routes.toml --shadow
```

### 2. 12-Language `ohmyrust`-Grade Guardrails & `fast-anything` A/B Performance Lab

```bash
# Auto-detect and audit ANY of the 12 supported languages (Rust, Go, Python, TS, JS, C++, Java, Kotlin, C#, Zig, Ruby, PHP)
aa lang audit --cwd ./my-python-app --format sarif > results.sarif
aa lang gate --cwd ./my-kotlin-app --save-receipt --json
aa inspect --diff .aa/receipts/base.json .aa/receipts/head.json   # exits 2 on any regression

# Scan for O(n^2) loop lookups & loop allocations, then verify speedups with noise-gated A/B runs
aa fast scan --cwd ./ts-invoices --cmd "node bench.js" --runs 5
aa fast verify --baseline "node old.js" --candidate "node new.js" --runs 7 --json
aa fast plan --mode auto --json
```

### 3. Evidence-Backed Reverse Engineering & Release Security Gate

Static commands are strictly **read-only and never execute target binaries**.

```bash
# Inspect ELF/PE/Mach-O symbols, sections, URL/IPC string offsets + explicit limitations
aa re inspect ./target/release/aa --json

# Unpack an Electron .asar archive safely (blocks path traversal) and trace IPC channels
aa re asar ./app.asar --trace-ipc --extract ./unpacked --json

# Block CI releases containing leaked .js.map source maps, AWS/GitHub tokens, or exposed IPC
aa re expose-gate ./dist --strict --json

# Turn a browser HAR capture into a deterministic offline Axum mock sandbox
aa re env-build ./session.har --port 8080 --serve
```

### 4. Build & Verify Playable Browser Games (incl. 2.5D Sprite-Stacking)

```bash
# Scaffold a 2.5D voxel sprite-stacked game (or simulation | puzzle | card | strategy)
aa game new voxel-racer --topic "arcade-drift" --template sprite-stack --style pixel

# Serve locally or verify via pure-Rust headless Chromium CDP (zero Node.js / Playwright)
aa game serve ./voxel-racer --port 4173
aa game verify ./voxel-racer --details --screenshots ./frames --json

# Step the game's AgentEnv directly over stdio for RL / playtesting rollouts
printf '{"cmd":"reset"}\n{"cmd":"step","action":"advance"}\n' | aa game env ./voxel-racer
```

### 5. Programmatic Video Studio & Anti-Slop Web Design Gates

<p align="center">
  <img src="docs/design-comparison.svg" alt="Before and After aa web Anti-Slop Design Comparison" width="820">
</p>

```bash
# Scaffold a Remotion/Hyperframes-style programmatic video composition (no Node.js)
aa video new launch-promo --title "Meet absolutely-anything" --fps 30 --duration 6
aa video preview ./launch-promo --port 4174
aa video verify ./launch-promo --json

# Scaffold an intentional, WCAG AA verified site with DESIGN.md + tokens.css
aa web new studio --template landing --palette obsidian
aa web audit ./studio --json      # catches purple-glow AI slop, cliché copy, missing alt/lang/focus
aa web tokens ./studio --json     # mathematically proves WCAG 2.2 AA (>= 4.5:1) contrast ratio
```

### 6. Chain All Domains in One Declarative Pipeline

```toml
# aa-pipeline.toml
[pipeline]
name = "re-port-harden"

[[steps]]
id = "inspect_legacy"
command = "re.inspect"
args = { target = "./legacy/engine.so" }

[[steps]]
id = "gate_port"
command = "port.gate"
args = { unit = "pricing", fuzz = 100 }

[[steps]]
id = "harden_crate"
command = "lang.gate"
args = { lang = "rust", strict = true }
```

```bash
aa pipeline run aa-pipeline.toml --json
```

---

## Benchmarks

<p align="center">
  <img src="docs/bench-comparison.svg" alt="Measured Performance: aa vs Multi-Runtime Stack" width="820">
</p>

Measured directly on this repository's `--release` binary (`x86_64` Linux, `rustc 1.99.1`, median over 15 runs, zero warm daemon):

| Workload | `aa` (Pure Rust) | Typical Multi-Runtime Stack (Node.js + Python + Go) |
|---|---|---|
| **Cold CLI startup** (`aa --help`) | **2.43 ms** | 80–250 ms (Node/Python VM boot) |
| **MCP `initialize` + `tools/list` (26 tools)** | **2.53 ms** | 120–300 ms (Node MCP server boot) |
| **6-agent config discovery** (`aa setup --dry-run`) | **2.68 ms** | 150–400 ms |
| **23-language runtime probe** (`aa port langs`) | **3.33 ms** | 200–500 ms |
| **Zero-compile static audit** (`aa lang audit`, `junegunn/fzf` / `sharkdp/fd`) | **3–8 ms** | 1,500–8,000 ms (`cargo check` / linter boot) |
| **Loop hotspot scan** (`aa fast scan` on `fast-anything/examples/ts-invoices`) | **< 1 ms** | 740–6,230 ms |
| **Multi-language complexity ranking** (`aa port analyze` on 11.7k-file repo) | **1,010 ms** | 5,000–20,000 ms |
| **Full 11.15 MiB ELF binary inspection** (`goblin` + BLAKE3 + string offsets) | **33.81 ms** | 400–2,000 ms (Python/shell wrappers) |
| **Total runtime footprint** | **1 binary (11.15 MiB)** | Node 22 + Go 1.22 + Python 3.10 + Playwright (~900+ MiB) |

> Run the exact benchmark on your own machine:
> ```bash
> cargo build --release --bin aa && ./target/release/aa selftest --json
> ```

---

## Command Surface

- **Core**: `aa setup`, `aa doctor`, `aa mcp --transport stdio|http [--port 8765]`, `aa report [--report-format html|md]`, `aa hooks <install|status|uninstall>`, `aa completions <bash|zsh|fish|powershell>`, `aa pipeline run <file>`, `aa inspect [<receipt.json> | --diff <base> <head>]`, `aa selftest`
- **12-Language Harness (`aa lang`)**: `doctor`, `init`, `new <cli|lib|service|workspace> --lang <...>`, `audit` (0–100 score + waivers), `rules`, `waive`, `fix [--apply]`, `deps`, `clean`, `gate`
- **Security &amp; Supply Chain (`aa sec`)**: `scan [path]`, `sbom [--out sbom.cdx.json]`, `license [--allow ...]`
- **Architecture (`aa arch`)**: `graph [--out arch.mmd]`, `complexity [--max-loc 800] [--max-depth 7]`, `boundaries [--config .aa/arch.toml]`
- **Performance (`aa fast`)**: `scan [--cmd ...]`, `verify --baseline <cmd> --candidate <cmd>`, `plan [--mode auto|native|port]`
- **Porting (`aa port`)**: `langs`, `init-lang`, `analyze`, `bridge`, `record`, `diff`, `gate`, `bench`, `front-door`, `selftest`
- **Reverse Engineering (`aa re`)**: `inspect`, `strings`, `asar`, `decompile`, `expose-gate`, `env-build`
- **Games (`aa game`)**: `new` (`simulation|puzzle|card|strategy|sprite-stack`), `serve`, `verify`, `env`
- **Videos (`aa video`)**: `new`, `preview`, `verify`, `render`
- **Web Design (`aa web`)**: `new`, `audit`, `tokens`

Every command supports `--json`, `--format human|json|sarif` (SARIF 2.1.0 for GitHub Code Scanning), `--strict`, `--save-receipt`, `--cwd <path>`, and `--timeout <sec>`.

### Unified MCP Server (38 Tools)

Start over stdio (for Claude Code, Codex, Cursor, Gemini CLI) or Streamable HTTP (`/mcp`):

```bash
aa mcp --transport stdio
aa mcp --transport http --port 8765
```

Exposed tools: `aa_doctor`, `aa_setup`, `aa_selftest`, `aa_inspect_diff`, `aa_report`, `aa_hooks_status`, `aa_lang_doctor`, `aa_lang_init`, `aa_lang_audit`, `aa_lang_rules`, `aa_lang_waive`, `aa_lang_fix`, `aa_lang_deps`, `aa_lang_clean`, `aa_lang_gate`, `aa_sec_scan`, `aa_sec_sbom`, `aa_sec_license`, `aa_arch_graph`, `aa_arch_complexity`, `aa_arch_boundaries`, `aa_fast_scan`, `aa_fast_verify`, `aa_fast_plan`, `aa_port_langs`, `aa_port_analyze`, `aa_port_bridge`, `aa_port_diff`, `aa_port_gate`, `aa_re_inspect`, `aa_re_strings`, `aa_re_asar`, `aa_re_expose_gate`, `aa_game_verify`, `aa_video_verify`, `aa_web_new`, `aa_web_audit`, `aa_web_tokens`.

---

## Hard Invariants

1. **Degraded Is Never Silent:** Missing optional providers (`cargo-deny`, `govulncheck`, `rizin`, `chromium`) are explicitly marked `"status": "degraded"` and appended to `limitations[]`. Under `--strict`, degraded passes exit `3`.
2. **Cryptographically Locked Exceptions:** `known-diffs.jsonl` is hashed with `blake3`. Any unreviewed edit invalidates the lock and blocks `aa port diff` / `aa port gate`.
3. **Bounded Deterministic Subprocesses:** Combined stdout+stderr is strictly capped at **4 MiB** with wall-clock timeouts and process cleanup so runaway builds or decompilers never blow out an agent's context window.
4. **Dogfooded Quality Floor:** `absolutely-anything` enforces `unwrap_used = "deny"`, `expect_used = "deny"`, `panic = "deny"`, `max-fn-params-bools = 0`, `await_holding_lock = "deny"`, and passes `ohmyrust audit` at **100/100**.

| Exit Code | Meaning |
|---|---|
| `0` | **Pass** — All required checks passed with zero unreviewed diffs |
| `1` | **Verification Failed** — Lint, test, behavioral diff, leaked `.map`, or runtime error |
| `2` | **Environment / Config Conflict or Regression** — Stacked `RUSTC_WRAPPER` (`kache` + `sccache`) or `aa inspect --diff` regression |
| `3` | **Degraded Pass (Strict Failure)** — Optional provider missing while `--strict` was set |

---

## Workspace Layout

```text
absolutely-anything/
├── Cargo.toml             # Workspace manifest + shared [workspace.lints]
├── clippy.toml            # BeautifulRust rules (max-fn-params-bools = 0)
├── deny.toml              # Supply-chain license & advisory policy
├── justfile               # Local fmt / lint / test / gate / selftest recipes
├── crates/
│   ├── aa-core/           # EvidenceReceipt, BLAKE3, SandboxRunner, ProviderRegistry, Git Hooks, Pipeline
│   ├── aa-lang/           # 12-language ohmyrust-grade harness (Rust, Go, Python, TS, JS, C++, Java, Kotlin, C#, Zig, Ruby, PHP)
│   ├── aa-sec/            # Pure-Rust secret + Shannon entropy scanner, CycloneDX 1.5 SBOM, SPDX license gate
│   ├── aa-arch/           # Mermaid dependency graph + cycle detector, polyglot complexity gate, layer boundaries
│   ├── aa-fast/           # fast-anything engine: loop hotspot scanner, interleaved A/B verify, native-vs-port planner
│   ├── aa-port/           # 23+ language registry, any-to-any bridge, diff/fuzz gate, Axum proxy
│   ├── aa-re/             # goblin ELF/PE/Mach-O, ASAR + oxc IPC, strings, decompile, expose-gate, HAR mock
│   ├── aa-game/           # 5 game templates (incl. 2.5D sprite-stack), Axum serve, Rust CDP, AgentEnv
│   ├── aa-video/          # Programmatic video studio (composition.json, __AA_VIDEO__, preview, CDP+ffmpeg render)
│   ├── aa-web/            # Anti-slop UI/UX gate, WCAG 2.2 luminance contrast (hex + rgb), bespoke templates
│   ├── aa-mcp/            # Native JSON-RPC 2.0 MCP server (38 tools, stdio + Streamable HTTP)
│   ├── aa-setup/          # 6-agent config detector, backup, MCP registration & 10 embedded skills
│   └── aa-cli/            # `aa` binary, HTML/MD health report, completions, SARIF 2.1.0, 24-check selftest & E2E tests
└── skills/                # Embedded agent skill markdowns (SKILL.md + 9 domain guides)
```

---

## License

MIT © [agnogad](https://github.com/agnogad)

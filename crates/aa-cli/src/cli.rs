use std::path::PathBuf;

use aa_core::Domain;
use aa_setup::AgentTarget;
use clap::{Parser, Subcommand, ValueEnum};

#[derive(Debug, Parser)]
#[command(
    name = "aa",
    version,
    about = "Unified deterministic Rust harness for lang, port, re, game, video, and web workflows."
)]
pub struct Cli {
    /// Emit machine-readable EvidenceReceipt JSON to stdout (shorthand for `--format json`).
    #[arg(long, global = true)]
    pub json: bool,

    /// Output format: human, json, or sarif (SARIF 2.1.0 for GitHub Code Scanning).
    #[arg(long, value_enum, global = true, default_value_t = OutputFormat::Human)]
    pub format: OutputFormat,

    /// Fail with exit code 3 if any optional check is degraded.
    #[arg(long, global = true)]
    pub strict: bool,

    /// Working directory override.
    #[arg(long, global = true)]
    pub cwd: Option<PathBuf>,

    /// Command timeout in seconds.
    #[arg(long, global = true, default_value_t = 120)]
    pub timeout: u64,

    /// Persist the EvidenceReceipt to `.aa/receipts/<tool>-latest.json`.
    #[arg(long, global = true)]
    pub save_receipt: bool,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Detect coding agents, register MCP server, and install embedded skills.
    Setup {
        #[arg(long, value_enum, default_value_t = CliAgent::All)]
        agent: CliAgent,
        #[arg(long)]
        dry_run: bool,
    },
    /// Inspect host toolchains and environment readiness across domains.
    Doctor {
        #[arg(long, value_enum, default_value_t = CliDomain::All)]
        domain: CliDomain,
    },
    /// Start the unified JSON-RPC 2.0 MCP server (stdio or HTTP).
    Mcp {
        #[arg(long, default_value = "stdio")]
        transport: String,
        #[arg(long, default_value_t = 8765)]
        port: u16,
    },
    /// Execute a declarative multi-domain TOML pipeline.
    Pipeline {
        #[command(subcommand)]
        action: PipelineCmd,
    },
    /// Run fault-injected selftest proving aa gates catch defects across all engines.
    Selftest,
    /// Inspect a saved EvidenceReceipt or diff two receipts to catch regressions (exits 2).
    Inspect {
        /// Path to a single receipt JSON file.
        file: Option<PathBuf>,
        /// Diff two receipt files (`--diff <base> <head>`), exiting 2 on regression.
        #[arg(long, num_args = 2, value_names = ["BASE", "HEAD"])]
        diff: Option<Vec<PathBuf>>,
    },
    /// Language harnesses (ohmyrust + ohmygo).
    #[cfg(feature = "lang")]
    Lang {
        #[arg(long, value_enum, global = true)]
        lang: Option<CliLang>,
        #[command(subcommand)]
        action: LangCmd,
    },
    /// Differential porting engine (any language -> any language).
    #[cfg(feature = "port")]
    Port {
        #[command(subcommand)]
        action: PortCmd,
    },
    /// Evidence-backed static reverse engineering (REA).
    #[cfg(feature = "re")]
    Re {
        #[command(subcommand)]
        action: ReCmd,
    },
    /// Playable browser game scaffolding and verification (Game-Anything + Sprite-Stacking).
    #[cfg(feature = "game")]
    Game {
        #[command(subcommand)]
        action: GameCmd,
    },
    /// Programmatic video composition, preview, and frame-driven rendering (Remotion + Hyperframes).
    #[cfg(feature = "video")]
    Video {
        #[command(subcommand)]
        action: VideoCmd,
    },
    /// Intentional web design scaffolding, WCAG 2.2 tokens, and anti-slop UI/UX auditing.
    #[cfg(feature = "web")]
    Web {
        #[command(subcommand)]
        action: WebCmd,
    },
    /// Performance profiling, hotspot scanning, and noise-gated A/B speedup verification (fast-anything).
    #[cfg(feature = "fast")]
    Fast {
        #[command(subcommand)]
        action: FastCmd,
    },
    /// Security & supply-chain engine: secret scanning, CycloneDX 1.5 SBOM, and license compliance.
    #[cfg(feature = "sec")]
    Sec {
        #[command(subcommand)]
        action: SecCmd,
    },
    /// Generate a unified multi-engine Engineering Health Report (self-contained HTML or Markdown).
    Report {
        #[arg(long, value_enum, default_value_t = CliReportFormat::Html)]
        report_format: CliReportFormat,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Manage deterministic local git hooks (`pre-commit` and `pre-push`).
    Hooks {
        #[command(subcommand)]
        action: HooksCmd,
    },
    /// Architecture engine: Mermaid dependency graph + cycle detection, complexity gate, and layer boundaries.
    #[cfg(feature = "arch")]
    Arch {
        #[command(subcommand)]
        action: ArchCmd,
    },
    /// Generate shell completion scripts for bash, zsh, fish, or powershell.
    Completions {
        #[arg(value_enum)]
        shell: clap_complete::Shell,
    },
}

#[derive(Debug, Subcommand)]
pub enum PipelineCmd {
    Run { file: PathBuf },
}

#[cfg(feature = "lang")]
#[derive(Debug, Subcommand)]
pub enum LangCmd {
    Doctor,
    Init {
        #[arg(long)]
        dry_run: bool,
    },
    New {
        #[arg(value_enum)]
        kind: CliProjectKind,
        name: String,
    },
    Audit {
        /// Optional target directory (defaults to `--cwd` or current directory).
        path: Option<PathBuf>,
    },
    /// List all static audit rules across 12 supported languages.
    Rules,
    /// Run safe auto-formatters/auto-fixes (dry-run by default; pass --apply to execute).
    Fix {
        #[arg(long)]
        apply: bool,
    },
    /// Audit lockfiles and dependencies (duplicate crates, openssl-sys, local Go replace, unpinned deps).
    Deps,
    /// Record a justified project-level audit rule waiver in `.aa/waivers.json`.
    Waive {
        rule: String,
        #[arg(long)]
        reason: String,
        #[arg(long)]
        file: Option<String>,
    },
    Clean {
        #[arg(long)]
        dry_run: bool,
    },
    Gate,
}

#[cfg(feature = "port")]
#[derive(Debug, Subcommand)]
pub enum PortCmd {
    /// List all 23+ built-in languages and detect available host runtimes/compilers.
    Langs,
    /// Register a reusable custom language plugin in `.aa/port/langs/<name>.toml`.
    InitLang {
        name: String,
        #[arg(long)]
        ext: String,
        #[arg(long, default_value = "main.src")]
        entry: String,
        #[arg(long)]
        run_cmd: String,
    },
    /// Rank porting candidates across any supported programming language.
    Analyze {
        path: PathBuf,
        #[arg(long)]
        from: Option<String>,
    },
    /// Scaffold a JSON-over-stdio bridge from ANY source language to ANY target language.
    Bridge {
        unit: String,
        #[arg(long)]
        from: Option<String>,
        #[arg(long)]
        to: String,
        #[arg(long)]
        source_cmd: Option<String>,
        #[arg(long)]
        target_cmd: Option<String>,
    },
    Record {
        unit: String,
        #[arg(long)]
        inputs: PathBuf,
        #[arg(long)]
        pin_clock: Option<String>,
        #[arg(long)]
        source_cmd: Option<String>,
    },
    Diff {
        unit: String,
    },
    Gate {
        unit: String,
        #[arg(long, default_value_t = 50)]
        fuzz: usize,
        #[arg(long)]
        accept_known_diffs: Option<String>,
    },
    Bench {
        unit: String,
        #[arg(long, default_value_t = 10)]
        iters: usize,
    },
    FrontDoor {
        #[arg(long, default_value = "127.0.0.1:8088")]
        listen: String,
        #[arg(long)]
        upstream: String,
        #[arg(long)]
        port: String,
        #[arg(long)]
        routes: PathBuf,
        #[arg(long)]
        shadow: bool,
    },
    Selftest,
}

#[cfg(feature = "re")]
#[derive(Debug, Subcommand)]
pub enum ReCmd {
    Inspect {
        target: PathBuf,
    },
    Strings {
        target: PathBuf,
        #[arg(long, default_value_t = 6)]
        min_len: usize,
        #[arg(long)]
        filter: Option<String>,
        #[arg(long, default_value_t = 50)]
        max: usize,
    },
    Asar {
        archive: PathBuf,
        #[arg(long)]
        extract: Option<PathBuf>,
        #[arg(long)]
        trace_ipc: bool,
    },
    Decompile {
        binary: PathBuf,
        #[arg(long)]
        symbol: String,
        #[arg(long, value_enum, default_value_t = CliDecompileProvider::Auto)]
        provider: CliDecompileProvider,
    },
    ExposeGate {
        path: PathBuf,
    },
    EnvBuild {
        har: PathBuf,
        #[arg(long, default_value_t = 8080)]
        port: u16,
        #[arg(long)]
        serve: bool,
    },
}

#[cfg(feature = "game")]
#[derive(Debug, Subcommand)]
pub enum GameCmd {
    New {
        name: String,
        #[arg(long)]
        topic: String,
        #[arg(long, value_enum, default_value_t = CliGameTemplate::Simulation)]
        template: CliGameTemplate,
        #[arg(long, value_enum, default_value_t = CliGameStyle::Minimal)]
        style: CliGameStyle,
    },
    Serve {
        dir: PathBuf,
        #[arg(long, default_value_t = 4173)]
        port: u16,
    },
    Verify {
        dir: PathBuf,
        #[arg(long)]
        details: bool,
        #[arg(long)]
        screenshots: Option<PathBuf>,
    },
    Env {
        dir: PathBuf,
    },
}

#[cfg(feature = "video")]
#[derive(Debug, Subcommand)]
pub enum VideoCmd {
    New {
        name: String,
        #[arg(long)]
        title: String,
        #[arg(long, value_enum, default_value_t = CliVideoTemplate::Promo)]
        template: CliVideoTemplate,
        #[arg(long, default_value_t = 1920)]
        width: u32,
        #[arg(long, default_value_t = 1080)]
        height: u32,
        #[arg(long, default_value_t = 30)]
        fps: u32,
        #[arg(long, default_value_t = 6)]
        duration: u32,
    },
    Preview {
        dir: PathBuf,
        #[arg(long, default_value_t = 4174)]
        port: u16,
    },
    Verify {
        dir: PathBuf,
    },
    Render {
        dir: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
}

#[cfg(feature = "web")]
#[derive(Debug, Subcommand)]
pub enum WebCmd {
    New {
        name: String,
        #[arg(long, value_enum, default_value_t = CliWebTemplate::Landing)]
        template: CliWebTemplate,
        #[arg(long, value_enum, default_value_t = CliWebPalette::Obsidian)]
        palette: CliWebPalette,
    },
    Audit {
        path: PathBuf,
    },
    Tokens {
        path: PathBuf,
    },
}

#[cfg(feature = "fast")]
#[derive(Debug, Subcommand)]
pub enum FastCmd {
    /// Profile a command baseline and scan workspace for loop/allocation hotspots.
    Scan {
        #[arg(long)]
        cmd: Option<String>,
        #[arg(long, default_value_t = 5)]
        runs: usize,
    },
    /// Noise-controlled interleaved A/B benchmark with BLAKE3 output parity check.
    Verify {
        #[arg(long)]
        baseline: String,
        #[arg(long)]
        candidate: String,
        #[arg(long, default_value_t = 7)]
        runs: usize,
    },
    /// Compare native in-language optimization vs porting hot paths with `aa port`.
    Plan {
        #[arg(long, value_enum, default_value_t = CliFastPlanMode::Auto)]
        mode: CliFastPlanMode,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum OutputFormat {
    Human,
    Json,
    Sarif,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliAgent {
    All,
    Claude,
    Codex,
    Cursor,
    Gemini,
    Opencode,
    Pi,
}

impl From<CliAgent> for AgentTarget {
    fn from(value: CliAgent) -> Self {
        match value {
            CliAgent::All => Self::All,
            CliAgent::Claude => Self::Claude,
            CliAgent::Codex => Self::Codex,
            CliAgent::Cursor => Self::Cursor,
            CliAgent::Gemini => Self::Gemini,
            CliAgent::Opencode => Self::Opencode,
            CliAgent::Pi => Self::Pi,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliDomain {
    All,
    Lang,
    Port,
    Re,
    Game,
}

impl From<CliDomain> for Domain {
    fn from(value: CliDomain) -> Self {
        match value {
            CliDomain::All => Self::All,
            CliDomain::Lang => Self::Lang,
            CliDomain::Port => Self::Port,
            CliDomain::Re => Self::Re,
            CliDomain::Game => Self::Game,
        }
    }
}

#[cfg(feature = "lang")]
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliLang {
    Rust,
    Go,
    Python,
    Typescript,
    Javascript,
    Cpp,
    Java,
    Kotlin,
    Csharp,
    Zig,
    Ruby,
    Php,
}

#[cfg(feature = "lang")]
impl From<CliLang> for aa_lang::Lang {
    fn from(value: CliLang) -> Self {
        match value {
            CliLang::Rust => Self::Rust,
            CliLang::Go => Self::Go,
            CliLang::Python => Self::Python,
            CliLang::Typescript => Self::TypeScript,
            CliLang::Javascript => Self::JavaScript,
            CliLang::Cpp => Self::Cpp,
            CliLang::Java => Self::Java,
            CliLang::Kotlin => Self::Kotlin,
            CliLang::Csharp => Self::CSharp,
            CliLang::Zig => Self::Zig,
            CliLang::Ruby => Self::Ruby,
            CliLang::Php => Self::Php,
        }
    }
}

#[cfg(feature = "fast")]
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliFastPlanMode {
    Auto,
    Native,
    Port,
}

#[cfg(feature = "fast")]
impl From<CliFastPlanMode> for aa_fast::PlanMode {
    fn from(value: CliFastPlanMode) -> Self {
        match value {
            CliFastPlanMode::Auto => Self::Auto,
            CliFastPlanMode::Native => Self::Native,
            CliFastPlanMode::Port => Self::Port,
        }
    }
}

#[cfg(feature = "lang")]
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliProjectKind {
    Cli,
    Lib,
    Service,
    Workspace,
}

#[cfg(feature = "lang")]
impl From<CliProjectKind> for aa_lang::ProjectKind {
    fn from(value: CliProjectKind) -> Self {
        match value {
            CliProjectKind::Cli => Self::Cli,
            CliProjectKind::Lib => Self::Lib,
            CliProjectKind::Service => Self::Service,
            CliProjectKind::Workspace => Self::Workspace,
        }
    }
}

#[cfg(feature = "re")]
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliDecompileProvider {
    Auto,
    Objdump,
    Rizin,
    Ghidra,
    Jadx,
}

#[cfg(feature = "re")]
impl From<CliDecompileProvider> for aa_re::DecompileProvider {
    fn from(value: CliDecompileProvider) -> Self {
        match value {
            CliDecompileProvider::Auto => Self::Auto,
            CliDecompileProvider::Objdump => Self::Objdump,
            CliDecompileProvider::Rizin => Self::Rizin,
            CliDecompileProvider::Ghidra => Self::Ghidra,
            CliDecompileProvider::Jadx => Self::Jadx,
        }
    }
}

#[cfg(feature = "game")]
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliGameTemplate {
    Simulation,
    Puzzle,
    Card,
    Strategy,
    SpriteStack,
}

#[cfg(feature = "game")]
impl From<CliGameTemplate> for aa_game::GameTemplate {
    fn from(value: CliGameTemplate) -> Self {
        match value {
            CliGameTemplate::Simulation => Self::Simulation,
            CliGameTemplate::Puzzle => Self::Puzzle,
            CliGameTemplate::Card => Self::Card,
            CliGameTemplate::Strategy => Self::Strategy,
            CliGameTemplate::SpriteStack => Self::SpriteStack,
        }
    }
}

#[cfg(feature = "game")]
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliGameStyle {
    Minimal,
    Comic,
    Pixel,
}

#[cfg(feature = "game")]
impl From<CliGameStyle> for aa_game::GameStyle {
    fn from(value: CliGameStyle) -> Self {
        match value {
            CliGameStyle::Minimal => Self::Minimal,
            CliGameStyle::Comic => Self::Comic,
            CliGameStyle::Pixel => Self::Pixel,
        }
    }
}

#[cfg(feature = "video")]
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliVideoTemplate {
    Promo,
    Explainer,
    Demo,
}

#[cfg(feature = "video")]
impl From<CliVideoTemplate> for aa_video::VideoTemplate {
    fn from(value: CliVideoTemplate) -> Self {
        match value {
            CliVideoTemplate::Promo => Self::Promo,
            CliVideoTemplate::Explainer => Self::Explainer,
            CliVideoTemplate::Demo => Self::Demo,
        }
    }
}

#[cfg(feature = "web")]
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliWebTemplate {
    Landing,
    Dashboard,
    Docs,
    App,
}

#[cfg(feature = "web")]
impl From<CliWebTemplate> for aa_web::WebTemplate {
    fn from(value: CliWebTemplate) -> Self {
        match value {
            CliWebTemplate::Landing => Self::Landing,
            CliWebTemplate::Dashboard => Self::Dashboard,
            CliWebTemplate::Docs => Self::Docs,
            CliWebTemplate::App => Self::App,
        }
    }
}

#[cfg(feature = "sec")]
#[derive(Debug, Subcommand)]
pub enum SecCmd {
    /// Scan workspace for hardcoded secrets, tokens, private keys, and DB credentials.
    Scan { path: Option<PathBuf> },
    /// Generate a pure-Rust CycloneDX 1.5 JSON SBOM from Cargo.lock, go.mod, package.json, and requirements.txt.
    Sbom {
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Verify repository LICENSE presence and SPDX license allowlist compliance.
    License {
        #[arg(long)]
        allow: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum HooksCmd {
    /// Install managed git hooks (`pre-commit`, `pre-push`, or both).
    Install {
        #[arg(long, value_enum, default_value_t = CliHookScope::Both)]
        scope: CliHookScope,
        #[arg(long)]
        force: bool,
    },
    /// Show status of installed git hooks.
    Status,
    /// Remove only aa-managed git hooks.
    Uninstall,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliHookScope {
    PreCommit,
    PrePush,
    Both,
}

impl From<CliHookScope> for aa_core::HookScope {
    fn from(value: CliHookScope) -> Self {
        match value {
            CliHookScope::PreCommit => Self::PreCommit,
            CliHookScope::PrePush => Self::PrePush,
            CliHookScope::Both => Self::Both,
        }
    }
}

#[cfg(feature = "arch")]
#[derive(Debug, Subcommand)]
pub enum ArchCmd {
    /// Extract dependency graph, detect circular dependencies, and emit a Mermaid diagram.
    Graph {
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Enforce polyglot file LOC and brace-nesting complexity ceilings.
    Complexity {
        #[arg(long, default_value_t = 800)]
        max_loc: usize,
        #[arg(long, default_value_t = 10)]
        max_depth: usize,
    },
    /// Enforce architectural layer boundaries defined in `.aa/arch.toml`.
    Boundaries {
        #[arg(long)]
        config: Option<PathBuf>,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliReportFormat {
    Html,
    Md,
}

#[cfg(feature = "web")]
#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliWebPalette {
    Editorial,
    Obsidian,
    Brutalist,
    Warm,
}

#[cfg(feature = "web")]
impl From<CliWebPalette> for aa_web::WebPalette {
    fn from(value: CliWebPalette) -> Self {
        match value {
            CliWebPalette::Editorial => Self::Editorial,
            CliWebPalette::Obsidian => Self::Obsidian,
            CliWebPalette::Brutalist => Self::Brutalist,
            CliWebPalette::Warm => Self::Warm,
        }
    }
}

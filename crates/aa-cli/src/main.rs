mod dispatch;
mod selftest;

use std::io;
use std::path::PathBuf;
use std::process::ExitCode as ProcessExitCode;
use std::time::Instant;

use aa_core::{CheckResult, CheckStatus, Domain, EvidenceReceipt, Strictness};
use aa_setup::{AgentTarget, SetupMode};
use clap::{Parser, Subcommand, ValueEnum};

#[derive(Debug, Parser)]
#[command(
    name = "aa",
    version,
    about = "Unified deterministic Rust harness for lang, port, re, and game workflows."
)]
struct Cli {
    /// Emit machine-readable EvidenceReceipt JSON to stdout.
    #[arg(long, global = true)]
    json: bool,

    /// Fail with exit code 3 if any optional check is degraded.
    #[arg(long, global = true)]
    strict: bool,

    /// Working directory override.
    #[arg(long, global = true)]
    cwd: Option<PathBuf>,

    /// Command timeout in seconds.
    #[arg(long, global = true, default_value_t = 120)]
    timeout: u64,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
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
    /// Language harnesses (ohmyrust + ohmygo).
    #[cfg(feature = "lang")]
    Lang {
        #[arg(long, value_enum, global = true)]
        lang: Option<CliLang>,
        #[command(subcommand)]
        action: LangCmd,
    },
    /// Differential porting engine (rust-anything + go-anything).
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
}

#[derive(Debug, Subcommand)]
enum PipelineCmd {
    Run { file: PathBuf },
}

#[cfg(feature = "lang")]
#[derive(Debug, Subcommand)]
enum LangCmd {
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
    Audit,
    Clean {
        #[arg(long)]
        dry_run: bool,
    },
    Gate,
}

#[cfg(feature = "port")]
#[derive(Debug, Subcommand)]
enum PortCmd {
    /// List all 22+ built-in languages and detect available host runtimes/compilers.
    Langs,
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
enum ReCmd {
    Inspect {
        target: PathBuf,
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
enum GameCmd {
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
enum VideoCmd {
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
enum WebCmd {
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

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliAgent {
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
enum CliDomain {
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
enum CliLang {
    Rust,
    Go,
}

#[cfg(feature = "lang")]
impl From<CliLang> for aa_lang::Lang {
    fn from(value: CliLang) -> Self {
        match value {
            CliLang::Rust => Self::Rust,
            CliLang::Go => Self::Go,
        }
    }
}

#[cfg(feature = "lang")]
#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliProjectKind {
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
enum CliDecompileProvider {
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
enum CliGameTemplate {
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

#[cfg(feature = "video")]
#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliVideoTemplate {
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
enum CliWebTemplate {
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

#[cfg(feature = "web")]
#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliWebPalette {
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

#[cfg(feature = "game")]
#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliGameStyle {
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

fn print_human(receipt: &EvidenceReceipt) {
    println!(
        "[{}] status={:?} exit_code={} duration={}ms",
        receipt.tool, receipt.status, receipt.exit_code, receipt.duration_ms
    );
    for check in &receipt.checks {
        let tag = match check.status {
            CheckStatus::Pass => "PASS",
            CheckStatus::Fail => "FAIL",
            CheckStatus::Degraded => "DEGRADED",
        };
        match &check.reason {
            Some(reason) => println!("  [{tag}] {}: {reason}", check.name),
            None => println!("  [{tag}] {}", check.name),
        }
        for finding in &check.findings {
            println!("    - {finding}");
        }
    }
    if !receipt.limitations.is_empty() {
        println!("Limitations:");
        for lim in &receipt.limitations {
            println!("  * {lim}");
        }
    }
}

fn main() -> ProcessExitCode {
    let cli = Cli::parse();
    let cwd = cli
        .cwd
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let strictness = if cli.strict {
        Strictness::Strict
    } else {
        Strictness::Normal
    };

    let receipt = match cli.command {
        Commands::Setup { agent, dry_run } => {
            let mode = if dry_run {
                SetupMode::DryRun
            } else {
                SetupMode::Apply
            };
            aa_setup::run_setup(agent.into(), mode)
        }
        Commands::Doctor { domain } => dispatch::run_global_doctor(&cwd, domain.into(), strictness),
        Commands::Mcp { transport, port } => match transport.as_str() {
            "stdio" => {
                let stdin = io::stdin();
                let stdout = io::stdout();
                let res = aa_mcp::run_stdio_server(stdin.lock(), stdout.lock(), |name, args| {
                    dispatch::dispatch_mcp_tool(name, args, &cwd, cli.timeout)
                });
                return match res {
                    Ok(()) => ProcessExitCode::SUCCESS,
                    Err(err) => {
                        eprintln!("mcp server error: {err}");
                        ProcessExitCode::from(1)
                    }
                };
            }
            "http" => {
                let base_cwd = cwd;
                let timeout = cli.timeout;
                return match dispatch::run_async(aa_mcp::run_http_server(
                    port,
                    move |name, args| dispatch::dispatch_mcp_tool(name, args, &base_cwd, timeout),
                )) {
                    Ok(Ok(())) => ProcessExitCode::SUCCESS,
                    Ok(Err(e)) | Err(e) => {
                        eprintln!("mcp http error: {e}");
                        ProcessExitCode::from(1)
                    }
                };
            }
            other => {
                eprintln!("unsupported --transport `{other}`; use `stdio` or `http`");
                return ProcessExitCode::from(2);
            }
        },
        Commands::Pipeline {
            action: PipelineCmd::Run { file },
        } => dispatch::run_pipeline(&cwd, &file, strictness, cli.timeout),
        Commands::Selftest => selftest::run_selftest(strictness),
        #[cfg(feature = "lang")]
        Commands::Lang { lang, action } => {
            let resolved_lang = lang.map(Into::into);
            match action {
                LangCmd::Doctor => aa_lang::doctor::run_doctor(&cwd, resolved_lang, strictness),
                LangCmd::Init { dry_run } => {
                    let mode = if dry_run {
                        aa_lang::ApplyMode::DryRun
                    } else {
                        aa_lang::ApplyMode::Apply
                    };
                    aa_lang::init::run_init(&cwd, resolved_lang, mode)
                }
                LangCmd::New { kind, name } => {
                    let target_lang = resolved_lang.unwrap_or(aa_lang::Lang::Rust);
                    aa_lang::init::run_new(&cwd, kind.into(), &name, target_lang)
                }
                LangCmd::Audit => aa_lang::audit::run_audit(&cwd, resolved_lang, strictness),
                LangCmd::Clean { dry_run } => {
                    let mode = if dry_run {
                        aa_lang::ApplyMode::DryRun
                    } else {
                        aa_lang::ApplyMode::Apply
                    };
                    aa_lang::clean::run_clean(&cwd, resolved_lang, mode)
                }
                LangCmd::Gate => {
                    aa_lang::gate::run_gate(&cwd, resolved_lang, strictness, cli.timeout)
                }
            }
        }
        #[cfg(feature = "port")]
        Commands::Port { action } => match action {
            PortCmd::Langs => aa_port::bridge::run_list_langs(strictness),
            PortCmd::Analyze { path, from } => {
                aa_port::analyze::run_analyze(&path, from.as_deref(), strictness)
            }
            PortCmd::Bridge {
                unit,
                from,
                to,
                source_cmd,
                target_cmd,
            } => aa_port::bridge::run_bridge(
                &cwd,
                &unit,
                from.as_deref(),
                &to,
                source_cmd.as_deref(),
                target_cmd.as_deref(),
            ),
            PortCmd::Record {
                unit,
                inputs,
                pin_clock,
                source_cmd,
            } => aa_port::record_gate::run_record(
                &cwd,
                &unit,
                &inputs,
                pin_clock.as_deref(),
                source_cmd.as_deref(),
                cli.timeout,
            ),
            PortCmd::Diff { unit } => aa_port::record_gate::run_diff(&cwd, &unit, cli.timeout),
            PortCmd::Gate {
                unit,
                fuzz,
                accept_known_diffs,
            } => aa_port::record_gate::run_gate(
                &cwd,
                &unit,
                fuzz,
                accept_known_diffs.as_deref(),
                strictness,
                cli.timeout,
            ),
            PortCmd::Bench { unit, iters } => {
                aa_port::record_gate::run_bench(&cwd, &unit, iters, cli.timeout)
            }
            PortCmd::FrontDoor {
                listen,
                upstream,
                port,
                routes,
                shadow,
            } => {
                let cfg = match aa_port::front_door::load_routes_config(&routes) {
                    Ok(c) => c,
                    Err(err) => {
                        eprintln!("{err}");
                        return ProcessExitCode::from(2);
                    }
                };
                let mode = if shadow {
                    aa_port::ShadowMode::Enabled
                } else {
                    aa_port::ShadowMode::Disabled
                };
                return match dispatch::run_async(aa_port::front_door::serve_front_door(
                    &listen, upstream, port, cfg, mode,
                )) {
                    Ok(Ok(())) => ProcessExitCode::SUCCESS,
                    Ok(Err(e)) | Err(e) => {
                        eprintln!("{e}");
                        ProcessExitCode::from(1)
                    }
                };
            }
            PortCmd::Selftest => aa_port::record_gate::run_port_selftest(strictness),
        },
        #[cfg(feature = "re")]
        Commands::Re { action } => match action {
            ReCmd::Inspect { target } => aa_re::run_inspect(&target, strictness),
            ReCmd::Asar {
                archive,
                extract,
                trace_ipc,
            } => {
                let ext_mode = match extract.as_deref() {
                    Some(dir) => aa_re::AsarExtractMode::ExtractTo(dir),
                    None => aa_re::AsarExtractMode::None,
                };
                let ipc_mode = if trace_ipc {
                    aa_re::IpcTraceMode::Enabled
                } else {
                    aa_re::IpcTraceMode::Disabled
                };
                aa_re::run_asar(&archive, ext_mode, ipc_mode, strictness)
            }
            ReCmd::Decompile {
                binary,
                symbol,
                provider,
            } => aa_re::run_decompile(&binary, &symbol, provider.into(), strictness, cli.timeout),
            ReCmd::ExposeGate { path } => aa_re::run_expose_gate(&path, strictness),
            ReCmd::EnvBuild { har, port, serve } => {
                if serve {
                    return match dispatch::run_async(aa_re::serve_har_mock(&har, port)) {
                        Ok(Ok(())) => ProcessExitCode::SUCCESS,
                        Ok(Err(e)) | Err(e) => {
                            eprintln!("{e}");
                            ProcessExitCode::from(1)
                        }
                    };
                }
                aa_re::run_env_build(&har, strictness)
            }
        },
        #[cfg(feature = "game")]
        Commands::Game { action } => match action {
            GameCmd::New {
                name,
                topic,
                template,
                style,
            } => aa_game::run_new(&cwd, &name, &topic, template.into(), style.into()),
            GameCmd::Serve { dir, port } => {
                return match dispatch::run_async(aa_game::serve_game(&dir, port)) {
                    Ok(Ok(())) => ProcessExitCode::SUCCESS,
                    Ok(Err(e)) | Err(e) => {
                        eprintln!("{e}");
                        ProcessExitCode::from(1)
                    }
                };
            }
            GameCmd::Verify {
                dir,
                details,
                screenshots,
            } => {
                let detail_mode = if details {
                    aa_game::DetailMode::Detailed
                } else {
                    aa_game::DetailMode::Summary
                };
                match dispatch::run_async(aa_game::run_verify(
                    &dir,
                    detail_mode,
                    screenshots.as_deref(),
                    strictness,
                    cli.timeout,
                )) {
                    Ok(r) => r,
                    Err(e) => EvidenceReceipt::finalize(
                        "aa.game.verify",
                        Instant::now(),
                        None,
                        vec![CheckResult::fail("runtime", e, Vec::new())],
                        Vec::new(),
                        Vec::new(),
                        strictness,
                    ),
                }
            }
            GameCmd::Env { dir } => {
                let stdin = io::stdin();
                let stdout = io::stdout();
                return match aa_game::run_env_stdio(&dir, stdin.lock(), stdout.lock()) {
                    Ok(()) => ProcessExitCode::SUCCESS,
                    Err(err) => {
                        eprintln!("{err}");
                        ProcessExitCode::from(1)
                    }
                };
            }
        },
        #[cfg(feature = "video")]
        Commands::Video { action } => match action {
            VideoCmd::New {
                name,
                title,
                template,
                width,
                height,
                fps,
                duration,
            } => {
                let cfg = aa_video::VideoConfig {
                    title,
                    template: template.into(),
                    width,
                    height,
                    fps,
                    duration_secs: duration,
                };
                aa_video::run_new(&cwd, &name, &cfg)
            }
            VideoCmd::Preview { dir, port } => {
                return match dispatch::run_async(aa_video::preview_video(&dir, port)) {
                    Ok(Ok(())) => ProcessExitCode::SUCCESS,
                    Ok(Err(e)) | Err(e) => {
                        eprintln!("{e}");
                        ProcessExitCode::from(1)
                    }
                };
            }
            VideoCmd::Verify { dir } => aa_video::run_verify(&dir, strictness),
            VideoCmd::Render { dir, out } => aa_video::run_render(&dir, &out, strictness),
        },
        #[cfg(feature = "web")]
        Commands::Web { action } => match action {
            WebCmd::New {
                name,
                template,
                palette,
            } => aa_web::run_new(&cwd, &name, template.into(), palette.into()),
            WebCmd::Audit { path } => aa_web::run_audit(&path, strictness),
            WebCmd::Tokens { path } => aa_web::run_tokens(&path, strictness),
        },
    };

    if cli.json {
        match receipt.to_json_pretty() {
            Ok(json_out) => println!("{json_out}"),
            Err(err) => {
                eprintln!("failed to serialize receipt: {err}");
                return ProcessExitCode::from(1);
            }
        }
    } else {
        print_human(&receipt);
    }

    ProcessExitCode::from(receipt.exit_code)
}

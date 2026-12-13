mod cli;
mod dispatch;
mod report;
mod selftest;

use std::io;
use std::path::PathBuf;
use std::process::ExitCode as ProcessExitCode;
use std::time::Instant;

use aa_core::{CheckResult, CheckStatus, EvidenceReceipt, Strictness};
use aa_setup::SetupMode;
use clap::Parser;

#[cfg(feature = "arch")]
use crate::cli::ArchCmd;
#[cfg(feature = "fast")]
use crate::cli::FastCmd;
#[cfg(feature = "game")]
use crate::cli::GameCmd;
#[cfg(feature = "lang")]
use crate::cli::LangCmd;
#[cfg(feature = "port")]
use crate::cli::PortCmd;
#[cfg(feature = "re")]
use crate::cli::ReCmd;
#[cfg(feature = "sec")]
use crate::cli::SecCmd;
#[cfg(feature = "video")]
use crate::cli::VideoCmd;
#[cfg(feature = "web")]
use crate::cli::WebCmd;
use crate::cli::{Cli, CliReportFormat, Commands, HooksCmd, OutputFormat, PipelineCmd};

fn print_human(receipt: &EvidenceReceipt) -> io::Result<()> {
    use std::io::Write;
    let mut out = io::stdout().lock();
    writeln!(
        out,
        "[{}] status={:?} exit_code={} duration={}ms",
        receipt.tool, receipt.status, receipt.exit_code, receipt.duration_ms
    )?;
    for check in &receipt.checks {
        let tag = match check.status {
            CheckStatus::Pass => "PASS",
            CheckStatus::Fail => "FAIL",
            CheckStatus::Degraded => "DEGRADED",
        };
        match &check.reason {
            Some(reason) => writeln!(out, "  [{tag}] {}: {reason}", check.name)?,
            None => writeln!(out, "  [{tag}] {}", check.name)?,
        }
        for finding in &check.findings {
            writeln!(out, "    - {finding}")?;
        }
    }
    if !receipt.limitations.is_empty() {
        writeln!(out, "Limitations:")?;
        for lim in &receipt.limitations {
            writeln!(out, "  * {lim}")?;
        }
    }
    Ok(())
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
        Commands::Inspect { file, diff } => {
            if let Some(pair) = diff
                && pair.len() == 2
            {
                aa_core::diff_receipts(&pair[0], &pair[1])
            } else if let Some(path) = file {
                match aa_core::load_receipt(&path) {
                    Ok(r) => r,
                    Err(err) => EvidenceReceipt::finalize(
                        "aa.inspect",
                        Instant::now(),
                        None,
                        vec![CheckResult::fail(
                            "load_receipt",
                            err.to_string(),
                            Vec::new(),
                        )],
                        Vec::new(),
                        Vec::new(),
                        strictness,
                    )
                    .with_env_conflict(),
                }
            } else {
                EvidenceReceipt::finalize(
                    "aa.inspect",
                    Instant::now(),
                    None,
                    vec![CheckResult::fail(
                        "inspect_args",
                        "pass <receipt.json> or --diff <base.json> <head.json>",
                        Vec::new(),
                    )],
                    Vec::new(),
                    Vec::new(),
                    strictness,
                )
                .with_env_conflict()
            }
        }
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
                LangCmd::Audit { path } => {
                    let target = path.as_deref().unwrap_or(cwd.as_path());
                    aa_lang::audit::run_audit(target, resolved_lang, strictness)
                }
                LangCmd::Rules => aa_lang::fix::run_list_rules(resolved_lang),
                LangCmd::Fix { apply } => {
                    let mode = if apply {
                        aa_lang::ApplyMode::Apply
                    } else {
                        aa_lang::ApplyMode::DryRun
                    };
                    aa_lang::fix::run_fix(&cwd, resolved_lang, mode, strictness, cli.timeout)
                }
                LangCmd::Deps => aa_lang::deps::run_deps(&cwd, resolved_lang, strictness),
                LangCmd::Waive { rule, reason, file } => {
                    aa_lang::waive::run_waive(&cwd, &rule, &reason, file.as_deref())
                }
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
            PortCmd::InitLang {
                name,
                ext,
                entry,
                run_cmd,
            } => aa_port::bridge::run_init_lang(&cwd, &name, &ext, &entry, &run_cmd),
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
            ReCmd::Strings {
                target,
                min_len,
                filter,
                max,
            } => aa_re::run_strings(&target, min_len, filter.as_deref(), max, strictness),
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
            VideoCmd::Render { dir, out } => {
                match dispatch::run_async(aa_video::run_render(&dir, &out, strictness, cli.timeout))
                {
                    Ok(r) => r,
                    Err(e) => EvidenceReceipt::finalize(
                        "aa.video.render",
                        Instant::now(),
                        None,
                        vec![CheckResult::fail("runtime", e, Vec::new())],
                        Vec::new(),
                        Vec::new(),
                        strictness,
                    ),
                }
            }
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
        #[cfg(feature = "fast")]
        Commands::Fast { action } => match action {
            FastCmd::Scan { cmd, runs } => {
                aa_fast::run_scan(&cwd, cmd.as_deref(), runs, strictness, cli.timeout)
            }
            FastCmd::Verify {
                baseline,
                candidate,
                runs,
            } => aa_fast::run_verify(&cwd, &baseline, &candidate, runs, strictness, cli.timeout),
            FastCmd::Plan { mode } => aa_fast::run_plan(&cwd, mode.into(), strictness),
        },
        #[cfg(feature = "sec")]
        Commands::Sec { action } => match action {
            SecCmd::Scan { path } => {
                let target = path.as_deref().unwrap_or(cwd.as_path());
                aa_sec::scan::run_scan(target, strictness)
            }
            SecCmd::Sbom { out } => aa_sec::sbom::run_sbom(&cwd, out.as_deref(), strictness),
            SecCmd::License { allow } => {
                aa_sec::license::run_license(&cwd, allow.as_deref(), strictness)
            }
        },
        Commands::Report { report_format, out } => {
            let fmt = match report_format {
                CliReportFormat::Html => report::ReportFormat::Html,
                CliReportFormat::Md => report::ReportFormat::Markdown,
            };
            report::run_report(&cwd, fmt, out.as_deref(), strictness)
        }
        Commands::Hooks { action } => match action {
            HooksCmd::Install { scope, force } => {
                let overwrite = if force {
                    aa_core::HookOverwrite::Force
                } else {
                    aa_core::HookOverwrite::KeepExisting
                };
                aa_core::install_hooks(&cwd, scope.into(), overwrite, strictness)
            }
            HooksCmd::Status => aa_core::status_hooks(&cwd, strictness),
            HooksCmd::Uninstall => aa_core::uninstall_hooks(&cwd, strictness),
        },
        #[cfg(feature = "arch")]
        Commands::Arch { action } => match action {
            ArchCmd::Graph { out } => aa_arch::graph::run_graph(&cwd, out.as_deref(), strictness),
            ArchCmd::Complexity { max_loc, max_depth } => aa_arch::complexity::run_complexity(
                &cwd,
                aa_arch::complexity::ComplexityThresholds {
                    max_file_loc: max_loc,
                    max_nesting_depth: max_depth,
                },
                strictness,
            ),
            ArchCmd::Boundaries { config } => {
                aa_arch::boundaries::run_boundaries(&cwd, config.as_deref(), strictness)
            }
        },
        Commands::Completions { shell } => {
            use clap::CommandFactory;
            let mut cmd = Cli::command();
            clap_complete::generate(shell, &mut cmd, "aa", &mut io::stdout());
            return ProcessExitCode::SUCCESS;
        }
    };

    if cli.save_receipt
        && let Err(err) = aa_core::save_receipt(&cwd, &receipt)
    {
        eprintln!("warning: failed to save receipt: {err}");
    }

    let out_fmt = if cli.json {
        OutputFormat::Json
    } else {
        cli.format
    };

    match out_fmt {
        OutputFormat::Json => {
            use std::io::Write;
            match receipt.to_json_pretty() {
                Ok(json_out) => {
                    if let Err(err) = writeln!(io::stdout().lock(), "{json_out}")
                        && err.kind() != io::ErrorKind::BrokenPipe
                    {
                        eprintln!("failed to write stdout: {err}");
                        return ProcessExitCode::from(1);
                    }
                }
                Err(err) => {
                    eprintln!("failed to serialize receipt: {err}");
                    return ProcessExitCode::from(1);
                }
            }
        }
        OutputFormat::Sarif => {
            use std::io::Write;
            match receipt.to_sarif_json() {
                Ok(sarif_out) => {
                    if let Err(err) = writeln!(io::stdout().lock(), "{sarif_out}")
                        && err.kind() != io::ErrorKind::BrokenPipe
                    {
                        eprintln!("failed to write stdout: {err}");
                        return ProcessExitCode::from(1);
                    }
                }
                Err(err) => {
                    eprintln!("failed to serialize SARIF: {err}");
                    return ProcessExitCode::from(1);
                }
            }
        }
        OutputFormat::Human => {
            if let Err(err) = print_human(&receipt)
                && err.kind() != io::ErrorKind::BrokenPipe
            {
                eprintln!("failed to write stdout: {err}");
                return ProcessExitCode::from(1);
            }
        }
    }

    ProcessExitCode::from(receipt.exit_code)
}

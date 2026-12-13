use std::path::{Path, PathBuf};
use std::time::Instant;

use aa_core::{
    CheckResult, CheckStatus, Domain, EvidenceReceipt, Strictness, TargetInfo, doctor_providers,
    parse_pipeline_file,
};
use aa_setup::{AgentTarget, SetupMode};
use serde_json::Value;

use crate::selftest;

pub fn run_async<F: std::future::Future>(fut: F) -> Result<F::Output, String> {
    let rt = tokio::runtime::Runtime::new().map_err(|e| format!("tokio runtime error: {e}"))?;
    Ok(rt.block_on(fut))
}

#[must_use]
pub fn run_global_doctor(cwd: &Path, domain: Domain, strictness: Strictness) -> EvidenceReceipt {
    let started = Instant::now();
    let providers = doctor_providers(domain, cwd);
    let mut checks = Vec::new();
    let mut env_conflict = false;

    #[cfg(feature = "lang")]
    if matches!(domain, Domain::All | Domain::Lang) {
        let wrappers = aa_lang::wrapper::detect_rustc_wrappers(cwd);
        if wrappers.conflict {
            env_conflict = true;
            let findings = wrappers
                .entries
                .iter()
                .map(|e| format!("{} => {}", e.source, e.value))
                .collect();
            checks.push(CheckResult::fail(
                "rustc_wrapper_conflict",
                "conflicting RUSTC_WRAPPER settings",
                findings,
            ));
        } else {
            checks.push(CheckResult::pass("rustc_wrapper_conflict"));
        }
    }

    for info in providers {
        if info.installed {
            checks.push(CheckResult::pass(format!("provider_{}", info.name)));
        } else {
            checks.push(CheckResult::degraded(
                format!("provider_{}", info.name),
                format!("{} not installed on PATH", info.name),
            ));
        }
    }

    let receipt = EvidenceReceipt::finalize(
        "aa.doctor",
        started,
        Some(TargetInfo {
            path: cwd.display().to_string(),
            target_lang: None,
            content_blake3: None,
        }),
        checks,
        Vec::new(),
        Vec::new(),
        strictness,
    );
    if env_conflict {
        receipt.with_env_conflict()
    } else {
        receipt
    }
}

#[must_use]
pub fn run_pipeline(
    cwd: &Path,
    file: &Path,
    strictness: Strictness,
    timeout_secs: u64,
) -> EvidenceReceipt {
    let started = Instant::now();
    let spec = match parse_pipeline_file(file) {
        Ok(s) => s,
        Err(err) => {
            return EvidenceReceipt::finalize(
                "aa.pipeline.run",
                started,
                Some(TargetInfo {
                    path: file.display().to_string(),
                    target_lang: None,
                    content_blake3: None,
                }),
                vec![CheckResult::fail(
                    "parse_pipeline",
                    err.to_string(),
                    Vec::new(),
                )],
                Vec::new(),
                Vec::new(),
                strictness,
            )
            .with_env_conflict();
        }
    };

    let mut checks = Vec::new();
    for step in &spec.steps {
        let step_receipt = match step.command.as_str() {
            "doctor" => run_global_doctor(cwd, Domain::All, strictness),
            #[cfg(feature = "lang")]
            "lang.gate" => {
                let lang = step
                    .args
                    .get("lang")
                    .and_then(|v| v.as_str())
                    .and_then(aa_lang::Lang::from_name);
                let step_strict = if step.args.get("strict").and_then(|v| v.as_bool()) == Some(true)
                {
                    Strictness::Strict
                } else {
                    strictness
                };
                aa_lang::gate::run_gate(cwd, lang, step_strict, timeout_secs)
            }
            #[cfg(feature = "lang")]
            "lang.audit" => aa_lang::audit::run_audit(cwd, None, strictness),
            #[cfg(feature = "port")]
            "port.analyze" => {
                let target = step
                    .args
                    .get("path")
                    .and_then(|v| v.as_str())
                    .map_or_else(|| cwd.to_path_buf(), |s| cwd.join(s));
                let from = step.args.get("from").and_then(|v| v.as_str());
                aa_port::analyze::run_analyze(&target, from, strictness)
            }
            #[cfg(feature = "port")]
            "port.record" => {
                let unit = step
                    .args
                    .get("unit")
                    .and_then(|v| v.as_str())
                    .unwrap_or("default");
                let inputs = step
                    .args
                    .get("inputs")
                    .and_then(|v| v.as_str())
                    .map_or_else(|| cwd.join("cases.jsonl"), |s| cwd.join(s));
                let pin_clock = step.args.get("pin_clock").and_then(|v| v.as_str());
                aa_port::record_gate::run_record(cwd, unit, &inputs, pin_clock, None, timeout_secs)
            }
            #[cfg(feature = "port")]
            "port.gate" => {
                let unit = step
                    .args
                    .get("unit")
                    .and_then(|v| v.as_str())
                    .unwrap_or("default");
                let fuzz = step
                    .args
                    .get("fuzz")
                    .and_then(|v| v.as_integer())
                    .and_then(|n| usize::try_from(n).ok())
                    .unwrap_or(50);
                aa_port::record_gate::run_gate(cwd, unit, fuzz, None, strictness, timeout_secs)
            }
            #[cfg(feature = "re")]
            "re.inspect" => {
                let target = step
                    .args
                    .get("target")
                    .and_then(|v| v.as_str())
                    .map_or_else(|| cwd.to_path_buf(), |s| cwd.join(s));
                aa_re::run_inspect(&target, strictness)
            }
            #[cfg(feature = "re")]
            "re.expose-gate" => {
                let target = step
                    .args
                    .get("path")
                    .and_then(|v| v.as_str())
                    .map_or_else(|| cwd.to_path_buf(), |s| cwd.join(s));
                aa_re::run_expose_gate(&target, strictness)
            }
            #[cfg(feature = "game")]
            "game.verify" => {
                let dir = step
                    .args
                    .get("dir")
                    .and_then(|v| v.as_str())
                    .map_or_else(|| cwd.to_path_buf(), |s| cwd.join(s));
                run_async(aa_game::run_verify(
                    &dir,
                    aa_game::DetailMode::Detailed,
                    None,
                    strictness,
                    timeout_secs,
                ))
                .unwrap_or_else(|e| {
                    EvidenceReceipt::finalize(
                        "aa.game.verify",
                        Instant::now(),
                        None,
                        vec![CheckResult::fail("runtime", e, Vec::new())],
                        Vec::new(),
                        Vec::new(),
                        strictness,
                    )
                })
            }
            #[cfg(feature = "video")]
            "video.verify" => {
                let dir = step
                    .args
                    .get("dir")
                    .and_then(|v| v.as_str())
                    .map_or_else(|| cwd.to_path_buf(), |s| cwd.join(s));
                aa_video::run_verify(&dir, strictness)
            }
            #[cfg(feature = "web")]
            "web.audit" => {
                let target = step
                    .args
                    .get("path")
                    .and_then(|v| v.as_str())
                    .map_or_else(|| cwd.to_path_buf(), |s| cwd.join(s));
                aa_web::run_audit(&target, strictness)
            }
            #[cfg(feature = "web")]
            "web.tokens" => {
                let target = step
                    .args
                    .get("path")
                    .and_then(|v| v.as_str())
                    .map_or_else(|| cwd.to_path_buf(), |s| cwd.join(s));
                aa_web::run_tokens(&target, strictness)
            }
            other => EvidenceReceipt::finalize(
                format!("aa.pipeline.{}", step.id),
                Instant::now(),
                None,
                vec![CheckResult::degraded(
                    step.id.clone(),
                    format!("unsupported pipeline step command `{other}`"),
                )],
                Vec::new(),
                Vec::new(),
                strictness,
            ),
        };

        if step_receipt.exit_code == 0 {
            checks.push(CheckResult::pass(format!("step_{}", step.id)));
        } else if step_receipt.status == CheckStatus::Degraded {
            checks.push(CheckResult::degraded(
                format!("step_{}", step.id),
                format!("step `{}` degraded", step.command),
            ));
        } else {
            checks.push(CheckResult::fail(
                format!("step_{}", step.id),
                format!(
                    "step `{}` failed with exit_code {}",
                    step.command, step_receipt.exit_code
                ),
                step_receipt.limitations,
            ));
            break;
        }
    }

    EvidenceReceipt::finalize(
        "aa.pipeline.run",
        started,
        Some(TargetInfo {
            path: file.display().to_string(),
            target_lang: None,
            content_blake3: None,
        }),
        checks,
        Vec::new(),
        Vec::new(),
        strictness,
    )
}

pub fn dispatch_mcp_tool(
    name: &str,
    args: &Value,
    default_cwd: &Path,
    timeout_secs: u64,
) -> Result<EvidenceReceipt, String> {
    let cwd = args
        .get("cwd")
        .and_then(Value::as_str)
        .map_or_else(|| default_cwd.to_path_buf(), PathBuf::from);
    let strictness = if args.get("strict").and_then(Value::as_bool) == Some(true) {
        Strictness::Strict
    } else {
        Strictness::Normal
    };

    match name {
        "aa_doctor" => {
            let domain = match args.get("domain").and_then(Value::as_str) {
                Some("lang") => Domain::Lang,
                Some("port") => Domain::Port,
                Some("re") => Domain::Re,
                Some("game") => Domain::Game,
                _ => Domain::All,
            };
            Ok(run_global_doctor(&cwd, domain, strictness))
        }
        #[cfg(feature = "lang")]
        "aa_lang_doctor" => Ok(aa_lang::doctor::run_doctor(
            &cwd,
            parse_lang_arg(args),
            strictness,
        )),
        #[cfg(feature = "lang")]
        "aa_lang_init" => {
            let mode = if args.get("dry_run").and_then(Value::as_bool) == Some(true) {
                aa_lang::ApplyMode::DryRun
            } else {
                aa_lang::ApplyMode::Apply
            };
            Ok(aa_lang::init::run_init(&cwd, parse_lang_arg(args), mode))
        }
        #[cfg(feature = "lang")]
        "aa_lang_audit" => Ok(aa_lang::audit::run_audit(
            &cwd,
            parse_lang_arg(args),
            strictness,
        )),
        #[cfg(feature = "lang")]
        "aa_lang_rules" => Ok(aa_lang::fix::run_list_rules(parse_lang_arg(args))),
        #[cfg(feature = "lang")]
        "aa_lang_fix" => {
            let mode = if args.get("apply").and_then(Value::as_bool) == Some(true) {
                aa_lang::ApplyMode::Apply
            } else {
                aa_lang::ApplyMode::DryRun
            };
            Ok(aa_lang::fix::run_fix(
                &cwd,
                parse_lang_arg(args),
                mode,
                strictness,
                timeout_secs,
            ))
        }
        #[cfg(feature = "lang")]
        "aa_lang_deps" => Ok(aa_lang::deps::run_deps(
            &cwd,
            parse_lang_arg(args),
            strictness,
        )),
        #[cfg(feature = "lang")]
        "aa_lang_waive" => {
            let rule = args
                .get("rule")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `rule`".to_owned())?;
            let reason = args
                .get("reason")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `reason`".to_owned())?;
            let file = args.get("file").and_then(Value::as_str);
            Ok(aa_lang::waive::run_waive(&cwd, rule, reason, file))
        }
        #[cfg(feature = "lang")]
        "aa_lang_clean" => {
            let mode = if args.get("dry_run").and_then(Value::as_bool) == Some(true) {
                aa_lang::ApplyMode::DryRun
            } else {
                aa_lang::ApplyMode::Apply
            };
            Ok(aa_lang::clean::run_clean(&cwd, parse_lang_arg(args), mode))
        }
        #[cfg(feature = "lang")]
        "aa_lang_gate" => Ok(aa_lang::gate::run_gate(
            &cwd,
            parse_lang_arg(args),
            strictness,
            timeout_secs,
        )),
        #[cfg(feature = "port")]
        "aa_port_langs" => Ok(aa_port::bridge::run_list_langs(strictness)),
        #[cfg(feature = "port")]
        "aa_port_analyze" => {
            let p = args
                .get("path")
                .and_then(Value::as_str)
                .map_or_else(|| cwd.clone(), PathBuf::from);
            let from = args.get("from").and_then(Value::as_str);
            Ok(aa_port::analyze::run_analyze(&p, from, strictness))
        }
        #[cfg(feature = "port")]
        "aa_port_bridge" => {
            let unit = args
                .get("unit")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `unit`".to_owned())?;
            let to = args
                .get("to")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `to`".to_owned())?;
            let from = args.get("from").and_then(Value::as_str);
            let source_cmd = args.get("source_cmd").and_then(Value::as_str);
            let target_cmd = args.get("target_cmd").and_then(Value::as_str);
            Ok(aa_port::bridge::run_bridge(
                &cwd, unit, from, to, source_cmd, target_cmd,
            ))
        }
        #[cfg(feature = "port")]
        "aa_port_diff" => {
            let unit = args
                .get("unit")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `unit`".to_owned())?;
            Ok(aa_port::record_gate::run_diff(&cwd, unit, timeout_secs))
        }
        #[cfg(feature = "port")]
        "aa_port_gate" => {
            let unit = args
                .get("unit")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `unit`".to_owned())?;
            let fuzz = args
                .get("fuzz")
                .and_then(Value::as_u64)
                .and_then(|n| usize::try_from(n).ok())
                .unwrap_or(50);
            Ok(aa_port::record_gate::run_gate(
                &cwd,
                unit,
                fuzz,
                None,
                strictness,
                timeout_secs,
            ))
        }
        #[cfg(feature = "re")]
        "aa_re_inspect" => {
            let target = args
                .get("target")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `target`".to_owned())?;
            Ok(aa_re::run_inspect(Path::new(target), strictness))
        }
        #[cfg(feature = "re")]
        "aa_re_strings" => {
            let target = args
                .get("target")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `target`".to_owned())?;
            let min_len = args
                .get("min_len")
                .and_then(Value::as_u64)
                .and_then(|n| usize::try_from(n).ok())
                .unwrap_or(6);
            let filter = args.get("filter").and_then(Value::as_str);
            Ok(aa_re::run_strings(
                Path::new(target),
                min_len,
                filter,
                50,
                strictness,
            ))
        }
        #[cfg(feature = "re")]
        "aa_re_asar" => {
            let archive = args
                .get("archive")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `archive`".to_owned())?;
            let trace = if args.get("trace_ipc").and_then(Value::as_bool) == Some(true) {
                aa_re::IpcTraceMode::Enabled
            } else {
                aa_re::IpcTraceMode::Disabled
            };
            Ok(aa_re::run_asar(
                Path::new(archive),
                aa_re::AsarExtractMode::None,
                trace,
                strictness,
            ))
        }
        #[cfg(feature = "re")]
        "aa_re_expose_gate" => {
            let p = args
                .get("path")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `path`".to_owned())?;
            Ok(aa_re::run_expose_gate(Path::new(p), strictness))
        }
        #[cfg(feature = "game")]
        "aa_game_verify" => {
            let dir = args
                .get("dir")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `dir`".to_owned())?;
            run_async(aa_game::run_verify(
                Path::new(dir),
                aa_game::DetailMode::Detailed,
                None,
                strictness,
                timeout_secs,
            ))
        }
        #[cfg(feature = "video")]
        "aa_video_verify" => {
            let dir = args
                .get("dir")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `dir`".to_owned())?;
            Ok(aa_video::run_verify(Path::new(dir), strictness))
        }
        #[cfg(feature = "web")]
        "aa_web_audit" => {
            let p = args
                .get("path")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `path`".to_owned())?;
            Ok(aa_web::run_audit(Path::new(p), strictness))
        }
        #[cfg(feature = "web")]
        "aa_web_tokens" => {
            let p = args
                .get("path")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `path`".to_owned())?;
            Ok(aa_web::run_tokens(Path::new(p), strictness))
        }
        #[cfg(feature = "web")]
        "aa_web_new" => {
            let name = args
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `name`".to_owned())?;
            let template = match args.get("template").and_then(Value::as_str) {
                Some("dashboard") => aa_web::WebTemplate::Dashboard,
                Some("docs") => aa_web::WebTemplate::Docs,
                Some("app") => aa_web::WebTemplate::App,
                _ => aa_web::WebTemplate::Landing,
            };
            let palette = match args.get("palette").and_then(Value::as_str) {
                Some("editorial") => aa_web::WebPalette::Editorial,
                Some("brutalist") => aa_web::WebPalette::Brutalist,
                Some("warm") => aa_web::WebPalette::Warm,
                _ => aa_web::WebPalette::Obsidian,
            };
            Ok(aa_web::run_new(&cwd, name, template, palette))
        }
        "aa_setup" => {
            let agent = match args.get("agent").and_then(Value::as_str) {
                Some("claude") => AgentTarget::Claude,
                Some("codex") => AgentTarget::Codex,
                Some("cursor") => AgentTarget::Cursor,
                Some("gemini") => AgentTarget::Gemini,
                Some("opencode") => AgentTarget::Opencode,
                Some("pi") => AgentTarget::Pi,
                _ => AgentTarget::All,
            };
            let mode = if args.get("dry_run").and_then(Value::as_bool) == Some(true) {
                SetupMode::DryRun
            } else {
                SetupMode::Apply
            };
            Ok(aa_setup::run_setup(agent, mode))
        }
        "aa_inspect_diff" => {
            let base = args
                .get("base")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `base`".to_owned())?;
            let head = args
                .get("head")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `head`".to_owned())?;
            Ok(aa_core::diff_receipts(Path::new(base), Path::new(head)))
        }
        #[cfg(feature = "fast")]
        "aa_fast_scan" => {
            let cmd = args.get("cmd").and_then(Value::as_str);
            let runs = args
                .get("runs")
                .and_then(Value::as_u64)
                .and_then(|n| usize::try_from(n).ok())
                .unwrap_or(5);
            Ok(aa_fast::run_scan(&cwd, cmd, runs, strictness, timeout_secs))
        }
        #[cfg(feature = "fast")]
        "aa_fast_verify" => {
            let baseline = args
                .get("baseline")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `baseline`".to_owned())?;
            let candidate = args
                .get("candidate")
                .and_then(Value::as_str)
                .ok_or_else(|| "missing required argument `candidate`".to_owned())?;
            let runs = args
                .get("runs")
                .and_then(Value::as_u64)
                .and_then(|n| usize::try_from(n).ok())
                .unwrap_or(7);
            Ok(aa_fast::run_verify(
                &cwd,
                baseline,
                candidate,
                runs,
                strictness,
                timeout_secs,
            ))
        }
        #[cfg(feature = "fast")]
        "aa_fast_plan" => {
            let mode = match args.get("mode").and_then(Value::as_str) {
                Some("native") => aa_fast::PlanMode::Native,
                Some("port") => aa_fast::PlanMode::Port,
                _ => aa_fast::PlanMode::Auto,
            };
            Ok(aa_fast::run_plan(&cwd, mode, strictness))
        }
        #[cfg(feature = "sec")]
        "aa_sec_scan" => {
            let target = args
                .get("path")
                .and_then(Value::as_str)
                .map_or_else(|| cwd.clone(), PathBuf::from);
            Ok(aa_sec::scan::run_scan(&target, strictness))
        }
        #[cfg(feature = "sec")]
        "aa_sec_sbom" => {
            let out = args.get("out").and_then(Value::as_str).map(PathBuf::from);
            Ok(aa_sec::sbom::run_sbom(&cwd, out.as_deref(), strictness))
        }
        #[cfg(feature = "sec")]
        "aa_sec_license" => {
            let allow = args.get("allow").and_then(Value::as_str);
            Ok(aa_sec::license::run_license(&cwd, allow, strictness))
        }
        "aa_report" => {
            let fmt = match args.get("format").and_then(Value::as_str) {
                Some("md" | "markdown") => crate::report::ReportFormat::Markdown,
                _ => crate::report::ReportFormat::Html,
            };
            let out = args.get("out").and_then(Value::as_str).map(PathBuf::from);
            Ok(crate::report::run_report(
                &cwd,
                fmt,
                out.as_deref(),
                strictness,
            ))
        }
        "aa_hooks_status" => Ok(aa_core::status_hooks(&cwd, strictness)),
        #[cfg(feature = "arch")]
        "aa_arch_graph" => {
            let out = args.get("out").and_then(Value::as_str).map(PathBuf::from);
            Ok(aa_arch::graph::run_graph(&cwd, out.as_deref(), strictness))
        }
        #[cfg(feature = "arch")]
        "aa_arch_complexity" => {
            let max_file_loc = args
                .get("max_loc")
                .and_then(Value::as_u64)
                .and_then(|n| usize::try_from(n).ok())
                .unwrap_or(800);
            let max_nesting_depth = args
                .get("max_depth")
                .and_then(Value::as_u64)
                .and_then(|n| usize::try_from(n).ok())
                .unwrap_or(10);
            Ok(aa_arch::complexity::run_complexity(
                &cwd,
                aa_arch::complexity::ComplexityThresholds {
                    max_file_loc,
                    max_nesting_depth,
                },
                strictness,
            ))
        }
        #[cfg(feature = "arch")]
        "aa_arch_boundaries" => {
            let cfg = args
                .get("config")
                .and_then(Value::as_str)
                .map(PathBuf::from);
            Ok(aa_arch::boundaries::run_boundaries(
                &cwd,
                cfg.as_deref(),
                strictness,
            ))
        }
        "aa_selftest" => Ok(selftest::run_selftest(strictness)),
        other => Err(format!("unknown tool: {other}")),
    }
}

#[cfg(feature = "lang")]
fn parse_lang_arg(args: &Value) -> Option<aa_lang::Lang> {
    args.get("lang")
        .and_then(Value::as_str)
        .and_then(aa_lang::Lang::from_name)
}

use std::path::Path;
use std::time::{Duration, Instant};

use aa_core::{
    CheckResult, EvidenceItem, EvidenceReceipt, SandboxConfig, Strictness, TargetInfo,
    run_sandboxed, which_binary,
};

use crate::audit::run_audit;
use crate::{ApplyMode, Lang, detect_lang};

#[derive(Debug, Clone, Copy)]
pub struct RuleDoc {
    pub lang: Lang,
    pub id: &'static str,
    pub description: &'static str,
}

pub const ALL_RULES: &[RuleDoc] = &[
    RuleDoc {
        lang: Lang::Rust,
        id: "PROD_UNWRAP",
        description: "Avoid .unwrap() in production Rust code",
    },
    RuleDoc {
        lang: Lang::Rust,
        id: "PROD_EXPECT",
        description: "Avoid .expect() in production Rust code",
    },
    RuleDoc {
        lang: Lang::Rust,
        id: "DBG_MACRO",
        description: "Remove dbg!() debug macro",
    },
    RuleDoc {
        lang: Lang::Rust,
        id: "ALLOW_WITHOUT_REASON",
        description: "Add reason = \"...\" to #[allow(...)]",
    },
    RuleDoc {
        lang: Lang::Rust,
        id: "UNDOCUMENTED_UNSAFE",
        description: "Add // SAFETY: comment above unsafe block",
    },
    RuleDoc {
        lang: Lang::Go,
        id: "GO_BLANK_ERR",
        description: "Avoid discarding errors with `_ = ...` without explanation",
    },
    RuleDoc {
        lang: Lang::Go,
        id: "GO_PANIC",
        description: "Avoid panic() in production Go code",
    },
    RuleDoc {
        lang: Lang::Python,
        id: "PY_BARE_EXCEPT",
        description: "Catch explicit exception types instead of bare except:",
    },
    RuleDoc {
        lang: Lang::Python,
        id: "PY_MUTABLE_DEFAULT",
        description: "Avoid mutable [] or {} default arguments",
    },
    RuleDoc {
        lang: Lang::Python,
        id: "PY_EXEC_EVAL",
        description: "Avoid dynamic eval()/exec() in production Python",
    },
    RuleDoc {
        lang: Lang::TypeScript,
        id: "TS_ANY_ESCAPE",
        description: "Avoid `any` type escape; prefer `unknown` or explicit type",
    },
    RuleDoc {
        lang: Lang::TypeScript,
        id: "TS_IGNORE_BAN",
        description: "Use @ts-expect-error with reason instead of @ts-ignore",
    },
    RuleDoc {
        lang: Lang::TypeScript,
        id: "JS_EVAL_BAN",
        description: "Avoid eval() / new Function()",
    },
    RuleDoc {
        lang: Lang::JavaScript,
        id: "JS_EVAL_BAN",
        description: "Avoid eval() / new Function()",
    },
    RuleDoc {
        lang: Lang::Cpp,
        id: "CPP_UNSAFE_CSTR",
        description: "Avoid gets/strcpy/strcat/sprintf",
    },
    RuleDoc {
        lang: Lang::Cpp,
        id: "CPP_RAW_SYSTEM",
        description: "Avoid system() shell execution",
    },
    RuleDoc {
        lang: Lang::Java,
        id: "JAVA_PRINT_STACKTRACE",
        description: "Use structured logger instead of printStackTrace()",
    },
    RuleDoc {
        lang: Lang::Java,
        id: "JAVA_EMPTY_CATCH",
        description: "Do not swallow exceptions in empty catch blocks",
    },
    RuleDoc {
        lang: Lang::Kotlin,
        id: "KT_DOUBLE_BANG",
        description: "Avoid `!!` non-null assertions in production Kotlin",
    },
    RuleDoc {
        lang: Lang::Kotlin,
        id: "KT_EMPTY_CATCH",
        description: "Do not swallow exceptions in empty catch blocks",
    },
    RuleDoc {
        lang: Lang::CSharp,
        id: "CS_SYNC_OVER_ASYNC",
        description: "Avoid .Result / .Wait() sync-over-async deadlocks",
    },
    RuleDoc {
        lang: Lang::CSharp,
        id: "CS_EMPTY_CATCH",
        description: "Do not swallow exceptions in empty catch blocks",
    },
    RuleDoc {
        lang: Lang::Zig,
        id: "ZIG_CATCH_UNREACHABLE",
        description: "Propagate errors with `try` instead of `catch unreachable`",
    },
    RuleDoc {
        lang: Lang::Ruby,
        id: "RB_BARE_RESCUE",
        description: "Specify explicit exception classes in rescue",
    },
    RuleDoc {
        lang: Lang::Ruby,
        id: "RB_EVAL_BAN",
        description: "Avoid eval() in production Ruby",
    },
    RuleDoc {
        lang: Lang::Php,
        id: "PHP_EVAL_BAN",
        description: "Avoid eval() in production PHP",
    },
    RuleDoc {
        lang: Lang::Php,
        id: "PHP_DEBUG_DUMP",
        description: "Remove var_dump()/dd() debug calls",
    },
];

/// List all static audit rules (optionally filtered by language).
#[must_use]
pub fn run_list_rules(explicit_lang: Option<Lang>) -> EvidenceReceipt {
    let started = Instant::now();
    let evidence: Vec<EvidenceItem> = ALL_RULES
        .iter()
        .filter(|r| explicit_lang.is_none_or(|l| l == r.lang))
        .map(|r| EvidenceItem {
            kind: "audit_rule".to_owned(),
            artifact: format!("{}:{}", r.lang.as_str(), r.id),
            blake3: None,
            summary: Some(r.description.to_owned()),
        })
        .collect();

    EvidenceReceipt::finalize(
        "aa.lang.rules",
        started,
        None,
        vec![CheckResult::pass("list_audit_rules")],
        evidence,
        Vec::new(),
        Strictness::Normal,
    )
}

/// Apply safe auto-formatting and auto-fixes for the detected language, then re-audit.
#[must_use]
pub fn run_fix(
    cwd: &Path,
    explicit_lang: Option<Lang>,
    mode: ApplyMode,
    strictness: Strictness,
    timeout_secs: u64,
) -> EvidenceReceipt {
    let started = Instant::now();
    let Some(lang) = explicit_lang.or_else(|| detect_lang(cwd)) else {
        return EvidenceReceipt::finalize(
            "aa.lang.fix",
            started,
            None,
            vec![CheckResult::fail(
                "detect_language",
                "could not detect project language; pass --lang <lang>",
                Vec::new(),
            )],
            Vec::new(),
            Vec::new(),
            strictness,
        );
    };

    let fix_cmds: Vec<(&str, Vec<&str>)> = match lang {
        Lang::Rust => vec![("cargo", vec!["fmt", "--all"])],
        Lang::Go => vec![("gofmt", vec!["-w", "."])],
        Lang::Python => vec![
            ("ruff", vec!["format", "."]),
            ("ruff", vec!["check", "--fix", "."]),
        ],
        Lang::TypeScript | Lang::JavaScript => vec![("biome", vec!["check", "--write", "."])],
        Lang::Zig => vec![("zig", vec!["fmt", "."])],
        Lang::CSharp => vec![("dotnet", vec!["format"])],
        Lang::Ruby => vec![("rubocop", vec!["-A"])],
        Lang::Cpp | Lang::Java | Lang::Kotlin | Lang::Php => Vec::new(),
    };

    let mut checks = Vec::new();
    let mut evidence = Vec::new();
    let mut cfg = SandboxConfig::new(cwd.to_path_buf());
    cfg.timeout = Duration::from_secs(timeout_secs);

    for (prog, args) in &fix_cmds {
        let label = format!("fix_{prog}_{}", args.first().copied().unwrap_or("run"));
        match mode {
            ApplyMode::DryRun => {
                evidence.push(EvidenceItem {
                    kind: "planned_fix".to_owned(),
                    artifact: format!("{prog} {}", args.join(" ")),
                    blake3: None,
                    summary: Some("pass --apply to execute".to_owned()),
                });
                checks.push(CheckResult::pass(label));
            }
            ApplyMode::Apply => {
                if which_binary(prog).is_none() {
                    checks.push(CheckResult::degraded(
                        label,
                        format!("{prog} not installed on PATH"),
                    ));
                    continue;
                }
                match run_sandboxed(prog, args, &cfg) {
                    Ok(out) if out.exit_code == 0 => checks.push(CheckResult::pass(label)),
                    Ok(out) => checks.push(CheckResult::fail(
                        label,
                        format!("{prog} exited {}", out.exit_code),
                        out.stderr.lines().take(10).map(str::to_owned).collect(),
                    )),
                    Err(err) => checks.push(CheckResult::fail(label, err.to_string(), Vec::new())),
                }
            }
        }
    }

    if fix_cmds.is_empty() {
        checks.push(CheckResult::degraded(
            "lang_auto_fix",
            format!(
                "no built-in auto-formatter configured for {}",
                lang.as_str()
            ),
        ));
    }

    if mode == ApplyMode::Apply {
        let post_audit = run_audit(cwd, Some(lang), strictness);
        checks.extend(post_audit.checks);
    }

    EvidenceReceipt::finalize(
        "aa.lang.fix",
        started,
        Some(TargetInfo {
            path: cwd.display().to_string(),
            target_lang: Some(lang.as_str().to_owned()),
            content_blake3: None,
        }),
        checks,
        evidence,
        Vec::new(),
        strictness,
    )
}

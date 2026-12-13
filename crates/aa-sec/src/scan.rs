use std::fs;
use std::path::Path;
use std::time::Instant;

use aa_core::{CheckResult, EvidenceItem, EvidenceReceipt, Strictness, TargetInfo};

const MAX_FILE_BYTES: u64 = 512 * 1024;
const SKIP_DIRS: &[&str] = &[
    ".git",
    ".aa",
    "target",
    "node_modules",
    "dist",
    "build",
    "vendor",
    ".venv",
    "venv",
    "__pycache__",
    "promo",
];
const SKIP_EXTS: &[&str] = &[
    "lock", "sum", "png", "jpg", "jpeg", "gif", "webp", "svg", "ico", "mp4", "webm", "mp3", "wav",
    "pdf", "zip", "tar", "gz", "wasm", "bin", "exe", "so", "dylib", "dll", "a", "o", "pyc",
];

#[derive(Debug, Clone, Copy)]
struct SecretRule {
    id: &'static str,
    prefix: &'static str,
    min_tail_len: usize,
    alnum_tail: bool,
    description: &'static str,
}

fn rules() -> &'static [SecretRule] {
    &[
        SecretRule {
            id: "SEC_AWS_ACCESS_KEY",
            prefix: concat!("AK", "IA"),
            min_tail_len: 16,
            alnum_tail: true,
            description: "AWS Access Key ID",
        },
        SecretRule {
            id: "SEC_GITHUB_PAT",
            prefix: concat!("gh", "p_"),
            min_tail_len: 20,
            alnum_tail: true,
            description: "GitHub Personal Access Token",
        },
        SecretRule {
            id: "SEC_GITHUB_FINE_PAT",
            prefix: concat!("github_", "pat_"),
            min_tail_len: 20,
            alnum_tail: true,
            description: "GitHub Fine-Grained PAT",
        },
        SecretRule {
            id: "SEC_STRIPE_LIVE",
            prefix: concat!("sk_", "live_"),
            min_tail_len: 16,
            alnum_tail: true,
            description: "Stripe Live Secret Key",
        },
        SecretRule {
            id: "SEC_SLACK_BOT",
            prefix: concat!("xo", "xb-"),
            min_tail_len: 16,
            alnum_tail: false,
            description: "Slack Bot Token",
        },
        SecretRule {
            id: "SEC_SLACK_USER",
            prefix: concat!("xo", "xp-"),
            min_tail_len: 16,
            alnum_tail: false,
            description: "Slack User Token",
        },
        SecretRule {
            id: "SEC_GOOGLE_API",
            prefix: concat!("AI", "za"),
            min_tail_len: 30,
            alnum_tail: false,
            description: "Google API Key",
        },
        SecretRule {
            id: "SEC_ANTHROPIC_KEY",
            prefix: concat!("sk-", "ant-"),
            min_tail_len: 20,
            alnum_tail: false,
            description: "Anthropic API Key",
        },
        SecretRule {
            id: "SEC_OPENAI_KEY",
            prefix: concat!("sk-", "proj-"),
            min_tail_len: 20,
            alnum_tail: false,
            description: "OpenAI Project API Key",
        },
        SecretRule {
            id: "SEC_PEM_PRIVATE_KEY",
            prefix: concat!("-----", "BEGIN ", "PRIVATE ", "KEY-----"),
            min_tail_len: 0,
            alnum_tail: false,
            description: "PEM Private Key",
        },
        SecretRule {
            id: "SEC_RSA_PRIVATE_KEY",
            prefix: concat!("-----", "BEGIN RSA ", "PRIVATE ", "KEY-----"),
            min_tail_len: 0,
            alnum_tail: false,
            description: "RSA Private Key",
        },
        SecretRule {
            id: "SEC_EC_PRIVATE_KEY",
            prefix: concat!("-----", "BEGIN EC ", "PRIVATE ", "KEY-----"),
            min_tail_len: 0,
            alnum_tail: false,
            description: "EC Private Key",
        },
        SecretRule {
            id: "SEC_OPENSSH_PRIVATE_KEY",
            prefix: concat!("-----", "BEGIN OPENSSH ", "PRIVATE ", "KEY-----"),
            min_tail_len: 0,
            alnum_tail: false,
            description: "OpenSSH Private Key",
        },
    ]
}

/// Pure-Rust repository secret and hardcoded credential scanner.
#[must_use]
pub fn run_scan(root: &Path, strictness: Strictness) -> EvidenceReceipt {
    let started = Instant::now();
    let mut findings = Vec::new();
    let mut scanned_files = 0usize;
    let mut waived_count = 0usize;

    scan_dir(
        root,
        root,
        &mut scanned_files,
        &mut waived_count,
        &mut findings,
    );

    let mut checks = Vec::new();
    if findings.is_empty() {
        checks.push(CheckResult::pass("secret_scan"));
    } else {
        checks.push(CheckResult::fail(
            "secret_scan",
            format!(
                "{} potential secret(s) detected across {} scanned file(s)",
                findings.len(),
                scanned_files
            ),
            findings,
        ));
    }

    let evidence = vec![EvidenceItem {
        kind: "sec_scan_summary".to_string(),
        artifact: root.display().to_string(),
        blake3: None,
        summary: Some(format!(
            "scanned_files={scanned_files}, waived={waived_count}, rules={}",
            rules().len() + 1
        )),
    }];

    EvidenceReceipt::finalize(
        "aa.sec.scan",
        started,
        Some(TargetInfo {
            path: root.display().to_string(),
            target_lang: None,
            content_blake3: None,
        }),
        checks,
        evidence,
        Vec::new(),
        strictness,
    )
}

fn scan_dir(
    root: &Path,
    dir: &Path,
    scanned_files: &mut usize,
    waived_count: &mut usize,
    findings: &mut Vec<String>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();

    for path in paths {
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if path.is_dir() {
            if !SKIP_DIRS.contains(&name) && !name.starts_with('.') {
                scan_dir(root, &path, scanned_files, waived_count, findings);
            }
            continue;
        }
        if !path.is_file() {
            continue;
        }
        if let Some(ext) = path.extension().and_then(|e| e.to_str())
            && SKIP_EXTS.contains(&ext.to_ascii_lowercase().as_str())
        {
            continue;
        }
        if let Ok(meta) = fs::metadata(&path)
            && meta.len() > MAX_FILE_BYTES
        {
            continue;
        }
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        // Skip binary files containing NUL bytes.
        if bytes.iter().take(512).any(|&b| b == 0) {
            continue;
        }
        let Ok(content) = String::from_utf8(bytes) else {
            continue;
        };
        *scanned_files += 1;
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .display()
            .to_string();
        scan_file_content(&rel, &content, waived_count, findings);
    }
}

fn scan_file_content(
    rel: &str,
    content: &str,
    waived_count: &mut usize,
    findings: &mut Vec<String>,
) {
    for (idx, line) in content.lines().enumerate() {
        if line.contains("aa:allow") || line.contains("ohmyrust:allow") {
            *waived_count += 1;
            continue;
        }
        let line_no = idx + 1;
        for rule in rules() {
            if matches_rule(line, rule) {
                findings.push(format!(
                    "{rel}:{line_no}: [{}] {} detected",
                    rule.id, rule.description
                ));
            }
        }
        if has_hardcoded_db_url(line) {
            findings.push(format!(
                "{rel}:{line_no}: [SEC_DB_CREDENTIALS] hardcoded database password in connection URI"
            ));
        }
        if has_high_entropy_secret_assignment(line) {
            findings.push(format!(
                "{rel}:{line_no}: [SEC_HIGH_ENTROPY_ASSIGNMENT] high-entropy literal assigned to secret-like identifier"
            ));
        }
    }
}

fn matches_rule(line: &str, rule: &SecretRule) -> bool {
    let Some(pos) = line.find(rule.prefix) else {
        return false;
    };
    if rule.min_tail_len == 0 {
        return true;
    }
    let tail = &line[pos + rule.prefix.len()..];
    let token_len = tail
        .chars()
        .take_while(|c| {
            if rule.alnum_tail {
                c.is_ascii_alphanumeric() || *c == '_'
            } else {
                c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')
            }
        })
        .count();
    token_len >= rule.min_tail_len
}

fn has_hardcoded_db_url(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    for scheme in [
        "postgres://",
        "postgresql://",
        "mysql://",
        "mongodb+srv://",
        "redis://:",
    ] {
        if let Some(pos) = lower.find(scheme) {
            let rest = &lower[pos + scheme.len()..];
            if let Some(at_pos) = rest.find('@') {
                let auth = &rest[..at_pos];
                if auth.contains(':')
                    && !auth.contains("${")
                    && !auth.contains("user:pass")
                    && !auth.contains("example")
                    && !auth.contains("localhost")
                    && auth.len() >= 6
                {
                    return true;
                }
            }
        }
    }
    false
}

fn has_high_entropy_secret_assignment(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.starts_with("//") || trimmed.starts_with('#') || trimmed.starts_with('*') {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    let sensitive_key = [
        "api_key",
        "apikey",
        "secret_key",
        "access_token",
        "auth_token",
        "private_key",
        "client_secret",
    ]
    .iter()
    .any(|k| lower.contains(k));
    if !sensitive_key {
        return false;
    }
    // Extract quoted value after `=` (or `:` for JSON/YAML when no `=` is present).
    let Some(sep_pos) = trimmed.find('=').or_else(|| trimmed.find(':')) else {
        return false;
    };
    let rhs = trimmed[sep_pos + 1..].trim();
    let val = rhs
        .strip_prefix('"')
        .and_then(|s| s.split('"').next())
        .or_else(|| rhs.strip_prefix('\'').and_then(|s| s.split('\'').next()));
    let Some(lit) = val else {
        return false;
    };
    if lit.len() < 20
        || lit.contains(' ')
        || lit.contains('/')
        || lit.contains("${")
        || lit.to_ascii_lowercase().contains("example")
        || lit.to_ascii_lowercase().contains("placeholder")
    {
        return false;
    }
    shannon_entropy(lit) >= 4.0
}

fn shannon_entropy(s: &str) -> f64 {
    if s.is_empty() {
        return 0.0;
    }
    let mut counts = [0u32; 256];
    let bytes = s.as_bytes();
    for &b in bytes {
        counts[usize::from(b)] += 1;
    }
    #[expect(
        clippy::cast_precision_loss,
        reason = "secret token lengths are small (<1 KiB) so f64 is exact"
    )]
    let len = bytes.len() as f64;
    let mut entropy = 0.0;
    for &c in &counts {
        if c > 0 {
            let p = f64::from(c) / len;
            entropy -= p * p.log2();
        }
    }
    entropy
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catches_high_entropy_secret_assignment() {
        let mut findings = Vec::new();
        let mut waived = 0;
        scan_file_content(
            "src/auth.rs",
            "const API_KEY: &str = \"x9K2mP7qR4vW8nZ1cB6fH3jL5tY0\";",
            &mut waived,
            &mut findings,
        );
        assert_eq!(findings.len(), 1);
        assert!(findings[0].contains("SEC_HIGH_ENTROPY_ASSIGNMENT"));
    }

    #[test]
    fn catches_fake_aws_key_and_respects_waiver() {
        let fake_key = format!("{}IOSFODNN7EXAMPLE99", concat!("AK", "IA"));
        let mut findings = Vec::new();
        let mut waived = 0;
        scan_file_content(
            "src/cfg.rs",
            &format!("let k = \"{fake_key}\";"),
            &mut waived,
            &mut findings,
        );
        assert_eq!(findings.len(), 1);
        assert!(findings[0].contains("SEC_AWS_ACCESS_KEY"));

        findings.clear();
        scan_file_content(
            "src/cfg.rs",
            &format!("let k = \"{fake_key}\"; // aa:allow SEC_AWS_ACCESS_KEY"),
            &mut waived,
            &mut findings,
        );
        assert!(findings.is_empty());
        assert_eq!(waived, 1);
    }
}

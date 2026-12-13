use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::error::CoreError;

/// Default combined stdout + stderr output cap: 4 MiB.
pub const DEFAULT_MAX_OUTPUT_BYTES: usize = 4 * 1024 * 1024;
pub const DEFAULT_TIMEOUT_SECS: u64 = 120;

#[derive(Debug, Clone)]
pub struct SandboxConfig {
    pub cwd: PathBuf,
    pub timeout: Duration,
    pub max_output_bytes: usize,
    pub env: Vec<(String, String)>,
}

impl SandboxConfig {
    #[must_use]
    pub fn new(cwd: PathBuf) -> Self {
        Self {
            cwd,
            timeout: Duration::from_secs(DEFAULT_TIMEOUT_SECS),
            max_output_bytes: DEFAULT_MAX_OUTPUT_BYTES,
            env: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct SandboxOutput {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub truncated: bool,
    pub duration_ms: u64,
}

fn read_bounded<R: Read>(
    mut reader: R,
    shared_used: &Arc<AtomicUsize>,
    cap: usize,
) -> (Vec<u8>, bool) {
    let mut out = Vec::new();
    let mut truncated = false;
    let mut chunk = [0_u8; 8192];

    while let Ok(n) = reader.read(&mut chunk) {
        if n == 0 {
            break;
        }
        let prev = shared_used.fetch_add(n, Ordering::Relaxed);
        if prev < cap {
            let take = n.min(cap - prev);
            out.extend_from_slice(&chunk[..take]);
            if take < n {
                truncated = true;
            }
        } else {
            truncated = true;
        }
    }
    (out, truncated)
}

/// Run an external command with bounded combined output (default 4 MiB) and wall-clock timeout.
pub fn run_sandboxed(
    program: &str,
    args: &[&str],
    config: &SandboxConfig,
) -> Result<SandboxOutput, CoreError> {
    let started = Instant::now();
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(&config.cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    for (k, v) in &config.env {
        cmd.env(k, v);
    }

    let mut child = cmd.spawn()?;
    let cap = config.max_output_bytes;
    let used = Arc::new(AtomicUsize::new(0));

    let stdout_handle = child.stdout.take().map(|stream| {
        let used_clone = Arc::clone(&used);
        thread::spawn(move || read_bounded(stream, &used_clone, cap))
    });
    let stderr_handle = child.stderr.take().map(|stream| {
        let used_clone = Arc::clone(&used);
        thread::spawn(move || read_bounded(stream, &used_clone, cap))
    });

    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() >= config.timeout {
            let _ = child.kill();
            let _ = child.wait();
            if let Some(handle) = stdout_handle {
                let _ = handle.join();
            }
            if let Some(handle) = stderr_handle {
                let _ = handle.join();
            }
            let timeout_ms = u64::try_from(config.timeout.as_millis()).unwrap_or(u64::MAX);
            return Err(CoreError::Timeout {
                program: program.to_owned(),
                timeout_ms,
            });
        }
        thread::sleep(Duration::from_millis(10));
    };

    let (stdout_bytes, stdout_trunc) = stdout_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let (stderr_bytes, stderr_trunc) = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let exit_code = status.code().unwrap_or(1);

    Ok(SandboxOutput {
        exit_code,
        stdout: String::from_utf8_lossy(&stdout_bytes).into_owned(),
        stderr: String::from_utf8_lossy(&stderr_bytes).into_owned(),
        truncated: stdout_trunc || stderr_trunc,
        duration_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sandbox_captures_stdout_and_exit_code() {
        let cfg = SandboxConfig::new(std::env::temp_dir());
        let out = run_sandboxed("sh", &["-c", "printf 'ok'"], &cfg).unwrap();
        assert_eq!(out.exit_code, 0);
        assert_eq!(out.stdout, "ok");
        assert!(!out.truncated);
    }

    #[test]
    fn sandbox_truncates_over_cap() {
        let mut cfg = SandboxConfig::new(std::env::temp_dir());
        cfg.max_output_bytes = 32;
        let out = run_sandboxed(
            "sh",
            &[
                "-c",
                "printf '01234567890123456789012345678901234567890123456789'",
            ],
            &cfg,
        )
        .unwrap();
        assert!(out.truncated);
        assert!(out.stdout.len() <= 32);
    }

    #[test]
    fn sandbox_enforces_timeout() {
        let mut cfg = SandboxConfig::new(std::env::temp_dir());
        cfg.timeout = Duration::from_millis(80);
        let err = run_sandboxed("sh", &["-c", "sleep 2"], &cfg).unwrap_err();
        assert!(matches!(err, CoreError::Timeout { .. }));
    }
}

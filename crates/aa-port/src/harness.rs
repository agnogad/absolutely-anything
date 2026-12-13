use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use aa_core::{CoreError, DEFAULT_MAX_OUTPUT_BYTES};
use serde_json::Value;

#[derive(Debug, Clone)]
pub struct UnitInvocation {
    pub output: Value,
    pub exit_code: i32,
    pub stderr: String,
    pub duration_ms: u64,
}

fn read_capped<R: Read>(mut reader: R, shared: &Arc<AtomicUsize>, cap: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut chunk = [0_u8; 4096];
    while let Ok(n) = reader.read(&mut chunk) {
        if n == 0 {
            break;
        }
        let prev = shared.fetch_add(n, Ordering::Relaxed);
        if prev < cap {
            let take = n.min(cap - prev);
            out.extend_from_slice(&chunk[..take]);
        }
    }
    out
}

/// Invoke a unit command via the JSON-over-stdio line protocol with bounded output and timeout.
pub fn invoke_unit_stdio(
    shell_cmd: &str,
    cwd: &Path,
    input: &Value,
    pin_clock: Option<&str>,
    timeout: Duration,
) -> Result<UnitInvocation, CoreError> {
    let started = Instant::now();
    let mut cmd = Command::new("sh");
    cmd.args(["-c", shell_cmd])
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    if let Some(clock) = pin_clock {
        cmd.env("AA_PIN_CLOCK", clock);
    }

    let mut child = cmd.spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        let mut line = serde_json::to_string(input)?;
        line.push('\n');
        stdin.write_all(line.as_bytes())?;
    }

    let used = Arc::new(AtomicUsize::new(0));
    let cap = DEFAULT_MAX_OUTPUT_BYTES;
    let out_handle = child.stdout.take().map(|s| {
        let u = Arc::clone(&used);
        thread::spawn(move || read_capped(s, &u, cap))
    });
    let err_handle = child.stderr.take().map(|s| {
        let u = Arc::clone(&used);
        thread::spawn(move || read_capped(s, &u, cap))
    });

    let status = loop {
        if let Some(st) = child.try_wait()? {
            break st;
        }
        if started.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            if let Some(h) = out_handle {
                let _ = h.join();
            }
            if let Some(h) = err_handle {
                let _ = h.join();
            }
            let timeout_ms = u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX);
            return Err(CoreError::Timeout {
                program: shell_cmd.to_owned(),
                timeout_ms,
            });
        }
        thread::sleep(Duration::from_millis(5));
    };

    let stdout_bytes = out_handle.and_then(|h| h.join().ok()).unwrap_or_default();
    let stderr_bytes = err_handle.and_then(|h| h.join().ok()).unwrap_or_default();
    let stdout_str = String::from_utf8_lossy(&stdout_bytes);
    let stderr = String::from_utf8_lossy(&stderr_bytes).into_owned();
    let first_line = stdout_str.lines().next().unwrap_or("").trim();

    let output = if first_line.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(first_line).unwrap_or_else(|_| Value::String(first_line.to_owned()))
    };

    let duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    Ok(UnitInvocation {
        output,
        exit_code: status.code().unwrap_or(1),
        stderr,
        duration_ms,
    })
}

/// Invoke a unit command once with a batch of JSONL inputs on stdin for low-overhead microsecond benchmarking.
pub fn invoke_unit_batch_stdio(
    shell_cmd: &str,
    cwd: &Path,
    inputs: &[Value],
    pin_clock: Option<&str>,
    timeout: Duration,
) -> Result<(usize, u128), CoreError> {
    let mut payload = String::new();
    for val in inputs {
        let line = serde_json::to_string(val)?;
        payload.push_str(&line);
        payload.push('\n');
    }

    let started = Instant::now();
    let mut cmd = Command::new("sh");
    cmd.args(["-c", shell_cmd])
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    if let Some(clock) = pin_clock {
        cmd.env("AA_PIN_CLOCK", clock);
    }

    let mut child = cmd.spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(payload.as_bytes())?;
    }

    let used = Arc::new(AtomicUsize::new(0));
    let cap = DEFAULT_MAX_OUTPUT_BYTES;
    let out_handle = child.stdout.take().map(|s| {
        let u = Arc::clone(&used);
        thread::spawn(move || read_capped(s, &u, cap))
    });
    let err_handle = child.stderr.take().map(|s| {
        let u = Arc::clone(&used);
        thread::spawn(move || read_capped(s, &u, cap))
    });

    loop {
        if child.try_wait()?.is_some() {
            break;
        }
        if started.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            if let Some(h) = out_handle {
                let _ = h.join();
            }
            if let Some(h) = err_handle {
                let _ = h.join();
            }
            let timeout_ms = u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX);
            return Err(CoreError::Timeout {
                program: shell_cmd.to_owned(),
                timeout_ms,
            });
        }
        thread::sleep(Duration::from_millis(1));
    }

    let elapsed_us = started.elapsed().as_micros();
    let stdout_bytes = out_handle.and_then(|h| h.join().ok()).unwrap_or_default();
    let _ = err_handle.and_then(|h| h.join().ok());
    let lines_out = String::from_utf8_lossy(&stdout_bytes)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .count();
    Ok((lines_out, elapsed_us))
}

use std::fs;
use std::io::{BufRead, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnvState {
    pub score: u64,
    pub steps: u64,
    pub win_score: u64,
    pub max_steps: u64,
    pub done: bool,
    pub won: bool,
}

impl EnvState {
    #[must_use]
    pub const fn new(win_score: u64, max_steps: u64) -> Self {
        Self {
            score: 0,
            steps: 0,
            win_score,
            max_steps,
            done: false,
            won: false,
        }
    }

    pub fn reset(&mut self) {
        self.score = 0;
        self.steps = 0;
        self.done = false;
        self.won = false;
    }

    pub fn step(&mut self, action: &str) {
        if action == "reset" {
            self.reset();
            return;
        }
        if !self.done {
            self.steps += 1;
            if action == "advance" {
                self.score += 1;
            }
            if self.score >= self.win_score {
                self.done = true;
                self.won = true;
            } else if self.steps >= self.max_steps {
                self.done = true;
                self.won = false;
            }
        }
    }
}

/// Expose a deterministic JSON-lines AgentEnv stepping interface (`reset`, `step`, `observe`) over stdio.
pub fn run_env_stdio<R: BufRead, W: Write>(
    dir: &Path,
    mut reader: R,
    mut writer: W,
) -> Result<(), String> {
    let rules_raw =
        fs::read_to_string(dir.join("rules.json")).map_err(|e| format!("read rules.json: {e}"))?;
    let rules: Value =
        serde_json::from_str(&rules_raw).map_err(|e| format!("parse rules.json: {e}"))?;
    let win_score = rules.get("win_score").and_then(Value::as_u64).unwrap_or(5);
    let max_steps = rules.get("max_steps").and_then(Value::as_u64).unwrap_or(20);

    let mut state = EnvState::new(win_score, max_steps);
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(req) = serde_json::from_str::<Value>(trimmed) else {
            let _ = writeln!(writer, "{{\"error\":\"invalid JSON\"}}");
            continue;
        };
        match req.get("cmd").and_then(Value::as_str).unwrap_or("observe") {
            "reset" => state.reset(),
            "step" => {
                let action = req.get("action").and_then(Value::as_str).unwrap_or("hold");
                state.step(action);
            }
            _ => {}
        }
        if let Ok(out) = serde_json::to_string(&state) {
            writeln!(writer, "{out}").map_err(|e| e.to_string())?;
            writer.flush().map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_state_reaches_win_and_resets() {
        let mut s = EnvState::new(3, 10);
        s.step("advance");
        s.step("advance");
        s.step("advance");
        assert!(s.done && s.won);
        s.reset();
        assert_eq!(s.score, 0);
        assert!(!s.done);
    }
}

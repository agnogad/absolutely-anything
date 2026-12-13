use std::collections::BTreeSet;

use aa_core::hash_bytes;
use serde_json::{Map, Number, Value};

use crate::KnownDiffEntry;

/// Deep structural JSON diff producing exact JSON-path mismatches.
pub fn deep_diff_json(expected: &Value, actual: &Value, path: &str, out: &mut Vec<String>) {
    if expected == actual {
        return;
    }

    match (expected, actual) {
        (Value::Object(exp_map), Value::Object(act_map)) => {
            let mut keys: BTreeSet<&str> = exp_map.keys().map(String::as_str).collect();
            keys.extend(act_map.keys().map(String::as_str));
            for key in keys {
                let child_path = format!("{path}.{key}");
                match (exp_map.get(key), act_map.get(key)) {
                    (Some(ev), Some(av)) => deep_diff_json(ev, av, &child_path, out),
                    (Some(ev), None) => {
                        out.push(format!("{child_path}: missing key (expected {ev})"));
                    }
                    (None, Some(av)) => {
                        out.push(format!("{child_path}: unexpected extra key ({av})"));
                    }
                    (None, None) => {}
                }
            }
        }
        (Value::Array(exp_arr), Value::Array(act_arr)) => {
            if exp_arr.len() != act_arr.len() {
                out.push(format!(
                    "{path}: array length mismatch (expected {}, actual {})",
                    exp_arr.len(),
                    act_arr.len()
                ));
            }
            for (idx, (ev, av)) in exp_arr.iter().zip(act_arr.iter()).enumerate() {
                let child_path = format!("{path}[{idx}]");
                deep_diff_json(ev, av, &child_path, out);
            }
        }
        _ => {
            out.push(format!("{path}: expected {expected}, actual {actual}"));
        }
    }
}

/// Compute the BLAKE3 lock hash for a `known-diffs.jsonl` payload.
#[must_use]
pub fn lock_known_diffs(jsonl: &str) -> String {
    hash_bytes(jsonl.as_bytes())
}

/// Parse `known-diffs.jsonl` into a set of reviewed case IDs.
pub fn parse_known_diffs(jsonl: &str) -> Result<BTreeSet<String>, String> {
    let mut allowed = BTreeSet::new();
    for (idx, line) in jsonl.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let entry: KnownDiffEntry = serde_json::from_str(trimmed)
            .map_err(|e| format!("known-diffs.jsonl:{}: {e}", idx + 1))?;
        allowed.insert(entry.case_id);
    }
    Ok(allowed)
}

/// Deterministically perturb seed JSON inputs to expose boundary and substring bugs.
#[must_use]
pub fn generate_perturbations(seeds: &[Value], count: usize) -> Vec<Value> {
    if seeds.is_empty() || count == 0 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let seed = &seeds[i % seeds.len()];
        let round = i / seeds.len();
        let mutated = mutate_value(seed, round);
        out.push(mutated);
    }
    out
}

fn mutate_value(val: &Value, step: usize) -> Value {
    match val {
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                let delta = match step % 9 {
                    0 => 0,
                    1 => -1,
                    2 => 1,
                    3 => i64::MAX,
                    4 => i64::MIN,
                    5 => i.saturating_sub(1),
                    6 => i.saturating_add(1),
                    7 => i.saturating_neg(),
                    _ => 100_000,
                };
                Value::Number(Number::from(delta))
            } else {
                val.clone()
            }
        }
        Value::String(s) => match step % 8 {
            0 => Value::String(String::new()),
            1 => Value::String("straße".to_owned()),
            2 => Value::String("   ".to_owned()),
            3 => Value::String(format!("prefix_{s}")),
            4 => Value::String(format!(" {s} ")),
            5 => Value::String(s.to_uppercase()),
            6 => Value::String("İSTANBUL".to_owned()),
            _ => Value::String(format!("{s}_suffix")),
        },
        Value::Bool(b) => Value::Bool(!b),
        Value::Array(arr) => {
            if step.is_multiple_of(4) {
                Value::Array(Vec::new())
            } else {
                Value::Array(arr.iter().map(|v| mutate_value(v, step + 1)).collect())
            }
        }
        Value::Object(map) => {
            if step % 11 == 10 {
                return Value::Object(Map::new());
            }
            let mut next = Map::new();
            for (idx, (k, v)) in map.iter().enumerate() {
                if (step + idx).is_multiple_of(2) {
                    next.insert(k.clone(), mutate_value(v, (step + idx) / 2));
                } else {
                    next.insert(k.clone(), v.clone());
                }
            }
            if step % 7 == 6 {
                next.insert("__aa_unknown_field".to_owned(), Value::Null);
            }
            Value::Object(next)
        }
        Value::Null => Value::Null,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn deep_diff_reports_exact_json_path() {
        let mut diffs = Vec::new();
        deep_diff_json(
            &json!({"user": {"score": 10}}),
            &json!({"user": {"score": 11}}),
            "$",
            &mut diffs,
        );
        assert_eq!(diffs, vec!["$.user.score: expected 10, actual 11"]);
    }

    #[test]
    fn perturbations_generate_boundary_cases() {
        let seeds = vec![json!({"text": "vip", "n": 10})];
        let mutated = generate_perturbations(&seeds, 16);
        assert_eq!(mutated.len(), 16);
        assert!(mutated.iter().any(|v| v["text"] == "straße"));
        assert!(mutated.iter().any(|v| v["n"] == i64::MAX));
    }
}

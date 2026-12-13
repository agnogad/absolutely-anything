use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::time::Instant;

use aa_core::{CheckResult, EvidenceItem, EvidenceReceipt, Strictness, TargetInfo, hash_bytes};

const SKIP_DIRS: &[&str] = &[
    ".git",
    ".aa",
    "target",
    "node_modules",
    "dist",
    "build",
    "vendor",
    ".venv",
    "__pycache__",
    "promo",
];

/// Extract workspace/module dependency graph, detect circular dependencies, and emit a Mermaid diagram.
#[must_use]
pub fn run_graph(root: &Path, out_path: Option<&Path>, strictness: Strictness) -> EvidenceReceipt {
    let started = Instant::now();
    let mut adj: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();

    // 1. Rust Cargo workspace crate graph (if Cargo.toml workspace exists).
    collect_cargo_workspace_edges(root, &mut adj);

    // 2. Fallback / supplement: internal file import graph for TS/JS/Python/Go/Rust.
    if adj.is_empty() {
        collect_source_import_edges(root, root, &mut adj);
    }

    let cycles = find_cycles(&adj);
    let edge_count: usize = adj.values().map(BTreeSet::len).sum();
    let node_count = adj.len();

    let mermaid = render_mermaid(&adj);
    let digest = hash_bytes(mermaid.as_bytes());
    let dest = out_path.map_or_else(|| root.join(".aa").join("arch.mmd"), Path::to_path_buf);

    let mut checks = Vec::new();
    let mut evidence = Vec::new();

    let write_res = dest
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(&dest, &mermaid));

    match write_res {
        Ok(()) => {
            checks.push(CheckResult::pass("arch_graph_emit"));
            evidence.push(EvidenceItem {
                kind: "mermaid_graph".to_string(),
                artifact: dest.display().to_string(),
                blake3: Some(digest),
                summary: Some(format!(
                    "nodes={node_count}, edges={edge_count}, cycles={}",
                    cycles.len()
                )),
            });
        }
        Err(err) => {
            checks.push(CheckResult::fail(
                "arch_graph_emit",
                format!("failed writing {}: {err}", dest.display()),
                Vec::new(),
            ));
        }
    }

    if cycles.is_empty() {
        checks.push(CheckResult::pass("arch_no_cycles"));
    } else {
        checks.push(CheckResult::fail(
            "arch_no_cycles",
            format!("{} circular dependency cycle(s) detected", cycles.len()),
            cycles,
        ));
    }

    EvidenceReceipt::finalize(
        "aa.arch.graph",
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

fn collect_cargo_workspace_edges(root: &Path, adj: &mut BTreeMap<String, BTreeSet<String>>) {
    let Ok(root_toml) = fs::read_to_string(root.join("Cargo.toml")) else {
        return;
    };
    let Ok(val) = toml::from_str::<toml::Value>(&root_toml) else {
        return;
    };
    let Some(members) = val
        .get("workspace")
        .and_then(|w| w.get("members"))
        .and_then(toml::Value::as_array)
    else {
        return;
    };

    let mut member_names = BTreeSet::new();
    let mut member_paths = Vec::new();
    for m in members {
        if let Some(rel) = m.as_str() {
            let manifest = root.join(rel).join("Cargo.toml");
            if let Ok(text) = fs::read_to_string(&manifest)
                && let Ok(mval) = toml::from_str::<toml::Value>(&text)
                && let Some(name) = mval
                    .get("package")
                    .and_then(|p| p.get("name"))
                    .and_then(toml::Value::as_str)
            {
                member_names.insert(name.to_string());
                adj.entry(name.to_string()).or_default();
                member_paths.push((name.to_string(), mval));
            }
        }
    }

    for (name, mval) in member_paths {
        if let Some(deps) = mval.get("dependencies").and_then(toml::Value::as_table) {
            for dep in deps.keys() {
                if member_names.contains(dep) {
                    adj.entry(name.clone()).or_default().insert(dep.clone());
                }
            }
        }
    }
}

fn collect_source_import_edges(
    root: &Path,
    dir: &Path,
    adj: &mut BTreeMap<String, BTreeSet<String>>,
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
                collect_source_import_edges(root, &path, adj);
            }
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default();
        if !matches!(ext, "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "go") {
            continue;
        }
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        let node = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .with_extension("")
            .display()
            .to_string();
        let entry = adj.entry(node).or_default();

        for line in content.lines() {
            let trimmed = line.trim();
            if let Some(target) = extract_local_import(trimmed, ext) {
                entry.insert(target);
            }
        }
    }
}

fn extract_local_import(line: &str, ext: &str) -> Option<String> {
    match ext {
        "rs" => {
            let rest = line.strip_prefix("use crate::")?;
            let seg = rest.split("::").next()?.trim_end_matches(';');
            if seg.is_empty() {
                None
            } else {
                Some(seg.to_string())
            }
        }
        "ts" | "tsx" | "js" | "jsx" => {
            let idx = line.find("from ")?;
            let q = line[idx + 5..].trim();
            let inner = q
                .strip_prefix('"')
                .and_then(|s| s.split('"').next())
                .or_else(|| q.strip_prefix('\'').and_then(|s| s.split('\'').next()))?;
            if inner.starts_with('.') {
                Some(
                    inner
                        .trim_start_matches("./")
                        .trim_start_matches("../")
                        .to_string(),
                )
            } else {
                None
            }
        }
        "py" => {
            if let Some(rest) = line.strip_prefix("from .") {
                let seg = rest.split_whitespace().next()?;
                if !seg.is_empty() {
                    return Some(seg.replace('.', "/"));
                }
            }
            None
        }
        _ => None,
    }
}

/// Detect directed cycles via deterministic DFS.
pub(crate) fn find_cycles(adj: &BTreeMap<String, BTreeSet<String>>) -> Vec<String> {
    let mut visited = BTreeSet::new();
    let mut stack = Vec::new();
    let mut on_stack = BTreeSet::new();
    let mut cycles = Vec::new();

    for node in adj.keys() {
        if !visited.contains(node) {
            dfs(
                node,
                adj,
                &mut visited,
                &mut stack,
                &mut on_stack,
                &mut cycles,
            );
        }
    }
    cycles
}

fn dfs(
    node: &str,
    adj: &BTreeMap<String, BTreeSet<String>>,
    visited: &mut BTreeSet<String>,
    stack: &mut Vec<String>,
    on_stack: &mut BTreeSet<String>,
    cycles: &mut Vec<String>,
) {
    visited.insert(node.to_string());
    stack.push(node.to_string());
    on_stack.insert(node.to_string());

    if let Some(neighbors) = adj.get(node) {
        for next in neighbors {
            if !visited.contains(next) {
                dfs(next, adj, visited, stack, on_stack, cycles);
            } else if on_stack.contains(next)
                && let Some(pos) = stack.iter().position(|n| n == next)
            {
                let mut cycle_path: Vec<&str> = stack[pos..].iter().map(String::as_str).collect();
                cycle_path.push(next.as_str());
                cycles.push(format!("cycle: {}", cycle_path.join(" -> ")));
            }
        }
    }

    stack.pop();
    on_stack.remove(node);
}

fn render_mermaid(adj: &BTreeMap<String, BTreeSet<String>>) -> String {
    let mut out = String::from("flowchart LR\n");
    for (from, targets) in adj {
        let from_id = sanitize_id(from);
        if targets.is_empty() {
            let _ = writeln!(out, "  {from_id}[\"{from}\"]");
        } else {
            for to in targets {
                let to_id = sanitize_id(to);
                let _ = writeln!(out, "  {from_id}[\"{from}\"] --> {to_id}[\"{to}\"]");
            }
        }
    }
    out
}

fn sanitize_id(raw: &str) -> String {
    raw.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_circular_dependency_in_graph() {
        let mut adj = BTreeMap::new();
        adj.insert("a".to_string(), BTreeSet::from(["b".to_string()]));
        adj.insert("b".to_string(), BTreeSet::from(["c".to_string()]));
        adj.insert("c".to_string(), BTreeSet::from(["a".to_string()]));
        let cycles = find_cycles(&adj);
        assert_eq!(cycles.len(), 1);
        assert!(cycles[0].contains("a -> b -> c -> a"));
    }
}

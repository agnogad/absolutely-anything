use crate::Lang;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommentStyle {
    Slash,
    Hash,
}

/// Strip quoted string literals and trailing comments (`//` or `#` for script langs) so static scans ignore docs/literals.
#[must_use]
pub fn code_only(line: &str, style: CommentStyle) -> String {
    let hash_comments = style == CommentStyle::Hash;
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    let mut in_double = false;
    let mut in_single = false;

    while let Some(c) = chars.next() {
        if in_double {
            if c == '\\' {
                let _ = chars.next();
            } else if c == '"' {
                in_double = false;
            }
            continue;
        }
        if in_single {
            if c == '\\' {
                let _ = chars.next();
            } else if c == '\'' {
                in_single = false;
            }
            continue;
        }
        if c == '"' {
            in_double = true;
            continue;
        }
        if c == '\'' && hash_comments {
            in_single = true;
            continue;
        }
        if !hash_comments && c == '/' && chars.peek() == Some(&'/') {
            break;
        }
        if hash_comments && c == '#' {
            break;
        }
        out.push(c);
    }
    out
}

/// Check if the line or previous line carries a valid inline waiver (`aa:allow RULE_ID reason="..."`).
#[must_use]
pub fn has_valid_waiver(lines: &[&str], idx: usize, rule_id: &str) -> bool {
    let check_line = |l: &str| {
        l.contains("aa:allow")
            && l.contains(rule_id)
            && l.contains("reason=\"")
            && !l.contains("reason=\"\"")
    };
    check_line(lines[idx]) || (idx > 0 && check_line(lines[idx - 1]))
}

/// Apply language-specific `ohmyrust`-grade static anti-pattern rules to a single source file.
pub fn scan_file_for_lang(lang: Lang, rel: &str, content: &str, findings: &mut Vec<String>) {
    let is_generated = content
        .lines()
        .take(6)
        .any(|l| l.contains("Code generated") && l.contains("DO NOT EDIT"));
    if is_generated {
        return;
    }

    let lines: Vec<&str> = content.lines().collect();
    let comment_style = if matches!(lang, Lang::Python | Lang::Ruby) {
        CommentStyle::Hash
    } else {
        CommentStyle::Slash
    };

    for (idx, raw_line) in lines.iter().enumerate() {
        let trimmed_raw = raw_line.trim();
        if lang == Lang::Rust && trimmed_raw.starts_with("#[cfg(test)]") {
            break;
        }
        let code = code_only(raw_line, comment_style);
        let trimmed = code.trim();
        if trimmed.is_empty() {
            continue;
        }
        let line_no = idx + 1;

        let mut push_rule = |rule: &str, msg: &str| {
            if !has_valid_waiver(&lines, idx, rule) {
                findings.push(format!("{rel}:{line_no} {rule}: {msg}"));
            }
        };

        match lang {
            Lang::Rust => {
                if code.contains(".unwrap()") {
                    push_rule("PROD_UNWRAP", "avoid .unwrap() in production code");
                }
                if code.contains(".expect(") {
                    push_rule("PROD_EXPECT", "avoid .expect() in production code");
                }
                if code.contains("dbg!(") {
                    push_rule("DBG_MACRO", "remove dbg!() macro");
                }
                if code.contains("#[allow(") && !raw_line.contains("reason") {
                    push_rule(
                        "ALLOW_WITHOUT_REASON",
                        "add reason = \"...\" to #[allow(...)]",
                    );
                }
                if code.contains("unsafe {") {
                    let has_safety = idx > 0 && lines[idx - 1].contains("SAFETY:");
                    if !has_safety {
                        push_rule(
                            "UNDOCUMENTED_UNSAFE",
                            "add `// SAFETY:` comment above unsafe block",
                        );
                    }
                }
            }
            Lang::Go => {
                if trimmed.starts_with("_ = ")
                    && !raw_line.contains("//")
                    && !trimmed.starts_with("_ = x[")
                {
                    push_rule(
                        "GO_BLANK_ERR",
                        "avoid discarding error with `_ = ...` (or add explanatory `// ...` comment)",
                    );
                }
                if code.contains("panic(") {
                    push_rule("GO_PANIC", "avoid panic() in production Go code");
                }
            }
            Lang::Python => {
                if trimmed == "except:" || trimmed.starts_with("except: ") {
                    push_rule(
                        "PY_BARE_EXCEPT",
                        "avoid bare `except:`; catch a specific exception type",
                    );
                }
                if trimmed.starts_with("def ") && (code.contains("=[]") || code.contains("={}")) {
                    push_rule(
                        "PY_MUTABLE_DEFAULT",
                        "avoid mutable default argument ([] or {}) in function signature",
                    );
                }
                if code.contains("eval(") || code.contains("exec(") {
                    push_rule(
                        "PY_EXEC_EVAL",
                        "avoid dynamic eval()/exec() in production Python",
                    );
                }
            }
            Lang::TypeScript | Lang::JavaScript => {
                if lang == Lang::TypeScript && (code.contains(": any") || code.contains("as any")) {
                    push_rule(
                        "TS_ANY_ESCAPE",
                        "avoid `any` type escape; use `unknown` or explicit type",
                    );
                }
                if raw_line.contains("@ts-ignore") || raw_line.contains("@ts-nocheck") {
                    push_rule(
                        "TS_IGNORE_BAN",
                        "use `@ts-expect-error` with explanation instead of `@ts-ignore`/`@ts-nocheck`",
                    );
                }
                if code.contains("eval(") || code.contains("new Function(") {
                    push_rule(
                        "JS_EVAL_BAN",
                        "avoid eval() / new Function() in production code",
                    );
                }
            }
            Lang::Cpp => {
                for banned in ["gets(", "strcpy(", "strcat(", "sprintf("] {
                    if code.contains(banned) {
                        push_rule(
                            "CPP_UNSAFE_CSTR",
                            "avoid unbounded C string function; use strncpy/snprintf/std::string",
                        );
                        break;
                    }
                }
                if code.contains("system(") {
                    push_rule(
                        "CPP_RAW_SYSTEM",
                        "avoid system() shell execution; use execv/posix_spawn",
                    );
                }
            }
            Lang::Java => {
                if code.contains("printStackTrace()") {
                    push_rule(
                        "JAVA_PRINT_STACKTRACE",
                        "use structured logger instead of printStackTrace()",
                    );
                }
                if trimmed.starts_with("catch") && trimmed.ends_with("{}") {
                    push_rule(
                        "JAVA_EMPTY_CATCH",
                        "do not swallow exceptions in empty catch block",
                    );
                }
            }
            Lang::Kotlin => {
                if code.contains("!!") {
                    push_rule(
                        "KT_DOUBLE_BANG",
                        "avoid `!!` non-null assertion in production Kotlin",
                    );
                }
                if trimmed.starts_with("catch") && trimmed.ends_with("{}") {
                    push_rule(
                        "KT_EMPTY_CATCH",
                        "do not swallow exceptions in empty catch block",
                    );
                }
            }
            Lang::CSharp => {
                if code.contains(".Result") || code.contains(".Wait()") {
                    push_rule(
                        "CS_SYNC_OVER_ASYNC",
                        "avoid sync-over-async (.Result / .Wait()); await asynchronously",
                    );
                }
                if trimmed.starts_with("catch") && trimmed.ends_with("{}") {
                    push_rule(
                        "CS_EMPTY_CATCH",
                        "do not swallow exceptions in empty catch block",
                    );
                }
            }
            Lang::Zig => {
                if code.contains("catch unreachable") {
                    push_rule(
                        "ZIG_CATCH_UNREACHABLE",
                        "avoid `catch unreachable` in production Zig; propagate error with `try`",
                    );
                }
            }
            Lang::Ruby => {
                if trimmed == "rescue" || trimmed == "rescue => e; end" {
                    push_rule(
                        "RB_BARE_RESCUE",
                        "specify explicit exception class in rescue",
                    );
                }
                if code.contains("eval(") {
                    push_rule("RB_EVAL_BAN", "avoid eval() in production Ruby");
                }
            }
            Lang::Php => {
                if code.contains("eval(") {
                    push_rule("PHP_EVAL_BAN", "avoid eval() in production PHP");
                }
                if code.contains("var_dump(") || code.contains("dd(") {
                    push_rule("PHP_DEBUG_DUMP", "remove var_dump()/dd() debug call");
                }
            }
        }
    }
}

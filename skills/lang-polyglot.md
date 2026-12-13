# `aa lang` (12-Language `ohmyrust`-Grade Guardrails)

Supported languages with auto-detection (`doctor`, `new`, `init`, `audit` 0–100 score + waivers, `clean`, `gate`):
- `rust`, `go`, `python`, `typescript`, `javascript`, `cpp`, `java`, `kotlin`, `csharp`, `zig`, `ruby`, `php`.
- Inline waivers require explicit justification: `// aa:allow RULE_ID reason="..."` (or `# aa:allow RULE_ID reason="..."`).
- Missing optional linters/typecheckers are always reported as `degraded`, never silently skipped.

pub const PY_PYPROJECT_TOML: &str = r#"[tool.ruff]
line-length = 100
target-version = "py312"

[tool.ruff.lint]
select = ["E", "F", "I", "B", "UP", "SIM"]

[tool.mypy]
strict = true

[tool.pytest.ini_options]
addopts = "-q"
"#;

pub const PY_JUSTFILE: &str = r#"default:
    @just --list

fmt:
    ruff format .

lint:
    ruff check . && mypy .

test:
    pytest

check: fmt lint test
"#;

pub const TS_TSCONFIG_JSON: &str = r#"{
  "compilerOptions": {
    "target": "ES2022",
    "module": "ESNext",
    "moduleResolution": "bundler",
    "strict": true,
    "noUncheckedIndexedAccess": true,
    "noImplicitOverride": true,
    "skipLibCheck": true
  }
}
"#;

pub const TS_BIOME_JSON: &str = r#"{
  "$schema": "https://biomejs.dev/schemas/1.9.4/schema.json",
  "linter": { "enabled": true, "rules": { "recommended": true } },
  "formatter": { "enabled": true, "indentStyle": "space" }
}
"#;

pub const CPP_CLANG_FORMAT: &str = r#"BasedOnStyle: LLVM
IndentWidth: 4
ColumnLimit: 100
"#;

pub const CPP_CLANG_TIDY: &str = r#"Checks: 'clang-diagnostic-*,clang-analyzer-*,bugprone-*,modernize-*,performance-*'
WarningsAsErrors: ''
"#;

pub const ZIG_JUSTFILE: &str = r#"default:
    @just --list

fmt:
    zig fmt .

test:
    zig build test

check: fmt test
"#;

pub const RUBY_RUBOCOP_YML: &str = r#"AllCops:
  NewCops: enable
"#;

pub const PHP_PHPSTAN_NEON: &str = r#"parameters:
    level: 8
    paths:
        - src
"#;

#[must_use]
pub fn init_files_for_lang(lang: crate::Lang) -> Vec<(&'static str, &'static str)> {
    match lang {
        crate::Lang::Rust => vec![
            ("clippy.toml", crate::templates::RUST_CLIPPY_TOML),
            ("deny.toml", crate::templates::RUST_DENY_TOML),
            ("justfile", crate::templates::RUST_JUSTFILE),
            (".github/workflows/ci.yml", crate::templates::RUST_CI_YML),
        ],
        crate::Lang::Go => vec![
            (".golangci.yml", crate::templates::GO_GOLANGCI_YML),
            ("justfile", crate::templates::GO_JUSTFILE),
            (".github/workflows/ci.yml", crate::templates::GO_CI_YML),
        ],
        crate::Lang::Python => vec![
            ("pyproject.toml", PY_PYPROJECT_TOML),
            ("justfile", PY_JUSTFILE),
        ],
        crate::Lang::TypeScript => vec![
            ("tsconfig.json", TS_TSCONFIG_JSON),
            ("biome.json", TS_BIOME_JSON),
        ],
        crate::Lang::JavaScript => vec![("biome.json", TS_BIOME_JSON)],
        crate::Lang::Cpp => vec![
            (".clang-format", CPP_CLANG_FORMAT),
            (".clang-tidy", CPP_CLANG_TIDY),
        ],
        crate::Lang::Zig => vec![("justfile", ZIG_JUSTFILE)],
        crate::Lang::Ruby => vec![(".rubocop.yml", RUBY_RUBOCOP_YML)],
        crate::Lang::Php => vec![("phpstan.neon", PHP_PHPSTAN_NEON)],
        crate::Lang::Java | crate::Lang::Kotlin | crate::Lang::CSharp => {
            vec![("justfile", "default:\n    @just --list\n")]
        }
    }
}

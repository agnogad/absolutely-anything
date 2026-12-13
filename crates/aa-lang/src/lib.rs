pub mod audit;
pub mod audit_rules;
pub mod clean;
pub mod deps;
pub mod doctor;
pub mod fix;
pub mod gate;
pub mod init;
pub mod templates;
pub mod templates_extra;
pub mod waive;
pub mod wrapper;

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lang {
    Rust,
    Go,
    Python,
    TypeScript,
    JavaScript,
    Cpp,
    Java,
    Kotlin,
    CSharp,
    Zig,
    Ruby,
    Php,
}

impl Lang {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::Go => "go",
            Self::Python => "python",
            Self::TypeScript => "typescript",
            Self::JavaScript => "javascript",
            Self::Cpp => "cpp",
            Self::Java => "java",
            Self::Kotlin => "kotlin",
            Self::CSharp => "csharp",
            Self::Zig => "zig",
            Self::Ruby => "ruby",
            Self::Php => "php",
        }
    }

    #[must_use]
    pub fn from_name(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "rust" | "rs" => Some(Self::Rust),
            "go" | "golang" => Some(Self::Go),
            "python" | "py" | "py3" => Some(Self::Python),
            "typescript" | "ts" => Some(Self::TypeScript),
            "javascript" | "js" | "node" => Some(Self::JavaScript),
            "c" | "cpp" | "c++" | "cxx" => Some(Self::Cpp),
            "java" => Some(Self::Java),
            "kotlin" | "kt" => Some(Self::Kotlin),
            "csharp" | "cs" | "c#" | "dotnet" => Some(Self::CSharp),
            "zig" => Some(Self::Zig),
            "ruby" | "rb" => Some(Self::Ruby),
            "php" => Some(Self::Php),
            _ => None,
        }
    }

    #[must_use]
    pub const fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Rust => &["rs"],
            Self::Go => &["go"],
            Self::Python => &["py"],
            Self::TypeScript => &["ts", "tsx", "mts", "cts"],
            Self::JavaScript => &["js", "jsx", "mjs", "cjs"],
            Self::Cpp => &["c", "h", "cpp", "cc", "cxx", "hpp"],
            Self::Java => &["java"],
            Self::Kotlin => &["kt", "kts"],
            Self::CSharp => &["cs"],
            Self::Zig => &["zig"],
            Self::Ruby => &["rb"],
            Self::Php => &["php"],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectKind {
    Cli,
    Lib,
    Service,
    Workspace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyMode {
    DryRun,
    Apply,
}

fn has_file_with_ext(dir: &Path, ext: &str) -> bool {
    fs::read_dir(dir).ok().is_some_and(|entries| {
        entries
            .flatten()
            .any(|e| e.path().extension().and_then(|s| s.to_str()) == Some(ext))
    })
}

/// Auto-detect project language from standard manifest files across 12 popular languages.
#[must_use]
pub fn detect_lang(cwd: &Path) -> Option<Lang> {
    if cwd.join("Cargo.toml").is_file() {
        Some(Lang::Rust)
    } else if cwd.join("go.mod").is_file() {
        Some(Lang::Go)
    } else if cwd.join("build.zig").is_file() {
        Some(Lang::Zig)
    } else if cwd.join("pyproject.toml").is_file()
        || cwd.join("requirements.txt").is_file()
        || cwd.join("setup.py").is_file()
    {
        Some(Lang::Python)
    } else if cwd.join("tsconfig.json").is_file() {
        Some(Lang::TypeScript)
    } else if cwd.join("package.json").is_file() {
        Some(Lang::JavaScript)
    } else if cwd.join("CMakeLists.txt").is_file() || cwd.join("meson.build").is_file() {
        Some(Lang::Cpp)
    } else if cwd.join("build.gradle.kts").is_file() {
        Some(Lang::Kotlin)
    } else if cwd.join("pom.xml").is_file() || cwd.join("build.gradle").is_file() {
        Some(Lang::Java)
    } else if has_file_with_ext(cwd, "csproj") || has_file_with_ext(cwd, "sln") {
        Some(Lang::CSharp)
    } else if cwd.join("Gemfile").is_file() || has_file_with_ext(cwd, "gemspec") {
        Some(Lang::Ruby)
    } else if cwd.join("composer.json").is_file() {
        Some(Lang::Php)
    } else {
        None
    }
}

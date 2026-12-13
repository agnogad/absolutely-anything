use std::path::Path;

use aa_core::which_binary;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SyntaxFamily {
    JsTs,
    Brace,
    Indent,
    KeywordBlock,
    Functional,
}

#[derive(Debug, Clone, Serialize)]
pub struct LanguageProfile {
    pub id: &'static str,
    pub display_name: &'static str,
    pub extensions: &'static [&'static str],
    pub runtime_bins: &'static [&'static str],
    pub syntax: SyntaxFamily,
    pub entry_file: &'static str,
}

pub const BUILTIN_LANGUAGES: &[LanguageProfile] = &[
    LanguageProfile {
        id: "rust",
        display_name: "Rust",
        extensions: &["rs"],
        runtime_bins: &["cargo", "rustc"],
        syntax: SyntaxFamily::Brace,
        entry_file: "src/main.rs",
    },
    LanguageProfile {
        id: "go",
        display_name: "Go",
        extensions: &["go"],
        runtime_bins: &["go"],
        syntax: SyntaxFamily::Brace,
        entry_file: "main.go",
    },
    LanguageProfile {
        id: "python",
        display_name: "Python",
        extensions: &["py"],
        runtime_bins: &["python3", "python"],
        syntax: SyntaxFamily::Indent,
        entry_file: "main.py",
    },
    LanguageProfile {
        id: "typescript",
        display_name: "TypeScript",
        extensions: &["ts", "tsx", "mts", "cts"],
        runtime_bins: &["bun", "deno", "tsx", "node"],
        syntax: SyntaxFamily::JsTs,
        entry_file: "main.ts",
    },
    LanguageProfile {
        id: "javascript",
        display_name: "JavaScript",
        extensions: &["js", "jsx", "mjs", "cjs"],
        runtime_bins: &["node", "bun", "deno"],
        syntax: SyntaxFamily::JsTs,
        entry_file: "main.js",
    },
    LanguageProfile {
        id: "c",
        display_name: "C",
        extensions: &["c", "h"],
        runtime_bins: &["cc", "gcc", "clang"],
        syntax: SyntaxFamily::Brace,
        entry_file: "main.c",
    },
    LanguageProfile {
        id: "cpp",
        display_name: "C++",
        extensions: &["cpp", "cc", "cxx", "hpp", "hh"],
        runtime_bins: &["c++", "g++", "clang++"],
        syntax: SyntaxFamily::Brace,
        entry_file: "main.cpp",
    },
    LanguageProfile {
        id: "zig",
        display_name: "Zig",
        extensions: &["zig"],
        runtime_bins: &["zig"],
        syntax: SyntaxFamily::Brace,
        entry_file: "main.zig",
    },
    LanguageProfile {
        id: "java",
        display_name: "Java",
        extensions: &["java"],
        runtime_bins: &["java", "javac"],
        syntax: SyntaxFamily::Brace,
        entry_file: "Main.java",
    },
    LanguageProfile {
        id: "kotlin",
        display_name: "Kotlin",
        extensions: &["kt", "kts"],
        runtime_bins: &["kotlin", "kotlinc"],
        syntax: SyntaxFamily::Brace,
        entry_file: "Main.kt",
    },
    LanguageProfile {
        id: "csharp",
        display_name: "C#",
        extensions: &["cs"],
        runtime_bins: &["dotnet"],
        syntax: SyntaxFamily::Brace,
        entry_file: "Program.cs",
    },
    LanguageProfile {
        id: "swift",
        display_name: "Swift",
        extensions: &["swift"],
        runtime_bins: &["swift"],
        syntax: SyntaxFamily::Brace,
        entry_file: "main.swift",
    },
    LanguageProfile {
        id: "ruby",
        display_name: "Ruby",
        extensions: &["rb"],
        runtime_bins: &["ruby"],
        syntax: SyntaxFamily::KeywordBlock,
        entry_file: "main.rb",
    },
    LanguageProfile {
        id: "php",
        display_name: "PHP",
        extensions: &["php"],
        runtime_bins: &["php"],
        syntax: SyntaxFamily::Brace,
        entry_file: "main.php",
    },
    LanguageProfile {
        id: "elixir",
        display_name: "Elixir",
        extensions: &["ex", "exs"],
        runtime_bins: &["elixir"],
        syntax: SyntaxFamily::KeywordBlock,
        entry_file: "main.exs",
    },
    LanguageProfile {
        id: "lua",
        display_name: "Lua",
        extensions: &["lua"],
        runtime_bins: &["lua", "luajit"],
        syntax: SyntaxFamily::KeywordBlock,
        entry_file: "main.lua",
    },
    LanguageProfile {
        id: "shell",
        display_name: "POSIX Shell",
        extensions: &["sh", "bash"],
        runtime_bins: &["sh", "bash"],
        syntax: SyntaxFamily::KeywordBlock,
        entry_file: "main.sh",
    },
    LanguageProfile {
        id: "dart",
        display_name: "Dart",
        extensions: &["dart"],
        runtime_bins: &["dart"],
        syntax: SyntaxFamily::Brace,
        entry_file: "main.dart",
    },
    LanguageProfile {
        id: "haskell",
        display_name: "Haskell",
        extensions: &["hs"],
        runtime_bins: &["runghc", "ghc"],
        syntax: SyntaxFamily::Functional,
        entry_file: "Main.hs",
    },
    LanguageProfile {
        id: "scala",
        display_name: "Scala",
        extensions: &["scala"],
        runtime_bins: &["scala", "scala-cli"],
        syntax: SyntaxFamily::Brace,
        entry_file: "Main.scala",
    },
    LanguageProfile {
        id: "ocaml",
        display_name: "OCaml",
        extensions: &["ml", "mli"],
        runtime_bins: &["ocaml"],
        syntax: SyntaxFamily::Functional,
        entry_file: "main.ml",
    },
    LanguageProfile {
        id: "nim",
        display_name: "Nim",
        extensions: &["nim"],
        runtime_bins: &["nim"],
        syntax: SyntaxFamily::Indent,
        entry_file: "main.nim",
    },
    LanguageProfile {
        id: "umay",
        display_name: "Umay",
        extensions: &["um"],
        runtime_bins: &["umay"],
        syntax: SyntaxFamily::Brace,
        entry_file: "src/main.um",
    },
];

/// Normalize common language aliases (`rs` -> `rust`, `py` -> `python`, `ts` -> `typescript`, etc.).
#[must_use]
pub fn normalize_lang_id(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "rs" => "rust".to_owned(),
        "golang" => "go".to_owned(),
        "py" | "py3" => "python".to_owned(),
        "ts" | "tsx" => "typescript".to_owned(),
        "js" | "jsx" | "node" | "nodejs" => "javascript".to_owned(),
        "c++" | "cxx" | "cc" => "cpp".to_owned(),
        "cs" | "c#" | "dotnet" => "csharp".to_owned(),
        "kt" => "kotlin".to_owned(),
        "rb" => "ruby".to_owned(),
        "ex" | "exs" => "elixir".to_owned(),
        "sh" | "bash" | "zsh" => "shell".to_owned(),
        "hs" => "haskell".to_owned(),
        "ml" => "ocaml".to_owned(),
        other => other.to_owned(),
    }
}

#[must_use]
pub fn find_language(id_or_alias: &str) -> Option<&'static LanguageProfile> {
    let norm = normalize_lang_id(id_or_alias);
    BUILTIN_LANGUAGES.iter().find(|p| p.id == norm)
}

#[must_use]
pub fn detect_language_from_path(path: &Path) -> Option<&'static LanguageProfile> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    BUILTIN_LANGUAGES
        .iter()
        .find(|p| p.extensions.iter().any(|e| *e == ext))
}

#[must_use]
pub fn detect_installed_runtime(profile: &LanguageProfile) -> Option<&'static str> {
    profile
        .runtime_bins
        .iter()
        .copied()
        .find(|bin| which_binary(bin).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_aliases_and_detects_extensions() {
        assert_eq!(normalize_lang_id("c++"), "cpp");
        assert_eq!(normalize_lang_id("py3"), "python");
        assert_eq!(normalize_lang_id("rs"), "rust");
        assert_eq!(
            detect_language_from_path(Path::new("calc.zig")).map(|p| p.id),
            Some("zig")
        );
        assert_eq!(
            detect_language_from_path(Path::new("app.ex")).map(|p| p.id),
            Some("elixir")
        );
    }
}

pub mod asar;
pub mod decompile;
pub mod env_build;
pub mod expose_gate;
pub mod inspect;

use std::path::Path;

pub use asar::{AsarExtractMode, IpcTraceMode, run_asar};
pub use decompile::{DecompileProvider, run_decompile};
pub use env_build::{HarMockRoute, parse_har_routes, run_env_build, serve_har_mock};
pub use expose_gate::run_expose_gate;
pub use inspect::{run_inspect, run_strings};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtifactFormat {
    Elf,
    MachO,
    Pe,
    Wasm,
    ZipOrApk,
    Asar,
    Har,
    JavaScript,
    Unknown,
}

impl ArtifactFormat {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Elf => "elf",
            Self::MachO => "mach-o",
            Self::Pe => "pe",
            Self::Wasm => "wasm",
            Self::ZipOrApk => "zip/apk",
            Self::Asar => "asar",
            Self::Har => "har",
            Self::JavaScript => "javascript/typescript",
            Self::Unknown => "unknown",
        }
    }
}

/// Detect binary/archive format strictly from header magic bytes (read-only, never executes).
#[must_use]
pub fn detect_format(path: &Path, header: &[u8]) -> ArtifactFormat {
    if header.starts_with(b"\x7fELF") {
        ArtifactFormat::Elf
    } else if header.starts_with(b"\x00asm") {
        ArtifactFormat::Wasm
    } else if header.starts_with(b"MZ") {
        ArtifactFormat::Pe
    } else if header.starts_with(b"PK\x03\x04") {
        ArtifactFormat::ZipOrApk
    } else if header.len() >= 4
        && matches!(
            &header[..4],
            [0xFE, 0xED, 0xFA, 0xCE]
                | [0xFE, 0xED, 0xFA, 0xCF]
                | [0xCE, 0xFA, 0xED, 0xFE]
                | [0xCF, 0xFA, 0xED, 0xFE]
        )
    {
        ArtifactFormat::MachO
    } else if path.extension().and_then(|e| e.to_str()) == Some("asar") {
        ArtifactFormat::Asar
    } else if path.extension().and_then(|e| e.to_str()) == Some("har") {
        ArtifactFormat::Har
    } else if matches!(
        path.extension().and_then(|e| e.to_str()),
        Some("js" | "mjs" | "cjs" | "ts" | "tsx")
    ) {
        ArtifactFormat::JavaScript
    } else {
        ArtifactFormat::Unknown
    }
}

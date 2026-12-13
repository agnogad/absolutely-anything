use std::fs;
use std::time::Instant;

use aa_core::{CheckResult, EvidenceReceipt, Strictness, TargetInfo};

/// Run fault-injected end-to-end checks across all 4 engines in an isolated scratch directory.
#[must_use]
pub fn run_selftest(strictness: Strictness) -> EvidenceReceipt {
    let started = Instant::now();
    let base = std::env::temp_dir().join(format!(
        "aa-selftest-{}-{}",
        std::process::id(),
        started.elapsed().as_nanos()
    ));
    if base.exists()
        && let Err(err) = fs::remove_dir_all(&base)
    {
        return EvidenceReceipt::finalize(
            "aa.selftest",
            started,
            None,
            vec![CheckResult::fail(
                "clean_scratch",
                err.to_string(),
                Vec::new(),
            )],
            Vec::new(),
            Vec::new(),
            strictness,
        );
    }

    let mut checks = Vec::new();
    if let Err(err) = fs::create_dir_all(&base) {
        checks.push(CheckResult::fail(
            "create_scratch",
            err.to_string(),
            Vec::new(),
        ));
        return EvidenceReceipt::finalize(
            "aa.selftest",
            started,
            None,
            checks,
            Vec::new(),
            Vec::new(),
            strictness,
        );
    }

    // 1. `aa lang`: Fault-injected Rust unwrap + clean Go scaffold.
    #[cfg(feature = "lang")]
    {
        let bad_rust = base.join("bad_rust");
        let setup_res = fs::create_dir_all(bad_rust.join("src"))
            .and_then(|()| {
                fs::write(
                    bad_rust.join("Cargo.toml"),
                    "[package]\nname = \"bad\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
                )
            })
            .and_then(|()| {
                fs::write(
                    bad_rust.join("src/lib.rs"),
                    "pub fn boom() -> i32 { Some(1).unwrap() }\n",
                )
            });
        if let Err(err) = setup_res {
            checks.push(CheckResult::fail(
                "selftest_rust_unwrap_caught",
                err.to_string(),
                Vec::new(),
            ));
        } else {
            let res =
                aa_lang::audit::run_audit(&bad_rust, Some(aa_lang::Lang::Rust), Strictness::Normal);
            if res.exit_code == 1 {
                checks.push(CheckResult::pass("selftest_rust_unwrap_caught"));
            } else {
                checks.push(CheckResult::fail(
                    "selftest_rust_unwrap_caught",
                    format!("expected exit_code 1, got {}", res.exit_code),
                    Vec::new(),
                ));
            }
        }

        let go_new = aa_lang::init::run_new(
            &base,
            aa_lang::ProjectKind::Cli,
            "demo_go",
            aa_lang::Lang::Go,
        );
        let go_audit = aa_lang::audit::run_audit(
            &base.join("demo_go"),
            Some(aa_lang::Lang::Go),
            Strictness::Normal,
        );
        if go_new.exit_code == 0 && go_audit.exit_code == 0 {
            checks.push(CheckResult::pass("selftest_go_scaffold_clean"));
        } else {
            checks.push(CheckResult::fail(
                "selftest_go_scaffold_clean",
                format!("new={}, audit={}", go_new.exit_code, go_audit.exit_code),
                Vec::new(),
            ));
        }

        // Polyglot `aa lang` check: Python & Zig scaffolds clean, injected anti-patterns caught.
        let py_new = aa_lang::init::run_new(
            &base,
            aa_lang::ProjectKind::Lib,
            "demo_py",
            aa_lang::Lang::Python,
        );
        let py_clean = aa_lang::audit::run_audit(
            &base.join("demo_py"),
            Some(aa_lang::Lang::Python),
            Strictness::Normal,
        );
        let bad_py_written = fs::write(
            base.join("demo_py/src/bad.py"),
            "def f(x=[]):\n  try:\n    eval(x)\n  except:\n    pass\n",
        );
        let py_caught = bad_py_written.is_ok()
            && aa_lang::audit::run_audit(
                &base.join("demo_py"),
                Some(aa_lang::Lang::Python),
                Strictness::Normal,
            )
            .exit_code
                == 1;
        if py_new.exit_code == 0 && py_clean.exit_code == 0 && py_caught {
            checks.push(CheckResult::pass("selftest_polyglot_python_audit"));
        } else {
            checks.push(CheckResult::fail(
                "selftest_polyglot_python_audit",
                "polyglot python scaffold/audit check failed",
                Vec::new(),
            ));
        }
    }

    // 2. `aa port`: Fault-injected Rust + Go differential porting checks.
    #[cfg(feature = "port")]
    {
        let port_res = aa_port::record_gate::run_port_selftest(strictness);
        checks.extend(port_res.checks);
    }

    // 3. `aa re`: ELF binary inspection on current `aa` executable + ASAR IPC + expose-gate.
    #[cfg(feature = "re")]
    {
        if let Ok(exe) = std::env::current_exe() {
            let elf_res = aa_re::run_inspect(&exe, Strictness::Normal);
            if elf_res.exit_code == 0
                && !elf_res.limitations.is_empty()
                && !elf_res.evidence.is_empty()
            {
                checks.push(CheckResult::pass("selftest_re_elf_inspect"));
            } else {
                checks.push(CheckResult::fail(
                    "selftest_re_elf_inspect",
                    format!(
                        "inspect exit={} evidence={}",
                        elf_res.exit_code,
                        elf_res.evidence.len()
                    ),
                    Vec::new(),
                ));
            }
        }

        let asar_path = base.join("sample.asar");
        let asar_bytes = aa_re::asar::build_asar_bytes(&[(
            "main.js",
            b"ipcMain.handle('demo:ping', () => 'pong');\nipcRenderer.invoke('demo:ping');\n",
        )]);
        if fs::write(&asar_path, asar_bytes).is_ok() {
            let asar_res = aa_re::run_asar(
                &asar_path,
                aa_re::AsarExtractMode::None,
                aa_re::IpcTraceMode::Enabled,
                Strictness::Normal,
            );
            let found_ipc = asar_res
                .evidence
                .iter()
                .any(|e| e.kind == "ipc_channel" && e.artifact == "demo:ping");
            if asar_res.exit_code == 0 && found_ipc {
                checks.push(CheckResult::pass("selftest_re_asar_ipc"));
            } else {
                checks.push(CheckResult::fail(
                    "selftest_re_asar_ipc",
                    "failed to trace demo:ping IPC channel in sample.asar",
                    Vec::new(),
                ));
            }
        }

        let bad_dist = base.join("bad_dist");
        let setup_res = fs::create_dir_all(&bad_dist)
            .and_then(|()| fs::write(bad_dist.join("app.js.map"), "{\"version\":3}"));
        if let Err(err) = setup_res {
            checks.push(CheckResult::fail(
                "selftest_re_sourcemap_caught",
                err.to_string(),
                Vec::new(),
            ));
        } else {
            let res = aa_re::run_expose_gate(&bad_dist, Strictness::Normal);
            if res.exit_code == 1 {
                checks.push(CheckResult::pass("selftest_re_sourcemap_caught"));
            } else {
                checks.push(CheckResult::fail(
                    "selftest_re_sourcemap_caught",
                    format!("expected exit_code 1, got {}", res.exit_code),
                    Vec::new(),
                ));
            }
        }
    }

    // 4. `aa game`: Scaffold + AgentEnv deterministic rollout.
    #[cfg(feature = "game")]
    {
        let res = aa_game::run_new(
            &base,
            "demo_game",
            "supply-demand",
            aa_game::GameTemplate::Simulation,
            aa_game::GameStyle::Minimal,
        );
        let game_dir = base.join("demo_game");
        let ok = res.exit_code == 0
            && game_dir.join("index.html").is_file()
            && game_dir.join("rules.json").is_file();
        if ok {
            checks.push(CheckResult::pass("selftest_game_scaffold"));
        } else {
            checks.push(CheckResult::fail(
                "selftest_game_scaffold",
                format!("game scaffold failed (exit_code={})", res.exit_code),
                Vec::new(),
            ));
        }

        let input = b"{\"cmd\":\"reset\"}\n{\"cmd\":\"step\",\"action\":\"advance\"}\n{\"cmd\":\"step\",\"action\":\"advance\"}\n{\"cmd\":\"step\",\"action\":\"advance\"}\n{\"cmd\":\"step\",\"action\":\"advance\"}\n{\"cmd\":\"step\",\"action\":\"advance\"}\n";
        let mut out = Vec::new();
        if aa_game::run_env_stdio(&game_dir, &input[..], &mut out).is_ok()
            && String::from_utf8_lossy(&out).contains("\"won\":true")
        {
            checks.push(CheckResult::pass("selftest_game_agent_env"));
        } else {
            checks.push(CheckResult::fail(
                "selftest_game_agent_env",
                "AgentEnv rollout failed to reach won=true",
                Vec::new(),
            ));
        }

        let ss = aa_game::run_new(
            &base,
            "voxel_car",
            "sprite-stacking",
            aa_game::GameTemplate::SpriteStack,
            aa_game::GameStyle::Pixel,
        );
        if ss.exit_code == 0 && base.join("voxel_car/index.html").is_file() {
            checks.push(CheckResult::pass("selftest_game_sprite_stack"));
        } else {
            checks.push(CheckResult::fail(
                "selftest_game_sprite_stack",
                "sprite-stack template scaffold failed",
                Vec::new(),
            ));
        }
    }

    // 5. `aa video`: Scaffold + composition/seek contract verification.
    #[cfg(feature = "video")]
    {
        let cfg = aa_video::VideoConfig {
            title: "Selftest Promo".to_owned(),
            template: aa_video::VideoTemplate::Promo,
            width: 1280,
            height: 720,
            fps: 30,
            duration_secs: 3,
        };
        let created = aa_video::run_new(&base, "demo_vid", &cfg);
        let verified = aa_video::run_verify(&base.join("demo_vid"), Strictness::Normal);
        if created.exit_code == 0 && verified.exit_code == 0 {
            checks.push(CheckResult::pass("selftest_video_contract"));
        } else {
            checks.push(CheckResult::fail(
                "selftest_video_contract",
                format!("new={}, verify={}", created.exit_code, verified.exit_code),
                Vec::new(),
            ));
        }
    }

    // 6. `aa web`: Clean scaffold passes audit + WCAG AA tokens; injected purple slop fails audit.
    #[cfg(feature = "web")]
    {
        let created = aa_web::run_new(
            &base,
            "clean_site",
            aa_web::WebTemplate::Landing,
            aa_web::WebPalette::Obsidian,
        );
        let site_dir = base.join("clean_site");
        let audit_ok = aa_web::run_audit(&site_dir, Strictness::Normal);
        let tokens_ok = aa_web::run_tokens(&site_dir, Strictness::Normal);
        if created.exit_code == 0 && audit_ok.exit_code == 0 && tokens_ok.exit_code == 0 {
            checks.push(CheckResult::pass("selftest_web_clean_and_wcag"));
        } else {
            checks.push(CheckResult::fail(
                "selftest_web_clean_and_wcag",
                format!(
                    "new={}, audit={}, tokens={}",
                    created.exit_code, audit_ok.exit_code, tokens_ok.exit_code
                ),
                Vec::new(),
            ));
        }

        let slop_dir = base.join("slop_site");
        let slop_setup = fs::create_dir_all(&slop_dir).and_then(|()| {
            fs::write(
                slop_dir.join("index.html"),
                "<html><body><img src='x.png'><p>Revolutionize your workflow</p></body></html>",
            )
        });
        if slop_setup.is_ok() {
            let slop_audit = aa_web::run_audit(&slop_dir, Strictness::Normal);
            if slop_audit.exit_code == 1 {
                checks.push(CheckResult::pass("selftest_web_slop_caught"));
            } else {
                checks.push(CheckResult::fail(
                    "selftest_web_slop_caught",
                    "web audit failed to catch AI slop and missing alt/lang",
                    Vec::new(),
                ));
            }
        }
    }

    // 7. `aa fast`: Interleaved A/B verify accepts clear win and rejects output mismatch.
    #[cfg(feature = "fast")]
    {
        let win = aa_fast::run_verify(
            &base,
            "sleep 0.03 && printf ok",
            "printf ok",
            5,
            Strictness::Normal,
            15,
        );
        let bad = aa_fast::run_verify(&base, "printf a", "printf b", 3, Strictness::Normal, 15);
        if win.exit_code == 0 && bad.exit_code == 1 {
            checks.push(CheckResult::pass("selftest_fast_ab_verify"));
        } else {
            checks.push(CheckResult::fail(
                "selftest_fast_ab_verify",
                format!("win={}, mismatch={}", win.exit_code, bad.exit_code),
                Vec::new(),
            ));
        }
    }

    // 8. `aa sec`: Fault-injected secret detection + CycloneDX 1.5 SBOM generation.
    #[cfg(feature = "sec")]
    {
        let sec_dir = base.join("sec_fixture");
        let fake_aws = format!("{}IOSFODNN7EXAMPLE99", concat!("AK", "IA"));
        let sec_setup = fs::create_dir_all(&sec_dir)
            .and_then(|()| fs::write(sec_dir.join("leak.env"), format!("AWS_KEY={fake_aws}\n")))
            .and_then(|()| {
                fs::write(
                    sec_dir.join("Cargo.lock"),
                    "[[package]]\nname = \"demo\"\nversion = \"1.2.3\"\n",
                )
            });
        if sec_setup.is_ok() {
            let scan_res = aa_sec::scan::run_scan(&sec_dir, Strictness::Normal);
            if scan_res.exit_code == 1 {
                checks.push(CheckResult::pass("selftest_sec_secret_caught"));
            } else {
                checks.push(CheckResult::fail(
                    "selftest_sec_secret_caught",
                    format!("expected exit_code 1, got {}", scan_res.exit_code),
                    Vec::new(),
                ));
            }
            let sbom_res = aa_sec::sbom::run_sbom(
                &sec_dir,
                Some(&sec_dir.join("sbom.cdx.json")),
                Strictness::Normal,
            );
            if sbom_res.exit_code == 0 && sec_dir.join("sbom.cdx.json").is_file() {
                checks.push(CheckResult::pass("selftest_sec_sbom_generated"));
            } else {
                checks.push(CheckResult::fail(
                    "selftest_sec_sbom_generated",
                    format!("sbom exit_code={}", sbom_res.exit_code),
                    Vec::new(),
                ));
            }
        }
    }

    // 9. `aa arch`: Fault-injected layer boundary violation + complexity ceiling caught.
    #[cfg(feature = "arch")]
    {
        let arch_dir = base.join("arch_fixture");
        let arch_setup = fs::create_dir_all(arch_dir.join("crates/aa-core/src"))
            .and_then(|()| {
                fs::write(
                    arch_dir.join("crates/aa-core/src/bad.rs"),
                    "use aa_cli::boom;\n",
                )
            })
            .and_then(|()| {
                fs::write(
                    arch_dir.join("deep.rs"),
                    "fn d() { { { { { { { { { { { x(); } } } } } } } } } } }\n",
                )
            });
        if arch_setup.is_ok() {
            let b_res = aa_arch::boundaries::run_boundaries(&arch_dir, None, Strictness::Normal);
            if b_res.exit_code == 1 {
                checks.push(CheckResult::pass("selftest_arch_boundary_caught"));
            } else {
                checks.push(CheckResult::fail(
                    "selftest_arch_boundary_caught",
                    format!("expected exit_code 1, got {}", b_res.exit_code),
                    Vec::new(),
                ));
            }
            let c_res = aa_arch::complexity::run_complexity(
                &arch_dir,
                aa_arch::complexity::ComplexityThresholds::default(),
                Strictness::Normal,
            );
            if c_res.exit_code == 1 {
                checks.push(CheckResult::pass("selftest_arch_complexity_caught"));
            } else {
                checks.push(CheckResult::fail(
                    "selftest_arch_complexity_caught",
                    format!("expected exit_code 1, got {}", c_res.exit_code),
                    Vec::new(),
                ));
            }
        }
    }

    if let Err(err) = fs::remove_dir_all(&base) {
        checks.push(CheckResult::degraded(
            "cleanup_scratch",
            format!("failed to remove scratch dir {}: {err}", base.display()),
        ));
    }

    EvidenceReceipt::finalize(
        "aa.selftest",
        started,
        Some(TargetInfo {
            path: base.display().to_string(),
            target_lang: None,
            content_blake3: None,
        }),
        checks,
        Vec::new(),
        Vec::new(),
        strictness,
    )
}

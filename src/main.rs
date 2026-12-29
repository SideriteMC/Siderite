//! Siderite's build and update commands. The server itself runs upstream's binaries directly.
mod compatibility;
mod upstream;

use anyhow::{Context, Result, bail, ensure};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const USAGE: &str = "cargo run --locked -- build [--dev] | check-upstream | update [COMMIT]";

fn main() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut args = env::args().skip(1);
    let mode = args.next();
    let rest = args.collect::<Vec<_>>();
    match (mode.as_deref(), rest.as_slice()) {
        (Some("build"), []) => build(root, true),
        (Some("build"), [flag]) if flag == "--dev" => build(root, false),
        (Some("check-upstream"), []) => upstream::update(root, None, false),
        (Some("update"), []) => upstream::update(root, None, true),
        (Some("update"), [sha]) => upstream::update(root, Some(sha), true),
        (None | Some("--help" | "-h"), []) => {
            println!("{USAGE}");
            Ok(())
        }
        _ => bail!("Usage: {USAGE}"),
    }
}

fn build(root: &Path, release: bool) -> Result<()> {
    let sha = upstream::pin(root)?;
    let source = root.join("horizon");
    let dist = root.join("dist");
    fs::create_dir_all(&dist)?;
    let profile = if release { "release" } else { "debug" };
    let out = dist.join(format!("{sha}-{profile}"));
    ensure!(
        !out.try_exists()?,
        "{} already exists. Move it before rebuilding.",
        out.display()
    );
    // A failed build never exposes a partially replaced set of server programs.
    let stage = tempfile::tempdir_in(&dist)?;
    verify(
        &source,
        &sha,
        &root.join("target/horizon"),
        stage.path(),
        release,
    )?;
    ensure!(
        upstream::pin(root)? == sha,
        "Horizon pin changed during build"
    );
    fs::rename(stage.path(), &out)?;
    println!("Verified server in {}", out.display());
    Ok(())
}

fn program(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}{}", env::consts::EXE_SUFFIX))
}

fn verify(source: &Path, sha: &str, target: &Path, stage: &Path, release: bool) -> Result<()> {
    upstream::check_source(source, sha)?;
    compatibility::check_game_version(source)?;
    println!("Checking Horizon {sha}");
    let sandbox = compatibility::Sandbox::new()?;
    let cargo = |task: &str, packages: &[&str]| -> Result<()> {
        let mut cmd = Command::new("cargo");
        cmd.current_dir(source)
            .env("CARGO_TARGET_DIR", target)
            .env("CARGO_INCREMENTAL", "0")
            .env("CARGO_PROFILE_DEV_DEBUG", "0")
            .env_remove("HORIZON_GAME_BUILD_ID")
            .arg(task)
            .arg("--locked")
            .args(packages);
        if task == "test" {
            sandbox.isolate_tests(&mut cmd)?;
        } else if release {
            cmd.arg("--release");
        }
        let status = cmd.status().context("starting Cargo in Horizon")?;
        ensure!(status.success(), "cargo {task} failed for {packages:?}");
        Ok(())
    };
    // Keep the two feature sets separate, as in Horizon's docs/hosting.md.
    cargo("build", &["-p", "horizon-server", "-p", "horizon-prepare"])?;
    cargo(
        "build",
        &[
            "-p",
            "horizon-game",
            "--no-default-features",
            "--bin",
            "horizon-client",
        ],
    )?;
    let bin = target.join(if release { "release" } else { "debug" });
    for (from, to) in [
        ("horizon-server", "horizon-server"),
        ("horizon-client", "horizon-engine"),
        ("horizon-prepare", "horizon-prepare"),
    ] {
        fs::copy(program(&bin, from), program(stage, to))
            .with_context(|| format!("staging {from}"))?;
    }
    upstream::stage_inputs(source, stage)?;
    fs::write(stage.join("NOTICE.md"), include_str!("../NOTICE.md"))?;
    fs::write(stage.join("HORIZON_REVISION"), format!("{sha}\n"))?;
    compatibility::smoke_test(stage)?;
    let mut tests = vec![
        "--lib",
        "-p",
        "horizon-server",
        "-p",
        "horizon-server-launch",
        "-p",
        "horizon-server-files",
        "--quiet",
    ];
    if cfg!(windows) {
        // These loopback deadlines also fail in isolation on unmodified d46e9fd29e.
        // Match only the four exact names. Linux CI runs the unfiltered suite.
        tests.extend([
            "--", "--exact",
            "--skip", "events::tests::reconnect_after_control_timeout_resumes_the_event_cursor",
            "--skip", "proxy::session::tests::a_send_the_client_does_not_take_is_cut_at_the_deadline",
            "--skip", "proxy::session::tests::a_stalled_disconnect_is_cut_though_the_session_is_already_marked_ended",
            "--skip", "proxy::session::tests::slow_send_cut_logs_warn_without_raw_ip",
        ]);
        println!(
            "Windows runs the portable suite. Linux CI covers four additional network deadlines."
        );
    }
    cargo("test", &tests)?;
    upstream::check_source(source, sha)
}

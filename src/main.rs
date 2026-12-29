//! Siderite's build and update commands.
mod compatibility;
mod overlay;
mod upstream;

use anyhow::{Context, Result, bail, ensure};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const USAGE: &str = "cargo run --locked -- build [--dev] | install NEW_DIRECTORY | workspace | check-upstream | update [COMMIT]";

fn main() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut args = env::args().skip(1);
    let mode = args.next();
    let rest = args.collect::<Vec<_>>();
    match (mode.as_deref(), rest.as_slice()) {
        (Some("build"), []) => build(root, true, None),
        (Some("install"), [dir]) => build(root, true, Some(env::current_dir()?.join(dir))),
        (Some("workspace"), []) => overlay::workspace(root),
        (Some("build"), [flag]) if flag == "--dev" => build(root, false, None),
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

fn build(root: &Path, release: bool, destination: Option<PathBuf>) -> Result<()> {
    let sha = upstream::pin(root)?;
    let source = root.join("horizon");
    let profile = if release { "release" } else { "debug" };
    let revision = upstream::git(root, &["rev-parse", "HEAD"])?;
    let out = destination.unwrap_or_else(|| {
        root.join("dist").join(format!(
            "siderite-{}-{}-{profile}",
            &revision[..12],
            &sha[..12]
        ))
    });
    let dist = out.parent().context("Missing installation parent")?;
    fs::create_dir_all(dist)?;
    ensure!(
        !out.try_exists()?,
        "{} already exists. Move it before rebuilding.",
        out.display()
    );
    // A failed build never exposes a partially replaced set of server programs.
    let stage = tempfile::tempdir_in(dist)?;
    verify(
        root,
        &source,
        &sha,
        &root.join("target/horizon"),
        stage.path(),
        release,
    )?;
    fs::write(
        stage.path().join("SIDERITE_REVISION"),
        format!("{revision}\n"),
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

fn verify(
    root: &Path,
    source: &Path,
    sha: &str,
    target: &Path,
    stage: &Path,
    release: bool,
) -> Result<()> {
    upstream::check_source(source, sha)?;
    compatibility::check_game_version(source)?;
    println!("Checking Horizon {sha}");
    let temp = tempfile::tempdir()?;
    let workspace = temp.path().join("engine");
    overlay::assemble(root, source, sha, &workspace)?;
    let result = verify_server(&workspace, sha, target, stage, release);
    overlay::remove(source, &workspace)?;
    result?;
    upstream::check_source(source, sha)
}

fn verify_server(
    source: &Path,
    sha: &str,
    target: &Path,
    stage: &Path,
    release: bool,
) -> Result<()> {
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
    cargo(
        "test",
        &[
            "-p",
            "siderite-plugin-sdk",
            "-p",
            "horizon-command",
            "--quiet",
        ],
    )?;
    cargo(
        "test",
        &["-p", "horizon-items", "--lib", "a_potion_named_item_id"],
    )?;
    // Keep the load clients and report reader compatible with the same pin.
    cargo(
        "test",
        &[
            "-p",
            "horizon-bots",
            "-p",
            "horizon-perf-format",
            "--bin",
            "horizon-bots",
            "--example",
            "crowd-report",
            "build::",
        ],
    )?;
    cargo(
        "test",
        &[
            "-p",
            "horizon-client-render",
            "-p",
            "horizon-client-lib",
            "--no-default-features",
            "--lib",
            "--",
            "--include-ignored",
            "streaming::admission::",
            "world::modified::",
            "lan::siderite::",
            "tab_sync_tests::",
            "lan::conn::siderite::",
            "lan::conn::lifecycle::",
            "region_player_records_share_logout_barrier",
            "autosaves_keep_snapshots_and_order_before_logout",
            "autosave_failures_recover_and_drop_drains_writes",
            "latency_tick_tests::",
            "vanish_leaks_tests::",
            "shared_frames_are_the_frames_compressed_here",
            "spawn_selection::crowd::",
            "few_players_cap_like_many",
            "lava_jump_tests::",
            "motion::tests::lava_tests::",
            "a_glide_tick_matches_vanilla_to_the_bit",
            "clock::siderite::",
            "tps_commands_are_always_in_the_network_tree",
            "a_lagged_tick_batch_does_not_teleport_a_fast_flyer_back",
        ],
    )?;
    cargo(
        "build",
        &[
            "-p",
            "horizon-server",
            "-p",
            "horizon-prepare",
            "-p",
            "siderite-plugin-sdk",
        ],
    )?;
    cargo(
        "build",
        &[
            "-p",
            "horizon-game",
            "--no-default-features",
            "--features",
            "upstream-parallel-mobs",
            "--bin",
            "horizon-client",
        ],
    )?;
    let bin = target.join(if release { "release" } else { "debug" });
    for (from, to) in [
        ("horizon-server", "horizon-server"),
        ("horizon-client", "horizon-engine"),
        ("horizon-prepare", "horizon-prepare"),
        ("siderite-plugin", "siderite-plugin"),
    ] {
        fs::copy(program(&bin, from), program(stage, to))
            .with_context(|| format!("staging {from}"))?;
    }
    upstream::stage_inputs(source, stage)?;
    fs::write(stage.join("NOTICE.md"), include_str!("../NOTICE.md"))?;
    fs::write(stage.join("HORIZON_REVISION"), format!("{sha}\n"))?;
    compatibility::smoke_test(stage)?;
    compatibility::check_plugins(stage, source)?;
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
    Ok(())
}

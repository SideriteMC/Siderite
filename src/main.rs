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
    let cargo = |dir: &Path, task: &str, packages: &[&str]| -> Result<()> {
        let mut cmd = Command::new("cargo");
        cmd.current_dir(source)
            .env("CARGO_TARGET_DIR", dir)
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
            if env::var("SIDERITE_PR_BUILD").as_deref() == Ok("1") {
                cmd.arg("--config").arg(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/tools/ci/pr-profile.toml"
                ));
            }
        }
        let status = cmd.status().context("starting Cargo in Horizon")?;
        ensure!(status.success(), "cargo {task} failed for {packages:?}");
        Ok(())
    };
    let parallel = release && env::var("SIDERITE_PARALLEL_BUILD").as_deref() == Ok("1");
    let test = |packages: &[&str]| cargo(target, "test", packages);
    let engine_tests = || {
        test(&[
            "-p",
            "siderite-plugin-sdk",
            "-p",
            "horizon-command",
            "--quiet",
        ])?;
        test(&["-p", "horizon-items", "--lib", "a_potion_named_item_id"])
    };
    // The client tests have a separate feature graph. Avoid serializing them
    // on the same debug output lock as the command, item and server tests.
    let client_tests = |dir: &Path| {
        cargo(
            dir,
            "test",
            &[
                "-p",
                "horizon-client-render",
                "-p",
                "horizon-client-lib",
                "--no-default-features",
                "--lib",
                "--",
                "streaming::admission::",
                "clock::siderite::",
                "tps_commands_are_always_in_the_network_tree",
                "a_lagged_tick_batch_does_not_teleport_a_fast_flyer_back",
            ],
        )
    };
    let server_tests = || test(&server_test_args());

    // The two release feature sets must stay separate. Give the tools their
    // own Cargo lock when building concurrently. Tests use the debug profile.
    let separate_tools = target.join("tools");
    let tools_target = if parallel {
        separate_tools.as_path()
    } else {
        target
    };
    let tools = || {
        cargo(
            tools_target,
            "build",
            &[
                "-p",
                "horizon-server",
                "-p",
                "horizon-prepare",
                "-p",
                "siderite-plugin-sdk",
            ],
        )
    };
    let engine = || {
        cargo(
            target,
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
        )
    };
    if parallel {
        std::thread::scope(|scope| -> Result<()> {
            let engine = scope.spawn(engine);
            let tools = scope.spawn(tools);
            let client = scope.spawn(|| client_tests(&target.join("client-tests")));
            engine_tests()?;
            server_tests()?;
            client.join().expect("client tests panicked")?;
            tools.join().expect("tools build panicked")?;
            engine.join().expect("engine build panicked")
        })?;
    } else {
        engine_tests()?;
        client_tests(target)?;
        tools()?;
        engine()?;
    }

    let profile = if release { "release" } else { "debug" };
    for (dir, from, to) in [
        (tools_target, "horizon-server", "horizon-server"),
        (target, "horizon-client", "horizon-engine"),
        (tools_target, "horizon-prepare", "horizon-prepare"),
        (tools_target, "siderite-plugin", "siderite-plugin"),
    ] {
        fs::copy(program(&dir.join(profile), from), program(stage, to))
            .with_context(|| format!("staging {from}"))?;
    }
    upstream::stage_inputs(source, stage)?;
    fs::write(stage.join("NOTICE.md"), include_str!("../NOTICE.md"))?;
    fs::write(stage.join("HORIZON_REVISION"), format!("{sha}\n"))?;
    compatibility::smoke_test(stage)?;
    compatibility::check_plugins(stage, source)?;
    if !parallel {
        server_tests()?;
    }
    Ok(())
}

fn server_test_args() -> Vec<&'static str> {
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
    tests
}

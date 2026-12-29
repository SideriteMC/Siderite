//! Exercise the assembled Siderite server without opening a world.
use super::program;
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use tempfile::TempDir;

const MINECRAFT: &str = "26.4.1";

pub fn check_game_version(source: &Path) -> Result<()> {
    let lock: Value = serde_json::from_slice(&fs::read(source.join("research-lock.json"))?)?;
    let version = &lock["minecraft"]["version"];
    ensure!(
        version == MINECRAFT,
        "Horizon targets {version}. Review client, world and resource compatibility before leaving {MINECRAFT}"
    );
    Ok(())
}

pub struct Sandbox(TempDir);

const HOMES: &[&str] = &[
    "HORIZON_HOME",
    "HORIZON_LAUNCHER_HOME",
    "XDG_DATA_HOME",
    "XDG_CONFIG_HOME",
];

impl Sandbox {
    pub fn new() -> Result<Self> {
        let dir = tempfile::tempdir()?;
        for key in HOMES {
            fs::create_dir(dir.path().join(key))?;
        }
        Ok(Self(dir))
    }

    pub fn isolate(&self, command: &mut Command) {
        for key in HOMES {
            command.env(key, self.0.path().join(key));
        }
        command
            .env("HORIZON_LAUNCHER_NO_SELF_UPDATE", "1")
            .env("HORIZON_NO_AUDIO", "1")
            .env_remove("HORIZON_SESSION_FILE")
            .env_remove("HORIZON_BACKUPS_PATH");
    }

    pub fn isolate_tests(&self, command: &mut Command) -> Result<()> {
        self.isolate(command);
        // The backup tests compare the returned canonical path with the temp root.
        // Give both the same representation, including Windows' extended path prefix.
        let temp = self.0.path().canonicalize()?;
        command
            .env("TMP", &temp)
            .env("TEMP", &temp)
            .env("TMPDIR", temp);
        Ok(())
    }

    fn run(&self, mut cmd: Command) -> Result<Vec<u8>> {
        self.isolate(&mut cmd);
        let output = cmd
            .current_dir(self.0.path())
            .stdin(Stdio::null())
            .output()
            .with_context(|| format!("running {:?}", cmd.get_program()))?;
        ensure!(
            output.status.success(),
            "{:?} failed ({}): {}{}",
            cmd.get_program(),
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(output.stdout)
    }
}

fn launch_api(bin: &Path, name: &str, required: &[&str]) -> Result<Value> {
    let sandbox = Sandbox::new()?;
    let mut cmd = Command::new(program(bin, name));
    if name == "horizon-engine" {
        cmd.arg("--game-dir").arg(sandbox.0.path());
    }
    cmd.arg("--launch-api");
    let api: Value = serde_json::from_slice(&sandbox.run(cmd)?)
        .with_context(|| format!("invalid {name} launch API"))?;
    ensure!(
        api["minecraft"] == MINECRAFT,
        "{name} targets {}",
        api["minecraft"]
    );
    let options = api["options"]
        .as_array()
        .context("missing launch options")?;
    for key in required {
        ensure!(
            options.iter().any(|opt| opt["name"] == *key),
            "{name} lost {key}"
        );
    }
    Ok(api)
}

pub fn smoke_test(bin: &Path) -> Result<()> {
    let prepare = launch_api(
        bin,
        "horizon-prepare",
        &["--prepare", "--root", "--output", "--check"],
    )?;
    ensure!(
        prepare["java_major"] == 25 && prepare["schema"] == 7 && prepare["output_version"] == 6,
        "Review resource preparation changes before updating: {prepare}"
    );
    let engine = launch_api(bin, "horizon-engine", &["--game-dir", "--resources"])?;
    ensure!(
        engine["server_mod_http"] == 1,
        "Engine lacks the supervisor's HTTP policy support"
    );

    // Exercise the real dedicated entry point without opening a world or accepting the EULA.
    let game = Sandbox::new()?;
    let mut init = Command::new(program(bin, "horizon-engine"));
    init.arg("--game-dir")
        .arg(game.0.path())
        .args(["--dedicated", "--initSettings"]);
    game.run(init)?;
    for (file, expected) in [
        ("server.properties", "online-mode=true"),
        ("eula.txt", "eula=false"),
    ] {
        let text = fs::read_to_string(game.0.path().join(file))?;
        ensure!(
            text.lines().any(|line| line == expected),
            "Expected {expected} in {file}"
        );
    }

    let server = Sandbox::new()?;
    let dir = server.0.path().join("instance");
    fs::create_dir(&dir)?;
    fs::write(
        dir.join("server.toml"),
        "[server]\nport = 25575\nonline_mode = true\n[updates]\nauto_download = true\n",
    )?;
    let config = |args: &[&str]| -> Result<Value> {
        let mut cmd = Command::new(program(bin, "horizon-server"));
        cmd.arg("--dir")
            .arg(&dir)
            .arg("config")
            .args(args)
            .arg("--json");
        Ok(serde_json::from_slice(&server.run(cmd)?)?)
    };
    config(&["set", "world.difficulty=hard"])?;
    let saved = config(&[])?;
    ensure!(
        saved["world"]["difficulty"] == "hard"
            && saved["server"]["port"] == 25575
            && saved["server"]["online_mode"] == true
            && saved["engine"]["parallel_tick"] == true
            && saved["updates"].get("auto_download").is_none(),
        "Supervisor did not preserve the server configuration"
    );
    println!("Passed both launch APIs, dedicated initialization and supervisor configuration");
    Ok(())
}

pub fn check_plugins(bin: &Path, source: &Path) -> Result<()> {
    let sandbox = Sandbox::new()?;
    let plugin = || Command::new(program(bin, "siderite-plugin"));
    let mut examples = plugin();
    examples.arg("check").arg(source.join("examples/plugins"));
    let report = String::from_utf8(sandbox.run(examples)?)?;
    ensure!(
        report.contains("welcome 1.0.0") && report.contains("3 enabled"),
        "Missing example plugins: {report}"
    );
    let mut new = plugin();
    new.args(["new", "probe"]);
    sandbox.run(new)?;
    let mut check = plugin();
    check.arg("check");
    ensure!(
        String::from_utf8(sandbox.run(check)?)?.contains("probe 1.0.0"),
        "Plugin scaffold failed validation"
    );
    // The host must actually load plugins, including before --initSettings
    // opens a world. A standalone validator could pass with a missing bridge.
    let init = || {
        let mut cmd = Command::new(program(bin, "horizon-engine"));
        cmd.arg("--game-dir")
            .arg(sandbox.0.path())
            .args(["--dedicated", "--initSettings"]);
        cmd
    };
    sandbox.run(init())?;
    fs::write(sandbox.0.path().join("plugins/probe.toml"), "api = [")?;
    let err = sandbox
        .run(init())
        .expect_err("Engine accepted invalid plugin");
    ensure!(
        err.to_string().contains("plugin load refused"),
        "Unexpected startup failure: {err}"
    );
    Ok(())
}

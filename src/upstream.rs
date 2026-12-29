//! The Git link is the only version pin. A candidate gets its own worktree and Cargo target.
use anyhow::{Context, Result, ensure};
use std::fs;
use std::path::Path;
use std::process::Command;

const REPO: &str = "https://github.com/horizon-rust/horizon.git";

pub(crate) fn git(dir: &Path, args: &[&str]) -> Result<String> {
    let result = Command::new("git").current_dir(dir).args(args).output()?;
    ensure!(
        result.status.success(),
        "git {args:?} in {} failed: {}",
        dir.display(),
        String::from_utf8_lossy(&result.stderr).trim()
    );
    Ok(String::from_utf8(result.stdout)?.trim().to_owned())
}

pub fn pin(root: &Path) -> Result<String> {
    git(root, &["rev-parse", "--verify", ":horizon"])
}

// Keep preparation independent of the next checkout. Horizon hashes the complete
// Java source set. Never copy a user's compiled exporters, jars or resource cache.
pub fn stage_inputs(source: &Path, stage: &Path) -> Result<()> {
    let files = git(
        source,
        &[
            "ls-files",
            "-z",
            "--error-unmatch",
            "--",
            "research-lock.json",
            "LICENSE",
            "LICENSES/*.txt",
            "THIRD_PARTY_NOTICES.md",
            "crates/horizon-prepare/src/exporters.rs",
            "mods/horizon/src/test/java/*.java",
        ],
    )?;
    for path in files.split_terminator('\0') {
        let input = source.join(path);
        ensure!(
            input.symlink_metadata()?.is_file(),
            "Expected an ordinary file: {path}"
        );
        let out = stage.join(path);
        fs::create_dir_all(out.parent().context("missing output directory")?)?;
        fs::copy(input, out).with_context(|| format!("copying {path}"))?;
    }
    Ok(())
}

pub fn check_source(source: &Path, sha: &str) -> Result<()> {
    ensure!(
        source.join(".git").exists() && git(source, &["rev-parse", "HEAD"])? == sha,
        "Expected Horizon {sha}. Run git submodule update --init --checkout -- horizon"
    );
    ensure!(
        git(
            source,
            &["status", "--porcelain", "--untracked-files=normal"]
        )?
        .is_empty(),
        "Horizon has local changes. Keep Siderite changes outside horizon/"
    );
    Ok(())
}

fn candidate(revision: Option<&str>, source: &Path) -> Result<String> {
    if let Some(sha) = revision {
        ensure!(
            sha.len() == 40 && sha.bytes().all(|c| c.is_ascii_hexdigit()),
            "Use a full commit SHA"
        );
        return Ok(sha.to_ascii_lowercase());
    }
    let head = git(
        source,
        &["ls-remote", "--exit-code", REPO, "refs/heads/main"],
    )?;
    Ok(head
        .split_once('\t')
        .context("Missing Horizon main")?
        .0
        .to_owned())
}

pub fn update(root: &Path, revision: Option<&str>, stage: bool) -> Result<()> {
    let source = root.join("horizon");
    let old = pin(root)?;
    check_source(&source, &old)?;
    let new = candidate(revision, &source)?;
    if old == new {
        println!("Horizon is already pinned to {old}");
        return Ok(());
    }
    println!("Candidate: https://github.com/horizon-rust/horizon/compare/{old}...{new}");
    git(&source, &["fetch", "--no-tags", "--depth=1", REPO, &new])?;
    trial(root, &old, &new, stage)
}

fn trial(root: &Path, old: &str, new: &str, stage: bool) -> Result<()> {
    let source = root.join("horizon");
    fs::create_dir_all(root.join("target"))?;
    let temp = tempfile::tempdir_in(root.join("target"))?;
    let checkout = temp.path().join("source");
    let path = checkout.to_str().context("Non-UTF-8 worktree path")?;
    git(&source, &["worktree", "add", "--detach", path, new])?;
    let result = super::verify(
        root,
        &checkout,
        new,
        &temp.path().join("target"),
        temp.path(),
        true,
    );
    let cleanup = git(&source, &["worktree", "remove", path]);
    result.context("Candidate failed. The Siderite pin is unchanged")?;
    cleanup?;
    if !stage {
        println!("Candidate {new} passed. The Siderite pin is unchanged.");
        return Ok(());
    }
    // Recheck after the slow build so a concurrent edit cannot get silently staged.
    ensure!(pin(root)? == old, "The pin changed during verification");
    check_source(&source, old)?;
    git(&source, &["switch", "--detach", new])?;
    if let Err(error) = git(root, &["add", "--", "horizon"]) {
        git(&source, &["switch", "--detach", old])?;
        return Err(error);
    }
    println!("Verified and staged Horizon {new}. Review with git diff --cached --submodule=short");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejected_update_preserves_checkout_pin_and_existing_build() -> Result<()> {
        // A real local submodule. No network or player files.
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let repo = root.join("repo");
        git(root, &["init", "-q"])?;
        git(root, &["init", "-q", "repo"])?;
        git(&repo, &["config", "user.name", "Fixture"])?;
        git(&repo, &["config", "user.email", "fixture@example.invalid"])?;
        let commit = |version: &str| -> Result<String> {
            fs::write(
                repo.join("research-lock.json"),
                format!(r#"{{"minecraft":{{"version":"{version}"}}}}"#),
            )?;
            git(&repo, &["add", "research-lock.json"])?;
            git(&repo, &["commit", "--no-gpg-sign", "-qm", version])?;
            git(&repo, &["rev-parse", "HEAD"])
        };
        let old = commit("stable")?;
        let new = commit("unsupported")?;
        let conflict = commit("26.4.1")?;
        fs::create_dir(root.join("siderite"))?;
        fs::write(
            root.join("siderite/integration.patch"),
            "--- a/engine.rs\n+++ b/engine.rs\n@@ -1 +1 @@\n-previous\n+changed\n",
        )?;
        git(
            root,
            &[
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "add",
                "./repo",
                "horizon",
            ],
        )?;
        let source = root.join("horizon");
        git(&source, &["switch", "--detach", &old])?;
        git(root, &["add", "horizon"])?;
        fs::create_dir(root.join("dist"))?;
        fs::write(root.join("dist/server"), "previous build")?;
        let err = trial(root, &old, &new, true).unwrap_err();
        assert!(
            err.root_cause().to_string().contains("unsupported"),
            "{err:#}"
        );
        let err = trial(root, &old, &conflict, true).unwrap_err();
        assert!(err.to_string().contains("pin is unchanged"), "{err:#}");
        assert!(format!("{err:#}").contains("engine.rs"), "{err:#}");
        assert_eq!(pin(root)?, old);
        check_source(&source, &old)?;
        assert_eq!(git(&source, &["worktree", "list"])?.lines().count(), 1);
        assert_eq!(
            fs::read_to_string(root.join("dist/server"))?,
            "previous build"
        );
        Ok(())
    }
}

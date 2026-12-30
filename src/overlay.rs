//! Assemble Siderite in a fresh detached checkout. Never patch the submodule.
use crate::upstream::{self, git};
use anyhow::{Context, Result, ensure};
use std::fs;
use std::path::Path;

pub fn workspace(root: &Path) -> Result<()> {
    let source = root.join("horizon");
    let sha = upstream::pin(root)?;
    upstream::check_source(&source, &sha)?;
    let out = root.join("target/siderite");
    assemble(root, &source, &sha, &out)?;
    println!("Plugin development workspace at {}", out.display());
    Ok(())
}

pub fn assemble(root: &Path, source: &Path, sha: &str, out: &Path) -> Result<()> {
    ensure!(!out.try_exists()?, "{} already exists", out.display());
    let path = out.to_str().context("Non-UTF-8 worktree path")?;
    git(source, &["worktree", "add", "-q", "--detach", path, sha])?;
    if let Err(e) = apply(root, out) {
        remove(source, out)?;
        return Err(e.context("Horizon is incompatible with the Siderite layer"));
    }
    Ok(())
}

pub fn remove(source: &Path, out: &Path) -> Result<()> {
    let path = out.to_str().context("Non-UTF-8 worktree path")?;
    git(source, &["worktree", "remove", "--force", path])?;
    Ok(())
}

fn apply(root: &Path, out: &Path) -> Result<()> {
    // Git applies the entire patch atomically, without fuzz or three-way merging.
    // --index also rejects a mismatch between the checkout and its index.
    let patch = root.join("siderite/integration.patch");
    git(
        out,
        &[
            "apply",
            "--index",
            patch.to_str().context("Non-UTF-8 patch path")?,
        ],
    )?;
    // Enumerate only versioned files. No local plugins, caches or developer binaries.
    let paths = git(
        root,
        &[
            "ls-files",
            "-z",
            "--error-unmatch",
            "--",
            "siderite/modules/",
            "crates/siderite-plugin-sdk/",
            "examples/plugins/",
            "tools/siderite_plugin.py",
            "tools/siderite_plugin_smoke.py",
        ],
    )?;
    for path in paths.split_terminator('\0') {
        let input = root.join(path);
        ensure!(
            input.symlink_metadata()?.is_file(),
            "Expected an ordinary file: {path}"
        );
        let relative = path.strip_prefix("siderite/modules/").unwrap_or(path);
        let dest = out.join(relative);
        let parent = dest.parent().context("Missing output directory")?;
        fs::create_dir_all(parent)?;
        ensure!(
            parent.canonicalize()?.starts_with(out.canonicalize()?),
            "Path outside workspace: {relative}"
        );
        let mut file = fs::File::create_new(&dest)
            .with_context(|| format!("Siderite file collides with upstream: {relative}"))?;
        std::io::copy(&mut fs::File::open(input)?, &mut file)?;
    }
    Ok(())
}

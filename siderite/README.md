# Maintaining the Siderite layer

The initial port comes from Siderite `e213a2930c` and targets Horizon `d46e9fd29e`.
The gitlink at the repository root is authoritative. Never edit the submodule.

1. Run `cargo run --locked -- workspace` to create `target/siderite`. Keep your
   own source files and plugins outside this disposable worktree.
2. Edit new modules in `siderite/modules/`, the SDK in `crates/siderite-plugin-sdk/`
   and examples in `examples/plugins/`. The builder copies tracked files into
   the worktree and refuses to replace an upstream file. Stage new files before
   verifying. Recreate the workspace after changing these inputs.
3. For changes to upstream files, edit the generated worktree and run
   `git -C target/siderite diff HEAD --binary --output=../../siderite/integration.patch`.
   Review that diff. Only integration changes to existing upstream files belong
   in the patch. Leave new Rust modules out of the generated worktree's index.
4. Run `cargo run --locked -- build` for a fresh assembly and the release checks.
   After saving your changes outside the generated worktree, remove it with
   `git -C horizon worktree remove --force ../target/siderite`. This discards
   edits inside the generated copy.

For an incompatible upstream revision, keep the current pin. Use a separate
detached worktree of the candidate to resolve each rejected change. Check the
upstream implementation before carrying an old workaround forward. Regenerate
the patch there and retry `cargo run --locked -- update <full-commit-sha>`.
Review the patch and pin together. A failed trial preserves the previous pin
and distribution.

The layer keeps Horizon's region ownership, item provenance and native save
callbacks on the full save transaction. Ordinary dedicated saves can submit
bounded batches first. After 100 ticks the full transaction runs even if edits
are still arriving. The fast path for parallel mob preparation also defers to
the normal loop when a mod can supply a ladder hook.

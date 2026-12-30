# Contributing to Siderite

Check the [open issues](https://github.com/SideriteMC/Siderite/issues) and
pull requests before claiming an issue. Keep one change per pull request,
link its issue and use the [template](.github/pull_request_template.md).
Follow [Horizon’s contribution guide](https://github.com/horizon-rust/horizon/blob/d46e9fd29e1ee8e2739beabab7a3b86544baaaa2/CONTRIBUTING.md) for engine
changes and [Siderite's integration guide](siderite/README.md) for the
source layout. Keep the pinned submodule clean.

## Checks

Run these from a recursive checkout with the [build prerequisites](README.md#build-from-source).

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run --locked -- workspace
python3 -m unittest discover -s tests -v
cargo run --locked -- build
```

The workspace command creates the disposable source tree needed by the plugin
tests. The build command verifies the server, engine, resource preparer and
plugin CLI. Document the results and any skipped checks. For gameplay changes,
also include the relevant vanilla comparison and a demonstration on the
tested commit. Never commit game data, compiled binaries or private saves.

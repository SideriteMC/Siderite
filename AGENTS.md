# Siderite

Read [CONTRIBUTING.md](CONTRIBUTING.md) and [the integration guide](siderite/README.md).
The server targets Java Edition 26.4.1. The upstream project and its engineering
rules are in [horizon/AGENTS.md](https://github.com/horizon-rust/horizon/blob/d46e9fd29e1ee8e2739beabab7a3b86544baaaa2/AGENTS.md).
Keep that submodule clean. Use `cargo run --locked -- workspace` for a disposable
engine checkout.

Check linked and open pull requests before starting. Claim an available issue
with `🤖 Agent: /claim` and release it with `🤖 Agent: /unclaim` when stopping.
Mark agent issues, comments and reviews with `🤖 Agent:` once at the start.
End a pull request body with that mark, the model, tool and work performed.
Keep game files, credentials, prepared resources and player data out of Git.
Use isolated temporary directories and the safeguards in the upstream guide
for every server, client or launcher run.

# Siderite

Siderite is a **Minecraft Java Edition 26.4.1 dedicated server** in Rust. Players
can join with a vanilla client. The server builds on a pinned revision of
[Horizon](https://github.com/horizon-rust/horizon). Java is used for resource
preparation. The running server uses no JVM.

**[Download Siderite 0.2.0](https://github.com/SideriteMC/Siderite/releases/tag/v0.2.0)** · [Linux setup](#linux-download) · [Installers](#installers) · [Benchmarks](BENCHMARKS.md) · [Known gaps](KNOWN-GAPS.md) · [Changelog](CHANGELOG.md)

This is an early release. Start with a new world or a copy of your save.
Back up your original world separately and prepare fresh 26.4.1 resources.
Paper, Bukkit and Spigot JARs are unsupported.

## Server features

- Check latency with `/ping` and toggle your own health display with `/tpsbar`.
  Admins can use `/tps` or toggle bars for other players. Region-threaded servers
  retain Horizon's per-region TPS report. `/mspt` remains available.
- [Install TOML plugins or write Rust plugins](docs/plugins.md). Run
  `siderite-plugin check plugins` before using `splugins reload` in the console.
- Parallel ticking defaults to on. Terrain admission adapts to tick time,
  large autosaves spread chunk work over several ticks and fast flight accounts
  for slow server ticks. Elytra can glide in lava. Legacy potion IDs are repaired
  when reading and saving inventories.
- Horizon supplies the optional [item ledger](https://github.com/horizon-rust/horizon/blob/d46e9fd29e1ee8e2739beabab7a3b86544baaaa2/docs/antidupe.md),
  backups, web panel and chat, player and world hooks.

## Linux download

Download the `.tar.gz` matching `uname -m` (`x86_64` or `aarch64`) and
`SHA256SUMS` from the [release](https://github.com/SideriteMC/Siderite/releases/tag/v0.2.0).
Keep them together in a fresh directory. Use your own Minecraft Java Edition
26.4.1 installation, played once, the matching server JAR and JDK 25. On a
headless machine you can also copy the prepared `resources` folder from
your desktop and skip the preparation command.

```sh
sha256sum --check --ignore-missing SHA256SUMS
server="$HOME/SideriteServer-0.2.0"
mkdir -p "$server/bin"
tar -xzf "siderite-server-linux-$(uname -m).tar.gz" -C "$server/bin"
"$server/bin/horizon-prepare" --prepare --server-jar /path/to/server.jar --output "$server/resources"
"$server/bin/horizon-server" --dir "$server" init
"$server/bin/horizon-server" --dir "$server" run
```

Replace the JAR path with your own. Keep the unpacked files together.
Review the [Minecraft EULA](https://aka.ms/MinecraftEULA) at setup.
After `Done`, join with Java Edition 26.4.1 at `localhost:25565` on the same
machine. Type `stop` in the console to save and shut down. To restart, rerun
the final command.

## Build from source

Install Git, [stable Rust](https://rustup.rs/) 1.95 or newer and a native linker.
On Windows use the Visual Studio C++ Build Tools and Windows SDK. On Linux and
macOS install the platform's C/C++ development tools.
Linux ARM64 source builds also need LLVM's `lld` package. Leave `RUSTFLAGS`
unset or include `-Clink-arg=-fuse-ld=lld` in your override.

```sh
git clone --branch main --recurse-submodules https://github.com/SideriteMC/Siderite.git
cd Siderite
cargo run --locked -- build
```

To rebuild this release exactly, use `--branch v0.2.0` in place of `--branch main`.
GitHub's automatic source archives omit the Horizon submodule.

Already cloned? Run `git submodule update --init --checkout -- horizon` after switching
branches or pulling changes. For an unoptimized local build, run
`cargo run --locked -- build --dev`. Both build modes run the server tests and
exercise all four programs. Use the `-debug` folder in the commands below
when working with a development build.

**Windows coverage.** Four loopback network tests fail in isolation on Windows
at Horizon revision `d46e9fd29e`. One checks control reconnection and three
check stalled proxy sends. Windows runs the rest of the suite. The four exact
names are listed in [src/main.rs](src/main.rs). Treat these behaviors as
unverified on Windows and require the unfiltered Linux CI run before deploying an update.

The command prints the verified directory under `dist/siderite-<Siderite SHA>-<Horizon SHA>-release`
(or `-debug`). Each SHA uses 12 characters. It refuses to overwrite an existing build. Keep its four programs
together. Use a separate directory for the world, configuration and prepared files.

## Installers

For a verified build in a new directory, run `cargo run --locked -- install <new-directory>`.
On Windows, `.\install.ps1 -Prefix "$HOME\SideriteServer"` installs into `bin` under that
folder. On Linux, use `PREFIX="$HOME/SideriteServer" bash install.sh`. Pick a new
prefix for each upgrade, then switch the stopped server to the new binaries.

On Ubuntu, Debian or Fedora, running `bash install.sh` without `PREFIX` also installs
dependencies, prepares resources from Mojang and starts a server in
`~/SideriteServer-26.4.1`. Run as a non-root user with sudo access. Review the
[Minecraft EULA](https://aka.ms/MinecraftEULA) first. Set `HORIZON_EULA=true`
only if you agree. This quick start uses online authentication and no whitelist.

For Pterodactyl, import the [server egg](packaging/server/siderite-egg.json).
It fetches `main` and the exact Horizon pin, verifies the server, and prepares
resources before replacing the managed binaries. Accept the EULA in Startup
if you agree. The panel owns the port. Reinstalling keeps the previous binaries
in a hidden backup directory and leaves the world, configuration and plugins in place.

## Start a server

Use your own licensed Minecraft Java Edition 26.4.1 installation, played once,
the matching vanilla server JAR and JDK 25. Each build includes Horizon's
exporter sources. Java is only required for preparation.

From the Siderite checkout, with the path to your own JAR substituted, run the
following on Linux or macOS.

```sh
bin="$PWD/dist/siderite-$(git rev-parse --short=12 HEAD)-$(git -C horizon rev-parse --short=12 HEAD)-release"
server="$HOME/SideriteServer"
mkdir -p "$server"
"$bin/horizon-prepare" --prepare --server-jar /path/to/server.jar --output "$server/resources"
"$bin/horizon-server" --dir "$server" init
"$bin/horizon-server" --dir "$server" run
```

In Windows PowerShell, use these commands.

```powershell
$bin = Join-Path $PWD "dist/siderite-$(git rev-parse --short=12 HEAD)-$(git -C horizon rev-parse --short=12 HEAD)-release"
$server = Join-Path $HOME 'SideriteServer'
New-Item -ItemType Directory -Force -Path $server | Out-Null
& "$bin/horizon-prepare.exe" --prepare --server-jar "$HOME/Downloads/server.jar" --output "$server/resources"
& "$bin/horizon-server.exe" --dir $server init
& "$bin/horizon-server.exe" --dir $server run
```

Review the [Minecraft EULA](https://aka.ms/MinecraftEULA) at setup. Leave account
verification on and add your account to the whitelist. Once the server reports
`Done`, join at `localhost:25565` if you kept the default port. Type `stop` to
save and shut down. For subsequent starts use only the last command.
See [Horizon hosting](https://github.com/horizon-rust/horizon/blob/d46e9fd29e1ee8e2739beabab7a3b86544baaaa2/docs/hosting.md) for server settings.

### Adaptive terrain loading

On dedicated Siderite servers, `view-distance` is the maximum normal generated
view. Each player keeps terrain according to their current client view (or
plugin-set view), with a floor at the server's simulation distance, capped by
`view-distance`. The usual client tracking and lighting margins remain. For
example, view 32, simulation 10 and a client requesting 8 keep a generated
loading radius of 10 plus the two-chunk FULL margin rather than 32 plus two.
A player requesting 32 still receives the configured maximum. Neither simulation
distance nor separately forced, portal, spawn or viewed-area tickets change.
The optional `max_view_distance` saved-only far ring is not a generation request.

This Siderite policy changes the upstream vanilla loading footprint outside
the configured simulation range; integrated and LAN worlds keep their previous
behavior. Set `SIDERITE_ADAPTIVE_VIEW_DISTANCE=0` in the server process
environment before startup to restore the upstream fixed loading radius.


## Update Horizon

The Git submodule at `horizon/` is the version pin. The build tool applies the
Siderite changes, including locked SDK dependencies, to a disposable worktree.
Both local builds and update trials use this process. A push to Horizon cannot
replace a running server. Legacy `updates.auto_download` settings are ignored.
The stock supervisor's update, rollback and panel installation paths are disabled.

| Command | Effect |
| --- | --- |
| `cargo run --locked -- check-upstream` | Compare the pin with Horizon main. Test a new revision in a temporary checkout without staging it. |
| `cargo run --locked -- update` | Test the latest Horizon main and stage the submodule change only if it passes. |
| `cargo run --locked -- update <full-commit-sha>` | Test and stage a specific reviewed revision. |
| `git diff --cached --submodule=short` | Review the old and new revisions before committing. |

Run updates on a development machine. They compile and execute upstream code.
Each candidate uses its own checkout and Cargo target. The checks cover the
Minecraft version, patch application, file collisions, locked builds, server tests,
command permissions, plugin validation, terrain pacing, potion recovery, both launch APIs,
resource format, dedicated server initialization and a configuration round trip.
A new Minecraft version requires explicit review in [the compatibility checks](src/compatibility.rs).
The checks use temporary server directories and leave the EULA unaccepted.

After a successful update, review the upstream comparison, commit the pin and
build the new release. The [CI workflow](.github/workflows/server.yml) verifies
the pin on pushes and pull requests. Its weekly upstream check runs once this
workflow is on the default branch. It cannot change the pin or deploy.

**Before deployment**, back up the stopped server and test a copy of the world
with the new binaries and a matching client. The automated checks do not load a
live world or test every gameplay path. Keep the prior build, its prepared
resources and the pre-upgrade backup together. To roll back, stop the new
server and use that prior set. Avoid opening an upgraded save with older binaries.

To discard a staged update, run `git restore --staged -- horizon` followed by
`git submodule update --init --checkout -- horizon`. For a committed update,
revert the pin commit, then run the same submodule command.

## Where the code lives

| Responsibility | Source |
| --- | --- |
| Siderite build and packaging | [src/main.rs](src/main.rs) |
| Candidate checkout and promotion | [src/upstream.rs](src/upstream.rs) |
| Siderite compatibility requirements | [src/compatibility.rs](src/compatibility.rs) |
| Server CLI, supervisor, backups and panel | [horizon-server](https://github.com/horizon-rust/horizon/tree/d46e9fd29e1ee8e2739beabab7a3b86544baaaa2/crates/horizon-server/src/) |
| Configuration, executable discovery and launch | [horizon-server-launch](https://github.com/horizon-rust/horizon/tree/d46e9fd29e1ee8e2739beabab7a3b86544baaaa2/crates/horizon-server-launch/src/) |
| Headless engine and dedicated entry point | [horizon-game](https://github.com/horizon-rust/horizon/tree/d46e9fd29e1ee8e2739beabab7a3b86544baaaa2/crates/horizon-game/) and [dedicated](https://github.com/horizon-rust/horizon/tree/d46e9fd29e1ee8e2739beabab7a3b86544baaaa2/crates/horizon-client/src/game/interface/dedicated/) |
| Server properties, EULA, bans and whitelist | [horizon-server-files](https://github.com/horizon-rust/horizon/tree/d46e9fd29e1ee8e2739beabab7a3b86544baaaa2/crates/horizon-server-files/) |
| Resource preparation | [horizon-prepare](https://github.com/horizon-rust/horizon/tree/d46e9fd29e1ee8e2739beabab7a3b86544baaaa2/crates/horizon-prepare/) |

Keep Siderite code outside `horizon/`. The [SDK](crates/siderite-plugin-sdk) uses
Horizon hooks. [Additional Rust modules](siderite/modules) mirror their build
paths. The [integration patch](siderite/integration.patch) connects them to
private engine code in the build copy. See [maintaining the layer](siderite/README.md).
The full upstream workspace is present
because the server shares engine code with the client. Only the server programs
are packaged. The engine is Horizon's `horizon-client` built by `horizon-game`
with default features disabled and packaged as `horizon-engine`.

## Credits

Built on the work of the [Horizon Team and contributors](https://github.com/horizon-rust/horizon/graphs/contributors).
See [NOTICE.md](NOTICE.md), the [LGPL-3.0-or-later license](https://github.com/horizon-rust/horizon/blob/d46e9fd29e1ee8e2739beabab7a3b86544baaaa2/LICENSE),
[earlier MIT work](https://github.com/horizon-rust/horizon/blob/d46e9fd29e1ee8e2739beabab7a3b86544baaaa2/LICENSES/MIT.txt) and [third-party notices](https://github.com/horizon-rust/horizon/blob/d46e9fd29e1ee8e2739beabab7a3b86544baaaa2/THIRD_PARTY_NOTICES.md).

Siderite is independent of the Horizon Team. No Mojang files are distributed.
NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.
Minecraft is a trademark of Mojang Synergies AB.

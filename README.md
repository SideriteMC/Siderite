# Siderite

This branch builds the **Minecraft Java Edition 26.4.1 dedicated server** from
[Horizon](https://github.com/horizon-rust/horizon). Siderite pins one upstream
commit and verifies its three server programs together. Players connect with a
matching vanilla client.

This is the clean server base. The Siderite plugin SDK, gameplay changes and installers
on [Siderite main](https://github.com/SideriteMC/Siderite/tree/main) are outside this build.

## Build from source

Install Git, [stable Rust](https://rustup.rs/) 1.95 or newer and a native linker.
On Windows use the Visual Studio C++ Build Tools and Windows SDK. On Linux and
macOS install the platform's C/C++ development tools.

```sh
git clone --branch readme-only --recurse-submodules https://github.com/SideriteMC/Siderite.git
cd Siderite
cargo run --locked -- build
```

Already cloned? Run `git submodule update --init --checkout -- horizon` after switching
branches or pulling changes. For an unoptimized local build, run
`cargo run --locked -- build --dev`. Both build modes run the server tests and
exercise all three programs. Use the `-debug` folder in the commands below
when working with a development build.

**Windows coverage.** Four loopback network tests fail in isolation on Windows
at Horizon revision `d46e9fd29e`. One checks control reconnection and three
check stalled proxy sends. Windows runs the rest of the suite. The four exact
names are listed in [src/main.rs](src/main.rs). Treat these behaviors as
unverified on Windows and require the unfiltered Linux CI run before deploying an update.

The command prints the verified directory under `dist/<Horizon commit>-release`
(or `-debug`). It refuses to overwrite an existing build. Keep its three programs
together. Use a separate directory for the world, configuration and prepared files.

## Start a server

Use your own licensed Minecraft Java Edition 26.4.1 installation, played once,
the matching vanilla server JAR and JDK 25. Each build includes Horizon's
exporter sources. Java is only required for preparation.

From the Siderite checkout, with the path to your own JAR substituted, run the
following on Linux or macOS.

```sh
bin="$PWD/dist/$(git -C horizon rev-parse HEAD)-release"
server="$HOME/SideriteServer"
mkdir -p "$server"
"$bin/horizon-prepare" --prepare --server-jar /path/to/server.jar --output "$server/resources"
"$bin/horizon-server" --dir "$server" init
"$bin/horizon-server" --dir "$server" run
```

In Windows PowerShell, use these commands.

```powershell
$bin = Join-Path $PWD "dist/$(git -C horizon rev-parse HEAD)-release"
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
See [Horizon hosting](https://github.com/horizon-rust/horizon/blob/main/docs/hosting.md) for server settings.

## Update Horizon

The Git submodule at `horizon/` is the version pin. Normal builds use that exact
revision and its Cargo.lock. A push to Horizon cannot change a Siderite build
or replace an installed server.

| Command | Effect |
| --- | --- |
| `cargo run --locked -- check-upstream` | Compare the pin with Horizon main. Test a new revision in a temporary checkout without staging it. |
| `cargo run --locked -- update` | Test the latest Horizon main and stage the submodule change only if it passes. |
| `cargo run --locked -- update <full-commit-sha>` | Test and stage a specific reviewed revision. |
| `git diff --cached --submodule=short` | Review the old and new revisions before committing. |

Run updates on a development machine. They compile and execute upstream code.
Each candidate uses its own checkout and Cargo target. The checks cover the
Minecraft version, locked builds, upstream server tests, both launch APIs,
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
| Server CLI, supervisor, backups and panel | [horizon-server](https://github.com/horizon-rust/horizon/tree/main/crates/horizon-server/src/) |
| Configuration, executable discovery and launch | [horizon-server-launch](https://github.com/horizon-rust/horizon/tree/main/crates/horizon-server-launch/src/) |
| Headless engine and dedicated entry point | [horizon-game](https://github.com/horizon-rust/horizon/tree/main/crates/horizon-game/) and [dedicated](https://github.com/horizon-rust/horizon/tree/main/crates/horizon-client/src/game/interface/dedicated/) |
| Server properties, EULA, bans and whitelist | [horizon-server-files](https://github.com/horizon-rust/horizon/tree/main/crates/horizon-server-files/) |
| Resource preparation | [horizon-prepare](https://github.com/horizon-rust/horizon/tree/main/crates/horizon-prepare/) |

Keep Siderite code outside `horizon/`. Extend the Siderite layer through the
supervisor's CLI and APIs or the upstream mod interfaces. Add a check for each
new dependency on upstream behavior. The full upstream workspace is present
because the server shares engine code with the client. Only the server programs
are packaged. The engine is Horizon's `horizon-client` built by `horizon-game`
with default features disabled and packaged as `horizon-engine`.

## Credits

Built on the work of the [Horizon Team and contributors](https://github.com/horizon-rust/horizon/graphs/contributors).
See [NOTICE.md](NOTICE.md), the [LGPL-3.0-or-later license](https://github.com/horizon-rust/horizon/blob/main/LICENSE),
[earlier MIT work](https://github.com/horizon-rust/horizon/blob/main/LICENSES/MIT.txt) and [third-party notices](https://github.com/horizon-rust/horizon/blob/main/THIRD_PARTY_NOTICES.md).

Siderite is independent of the Horizon Team. No Mojang files are distributed.
NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.
Minecraft is a trademark of Mojang Synergies AB.

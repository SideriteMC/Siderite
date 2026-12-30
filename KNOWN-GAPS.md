# Siderite 0.2.0 known gaps

This release targets **Minecraft Java Edition 26.4.1** (protocol 779).
Use a new world or a copy of your save. Keep the previous world, resources
and server binaries together so you can roll back.

## Joining and hosting

- Use a matching vanilla client. Other protocol versions are outside the
  tested configuration.
- The [Linux archives](README.md#linux-download) contain no Mojang game data.
  Prepare fresh resources from your own matching installation and server JAR.
  Source builds require a recursive Git checkout.
- Automatic server updates and in-panel installs are disabled. Stop the
  server and install a new build separately before switching over.
- On Windows four upstream loopback tests are excluded. Control reconnection
  and timeouts for stalled proxy sends remain unverified there.
  [See the exact tests](src/main.rs).

## Playing and extending the server

- Java plugins for Paper, Bukkit and Spigot cannot run here. Use
  [TOML rules or the Rust SDK](docs/plugins.md). Rust plugins require a
  custom engine build and a restart.
- Elytra flight can continue through lava. In a vanilla 26.4.1 client test,
  pressing jump while already submerged did not start a glide.
- Large edits can cause [autosave pauses](BENCHMARKS.md). We have no
  production player-count guarantee. Test your farms, redstone and plugins
  on a copy before upgrading an established world.

[Report a reproducible problem](https://github.com/SideriteMC/Siderite/issues/new/choose)
with the client version, both revision files, configuration, steps and
redacted logs. Keep private data and game files out of the report.

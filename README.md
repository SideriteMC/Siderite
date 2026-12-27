# Siderite for Minecraft Java 26.4.1

Use a recent Ubuntu, Debian or Fedora host (x86_64 or ARM64) with Bash, curl and
root or sudo access. You need to own Minecraft Java Edition. **Running this
command accepts the [Minecraft EULA](https://aka.ms/MinecraftEULA).**

```bash
curl -fsSL https://raw.githubusercontent.com/SideriteMC/Siderite/linux-install/install.sh | bash
```

The installer builds the server and downloads the required Minecraft 26.4.1
files directly from Mojang. The first build can take a while. When the console
shows `Done`, connect with Java Edition **26.4.1** on `SERVER_IP:25565`.
Account verification is on. There is no whitelist. The installer leaves
your firewall unchanged.

Type `stop` to save and exit. Repeat the command to restart without rebuilding.
Your server lives in `~/SideriteServer-26.4.1`, or in
`/var/lib/siderite/SideriteServer-26.4.1` under the dedicated `siderite`
account if you installed as root. Older installations stay separate. Back up
an old world before opening a copy on 26.4.1. Do not copy old resources.

[Server source and manual setup](https://github.com/SideriteMC/Siderite/tree/8e1f69a45234835e5b5873284236fc47cf083eb8)

## Plugin SDK (26.3 source builds)

The source tree on `main` targets Minecraft 26.3. It includes [TOML plugins](examples/plugins/) and the [Rust SDK](docs/plugins.md) for commands, chat, rewards, timers, and build rules. Build using `install-legacy.sh` on Linux or `install.ps1` on Windows. The separate pinned 26.4.1 installer above does not include this SDK yet. Paper, Bukkit and Spigot JARs are not supported.

Browse the [Siderite plugin catalog](https://sideritemc.github.io/Plugins/) and [submit plugins](https://sideritemc.github.io/Plugins/#submit). Check the API compatibility of your server before installing.

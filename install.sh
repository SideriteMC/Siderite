#!/usr/bin/env bash
# With PREFIX, install a checkout for CI and developers. A piped install bootstraps a new server.
# --panel-install DIRECTORY prepares a payload in a hosting panel without starting it.
if [ -n "${PREFIX:-}" ] && [ -f "$(dirname "$0")/Cargo.toml" ] && [ "$0" != bash ]; then
    set -eu
    prefix=$PREFIX
    here=$(cd "$(dirname "$0")" && pwd)
    mkdir -p "$prefix"
    prefix=$(cd "$prefix" && pwd)
    cd "$here"
    cargo run --locked -- install "$prefix/bin"
    exit 0
fi

install_deps() {
    local admin=()
    local linker=()
    if [[ $(uname -m) == aarch64 ]]; then linker=(lld); fi
    if (( EUID != 0 )); then admin=(sudo); fi
    if command -v apt-get >/dev/null; then
        "${admin[@]}" apt-get update
        "${admin[@]}" env DEBIAN_FRONTEND=noninteractive apt-get install -y \
            ca-certificates curl python3 build-essential tar gzip fontconfig libstdc++6 \
            util-linux pkg-config cmake git libssl-dev libxkbcommon0 "${linker[@]}"
    elif command -v dnf >/dev/null; then
        "${admin[@]}" dnf install -y ca-certificates python3 gcc gcc-c++ tar gzip \
            fontconfig util-linux pkgconf-pkg-config cmake git openssl-devel libxkbcommon "${linker[@]}"
    else
        echo "Use a recent Debian, Ubuntu or Fedora host." >&2
        exit 1
    fi
}

prepare_java() {
    if javac -version 2>&1 | grep -Eq '^javac 25([.]|$)'; then
        export JAVA_HOME
        JAVA_HOME=$(dirname "$(dirname "$(readlink -f "$(command -v javac)")")")
    else
        local api hash url
        api="https://api.adoptium.net/v3/assets/latest/25/hotspot?architecture=$1&image_type=jdk&os=linux&vendor=eclipse"
        curl -fsSL --retry 4 "$api" -o java.json
        read -r hash url < <(python3 -c 'import json; p=json.load(open("java.json"))[0]["binary"]["package"]; print(p["checksum"],p["link"])')
        if ! echo "$hash  java.tgz" | sha256sum --status -c - 2>/dev/null; then
            curl --proto '=https' -fSL --retry 4 "$url" -o java.tgz.part
            echo "$hash  java.tgz.part" | sha256sum -c -
            mv java.tgz.part java.tgz
        fi
        mkdir -p jdk
        tar -xzf java.tgz --strip-components=1 -C jdk
        export JAVA_HOME="$PWD/jdk"
    fi
    export PATH="$JAVA_HOME/bin:$PATH"
}

prepare_assets() {
    python3 - <<'PY'
import concurrent.futures, hashlib, json, subprocess
from pathlib import Path

def fetch(path, info):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    def valid(p):
        return p.is_file() and hashlib.sha1(p.read_bytes()).hexdigest() == info["sha1"]
    if not valid(path):
        tmp = path.with_name(path.name + ".part")
        subprocess.run(["curl", "-fsSL", "--retry", "4", "--connect-timeout", "20",
                        "--proto", "=https", "-o", str(tmp), info["url"]], check=True)
        if not valid(tmp):
            raise RuntimeError("Checksum mismatch for " + str(path))
        tmp.replace(path)
    return path

pin = "2e78ccd27d8b41f8450ba452a9d47689ee544578"
base = Path("minecraft/versions/26.4.1/26.4.1")
meta = json.loads(fetch(str(base)+".json", dict(sha1=pin,
    url=f"https://piston-meta.mojang.com/v1/packages/{pin}/26.4.1.json")).read_bytes())
jobs = {str(base)+".jar": meta["downloads"]["client"], "server.jar": meta["downloads"]["server"]}
for lib in meta["libraries"]:
    a = lib["downloads"]["artifact"]
    if "natives-" not in a["path"] or "natives-linux" in a["path"]:
        jobs["minecraft/libraries/"+a["path"]] = a
idx = meta["assetIndex"]
assets = json.loads(fetch("minecraft/assets/indexes/"+idx["id"]+".json", idx).read_bytes())
for name, obj in assets["objects"].items():
    if name.startswith(("minecraft/font/", "minecraft/textures/")):
        h = obj["hash"]
        key = h[:2]+"/"+h
        jobs["minecraft/assets/objects/"+key] = dict(sha1=h, url="https://resources.download.minecraft.net/"+key)
print(f"Checking {len(jobs)} Minecraft files...", flush=True)
with concurrent.futures.ThreadPoolExecutor(6) as pool:
    list(pool.map(fetch, jobs.keys(), jobs.values()))
PY
}

prepare_payload() {
    local dir=$1 src=$2 java_arch=$3
    python3 -c 'import json,sys; sys.exit(json.load(open(sys.argv[1]))["minecraft"]["version"] != "26.4.1")' "$src/horizon/research-lock.json"
    prepare_java "$java_arch"
    prepare_assets
    export RUSTUP_HOME="$PWD/rustup" CARGO_HOME="$PWD/cargo"
    export PATH="$CARGO_HOME/bin:$PATH"
    if [[ ! -x "$CARGO_HOME/bin/cargo" ]]; then
        curl --proto '=https' -fsSL --retry 4 https://sh.rustup.rs -o rustup.sh
        sh rustup.sh -y --no-modify-path --profile minimal --default-toolchain stable
    fi
    echo "Building Siderite. The first build can take a while."
    export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-2}
    # Keep the ARM64 target's LLD flags from the assembled Cargo configuration.
    if [[ $java_arch != aarch64 ]]; then export RUSTFLAGS="${RUSTFLAGS:--C debuginfo=0}"; fi
    PREFIX="$dir" bash "$src/install.sh"
    "$dir/bin/horizon-prepare" --prepare --root "$src/horizon" --minecraft-dir "$PWD/minecraft" \
        --server-jar "$PWD/server.jar" --output "$PWD/prepared"
    test -s prepared/registries.json
    python3 -c 'import json,sys; sys.exit(json.load(open("prepared/horizon-resources.json"))["minecraft"] != "26.4.1")'
}

# Hosting panels already provide a service account, a managed working directory
# and a console. Install the payload only; never start the server or accept the EULA.
panel_install() (
    set -euo pipefail
    umask 022
    local dir=$1 src java_arch work stage
    src=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
    case "$(uname -sm)" in
        "Linux x86_64") java_arch=x64 ;;
        "Linux aarch64") java_arch=aarch64 ;;
        *) echo "Requires Linux x86_64 or ARM64." >&2; exit 1 ;;
    esac
    mkdir -p "$dir"
    dir=$(cd "$dir" && pwd)
    # Wings serializes installs and stops the server before reinstalling.
    # Do not follow a user-provided symlink for the managed bin directory.
    [[ ! -L "$dir/bin" ]] || { echo "bin/ must not be a symlink." >&2; exit 1; }
    install_deps
    if [[ -e "$dir/resources" || -L "$dir/resources" ]]; then
        test -s "$dir/resources/registries.json" &&
            python3 -c 'import json,sys; sys.exit(json.load(open(sys.argv[1]))["minecraft"] != "26.4.1")' "$dir/resources/horizon-resources.json" ||
            { echo "Existing resources are not prepared for 26.4.1. Back them up and rename resources/ before reinstalling." >&2; exit 1; }
    fi
    work=$(mktemp -d)
    stage=$(mktemp -d "$dir/.siderite-install.XXXXXX")
    trap 'rm -rf -- "$work" "$stage"' EXIT
    cd "$work"
    prepare_payload "$stage" "$src" "$java_arch"
    # Publish only after the build and preparation succeed. Existing valid
    # resources can include host-specific changes, so leave them intact.
    if [[ ! -e "$dir/resources" && ! -L "$dir/resources" ]]; then
        mv -T prepared "$stage/resources"
        mv -T "$stage/resources" "$dir/resources"
    fi
    # Keep the old binaries available if the final directory switch fails.
    if [[ -d "$dir/bin" ]]; then
        local backup
        backup=$(mktemp -d "$dir/.siderite-previous.XXXXXX")
        mv -T "$dir/bin" "$backup/bin"
        if ! mv -T "$stage/bin" "$dir/bin"; then
            mv -T "$backup/bin" "$dir/bin"
            exit 1
        fi
        echo "Previous binaries retained in $backup/bin."
    else
        mv -T "$stage/bin" "$dir/bin"
    fi
    echo "Siderite 26.4.1 installed in $dir. Ready for panel startup."
)

run_server() {
    set -euo pipefail
    umask 077
    local dir="$HOME/SideriteServer-26.4.1" java_arch src
    # Fetch the Siderite layer with its pinned Horizon revision.
    local source_ref="${SIDERITE_SOURCE_REF:-main}"
    case "$(uname -sm)" in
        "Linux x86_64") java_arch=x64 ;;
        "Linux aarch64") java_arch=aarch64 ;;
        *) echo "Requires Linux x86_64 or ARM64." >&2; exit 1 ;;
    esac
    mkdir -p "$dir"
    cd "$dir"
    if [[ ! -f .siderite-26.4.1 ]]; then
        if [[ -e server.toml || -e world || -e resources ]]; then
            echo "Existing server in $dir. Refusing to overwrite it." >&2
            exit 1
        fi
        echo "Siderite for Minecraft Java 26.4.1. Installing accepts https://aka.ms/MinecraftEULA"
        if [[ $1 != root ]]; then install_deps; fi
        mkdir -p .setup
        cd .setup
        exec 9>install.lock
        flock -n 9 || { echo "An installation is already running." >&2; exit 1; }
        if [[ -n ${SIDERITE_SOURCE:-} ]]; then
            src=$SIDERITE_SOURCE
        else
            src=$PWD/source
            mkdir -p "$src"
            git -C "$src" init -q
            git -C "$src" fetch --no-tags --depth=1 https://github.com/SideriteMC/Siderite.git "$source_ref"
            git -C "$src" checkout --detach FETCH_HEAD
            git -C "$src" submodule update --init --checkout --depth 1 -- horizon
        fi
        local stage
        stage=$(mktemp -d "$dir/.setup/payload.XXXXXX")
        prepare_payload "$stage" "$src" "$java_arch"
        mv -T "$stage/bin" "$dir/bin"
        mv -T prepared "$dir/resources"
        cd "$dir"
        touch .siderite-26.4.1
        exec 9>&-
    fi
    if [[ ! -f server.toml ]]; then
        ./bin/horizon-server init --yes --no-whitelist
    fi
    echo "Starting Siderite in $dir (TCP 25565)."
    if [[ -t 0 ]]; then
        echo "Type stop to save and exit."
    else
        echo "To save and stop, run $dir/bin/horizon-server stop --dir $dir as $(id -un)."
    fi
    exec ./bin/horizon-server run
}

bootstrap() {
    set -euo pipefail
    # Bash reads the installer from a pipe. Reattach the console if there is one.
    if { : </dev/tty; } 2>/dev/null; then
        exec </dev/tty
    else
        exec </dev/null
    fi
    if [[ -n ${BASH_SOURCE[0]:-} && -f ${BASH_SOURCE[0]} ]]; then
        export SIDERITE_SOURCE
        SIDERITE_SOURCE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
    fi
    if (( EUID == 0 )); then
        if ! id siderite >/dev/null 2>&1; then
            useradd --system --create-home --home-dir /var/lib/siderite --shell /usr/sbin/nologin siderite
        fi
        if [[ ! -f /var/lib/siderite/SideriteServer-26.4.1/.siderite-26.4.1 ]]; then install_deps; fi
        exec runuser -u siderite -- bash -c "$(declare -f prepare_java prepare_assets prepare_payload run_server); run_server root"
    fi
    run_server user
}

if [[ ${1:-} == --panel-install ]]; then
    [[ $# == 2 ]] || { echo "Usage: install.sh --panel-install DIRECTORY" >&2; exit 2; }
    panel_install "$2"
else
    bootstrap
fi

#!/bin/bash
# Wings sets SERVER_PORT and sends commands, including stop, to stdin.
set -euo pipefail
cd "$(dirname "$0")"
port=${SERVER_PORT:-}
if [[ ! "$port" =~ ^[0-9]{1,5}$ ]] || (( 10#$port < 1 || 10#$port > 65535 )); then
    echo "SERVER_PORT must be a valid Pterodactyl allocation (1-65535)." >&2
    exit 1
fi
port=$((10#$port))
if [[ ! -x bin/horizon-server || ! -x bin/horizon-engine || ! -s resources/registries.json ]]; then
    echo "Siderite is not installed. Run the server installation from the panel." >&2
    exit 1
fi
if [[ ! -f server.toml ]]; then
    # The native init command requires affirmative EULA acceptance and reads
    # the HORIZON_* settings. Never supply --eula on the user's behalf.
    ./bin/horizon-server init --yes --port "$port"
else
    # Only the panel-owned allocation changes on subsequent starts.
    ./bin/horizon-server config set "server.port=$port"
fi
exec ./bin/horizon-server run

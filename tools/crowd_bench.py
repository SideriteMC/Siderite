"""Run an isolated Siderite build-and-inventory load test against local loopback."""
import argparse
import gzip
import hashlib
import json
import math
import os
from pathlib import Path
import queue
import re
import socket
import subprocess as sp
import tempfile
import threading
import time
import uuid

try:
    import psutil
except ImportError:
    psutil = None

FLAGS = (sp.CREATE_NO_WINDOW | sp.IDLE_PRIORITY_CLASS) if os.name == "nt" else 0


def counters(status):
    return {k: v for k, v in status.items() if k != "changes_by_builder"}


def verify_autosave(home, players, start_ns, end_ns):
    """Read the live files after timing ends, before logout can replace them."""
    root = home / "world" / "players"
    written = []

    def read(path):
        stamp = path.stat().st_mtime_ns
        if not start_ns <= stamp <= end_ns:
            raise RuntimeError(f"No save during capture for {path.name}")
        written.append(stamp)
        return path.read_bytes()

    for i in range(players):
        # Offline Java UUIDs are name-based. The build client uses Bot0, Bot1, ...
        digest = hashlib.md5(f"OfflinePlayer:Bot{i}".encode(), usedforsecurity=False).digest()
        player = uuid.UUID(bytes=digest, version=3)
        data = gzip.decompress(read(root / "data" / f"{player}.dat"))
        # UUID is a named NBT int array containing four big-endian integers.
        if b"\x0b\x00\x04UUID\x00\x00\x00\x04" + player.bytes not in data:
            raise RuntimeError(f"Wrong player data for Bot{i}")
        for folder in ("stats", "advancements"):
            record = json.loads(read(root / folder / f"{player}.json"))
            if not isinstance(record, dict) or not isinstance(record.get("DataVersion"), int):
                raise RuntimeError(f"Invalid {folder} for Bot{i}")
    return dict(players=players, files=len(written),
                first_write_s=round((min(written) - start_ns) / 1e9, 3),
                last_write_s=round((max(written) - start_ns) / 1e9, 3))


def autosave_checkpoints(value):
    try:
        checks = [int(field) for field in value.split(",")]
    except ValueError as exc:
        raise argparse.ArgumentTypeError("Use comma-separated seconds") from exc
    if not checks or checks[0] <= 0 or checks != sorted(set(checks)):
        raise argparse.ArgumentTypeError("Seconds must be positive and strictly increasing")
    return checks


def spawn_moves(players, areas):
    """Establish separated regions early, then fill each to its population share."""
    starts = [i * players // areas for i in range(areas + 1)]
    seed = min(15, players // areas)
    moves = {i * seed: i for i in range(1, areas)}
    for i in reversed(range(1, areas)):
        threshold = players - starts[i] + i * seed
        if threshold < players:
            moves[threshold] = i - 1
    return moves


def timings(analyzer, home):
    capture = max((home / "reports").glob("profile-*.hzperf"), key=lambda p: p.stat().st_mtime_ns)
    output = sp.check_output([analyzer, capture], text=True, creationflags=FLAGS, cwd=home)
    return {k: json.loads(v) for k, v in (line.split() for line in output.splitlines())}


def process_sample(proc):
    """CPU time is cumulative across threads. Include the local load generator separately."""
    process = psutil.Process(proc.pid)
    with process.oneshot():
        cpu = process.cpu_times()
        return time.monotonic(), cpu.user + cpu.system, process.memory_info().rss


def process_usage(start, end):
    elapsed = end[0] - start[0]
    return dict(mean_cpu_cores=round((end[1] - start[1]) / elapsed, 3),
                rss_before_mib=round(start[2] / 2**20), rss_after_mib=round(end[2] / 2**20))


def split_cpus(allowed, selection):
    bots = set(map(int, selection.split(",")))
    if not bots or not bots < set(allowed):
        raise ValueError("Select some of the available CPUs and leave at least one for the server")
    return {"server": sorted(set(allowed) - bots), "bots": sorted(bots)}


def save_peaks(log):
    """Include saves during login and warm-up, even if a different phase ran longer."""
    peaks = {}
    for line in log:
        match = re.search(r"regions: spike region (\d+) .* save_peak_ms ([\d.]+)", line)
        if match:
            region = match[1]
            peaks[region] = max(peaks.get(region, 0), float(match[2]))
    return peaks


def region_windows(log):
    """Include both 200-tick worker windows straddling the capture boundaries."""
    windows = []
    spikes = {}
    detail = counts = None
    recording = finished = False
    for line in log:
        if "Recording a performance" in line:
            windows.clear()
            spikes = {}
            recording, finished, detail, counts = True, False, None, None
        if not recording:
            continue
        if "Horizon: Saved" in line:
            finished = True
        if match := re.search(r"regions: spike region (\d+) slow (\d+) late_only (\d+) peak_ms ([\d.]+)"
                              r" lag_ms ([\d.]+) cpu_ms ([-\d.]+) phase (\w+) phase_ms ([\d.]+)", line):
            if match[1] in spikes:
                raise RuntimeError("Duplicate region timing")
            spikes[match[1]] = dict(slow=int(match[2]), late_only=int(match[3]), peak_ms=float(match[4]),
                                    lag_ms=float(match[5]), cpu_ms=None if float(match[6]) < 0 else float(match[6]),
                                    phase=match[7], phase_ms=float(match[8]))
        if match := re.search(r"regions: completed per region \{([^}]*)\}", line):
            counts = {key: int(n) for key, n in re.findall(r"(\d+): (\d+)", match[1])}
        if match := re.search(r"regions: worker detail ticks (\d+) scheduled (\d+) missed (\d+)", line):
            detail = tuple(map(int, match.groups()))
        if match := re.search(r"regions: region ticks (\d+) \(avg ([\d.]+) p95 ([\d.]+) p99 ([\d.]+) max ([\d.]+) ms\)", line):
            if not counts or detail is None or int(match[1]) != detail[0] or sum(counts.values()) != detail[0]:
                raise RuntimeError("Missing or inconsistent region timings")
            windows.append(dict(ticks=detail[0], scheduled=detail[1], missed=detail[2],
                                per_region=counts,
                                mean_ms=float(match[2]), p95_ms=float(match[3]),
                                p99_ms=float(match[4]), worst_ms=float(match[5])))
            # Keep older captures readable. When present, the per-worker breakdown
            # must account for the original engine's entire missed-deadline count.
            if spikes:
                if (counts.keys() != spikes.keys()
                        or sum(s["slow"] + s["late_only"] for s in spikes.values()) != detail[2]
                        or any(s["slow"] + s["late_only"] > counts[key] for key, s in spikes.items())):
                    raise RuntimeError("Inconsistent spike breakdown")
                windows[-1]["spikes"] = spikes
                spikes = {}
            detail = counts = None
            if finished:
                recording = False
    if recording or not windows or any("spikes" in w for w in windows) != all("spikes" in w for w in windows):
        raise RuntimeError("Missing region timing coverage")
    return windows


def meets_budget(profile, players, seconds, areas=1, windows=()):
    # A boundary tick can straddle the start or end of a capture. Check
    # the complete seconds and the full-resolution histogram as well.
    if areas > 1:
        if len(windows) < math.ceil(seconds / 10):
            return False
        regions = windows[0]["per_region"].keys()
        if len(regions) != areas or any(
                w["missed"] or w["worst_ms"] >= 50 or w["ticks"] != w["scheduled"]
                or w["per_region"].keys() != regions or min(w["per_region"].values()) < 199
                for w in windows):
            return False
    return (profile["min_players"] == profile["max_players"] == players
            and profile["seconds_sampled"] >= seconds - 1
            and profile["ticks"] >= seconds * 20 - 1
            and profile["mean_tps"] >= 20
            and profile["min_tps"] >= 20
            and profile["ticks_at_least_50ms"] == 0)


def worker_totals(windows, areas):
    # Each window spans 200 global ticks. This estimate is normalized
    # to the target global rate. Misses still count during catch-up.
    ticks = sum(w["ticks"] for w in windows)
    per_region = {}
    for window in windows:
        for region, count in window["per_region"].items():
            per_region[region] = per_region.get(region, 0) + count
    duration = 10 * len(windows)
    totals = dict(ticks=ticks, missed=sum(w["missed"] for w in windows),
                  worst_ms=max(w["worst_ms"] for w in windows),
                  approximate_tps_by_region={key: round(n / duration, 3) for key, n in per_region.items()},
                  approximate_tps_per_area=round(ticks / (duration * areas), 3))
    if "spikes" in windows[0]:
        rows = [dict(region=key, **s) for w in windows for key, s in w["spikes"].items()]
        totals.update(slow=sum(row["slow"] for row in rows), late_only=sum(row["late_only"] for row in rows),
                      peak=max(rows, key=lambda row: row["peak_ms"]))
    return totals


def sandbox(home):
    env = os.environ.copy()
    for key in ("HORIZON_SESSION_FILE", "HORIZON_BACKUPS_PATH", "HORIZON_BENCH_EXPLORATION",
                "SIDERITE_BOT_IDLE_REMINDER"):
        env.pop(key, None)
    for key in ("HORIZON_HOME", "HORIZON_LAUNCHER_HOME", "XDG_DATA_HOME", "XDG_CONFIG_HOME",
                "HORIZON_LAUNCHER_TRASH", "HORIZON_LAUNCHER_CLIPBOARD", "HORIZON_LAUNCHER_DESKTOP"):
        env[key] = tempfile.mkdtemp(dir=home, prefix=key + "-")
    env.update(HORIZON_LAUNCHER_NO_SELF_UPDATE="1", HORIZON_NO_AUDIO="1", HORIZON_PARALLEL_TICK="1")
    return env


def configure(home, count, distance):
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    (home / "server.properties").write_text(f"""server-ip=127.0.0.1
server-port={port}
online-mode=false
white-list=false
enforce-secure-profile=false
level-type=minecraft\\:flat
level-seed=42
generate-structures=false
generator-settings={{"layers":[{{"block":"minecraft:bedrock","height":1}},{{"block":"minecraft:stone","height":3}}],"biome":"minecraft:plains"}}
gamemode=creative
force-gamemode=true
difficulty=peaceful
max-players={count}
view-distance={distance}
simulation-distance={distance}
spawn-protection=0
pause-when-empty-seconds=-1
""", encoding="ascii")
    (home / "eula.txt").write_text("eula=true\n", encoding="ascii")
    return port


def launch(args, home, label, events, *, cpus, priority=None, **extra):
    flags = FLAGS
    if priority == "below-normal":
        flags = sp.CREATE_NO_WINDOW | sp.BELOW_NORMAL_PRIORITY_CLASS
    elif priority == "normal":
        flags = sp.CREATE_NO_WINDOW | sp.NORMAL_PRIORITY_CLASS
    proc = sp.Popen(args, cwd=home, env={**sandbox(home), **extra}, stdin=sp.PIPE, stdout=sp.PIPE,
                    stderr=sp.STDOUT, text=True, encoding="utf-8", errors="replace", creationflags=flags)
    if cpus:
        try:
            process = psutil.Process(proc.pid)
            process.cpu_affinity(cpus[label])
            if sorted(process.cpu_affinity()) != cpus[label]:
                raise RuntimeError(f"Could not isolate {label} on the requested CPUs")
        except Exception:
            proc.kill()
            proc.wait()
            raise

    def reader():
        with (home / (label + ".log")).open("w", encoding="utf-8") as log:
            for line in proc.stdout:
                log.write(line)
                log.flush()
                if label == "bots" or any(s in line for s in (
                    "Done (", "Horizon: Saved", "TPS from last", "MSPT:", "Recording a performance",
                    "crowd-fence", "panicked at", "Failed to bind", "regions: region ticks",
                    "lost connection:", "leave was dropped",
                )):
                    events.put((label, line.strip()))
        events.put((label, None))

    threading.Thread(target=reader, daemon=True).start()
    return proc


def send(proc, *commands):
    print(*commands, sep="\n", file=proc.stdin, flush=True)


def stop(proc):
    if proc and proc.poll() is None:
        try:
            send(proc, "stop")
        except OSError:
            pass
        try:
            proc.wait(timeout=90)
        except sp.TimeoutExpired:
            proc.kill()
            proc.wait()
            raise RuntimeError("Timed out stopping " + str(proc.args[0]))


def verify_logout(events, server, bots, players, timeout=100):
    """Keep the live consumer running until all simulated players leave."""
    deadline = time.monotonic() + timeout
    remaining = set(range(players))
    send(bots, "stop")
    while remaining:
        try:
            label, line = events.get(timeout=max(0, deadline - time.monotonic()))
        except queue.Empty:
            break
        if label == "server":
            if line is None or any(s in line for s in ("panicked at", "leave was dropped")):
                raise RuntimeError(f"Server failed during mass logout: {line}")
            match = re.search(r"\]: Bot(\d+) lost connection:", line)
            if match:
                player = int(match[1])
                if player not in remaining:
                    raise RuntimeError(f"Unexpected or repeated logout for Bot{player}")
                remaining.remove(player)
        if time.monotonic() >= deadline:
            break
    if remaining:
        raise RuntimeError(f"Mass logout incomplete: {len(remaining)} of {players} still online")
    bots.wait(timeout=max(1, deadline - time.monotonic()))
    if server.poll() is not None:
        raise RuntimeError("Server exited during the logout check")
    return {"players": players, "seconds": round(timeout - (deadline - time.monotonic()), 3)}


def run(args, home):
    port = configure(home, args.players, args.distance)
    events = queue.Queue()
    regions = "1" if args.areas > 1 else "0"
    server = launch([args.engine, "--dedicated", "--nogui", "--resources", args.resources,
                     "--game-dir", home], home, "server", events, cpus=args.cpus, priority=args.server_priority,
                    HORIZON_REGIONS=regions, HORIZON_REGION_PROFILE=regions)
    bots = None
    status = {}
    stats = {"target": args.players, "distance": args.distance, "seconds": args.seconds,
             "join_every": args.join_every, "build_rate": args.build_rate, "warmup": args.warmup,
             "movement": args.movement, "areas": args.areas, "steady_20_tps": False,
             "cpus": args.cpus, "server_priority": args.server_priority,
             "thread_settings": {key: os.getenv(key) for key in
                                 ("HORIZON_SERIAL_TICK", "HORIZON_SAVE_THREADS", "RAYON_NUM_THREADS")}}
    start = time.monotonic()
    moves = spawn_moves(args.players, args.areas)
    checkpoints = iter(args.autosave_checkpoints)
    check_at = next(checkpoints, None)
    capture_clock = save_floor = None

    def wait_for(done, seconds):
        nonlocal status, check_at, save_floor
        deadline = time.monotonic() + seconds
        while True:
            try:
                label, line = events.get(timeout=max(0, deadline - time.monotonic()))
            except queue.Empty as exc:
                raise TimeoutError(f"Timed out after {seconds}s, last bot count {counters(status)}") from exc
            if line is None:
                raise RuntimeError(label + " exited early, see " + label + ".log")
            if label == "server":
                print(round(time.monotonic() - start, 1), line[:220], flush=True)
                if "panicked at" in line or "Failed to bind" in line:
                    raise RuntimeError(line)
            elif line.startswith("{"):
                sample = json.loads(line)
                if "online" in sample:
                    status = sample
                    if psutil and psutil.virtual_memory().available < 3 * 1024**3:
                        raise RuntimeError("Less than 3 GiB of physical memory available")
                    if sample["t"] % 5 == 0:
                        print("clients", {k: sample[k] for k in ("t", "online", "ready", "failed",
                              "chunks", "block_changes", "pulled_back")}, flush=True)
                    if sample["failed"]:
                        raise RuntimeError(f"Lost clients: {counters(sample)}")
                    if moves and sample["online"] >= min(moves):
                        area = moves.pop(min(moves))
                        send(server, f"setworldspawn {area * 2048} -60 0")
                    if "before" in stats and sample["online"] != args.players:
                        raise RuntimeError("Client count dropped during capture")
                    if (capture_clock is not None and check_at is not None
                            and time.monotonic() >= capture_clock + check_at):
                        stamp = time.time_ns()
                        saved = verify_autosave(home, args.players, save_floor, stamp)
                        saved["checked_at_s"] = check_at
                        saved["since_s"] = round((save_floor - capture_start_ns) / 1e9, 3)
                        for key in ("first_write_s", "last_write_s"):
                            saved[key] = round(saved[key] + saved["since_s"], 3)
                        stats.setdefault("autosaves", []).append(saved)
                        print("Verified autosave", saved, flush=True)
                        save_floor = stamp
                        check_at = next(checkpoints, None)
            if done(label, line):
                return
            if time.monotonic() > deadline:
                raise TimeoutError(f"Timed out after {seconds}s, last bot count {counters(status)}")

    def console(phrase, timeout):
        wait_for(lambda label, line: label == "server" and phrase in line, timeout)

    try:
        console("Done (", 240)
        send(server, "gamerule respawn_radius 0", "say crowd-fence")
        console("crowd-fence", 30)
        movement_env = {"SIDERITE_BOT_IDLE_REMINDER": "1"} if args.movement == "reminder" else {}
        bots = launch([args.bots, "--server", f"127.0.0.1:{port}", "--behaviour", "build",
                       "--bots", str(args.players), "--join-every", str(args.join_every),
                       "--view-distance", str(args.distance), "--seed", "42", "--brand", "vanilla",
                       "--build-rate", str(args.build_rate), "--chest-every", "10",
                       "--chat-every", "0", "--msg-every", "0", "--stdin-stop",
                       "--seconds", "1800", "--report", home / "bots.json"], home, "bots", events, cpus=args.cpus,
                      SIDERITE_BOT_REGISTRIES=str(args.resources / "registries.json"), **movement_env)
        if args.profile_at:
            wait_for(lambda *_: status.get("online", 0) >= args.profile_at,
                     math.ceil(args.profile_at * args.join_every) + 150)
            send(server, "horizon-report 15 --no-samples")
            console("Recording a performance", 45)
            console("Horizon: Saved", 75)
            stats["ramp_profile"] = timings(args.analyzer, home)
            print("During login", stats["ramp_profile"], flush=True)
        wait_for(lambda *_: status.get("online") == args.players,
                 math.ceil((args.players - args.profile_at) * args.join_every) + 150)
        joined = status["t"]
        wait_for(lambda *_: status.get("ready") == args.players and status["t"] >= joined + args.warmup,
                 args.warmup + 120)
        stats["before"] = counters(status)
        before = status.get("changes_by_builder", [])
        if len(before) != args.players:
            raise RuntimeError("Missing activity counters, build horizon-bots from the Siderite workspace")
        send(server, f"horizon-report {args.seconds} --no-samples")
        console("Recording a performance", 45)
        capture_start_ns = time.time_ns()
        capture_clock = time.monotonic()
        save_floor = capture_start_ns
        if psutil:
            psutil.cpu_percent(interval=None)  # start the machine-wide sampling interval
            baseline = {name: process_sample(proc) for name, proc in (("server", server), ("bots", bots))}
        console("Horizon: Saved", args.seconds + 60)
        capture_end_ns = time.time_ns()
        capture_clock = None
        if check_at is not None:
            raise RuntimeError(f"Autosave checkpoint at +{check_at} seconds was outside the capture")
        if psutil:
            stats["host"] = {"logical_cpus": psutil.cpu_count(), "cpu_percent": psutil.cpu_percent(interval=None)}
            stats["resources"] = {name: process_usage(baseline[name], process_sample(proc))
                                  for name, proc in (("server", server), ("bots", bots))}
        stats["after"] = counters(status)
        after = status.get("changes_by_builder", [])
        if len(after) != args.players:
            raise RuntimeError("Missing player activity counters")
        stats["active"] = sum(b > a for a, b in zip(before, after))
        stats["confirmed_changes"] = sum(after) - sum(before)
        stats["minimum_changes"] = min(b - a for a, b in zip(before, after))
        send(server, "tps", "mspt", "say crowd-fence")
        console("crowd-fence", 45)
        stats["profile"] = timings(args.analyzer, home)
        if args.areas > 1:
            console("regions: region ticks", 60)
            with (home / "server.log").open(encoding="utf-8") as log:
                stats["region_windows"] = region_windows(log)
                log.seek(0)
                stats["save_peaks_ms"] = save_peaks(log)
            stats["workers"] = worker_totals(stats["region_windows"], args.areas)
        if args.verify_autosave:
            stats["autosave"] = verify_autosave(home, args.players, capture_start_ns, capture_end_ns)
        stats["steady_20_tps"] = meets_budget(stats["profile"], args.players, args.seconds,
                                              args.areas, stats.get("region_windows", ()))
        if args.verify_logout:
            stats["logout"] = verify_logout(events, server, bots, args.players)
    except Exception as exc:
        stats["error"] = str(exc)
        raise
    finally:
        try:
            stop(bots)
        finally:
            stop(server)
        stats["last"] = counters(status)
        report = home / "bots.json"
        if report.exists():
            result = json.loads(report.read_text(encoding="utf-8"))
            stats.update({k: result[k] for k in ("joined", "pulled_back", "block_changes", "chests_opened")})
            stats["builders"] = sum(row["block_changes"] > 1 for row in result["per_bot"])
        (home / "summary.json").write_text(json.dumps(stats, indent=2), encoding="utf-8")
        print(stats, flush=True)
    if stats.get("builders") != args.players or stats["active"] != args.players:
        raise RuntimeError("Some builders did not confirm activity during the run")
    if args.seconds >= 15 and not stats["chests_opened"]:
        raise RuntimeError("No chest opened, check the bot registry and permissions")
    if server.returncode or bots.returncode:
        raise RuntimeError(f"Exit codes: server {server.returncode}, bots {bots.returncode}")
    if not stats["steady_20_tps"]:
        raise RuntimeError("Missed the 20 TPS budget, see summary.json and reports/")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("engine", "bots", "resources"):
        parser.add_argument("--" + key, required=True, type=Path)
    parser.add_argument("--analyzer", type=Path, help="Path to the Siderite crowd-report example")
    parser.add_argument("--accept-eula", required=True, action="store_true",
                        help="You agree to https://aka.ms/MinecraftEULA for this disposable server")
    parser.add_argument("--players", type=int, default=25)
    parser.add_argument("--verify-autosave", action="store_true",
                        help="Require a complete online player autosave inside the timed interval")
    parser.add_argument("--autosave-checkpoints", type=autosave_checkpoints, default=[],
                        help="Verify a fresh complete save at each comma-separated capture offset in seconds")
    parser.add_argument("--verify-logout", action="store_true",
                        help="Require a logout for every client before stopping the server")
    if os.name == "nt":
        parser.add_argument("--server-priority", choices=("idle", "below-normal", "normal"), default="idle",
                            help="Windows process priority for the server. Bots stay at idle.")
    else:
        parser.set_defaults(server_priority=None)
    parser.add_argument("--bot-cpus", help="Reserve comma-separated logical CPU IDs for the clients. "
                        "The server runs on the other available CPUs. Requires psutil and CPU affinity support.")
    parser.add_argument("--areas", type=int, default=1,
                        help="Split arrivals across areas 2048 blocks apart and enable region ticking")
    parser.add_argument("--profile-at", type=int, default=0,
                        help="Also record a 15 second diagnostic when this many bots have joined")
    parser.add_argument("--join-every", type=float, default=0.1)
    parser.add_argument("--build-rate", type=float, default=1.0)
    parser.add_argument("--movement", choices=("every-tick", "reminder"), default="every-tick",
                        help="Send positions every tick or on movement and every 20 idle ticks")
    parser.add_argument("--distance", type=int, default=3)
    parser.add_argument("--seconds", type=int, default=60)
    parser.add_argument("--warmup", type=int, default=40)
    parser.add_argument("--output", type=Path, default=Path("target/live-tests"))
    args = parser.parse_args()
    args.cpus = None
    if args.bot_cpus is not None:
        if not psutil or not hasattr(psutil.Process, "cpu_affinity"):
            parser.error("--bot-cpus needs psutil and CPU affinity support")
        try:
            args.cpus = split_cpus(psutil.Process().cpu_affinity(), args.bot_cpus)
        except ValueError as exc:
            parser.error(str(exc))
    if not (0 <= args.profile_at < args.players <= 1000 and 1 <= args.areas <= min(16, args.players)
            and 2 <= args.distance <= 32
            and 0.05 <= args.join_every <= 1
            and 0.1 <= args.build_rate <= 5 and 5 <= args.seconds <= 600 and 1 <= args.warmup <= 120):
        parser.error("Check the load, duration and distance settings")
    if args.autosave_checkpoints and args.autosave_checkpoints[-1] >= args.seconds:
        parser.error("Autosave checkpoints must precede the end of the capture")
    for key in ("engine", "bots", "resources"):
        setattr(args, key, getattr(args, key).resolve(strict=True))
    if args.analyzer is None:
        args.analyzer = args.engine.parent / "examples" / ("crowd-report" + args.engine.suffix)
    args.analyzer = args.analyzer.resolve(strict=True)
    args.output.mkdir(exist_ok=True, parents=True)
    home = Path(tempfile.mkdtemp(prefix="crowd-", dir=args.output.resolve()))
    print("Run directory", home, flush=True)
    run(args, home)


if __name__ == "__main__":
    main()

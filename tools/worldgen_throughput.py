"""Profile the offline Overworld workload in fresh processes, rotating order."""

import argparse
import json
import os
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile


def measure(binary, resources, workers, mode, smoke, tile=6, seed=None):
    with tempfile.TemporaryDirectory(prefix="siderite-worldgen-") as scratch:
        env = os.environ.copy()
        for key in ("HORIZON_HOME", "HORIZON_LAUNCHER_HOME", "XDG_DATA_HOME",
                    "XDG_CONFIG_HOME", "HORIZON_LAUNCHER_TRASH",
                    "HORIZON_LAUNCHER_CLIPBOARD", "HORIZON_LAUNCHER_DESKTOP"):
            folder = Path(scratch) / key
            folder.mkdir()
            env[key] = str(folder)
        env.update(HORIZON_JOB_THREADS=str(workers), HORIZON_NO_AUDIO="1",
                   HORIZON_LAUNCHER_NO_SELF_UPDATE="1", TEMP=scratch, TMP=scratch,
                   TMPDIR=scratch)
        command = [binary, resources, str(workers)]
        if mode == "stream":
            command.append("--stream")
        else:
            command.extend(("--tile", "1" if mode == "linear" else str(tile)))
        if mode == "lz4":
            command.append("--lz4")
        if seed is not None:
            command.extend(("--seed", str(seed)))
        if smoke:
            command.append("--smoke")
        output = subprocess.check_output(command, cwd=scratch, env=env, text=True)
    results = [json.loads(line) for line in output.splitlines()]
    expected = [16, 64] if smoke else [4096, 16384]
    if [row["verified"] for row in results] != expected:
        raise ValueError(f"Expected {expected} verified chunks for {mode}")
    for row in results:
        if row["compression"] != ("lz4" if mode == "lz4" else "zlib"):
            raise ValueError(f"Wrong codec for {mode}")
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("resources", type=Path)
    parser.add_argument("--passes", type=int, default=3)
    parser.add_argument("--workers", type=int, default=16)
    parser.add_argument("--smoke", action="store_true")
    parser.add_argument("--compare", action="store_true",
                        help="also measure linear terrain scheduling and tiled LZ4")
    parser.add_argument("--tile", type=int, default=6, help="edge length of terrain jobs")
    parser.add_argument("--seed", type=int, help="override the benchmark seed")
    args = parser.parse_args()
    if min(args.passes, args.workers, args.tile) < 1:
        parser.error("passes, workers and tile size must be positive")

    modes = ("batch", "stream", "linear", "lz4") if args.compare else ("batch", "stream")
    samples = {}
    checksums = {}
    records = {}
    for i in range(args.passes):
        offset = i % len(modes)
        for mode in modes[offset:] + modes[:offset]:
            print(f"Pass {i+1}/{args.passes} {mode}", file=sys.stderr, flush=True)
            rows = measure(args.binary.resolve(strict=True), args.resources.resolve(strict=True),
                           args.workers, mode, args.smoke, args.tile, args.seed)
            for row in rows:
                count = row["verified"]
                print(json.dumps({"pass": i + 1, "case": mode, **row}), flush=True)
                identity = (row["checksum"], row["nbt_sha256"])
                if checksums.setdefault(count, identity) != identity:
                    sys.exit(f"Different world data for {count} chunks in {mode} pass {i+1}")
                # The streaming store iterates block entities in hash-map order.
                # Require identical compressed bytes too for each offline codec.
                if mode != "stream":
                    key = (count, row["compression"])
                    digest = row["records_sha256"]
                    if records.setdefault(key, digest) != digest:
                        sys.exit(f"Different compressed records for {key} in {mode} pass {i+1}")
                samples.setdefault((count, mode), []).append(row)
    for (count, mode), rows in sorted(samples.items()):
        packed = statistics.median(r["packed_cps"] for r in rows)
        rates = [r["saved_cps"] for r in rows]
        saved = statistics.median(rates)
        spread = f" ({min(rates):,.1f}-{max(rates):,.1f})" if len(rates) > 1 else ""
        stages = " ".join(
            f"{k}={statistics.median(r['stages_s'][k] for r in rows):.3f}s"
            for k in rows[0]["stages_s"]
        )
        print(f"{count:>6} {mode:6}  {packed:,.1f} packed/s  {saved:,.1f} saved/s{spread}  "
              f"{saved/14000:.1%} of 14k  {stages}", file=sys.stderr)


if __name__ == "__main__":
    main()

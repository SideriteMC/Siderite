"""Run the offline worldgen comparison in fresh processes, alternating order."""

import argparse
import json
import os
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile


def measure(binary, resources, workers, mode, smoke):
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
        if smoke:
            command.append("--smoke")
        output = subprocess.check_output(command, cwd=scratch, env=env, text=True)
    results = [json.loads(line) for line in output.splitlines()]
    expected = [16, 64] if smoke else [4096, 16384]
    if [row["verified"] for row in results] != expected:
        raise ValueError(f"Expected {expected} verified chunks for {mode}")
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("resources", type=Path)
    parser.add_argument("--passes", type=int, default=3)
    parser.add_argument("--workers", type=int, default=16)
    parser.add_argument("--smoke", action="store_true")
    args = parser.parse_args()
    if min(args.passes, args.workers) < 1:
        parser.error("passes and workers must be positive")

    samples = {}
    checksums = {}
    for i in range(args.passes):
        modes = ("batch", "stream") if i % 2 == 0 else ("stream", "batch")
        for mode in modes:
            print(f"Pass {i+1}/{args.passes} {mode}", file=sys.stderr, flush=True)
            rows = measure(args.binary.resolve(strict=True), args.resources.resolve(strict=True),
                           args.workers, mode, args.smoke)
            for row in rows:
                count = row["verified"]
                print(json.dumps({"pass": i + 1, **row}), flush=True)
                samples.setdefault((count, mode), []).append(row)
                checksums.setdefault(count, set()).add(row["checksum"])
    for (count, mode), rows in sorted(samples.items()):
        packed = statistics.median(r["packed_cps"] for r in rows)
        saved = statistics.median(r["saved_cps"] for r in rows)
        print(f"{count:>6} {mode:6}  {packed:,.1f} packed/s  {saved:,.1f} saved/s",
              file=sys.stderr)
    for count, values in checksums.items():
        if len(values) != 1:
            sys.exit(f"Different terrain checksums for {count} chunks: {sorted(values)}")


if __name__ == "__main__":
    main()

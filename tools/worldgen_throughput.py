"""Profile the offline Overworld workload in fresh processes, rotating order."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile


def measure(binary, resources, workers, mode, smoke, tile=6, seed=None, horizonx=False):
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
        if horizonx:
            command.append("--horizonx")
        output = subprocess.check_output(command, cwd=scratch, env=env, text=True)
    results = [json.loads(line) for line in output.splitlines()]
    expected = [16, 64] if smoke else [4225, 16641] if horizonx else [4096, 16384]
    if [row["verified"] for row in results] != expected:
        raise ValueError(f"Expected {expected} verified chunks for {mode}")
    for row, center in zip(results, (0, 1_000_000)):
        if row["workers"] != workers or row["mode"] != ("stream" if mode == "stream" else "batch"):
            raise ValueError(f"Different worker count or scheduler for {mode}")
        if row["center_blocks"] != [center, center] or (seed is not None and row["seed"] != seed):
            raise ValueError(f"Different coordinates or seed for {mode}")
        if mode != "stream":
            expected_tile = 1 if mode == "linear" else min(tile, row["side"] + 6)
            if row["profile"]["tile"] != expected_tile:
                raise ValueError(f"Different tile size for {mode}")
        if row["compression"] != ("lz4" if mode == "lz4" else "zlib"):
            raise ValueError(f"Wrong codec for {mode}")
    return results


def binary_digest(binary):
    with binary.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("resources", type=Path)
    parser.add_argument("--passes", type=int, default=3)
    parser.add_argument("--workers", type=int, default=16)
    parser.add_argument("--require-specialized", action="store_true",
                        help="require the density program on every candidate batch terrain chunk")
    area = parser.add_mutually_exclusive_group()
    area.add_argument("--smoke", action="store_true")
    area.add_argument("--horizonx", action="store_true",
                      help="use the December 19 HorizonX squares (65 and 129 chunks per side)")
    comparison = parser.add_mutually_exclusive_group()
    comparison.add_argument("--compare", action="store_true",
                            help="also measure linear terrain scheduling and tiled LZ4")
    comparison.add_argument("--baseline", type=Path,
                            help="compare tiled generation with a previous build instead of streaming")
    parser.add_argument("--lz4", action="store_true",
                        help="use LZ4 for both builds in a --baseline comparison")
    parser.add_argument("--tile", type=int, default=6, help="edge length of terrain jobs")
    parser.add_argument("--seed", type=int, help="override the benchmark seed")
    args = parser.parse_args()
    if min(args.passes, args.workers, args.tile) < 1:
        parser.error("passes, workers and tile size must be positive")

    if args.lz4 and not args.baseline:
        parser.error("--lz4 requires --baseline")
    binary = args.binary.resolve(strict=True)
    resources = args.resources.resolve(strict=True)
    digests = {binary: binary_digest(binary)}
    if args.baseline:
        baseline = args.baseline.resolve(strict=True)
        digests[baseline] = binary_digest(baseline)
        if digests[baseline] == digests[binary]:
            parser.error("baseline and candidate binaries are identical")
        workload = "lz4" if args.lz4 else "batch"
        cases = [("baseline", baseline, workload), ("candidate", binary, workload)]
    else:
        modes = ("batch", "stream", "linear", "lz4") if args.compare else ("batch", "stream")
        cases = [(mode, binary, mode) for mode in modes]
    samples = {}
    checksums = {}
    records = {}
    for i in range(args.passes):
        offset = i % len(cases)
        for case, exe, mode in cases[offset:] + cases[:offset]:
            print(f"Pass {i+1}/{args.passes} {case}", file=sys.stderr, flush=True)
            rows = measure(exe, resources, args.workers, mode, args.smoke, args.tile, args.seed,
                           args.horizonx)
            if binary_digest(exe) != digests[exe]:
                sys.exit(f"Executable changed during benchmark for {case} pass {i+1}")
            for row in rows:
                count = row["verified"]
                if args.require_specialized and exe == binary and mode != "stream":
                    profile = row["profile"]
                    runs = profile.get("specialized_chunks", 0)
                    if not runs or runs != profile["generated"]:
                        sys.exit(f"Density program ran on {runs}/{profile['generated']} terrain "
                                 f"chunks in {case} pass {i+1} ({count} saved)")
                print(json.dumps({"pass": i + 1, "case": case, "binary_sha256": digests[exe],
                                  **row}), flush=True)
                identity = (row["seed"], row["center_blocks"], row["checksum"], row["nbt_sha256"])
                if checksums.setdefault(count, identity) != identity:
                    sys.exit(f"Different world data for {count} chunks in {case} pass {i+1}")
                # The streaming store iterates block entities in hash-map order.
                # Require identical compressed bytes too for each offline codec.
                if mode != "stream":
                    key = (count, row["compression"])
                    digest = row["records_sha256"]
                    if records.setdefault(key, digest) != digest:
                        sys.exit(f"Different compressed records for {key} in {case} pass {i+1}")
                samples.setdefault((count, case), []).append(row)
    for (count, case), rows in sorted(samples.items()):
        packed = statistics.median(r["packed_cps"] for r in rows)
        rates = [r["saved_cps"] for r in rows]
        saved = statistics.median(rates)
        spread = f" ({min(rates):,.1f}-{max(rates):,.1f})" if len(rates) > 1 else ""
        stages = " ".join(
            f"{k}={statistics.median(r['stages_s'][k] for r in rows):.3f}s"
            for k in rows[0]["stages_s"]
        )
        coverage = ""
        profile = rows[0].get("profile")
        if profile and "specialized_chunks" in profile:
            coverage = f"  specialized={profile['specialized_chunks']}/{profile['generated']}"
            vertices = profile.get("cave_vertices")
            if vertices and vertices["total"]:
                coverage += f"  cave vertices skipped={vertices['skipped']/vertices['total']:.1%}"
        print(f"{count:>6} {case:9}  {packed:,.1f} packed/s  {saved:,.1f} saved/s{spread}  "
              f"{saved/14000:.1%} of 14k  {stages}{coverage}", file=sys.stderr)


if __name__ == "__main__":
    main()

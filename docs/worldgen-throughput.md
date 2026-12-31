# Offline Overworld throughput

This experiment compares Siderite's streaming scheduler with a whole-square batch
scheduler. It changes no server defaults. Both use the pinned Rust Overworld generator
with structures, the light engine, the chunk NBT encoder, zlib and the Anvil region writer.

## Local results

Medians of three passes on Windows, Ryzen 5 7600X (6 cores, 12 logical processors),
32 GB RAM, 16 workers, Rust 1.100.0. Siderite 0.2.0 at `d9d5a34016` with the
benchmark overlay, Minecraft 26.4.1 data, optimized `fast` profile, native CPU.

| Square | Scheduler | Packed chunks/s | Saved chunks/s | Time through sync |
|---|---|---:|---:|---:|
| 4,096 at origin | Streaming | 2,193 | 2,133 | 1.92 s |
| 4,096 at origin | Batch | 2,109 | 2,062 | 1.99 s |
| 16,384 far away | Streaming | 2,387 | 2,288 | 7.16 s |
| 16,384 far away | Batch | 2,490 | 2,396 | 6.84 s |

Batch saved 3.3% fewer chunks per second at the origin and 4.7% more on the
far square. The same scheduler won each of the three passes for each square.
Terrain generation (3.63 s) and decoration (1.85 s) accounted for most of the
far batch time. The median time spent writing after compression was 0.26 s.

All 122,880 chunk readbacks passed. Streaming and batch produced matching
checksums across all passes, `851f15d45d3729ba` at the origin and
`f602c8f43ab4205d` far away. The checks cover block states, biomes and
lighting. They do not establish parity with another generator or a live server.

## Reproduce

From a recursive Siderite checkout, set `$resources` to your prepared 26.4.1
resource directory in PowerShell. Skip the first line if this revision of the
workspace has already been assembled.

```powershell
cargo run --locked -- workspace
Push-Location target/siderite
$env:RUSTFLAGS = "-C target-cpu=native"
cargo build --locked --profile fast --no-default-features -p horizon-client-lib --example worldgen_throughput
Pop-Location
$bench = "target/siderite/target/fast/examples/worldgen_throughput.exe"
python tools/worldgen_throughput.py $bench $resources --workers 16 --passes 1 --smoke
python tools/worldgen_throughput.py $bench $resources --workers 16 --passes 3 > target/worldgen.jsonl
```

The Python driver starts each pass and mode in a new process with a private temporary
directory. It alternates which mode runs first. Standard output contains JSON lines.
Standard error shows progress and the median rates. The small smoke test uses 4×4
and 8×8 squares. Use the same binary for checksum comparisons.

## What counts

The [Calcite worldgen workload](https://github.com/ellipog/calcite/blob/main/bench/README.md#worldgen-benchmark)
uses seed `114862964781274189`. Each process first measures the 64×64 square at
the origin (chunk coordinates −32 through 31 on each axis). It then measures
128×128 chunks around block (1,000,000, 1,000,000), chunks 62,436 through 62,563.
The origin pass warms the generator for the second measurement. Both use normal
Overworld terrain without extra data packs.

- **Packed** starts after resource loading and generator setup. It includes generating
  neighbors, placing features, finishing columns, lighting, encoding NBT and compressing
  the requested chunks in memory. Only the requested square contributes to the count.
- **Saved** uses the same start and ends after the region writers finish and sync the
  new `.mca` files. Files are grouped by region and written in parallel.
- **Verification** runs after both timers. It reopens every region, checks the exact
  compressed records and positions, decodes full lit chunks and compares every
  section's blocks, biomes and light to memory. The runner compares checksums of
  these values across modes and repetitions. Temporary files are then removed.

The streaming control advances a band of about 1,024 chunks. The batch experiment
generates the entire square plus three rings of neighbors up front. A feature can
change a 3×3 area. To keep overlapping writes in the same order as the streaming
band, each decoration job waits for its western neighbor and the job two chunks
east in the preceding row. The western neighbor covers that dependency at the
right edge. Independent jobs continue as soon as their own inputs are ready.
Both modes retain lit output until verification, so this test uses more memory
than normal streaming.

These are offline chunk-region timings. They exclude server startup, tick-driven
postprocessing, separate entity and POI files, level metadata, networking and
rendering. The files are temporary terrain regions, not a playable world export.
The measurements cannot establish live flight speed or the performance of another
generator on different hardware.

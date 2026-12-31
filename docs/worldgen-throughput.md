# Offline Overworld throughput

This experiment compares Siderite's streaming scheduler with two ways of scheduling
a whole square. All use the pinned Rust Overworld generator with structures, the
light engine, the chunk NBT encoder and the Anvil region writer. The experiment
keeps zlib as the default. A separate LZ4 case measures the speed and size tradeoff
of another supported region codec.

## Local results

The fastest individual far run in the tuning sweep reached **2,638 packed
and 2,544 saved chunks/s** with 16 workers, 6×6 jobs and zlib, before the
writer change. That is 18.2% of the 14,000 saved chunks/s goal.

The final four-pass comparison ran while other builds and searches were active.
CPU idle time was still zero immediately after the benchmark. The table shows
median rates and the full range of saved rates under that load. The large
overlap between ranges limits estimates of the speedup from any one change.
Do not compare these medians directly to the earlier tuning run.

| Square | Scheduler and codec | Packed/s | Saved/s | Saved/s range | Region MiB |
|---|---|---:|---:|---:|---:|
| 4,096 at origin | Streaming, zlib | 855 | 848 | 638–1,031 | 34.5 |
| | Linear, zlib | 676 | 658 | 512–817 | 34.5 |
| | Tiled, zlib | 795 | 788 | 574–1,013 | 34.5 |
| | Tiled, LZ4 | 810 | 794 | 505–1,050 | 52.2 |
| 16,384 far away | Streaming, zlib | 1,009 | 989 | 777–1,178 | 153.9 |
| | Linear, zlib | 979 | 964 | 835–1,008 | 153.9 |
| | Tiled, zlib | 1,039 | 1,019 | 798–1,350 | 153.9 |
| | Tiled, LZ4 | 1,324 | 1,288 | 980–1,418 | 235.3 |

On the far square, the median tiled zlib times were 7.90 s for terrain,
4.63 s for decoration, 0.42 s for finishing, 1.03 s for lighting, 1.67 s for
packing and 0.40 s for writing. LZ4 reduced median packing time to 0.76 s
and used 53% more disk space. The writer change affected every case in this
comparison, so these numbers do not isolate its effect.

All **327,680** chunk readbacks passed. All four cases agreed on the decoded
chunk NBT, including 2,843 block entities at the origin and 6,983 far away.
The compressed zlib records of both batch schedules also matched the original
batch implementation instrumented with the same digest before tuning.

| Square | Terrain checksum | SHA-256 of original batch records |
|---|---|---|
| Origin | `851f15d45d3729ba` | `791b921d55c63ed8447d1e16a4e5341ce99286722ca1a36e1097ebc06a3e6e95` |
| Far | `f602c8f43ab4205d` | `0b340d9a614eca2aa420dc971072255bc93e172cdc5e118175d19ecbf5a6bd36` |

Machine and build were Windows, Ryzen 5 7600X (6 cores, 12 logical processors),
32 GB RAM, 16 workers, Rust 1.100.0, Siderite 0.2.0 with the benchmark overlay,
Minecraft 26.4.1 data and the optimized `fast` profile with native CPU features.

## What the profile showed

The initial linear sweep, before the writer change, produced the following far
rates. All five worker counts produced the same compressed zlib records. This was
a short tuning sweep with one run per setting and two for 16 workers.

| Workers | Packed chunks/s | Saved chunks/s |
|---:|---:|---:|
| 6 | 1,498 | 1,473 |
| 8 | 1,840 | 1,802 |
| 10 | 2,187 | 2,133 |
| 12 | 2,345 | 2,266 |
| 16 | 2,381 | 2,276 |

With 16 workers, the far square averaged 3.79 s in terrain and 1.88 s in
decoration. Roughly 72% of the accumulated terrain worker time went to the
fused pass. Native instruction samples from the benchmark process pointed to
Perlin noise volume evaluation and aquifers during terrain generation, ore
and tree placement during decoration, and deflate during packing. Samples
from an optimized binary can land on nearby symbols, so use the instrumented
times for comparisons.

For the same seed and square, visiting 6×6 tiles in reverse coordinate order
cut the carver timer from about 7.1 to 3.2 summed worker-seconds in an early
trial. In the loaded comparison it went from 16.6 to 8.2 worker-seconds.
Shared 2×2 lighting and overlapping feature placement with terrain work gave
no consistent improvement. The final implementation keeps the separate phases.

At 14,000 chunks/s the whole far run has **1.17 s**. Even the faster terrain
trial took **3.26 s** for terrain alone. Eliminating the cost of saving would
still leave terrain and decoration well over budget on this machine.

## Reproduce

From a recursive Siderite checkout, set `$resources` to your prepared 26.4.1
resource directory in PowerShell. Assemble this revision in a fresh workspace.

```powershell
cargo run --locked -- workspace
Push-Location target/siderite
$env:RUSTFLAGS = "-C target-cpu=native"
cargo build --locked --profile fast --no-default-features -p horizon-client-lib --example worldgen_throughput
Pop-Location
$bench = "target/siderite/target/fast/examples/worldgen_throughput.exe"
python tools/worldgen_throughput.py $bench $resources --workers 16 --compare --passes 1 --smoke
python tools/worldgen_throughput.py $bench $resources --workers 16 --compare --passes 4 > target/worldgen.jsonl
```

The Python driver starts each pass and mode in a new process with a private temporary
directory. It rotates the order so every case goes first once in four passes.
Standard output contains JSON lines. Standard error shows progress, median
rates and stage timings. The small smoke test uses 4×4 and 8×8 squares.
Omit `--compare` for just batch and streaming with zlib. Use `--tile N` to
change the batch terrain job size or `--seed N` to check a different signed
64-bit seed. Each comparison uses the same binary, world seed and coordinates.

The JSON field `stages_s` reports elapsed seconds. The batch-only field
`profile.terrain_worker_s` sums each generator timer across workers. Those
intervals overlap and include scheduling delays. The `fused` timer covers
noise, aquifers and the combined terrain and surface pass. The separate
`surface` timer stays at zero for this Overworld path. `profile.generated`
counts all terrain columns including the three outer rings.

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
  compressed payloads, timestamps, codecs and positions, decodes full lit chunks
  and compares every section's blocks, biomes and light to memory. Temporary
  files are then removed.

The driver fails if any case changes the terrain checksum or the SHA-256 digest
of the decoded NBT. Each region hashes its chunks in row order, then the run
hashes the region digests in coordinate order. The only list sorted for this
comparison is `block_entities`, by position. Streaming moves these into a live
hash map, so the control takes a save snapshot that restores the entities and
custom names. The original streaming benchmark omitted this step. For each
batch codec the driver also requires the same compressed bytes across schedules
and repetitions, with positions and lengths included in the digest.

The streaming control advances a band of about 1,024 chunks. The linear control
uses one terrain column per work item. A tiled job visits a 6×6 square from
the southeast corner so a worker can reuse recent carver paths and climate
samples. Edge jobs stop at the three-ring boundary. A feature can
change a 3×3 area. To keep overlapping writes in the same order as the streaming
band, each decoration job waits for its western neighbor and the job two chunks
east in the preceding row. The western neighbor covers that dependency at the
right edge. Independent jobs continue as soon as their own inputs are ready.
All cases retain lit output until verification, so this test uses more memory
than normal streaming.

The new-region writer buffers 256 KiB and appends sector padding with each
record. It flushes before writing the header, syncing the file and publishing
it with the existing non-overwriting hard link. Existing regions still use
the separate in-place writer.

These are offline chunk-region timings. They exclude server startup, tick-driven
postprocessing, separate entity and POI files, level metadata, networking and
rendering. The files are temporary terrain regions, not a playable world export.
The measurements cannot establish live flight speed or the performance of another
generator on different hardware.

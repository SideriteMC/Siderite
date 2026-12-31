# Offline Overworld throughput

This experiment measures Siderite's Overworld generator with structures, lighting,
chunk NBT encoding and the Anvil region writer. It compares two builds on identical
squares. A separate mode compares streaming, linear and tiled scheduling. The
default codec is zlib. LZ4 measures the speed and size tradeoff of another supported
region codec.

## Local results

The candidate's fastest median on the far square was **2,087 saved chunks/s**
with 16 workers and LZ4, or **14.9% of 14,000/s**. The control reached 2,131/s
with the same codec. With default zlib the candidate saved 1,778/s versus
1,828/s for the control. Terrain used less time with zlib, but the complete
workload showed no reliable throughput improvement. The candidate's best
individual saved rate on the far square was 2,196/s.

This replaces the previous four-pass report. Cargo had reused an earlier
scheduling experiment for that report. These results compare a fresh build of
`c0d203f9e7` with the generator changes below. Both use the same tiled
scheduler, 6×6 jobs and region writer. The executable SHA-256 prefixes
were `49cb39b66969` and `8509e80905f4` respectively.

The table shows medians and the range of saved rates. There were 12 runs
per build with zlib and six with LZ4 at the default seed. Background load
varied, and the slowest candidate zlib write took 2.93 s. All runs are
included. LZ4 used 53% more disk space for the far square.

| Chunks | Build and codec | Packed/s | Saved/s | Saved/s range | Region MiB |
|---:|---|---:|---:|---:|---:|
| 16,384 | Control · zlib | 1,890 | 1,828 | 1,646–2,150 | 153.9 |
| 16,384 | Candidate · zlib | 1,919 | 1,778 | 1,576–2,187 | 153.9 |
| 16,384 | Control · LZ4 | 2,205 | 2,131 | 1,599–2,282 | 235.3 |
| 16,384 | Candidate · LZ4 | 2,162 | 2,087 | 1,749–2,196 | 235.3 |
| 4,096 | Control · zlib | 1,582 | 1,557 | 1,203–1,690 | 34.5 |
| 4,096 | Candidate · zlib | 1,404 | 1,377 | 675–1,959 | 34.5 |
| 4,096 | Control · LZ4 | 1,525 | 1,500 | 1,352–1,562 | 52.2 |
| 4,096 | Candidate · LZ4 | 1,577 | 1,538 | 1,387–1,783 | 52.2 |

On the far square with zlib, median terrain time fell 4.9%. The fused pass
went from 55.13 to 52.63 summed worker-seconds. Feature placement took 2.5%
longer. The two builds used the same lighting, encoder and writer source code.

| Stage, wall seconds | Control | Candidate |
|---|---:|---:|
| Terrain | 4.727 | 4.496 |
| Feature placement | 2.441 | 2.502 |
| Finishing | 0.144 | 0.166 |
| Lighting | 0.445 | 0.520 |
| Encoding and compression | 0.898 | 0.960 |
| Region writes and sync | 0.257 | 0.286 |

Stage medians are independent. The throughput calculation uses actual total
elapsed time per pass. For the eight zlib runs per build with process timings,
median CPU time fell from 104.39 to 101.41 CPU-seconds (2.9%). Windows process
times sum work across threads and include setup, both squares and verification.

The default-seed comparison combined three series with rotating run order.

| Series | Passes per build | Far saved/s, control | Far saved/s, candidate |
|---|---:|---:|---:|
| Initial zlib | 4 | 1,948 | 1,875 |
| Initial LZ4 | 2 | 1,992 | 2,068 |
| CPU comparison, automatic dispatch, zlib | 4 | 1,743 | 1,678 |
| Interleaved codecs, zlib | 4 | 1,916 | 1,893 |
| Interleaved codecs, LZ4 | 4 | 2,131 | 2,092 |

The CPU comparison also ran an intermediate build and a forced AVX-512
configuration. These are separate diagnostic cases. Only the two specified
executables with automatic dispatch contribute to the comparison above.

All **778,240** chunk readbacks in this comparison passed, including one
additional pair of zlib runs with seed `-75814231`. This covers 40,960
distinct seed and position combinations. The builds agreed on terrain
checksums and decoded NBT. The compressed records were byte-identical
within each seed and codec. The default seed had 2,843 block entities at
the origin and 6,983 far away. Its zlib records still match the original
batch implementation.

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
trial. Shared 2×2 lighting and overlapping feature placement with terrain work gave
no consistent improvement. The final implementation keeps the separate phases.

At 14,000 chunks/s the whole far run has **1.17 s**. Terrain and decoration
each exceeded that budget on this machine, even before lighting or saving.

## Changes to the generator

- **Perlin noise.** An octave keeps one immutable set of vertical lattice cells,
  offsets, fades and run lengths. Reuse requires the exact Y origin, stride, count,
  scale and fudge, including the floating-point bits. A different grid uses local
  scratch space. One column of permutation rows serves all Z positions and adjacent
  X positions with the same permutation pair. Sparse volumes fill just the runs
  needed by the requested samples and their SIMD windows.
- **Aquifers.** The terrain path computes a band's air boundary from the fluid
  levels and the global lava cutoff. Mixed levels keep the five-block pressure
  margin. The fill groups uniform fluid rows only when the update flag stays
  clear. It tests rock density inside each run and resolves the first row over
  lava individually. Custom density callbacks and standalone queries retain
  the full search.
- **Feature placement.** When a placement ends with an in-square offset, a
  height draw and a biome check, the placer carries a single position through
  those steps. It keeps the original query order and uses the general path near
  the work limit. A separate comparison with the old placer matched the query
  sequence and the next random draw across 260 seeds, including injected errors.
- **Ore veins.** The interpolation fractions and sine factors depend only on
  vein size. The generator computes them when loading the feature and still draws
  each random radius in order. The per-state memo keeps the first matching target.
  Rules that draw random numbers bypass the memo. Row masks cover just the
  surviving spheres' footprint. Ore attempts check the first column before
  asking for height bounds. Computing a bound unpacks the chunk's heightmap
  in one pass.

An isolated native AVX-512 test of 5×49×5 Perlin volumes used four scales
and four patterns of requested rows, alternating old and new implementations
for 13 repetitions of 1,500 volumes per case. The median of the 16 ratios of
new to old time was 0.846. The requested samples matched bit for bit. This is
a diagnostic measurement of repeated grids. The full-world comparison above
includes the other stages and the cost of switching grids.

## Reproduce

From a recursive Siderite checkout, set `$resources` to your prepared 26.4.1
resource directory in PowerShell. Use Python 3.11 or later. Assemble this
revision in a fresh workspace.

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

For an engine comparison, build the benchmark from `c0d203f9e7` in a separate
recursive checkout using the same profile and flags. Copy that executable to
`target/control-hot.exe` in the candidate checkout. These commands repeat the
same workloads and counts in a single series per codec. The local measurements
above also interleaved codecs and collected separate process timings.

```powershell
python tools/worldgen_throughput.py $bench $resources --baseline target/control-hot.exe --passes 12 > target/paired.jsonl
python tools/worldgen_throughput.py $bench $resources --baseline target/control-hot.exe --passes 1 --seed -75814231 > target/second.jsonl
python tools/worldgen_throughput.py $bench $resources --baseline target/control-hot.exe --passes 6 --lz4 > target/lz4.jsonl
```

The Python driver starts each pass and mode in a new process with a private temporary
directory. It alternates which build goes first in paired runs. In `--compare`
mode every case goes first once in four passes. Each row records a SHA-256
fingerprint of its executable. Paired runs reject identical executables.
Standard output contains JSON lines. Standard error shows progress, median
rates and stage timings. The small smoke test uses 4×4 and 8×8 squares.
Omit `--compare` for just batch and streaming with zlib. Use `--tile N` to
change the batch terrain job size or `--seed N` to check a different signed
64-bit seed. Each comparison uses the same world seed and coordinates.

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

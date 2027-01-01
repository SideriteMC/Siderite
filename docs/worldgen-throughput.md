# Offline Overworld throughput

This experiment measures Siderite's Overworld generator with structures, lighting,
chunk NBT encoding and the Anvil region writer. It compares two builds on identical
squares. A separate mode compares streaming, linear and tiled scheduling. The
default codec is zlib. LZ4 measures the speed and size tradeoff of another supported
region codec.

## Specialized density execution

The control is `89096f0b66`. Both builds use the same generator inputs,
6×6 jobs, 16 workers, lighting, encoding and region writer. The candidate
changes how the engine evaluates the final Overworld density.

The highest median on the 16,384-chunk square was **2,159 saved chunks/s**
with LZ4, up 4.0% and **15.4% of 14,000/s**. The default zlib result
was almost unchanged. These are medians of four pairs per codec, with
fresh processes and alternating order on the same Windows Ryzen 5 7600X
(6 cores, 12 threads, 32 GB RAM, native CPU flags, 26.4.1 data).
The executable SHA-256 prefixes were `a92094e1bd17` and `1406989b0a9f`.

| Square | Codec | Previous packed/s | New packed/s | Previous saved/s | New saved/s | New saved/s range |
|---|---|---:|---:|---:|---:|---:|
| 16,384 far | zlib | 1,916 | 1,920 | 1,863 | 1,869 | 1,449–1,948 |
| 16,384 far | LZ4 | 2,143 | 2,225 | 2,076 | 2,159 | 2,089–2,195 |
| 4,096 origin | zlib | 1,506 | 1,725 | 1,488 | 1,699 | 1,269–1,722 |
| 4,096 origin | LZ4 | 1,700 | 1,716 | 1,671 | 1,683 | 1,643–1,773 |

LZ4 used 53% more region space on the distant square. The new program
won all four distant pairs with LZ4 and three with zlib. Background
load varied, especially during the zlib runs. A local wrapper measured
Windows process CPU time across startup, both squares and verification.
All eight pairs used less CPU time with the program. Median CPU time
fell from 104.07 to 100.40 seconds for zlib and 98.62 to 94.68 for LZ4.

| Far stage, median seconds | Previous zlib | New zlib | Previous LZ4 | New LZ4 |
|---|---:|---:|---:|---:|
| Terrain | 4.776 | 4.064 | 4.204 | 3.966 |
| Feature placement | 2.363 | 2.684 | 2.341 | 2.283 |
| Finishing | 0.157 | 0.163 | 0.149 | 0.152 |
| Lighting | 0.501 | 0.607 | 0.478 | 0.503 |
| Encoding and compression | 0.913 | 1.218 | 0.436 | 0.503 |
| Region writes and sync | 0.246 | 0.274 | 0.287 | 0.232 |

At 14,000/s the entire far run has **1.17 s**. Terrain and feature
placement each exceed that budget. Throughput uses the measured totals.
The independent stage medians need not sum to the median total.

The program handled all 4,900 and 17,956 terrain chunks, including the
border rings. It skipped 43.6% and 46.4% of coarse cave vertices. On the
distant square that eliminated 6,136,398 of 13,219,825 grid positions
shared by three fields. Eligible terrain noise samples fell from 267.9
million to 256.3 million across all fields before border reuse.

The paired runs and an additional zlib pair with seed `-75814231` checked
**368,640 chunk readbacks** across 40,960 distinct seed and position
combinations. Blocks, biomes, light and decoded NBT agreed. The compressed
region records also matched byte for byte within each codec. A separate
`--horizonx --compare` pass checked 83,464 more readbacks across tiled,
streaming, linear and LZ4 runs. The historical 16,641-chunk square reached
1,940 saved/s with tiled zlib and 2,217 with LZ4 in that single pass.

### Execution plan

The compiler recognizes the combination of five linear 4×8×4 upscales,
squeeze, range choice, two absolute ridges and their minimum with land.
It reads the thresholds and multipliers from the compiled operations.
The same noise samplers fill the five coarse grids in their original
order. The structure adjustment still runs after the minimum.

The SIMD loop interpolates one X plane and one Z column at a time.
It combines the five fields as it expands Y, keeping the original
floating-point operation order, tie handling and eight-block ramp.
A 184-row chunk uses 15 KiB of scratch for the five grids and the
interpolation workspace. One expanded intermediate alone took 184 KiB.
This excludes the output, scratch in child samplers and their caches.

For each cave selector vertex outside a conservative negative interval,
the program keeps the entire surrounding 3×3×3 neighborhood. That covers
every corner of each cell that could select cave thickness or either
ridge. The three fields can skip the remaining positions. A constant
selector branch can skip all three. Unrecognized graphs, mapped coordinates,
scalar and masked queries, partial cells, small volumes, sparse previews
and non-unit strides retain the existing evaluator.

A temporary side-by-side check compared the program's output with the
original sampler tree before the structure adjustment. All **22,179,840
density values** matched bit for bit across 343 volumes. These included
the prepared Overworld worker test on seed `12345` plus two 12×12 squares
at the benchmark centers on seed `114862964781274189`. The program skipped
some cave vertices on 195 volumes and all cave vertices on 69 more.
The regression test also compares a mixed selector with skipped vertices
set to NaN on every supported SIMD path.

A separate synthetic test with cheap corner inputs
timed the program against the ordinary sampler tree. Median time per mixed
184-row volume fell from 62.1 to 30.5 μs and per 224-row volume from 66.5
to 37.4 μs across 12 alternating pairs of 384 evaluations. Those timings
exclude the real cost of noise, generation and saving.

## Previous results with shared noise borders

The 16-worker experiment reached **2,122 saved chunks/s** with default
zlib on the distant square, 15.2% of the 14,000/s target. The previous
branch build reached 1,900/s. The zlib median rose 11.7%, but the LZ4
median fell 8.9%. Background load varied substantially. These trials do
not establish a consistent end-to-end speedup across codecs.

The table gives medians of four fresh processes per build and codec, with
the order reversed on alternating passes. The range covers every saved
rate in that series. The machine ran Windows on a Ryzen 5 7600X with
6 cores, 12 logical processors and 32 GB RAM. Both builds used native
CPU flags and Minecraft 26.4.1 data. The previous and new executable
SHA-256 prefixes were `8509e80905f4` and `a92094e1bd17`.

| Square | Codec | Previous packed/s | New packed/s | Previous saved/s | New saved/s | New saved/s range |
|---|---|---:|---:|---:|---:|---:|
| 16,384 far | zlib | 1,958 | 2,193 | 1,900 | 2,122 | 1,112–2,486 |
| 16,384 far | LZ4 | 2,317 | 2,086 | 2,219 | 2,021 | 1,584–2,376 |
| 4,096 origin | zlib | 1,722 | 1,837 | 1,693 | 1,808 | 1,383–1,985 |
| 4,096 origin | LZ4 | 1,939 | 1,765 | 1,897 | 1,725 | 1,484–2,005 |

The distant square needs to finish in **1.17 s** to reach 14,000/s.
Terrain alone took 3.94 s and feature placement took 2.12 s. Removing the
entire encoding and disk costs would still leave both stages over budget.
The new cache supplied 51.8 million of 267.9 million eligible noise samples
on the distant square and 14.8 million of 70.8 million at the origin.

| Median stage seconds, far zlib | Previous | New |
|---|---:|---:|
| Terrain | 4.506 | 3.940 |
| Feature placement | 2.190 | 2.124 |
| Finishing | 0.158 | 0.135 |
| Lighting | 0.550 | 0.504 |
| Encoding and compression | 0.981 | 0.895 |
| Region writes and sync | 0.259 | 0.251 |

The paired series and a separate zlib pair on seed `-75814231` checked
368,640 readbacks. Both builds matched for terrain, biomes, lighting,
decoded NBT and compressed records within each codec. One additional
`--horizonx --compare` pass checked 83,464 readbacks across tiled, linear,
streaming and LZ4 modes. All matched on terrain and decoded NBT. The tiled
zlib run saved 2,131/s on the 16,641-chunk historical area.

A separate two-pass sweep reversed the order of seven configurations
and collected Windows process times. For the standard 6×6 jobs, median
CPU time fell from 103.59 to 101.15 seconds with zlib and from 100.55 to
98.37 with LZ4. These totals include startup, both squares and verification.
Far saved rates changed from 1,865 to 2,095/s with zlib and from 1,978
to 1,996/s with LZ4. The 4×4 and 8×8 variants saved 1,972 and 1,952/s
with LZ4. Clustering alone reached 2,099/s in that small LZ4 sweep,
so the measurements do not isolate a speedup from noise reuse alone.

The initial pair, smoke test and tuning sweep added 327,840 readbacks,
bringing the total across these checks to **779,944**. The intentionally
discarded prototype with a differing digest is excluded.

## Interpreting the 14,000 target

The supplied comparisons time three different workloads. The first chart
claims 14,834 chunks/s with 16 workers through lighting and packing, with no
disk writes. The later charts give 12,997/s for 4,096 new chunks saved near the
origin and 13,795/s for a 16,384-chunk distant square. The clip says it was
drawn afterwards. Its total rises from 32,856 to 178,514 across ten one-second
intervals, about 14,566/s. That checks the counter's arithmetic. It gives no
information about what each chunk contains or how long rendering took.

The historical and current comparison areas differ slightly.

- [HorizonX's December 19 report](https://github.com/SaphirePay/HorizonX/blob/master/horizonsx/docs/performance/chunk-throughput.md)
  matches the quoted Calcite 26.3 value of 1,473.3/s. It used a Ryzen 7
  7800X3D, 4,225 warm-up chunks and 16,641 measured chunks. Its timer
  stopped at the server's completion message, before shutdown and final
  flush. Use `--horizonx` here for those coordinates, −32 through 32 and
  62,436 through 62,564 on both axes. Our saved timer includes sync.
- [Calcite's benchmark](https://github.com/ellipog/calcite/blob/main/bench/README.md#worldgen-benchmark)
  counts chunk midpoints. Its 128×128 square and 512-block origin warm-up
  are the default here. We use its vanilla-terrain option without packs.

I couldn't verify the Blood build, its CPU, its compression or a world
comparison against Siderite. Two public projects describe relevant techniques.
[HorizonX](https://github.com/SaphirePay/HorizonX/commit/e59aee7d0979d3ff3a6607482306ba321d1a6518)
shares density corners, resolves uniform fluid bands together and skips
interpolation where bounds prove air or stone. Its reported 16-worker result
was about 1,545/s. [MC Hyper's Blood terrain work](https://github.com/Noisemaker111/mc-hyper/commit/3250f9f468db7c2124de44d6cf6d0e67ee07e742)
also skips unnecessary noise and writes sections in bulk. Its 7.5× result
measured the terrain kernel alone. Neither source establishes the method
behind the supplied 14,834/s figure.

## Architecture experiments

The control for this series is `02a6c5a8b4`, the previous local experiment.
Use that revision's executable as `--baseline` for the default squares.
Both builds use the same seed, world data, feature order, lighting, NBT
encoder and region writer. The tile scheduler is specific to the offline
benchmark. The Perlin change is in the engine overlay.

- A first cache at the tiled interpolation step had zero hits. Tracing
  prepared Overworld generation showed that the expensive 5×24×5 grids
  bypassed that step. The retained cache works at the underlying noise
  sampler, before the graph combines fields.
- A scheduler that finished, lit and encoded columns during decoration
  produced a different saved NBT digest for the far square despite matching
  blocks, biomes and light. It was rejected. Delaying encoding until all
  decoration finished restored matching output on both seeds. The overlap
  used slightly more CPU than the simpler clustered scheduler in two trials,
  so the retained design keeps the separate stages.
- Workers claim adjacent tiles in reverse Morton order. The order of
  overlapping feature writes is unchanged. The new noise regression test
  compares adjacent grids with independent, full-volume noise evaluations
  after changing the mask, vertical extent, scale and seed.

## Earlier results for the previous branch build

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
python tools/worldgen_throughput.py $bench $resources --workers 16 --horizonx --compare --passes 1 > target/historical.jsonl
```

For the density comparison, build the benchmark from `89096f0b66` in a
separate recursive checkout using the same profile and flags. Copy that
executable to `target/arch3.exe` in the candidate checkout.

```powershell
python tools/worldgen_throughput.py $bench $resources --baseline target/arch3.exe --require-specialized --passes 4 > target/paired.jsonl
python tools/worldgen_throughput.py $bench $resources --baseline target/arch3.exe --require-specialized --passes 1 --seed -75814231 > target/second.jsonl
python tools/worldgen_throughput.py $bench $resources --baseline target/arch3.exe --require-specialized --passes 4 --lz4 > target/lz4.jsonl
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

`--require-specialized` fails if the candidate batch generator did not use
the density program once per generated terrain chunk. The control and
streaming runs are exempt. `profile.specialized_chunks` counts those calls.
`profile.cave_vertices` counts positions on the selector grid once per
vertex, even though three fields share the mask. Skipped vertices measure
how much of that grid the program can discard. Actual noise work also
depends on vertical limits and reuse of neighboring chunks.

`profile.border_samples` counts eligible Perlin samples in the terrain
context and how many came from previously generated neighbors. A masked
request counts only the requested heights. The count excludes the separate
climate lattice shared with biome sampling.
For a 5×5 grid at one height, an eastern neighbor can supply five points,
and a southern neighbor can supply four more. The sampler evaluates the
remaining 4×4 rectangle in one bulk call. It widens that rectangle whenever
an edge is unavailable or omits even one requested height.

The worker keeps the last west face and eight north faces per eligible
input, with at most 48 inputs and 64 vertical levels. It checks the input
allocation, both scale bit patterns, grid shape, spacing, coordinates and
valid heights. This runs only for built-in Perlin and smeared Perlin inputs
and stacks made of them. The higher-level density graph still sees its
original complete volume. Workers release the borders with their scratch
space.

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
uses one terrain column per work item. Workers claim nearby tiles in reverse
Morton order from a shared counter. This keeps more of the active workers'
17×17 cave-origin neighborhoods in the same shared cache. A tiled job visits
a 6×6 square from the southeast corner so a worker can reuse recent carver
paths and noise edges. Edge jobs stop at the three-ring boundary. A feature can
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

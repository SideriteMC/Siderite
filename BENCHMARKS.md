# Siderite benchmarks

## Minecraft Java Edition 26.4.1

The 0.2.0 release uses protocol 779 and [Horizon d46e9fd29e](https://github.com/horizon-rust/horizon/tree/d46e9fd29e1ee8e2739beabab7a3b86544baaaa2).
We have no measured player limit for the Linux release binaries.

### Saving a large edit

On 29 December 2026 a Windows development build of [Siderite f1ffd5b5a4](https://github.com/SideriteMC/Siderite/commit/f1ffd5b5a41cdbf4afb22acd8c472ad530df013a)
used the same Horizon pin and gameplay sources as 0.2.0. In one local run,
the profiler recorded **159.05 ms** of autosave work across three passes.
The longest pass took **151.62 ms**. At 20 ticks per second a tick has
50 ms, so an edit of this size can cause a visible pause.

| Workload | Result |
| --- | --- |
| 20 lines of 512 gold blocks across 640 chunks | 10,240 of 10,240 blocks verified on disk before shutdown |
| Autosave passes, in order | 4.98 ms, 2.45 ms, 151.62 ms |

The server used a fresh peaceful superflat world with seed 42, no players,
no plugins and no item ledger. It ran at low priority on four logical CPUs
with three Rayon workers and parallel ticks enabled. The test flushed the
baseline, paused saving during the edits, re-enabled it and accelerated the
save countdown with a tick sprint. It then read the region files while the
server was still running. These timings describe one burst of writes.
They do not measure sustained TPS, exploration or multiplayer capacity.

## Measuring your server

Use a disposable copy of the world and record the two revisions in the
archive, CPU, RAM, storage, view and simulation distances, plugins and player
activity. Check `/tps` and `/mspt` in game. From the server directory, run
`bin/horizon-server status --json` for a machine-readable sample.
Collect repeated samples during normal play, exploration and autosaves.
Keep the workloads separate and record the slow ticks as well as the average.

[Earlier benchmarks](https://github.com/SideriteMC/Siderite/blob/e213a2930ccd06ef59803a1dfbc539a94e8cc599/BENCHMARKS.md)
describe older builds, including Minecraft 26.3. Their player counts and tick
times do not establish capacity for this release.

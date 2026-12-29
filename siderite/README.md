# Maintaining the Siderite layer

The initial port comes from Siderite `e213a2930c` and targets Horizon `d46e9fd29e`.
The gitlink at the repository root is authoritative. Never edit the submodule.

1. Run `cargo run --locked -- workspace` to create `target/siderite`. Keep your
   own source files and plugins outside this disposable worktree.
2. Edit new modules in `siderite/modules/`, the SDK in `crates/siderite-plugin-sdk/`
   and examples in `examples/plugins/`. The builder copies tracked files into
   the worktree and refuses to replace an upstream file. Stage new files before
   verifying. Recreate the workspace after changing these inputs.
3. For changes to upstream files, edit the generated worktree and run
   `git -C target/siderite diff HEAD --binary --output=../../siderite/integration.patch`.
   Review that diff. Only integration changes to existing upstream files belong
   in the patch. Leave new Rust modules out of the generated worktree's index.
4. Run `cargo run --locked -- build` for a fresh assembly and the release checks.
   After saving your changes outside the generated worktree, remove it with
   `git -C horizon worktree remove --force ../target/siderite`. This discards
   edits inside the generated copy.

For an incompatible upstream revision, keep the current pin. Use a separate
detached worktree of the candidate to resolve each rejected change. Check the
upstream implementation before carrying an old workaround forward. Regenerate
the patch there and retry `cargo run --locked -- update <full-commit-sha>`.
Review the patch and pin together. A failed trial preserves the previous pin
and distribution.

The layer keeps Horizon's region ownership, item provenance and native save
callbacks on the full save transaction. Ordinary dedicated autosaves start
with 32 chunks per tick, increase the batch when edits accumulate and pause
submissions while the writer queue is at least three quarters full. After
100 ticks the full transaction runs even if edits are still arriving. Manual
flushes and shutdown bypass batching. The fast path for parallel mob preparation
also defers to the normal loop when a mod can supply a ladder hook.

The vanilla client sends jump input in lava without requesting a glide.
Siderite records a new jump press and runs the normal glide checks on the
guest's tick. Explicit glide commands take precedence. Horizon clients already
send a glide command and skip this fallback. Set `HORIZON_TEST_RESOURCES` to
the prepared Minecraft resource directory to run the lava input test with
the other layer checks.

## Testing large player counts

Use the assembled Siderite workspace above. Build the optimized dedicated
engine, protocol clients and capture reader with the same pin.

```sh
cd target/siderite
cargo build --locked --profile fast -p horizon-game --bin horizon-client --no-default-features --features upstream-parallel-mobs
cargo build --locked --profile fast -p horizon-bots
cargo build --locked --profile fast -p horizon-perf-format --example crowd-report
cd ../..
```

Only pass `--accept-eula` if you agree to the [Minecraft EULA](https://aka.ms/MinecraftEULA).
Point `--resources` at your prepared game data. On Windows add `.exe` to
the two executable paths. The analyzer defaults to `examples/crowd-report`
beside the engine. With a custom Cargo target directory adjust the paths.

```sh
python tools/crowd_bench.py --accept-eula \
  --engine target/siderite/target/fast/horizon-client \
  --bots target/siderite/target/fast/horizon-bots \
  --resources /path/to/26.4.1 --players 1000 --join-every 0.18 \
  --distance 3 --warmup 45 --seconds 60
```

This starts a private, offline, loopback-only server in a new directory
under `target/live-tests`. It uses a flat peaceful world in creative mode.
Each bot flies to its own work area, places or breaks a block once a second
and uses a chest every ten seconds. The default sends positions every tick.
`--movement reminder` sends every move and refreshes a stationary position
once per second. Both modes send tick ends and the same building actions.
The bots share the test machine with the server. Start with a small run
to check resource use. With Python's `psutil` installed the driver records
mean CPU cores and resident memory for the server and bots separately.
It stops the run when available physical memory falls below 3 GiB.
On hosts that support CPU affinity you can pass `--bot-cpus 1,3,5,7`
to keep the local clients off the server's logical CPUs. Choose CPU IDs
from the driver's allowed set. The server uses the rest. The driver
checks the applied masks and records them in `summary.json`. CPUs on
the same physical core still share execution resources.

On Windows the driver starts both processes hidden at idle priority.
Use `--server-priority below-normal` to give the server preference over
the local bots while keeping both processes in the background. On a free
test machine, `--server-priority normal` uses typical server priority and
leaves the bots at idle. The driver records the choice in `summary.json`.
Keep it constant across comparisons.

The timed window starts after everyone has joined, loaded their view and
warmed up. Inspect `summary.json`, `bots.json`, logs and `reports/*.hzperf`.
The driver checks per-player block confirmations, online counts and chest
use. It fails the timing check if any measured server tick takes 50 ms or
more, a complete second falls below 20 TPS or the capture is too short.
The timing check excludes login and travel. New terrain, survival mobs,
plugins, player density, hardware and network latency can change the result.

To measure groups in different parts of the same world, add
`--areas 4 --movement reminder --distance 2 --join-every 0.28` in place
of the corresponding options. This enables Horizon's region workers, moves
the world spawn 2,048 blocks for each new group and records their timings.
On a deployed server, `[regions]` with `enabled = true` in `server.toml`
turns on those workers at startup. Nearby areas can merge onto one worker.
Check your plugins for region compatibility before changing a live server.

Each worker timing window covers 200 global ticks. The check includes the
windows that overlap the beginning and end of the capture. A regional run
requires the same set of regions throughout, one for each area, at least
199 completions per region in each window to account for tick boundaries,
zero missed deadlines and all tick times below 50 ms. See
`workers.approximate_tps_by_region` in the summary for counts normalized to
20 global TPS. Detailed worker logs separate inbound packets, player ticks
and remaining network work. A fast global clock can coexist with slow regions.
Use `--profile-at 600` for an additional 15-second recording during login.
To compare workloads, `--build-rate 0.1` requests one block action every
ten seconds per player and leaves the chest schedule unchanged.

### Diagnosing regional spikes

The driver enables `HORIZON_REGION_PROFILE=1` for multi-area runs. The
server aggregates timings on the workers and writes one summary per
region every 200 global ticks. Look in `summary.json` for these fields.

| Field | What it measures |
| --- | --- |
| `workers.slow` | Ticks whose execution alone exceeded their scheduled interval |
| `workers.late_only` | Ticks that fit the interval but started too late to finish by the deadline |
| `workers.peak` | The single longest execution, its region, start lag, measured CPU time and longest phase |
| `region_windows[].spikes` | The same breakdown for every region in each window |
| `save_peaks_ms` | Longest save phase per region across all reported windows, including login and warm-up |

The two counts sum to the original missed-deadline count. A slow tick can
make several following ticks late. CPU time is for the worker thread and
excludes work on other threads. A gap between CPU and elapsed time can
include lock waits and scheduling delays. Use the same workload, hardware
and process priorities when comparing changes.

The Siderite layer staggers new region starts within one normal tick and
gives region jobs the same scheduling preference as the server thread
where the OS supports it. A chunk completion pass that would start too
close to a tick waits for the next processing opportunity. These changes
leave the configured rate, sprint behavior and catch-up rules intact.

The timed check covers the requested interval. Check `save_peaks_ms` even
when the timed check passes. To include a natural five-minute autosave in
the capture, start the capture before tick 6,000 and let it run past that
tick. For example, use the same paths and EULA option as above with these
load settings on an otherwise idle machine.

```sh
--players 1000 --areas 8 --movement reminder --distance 2 \
  --join-every 0.215 --warmup 45 --seconds 90 --verify-autosave
```

For the six-core Windows test host, add `--server-priority normal` and set
these variables in the benchmark shell before starting the driver.

```powershell
$env:HORIZON_SERIAL_TICK = "all"
$env:HORIZON_SAVE_THREADS = "1"
$env:RAYON_NUM_THREADS = "5"
```

The eight regions still tick in parallel. Keeping work such as entity
tracking on the region's own thread avoids waiting for shared helpers.
One chunk compression worker leaves more CPU time for simulation during
saves. Each region retains its player writer. The driver sets
`HORIZON_PARALLEL_TICK=1` and records the three variables above in
`thread_settings`. These settings are specific to this workload. Compare
them with the defaults before adopting them on a different host.

The optional `--verify-autosave` check reads the live files after timing
ends and before disconnecting the clients. It checks every offline bot's
compressed player data for its UUID, parses its statistics and advancements,
and requires all three files to have been written during the capture.
The `autosave` report gives file counts and first and last write timestamps
relative to the start. A late login ramp can push the save outside the
requested interval. Such a run fails the check.

For a longer headless run, use `--seconds 510 --autosave-checkpoints 105,405
--verify-logout` with the same player count, join interval and warm-up. Each
checkpoint requires fresh data, statistics and advancements for all 1,000
clients since the previous checkpoint or capture start. At the end, all
clients disconnect together. The driver requires one logout per player
while the server continues running.

### Routine regional saves

On a dedicated server, a region with at least eight guests can send
immutable player snapshots, statistics and advancements to the existing
per-region player writer. This applies to routine saves without native
mods, a local owner or a provenance host. The server still snapshots
the level and players in the same tick. The region acknowledges the save
round only after its player writes finish. Transfers between regions,
logout, explicit flushes and shutdown wait for pending writes. The
writer checks the same abandonment flag as the synchronous save path.

Large saves spread region starts over at most two seconds. Each background
writer spaces player writes by up to 50 ms, with the last write scheduled
within six seconds of that region's snapshot. Disk work can take longer.
The tick thread never sleeps for this pacing. A blocking save or transfer
wakes the writer and cancels all remaining delays in that batch.

Connection teardown publishes leave events to the bounded network inbox
whenever it has room. It falls back to the existing reserved control slot
under pressure. This lets a crowd disconnect without waiting for the server
to release that slot after each individual leave.

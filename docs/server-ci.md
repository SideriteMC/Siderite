# Server CI measurements

On 30 December 2026, the two pinned server verification steps consumed 3,771 of the
3,890 runner-seconds on main. The workflow now reuses compiled dependencies in
`target/horizon`. The builder still creates a fresh checkout, applies the integration
patch and executes every existing test and release check on both architectures.
Only a successful push to main can populate the cache. A miss takes the full build path.
Scheduled upstream checks use their own disposable target and bypass the cache.

## PR builds on December 31

The PR workflow uses [a Cargo profile override](../tools/ci/pr-profile.toml)
for the two release builds that feed the compatibility and packaging checks.
The server, simulation, executable entry points and plugin SDK use optimization
level 1. The large client libraries, mod host and Wasm bindings use level 0.
External dependencies default to level 0. Package-specific overrides still
apply. LTO is off and the PR archive uses fast gzip compression. Use a main
or release build for deployment and performance measurements.

The release features, assertions and test commands are unchanged. The client
tests run alongside the other tests in a separate Cargo target directory.
All workers must succeed before staging. A deliberately failing client test
in a disposable workspace stopped the build, removed the temporary checkout
and left the distribution directory empty.

The following comparisons use first attempts on the same pinned Horizon
revision. Branch pushes temporarily exercised the PR settings. Feedback
includes queueing through job completion. Full CI ends when the last of
`build`, `build-arm` and `packaging` finishes.

| Run | Required build | Full CI | Runner minutes | Estimated USD |
| --- | ---: | ---: | ---: | ---: |
| [Previous cold](https://github.com/SideriteMC/Siderite/actions/runs/52867105116) | 8m02s | 14m03s | 22.13 | $1.080 |
| [Previous warm](https://github.com/SideriteMC/Siderite/actions/runs/52869154271) | 7m17s | 13m04s | 20.43 | $1.040 |
| [Cold with compiler timings](https://github.com/SideriteMC/Siderite/actions/runs/52875736516) | 4m31s | 6m35s | 11.18 | $0.608 |
| [PR cold](https://github.com/SideriteMC/Siderite/actions/runs/52876747470) | 4m26s | 6m50s | 11.38 | $0.608 |
| [PR warm](https://github.com/SideriteMC/Siderite/actions/runs/52876450182) | 3m44s | 6m10s | 9.98 | $0.504 |

The warm run saved 3m33s for the required check and 6m54s overall compared
with the previous warm run. Restores from a cache populated by the production
profile took about 5s on x64 and 9s on ARM64. These are individual samples.
The costs use the rounded runner prices below, before credits and storage.
They describe the 32-vCPU Blacksmith runs only. Free tier quotas still
apply. The same timings have not been established on other providers.

All three PR profile runs matched the original test totals on each architecture
(612 Rust tests each) and passed all 29 Python packaging tests. The two
uninstrumented runs confirmed misses on both architectures for the cold
case and hits on both for the warm case. Each of the four archives contained
460 files. Checksums, architecture, executable modes, pinned revisions and
the inventory of non-binary files were verified across both runs.

The [production profile replay](https://github.com/SideriteMC/Siderite/actions/runs/52871751535)
with parallel client tests took 8m39s for x64 and 14m42s overall, including
cache saves, at an estimated $1.184. Main and release builds retain production
optimization. The five and ten minute targets apply to PR verification.

To revert the PR optimization independently, remove the workflow block
that sets `SIDERITE_PR_BUILD` and `PR_ARCHIVE`. That restores the default
release settings and compression. The unmodified production cache remains
usable for debug test dependencies.

## Earlier parallel builds on December 31

The first parallel version ran the engine, utilities and tests concurrently.
ARM64 uses the same steps. Both use 32 vCPUs on pushes and pull requests.
Packaging still uses four. These are first attempts on the same Rust and
Horizon versions as the December 30 runs, with the same release flags and tests.

| Run | Required build | Last job | Runner minutes | Estimated USD |
| --- | ---: | ---: | ---: | ---: |
| [Previous cold](https://github.com/SideriteMC/Siderite/actions/runs/52853230295) | 22m17s | 42m54s | 65.45 | $0.407 |
| [Parallel cold](https://github.com/SideriteMC/Siderite/actions/runs/52867105116) | 8m02s | 14m03s | 22.13 | $1.080 |
| [Previous warm](https://github.com/SideriteMC/Siderite/actions/runs/52859789558) | 18m42s | 36m25s | 55.32 | $0.345 |
| [Parallel warm](https://github.com/SideriteMC/Siderite/actions/runs/52869154271) | 7m17s | 13m04s | 20.43 | $1.040 |

Warm feedback improved by 11m25s for the required check and 23m21s overall.
The estimated increase was $0.695 per warm run. The two changes were measured
together. The sample does not establish a long-term median or tail latency.
Both parallel runs took 8s to start x64 and 11s to start ARM64. Warm restores
took 5s and 11s. The engine compile still took 6m28s and 11m48s respectively.

The [32-vCPU runners](https://docs.blacksmith.sh/blacksmith-runners/overview)
cost [an estimated $0.064/min for x64 and $0.040/min for ARM64](https://www.blacksmith.sh/pricing).
At their time limits, 14 x64 minutes, 25 ARM64 minutes and 5 packaging minutes
total $1.936 at list price. Job timeouts fail the run. They cannot enforce a
provider billing cap. Manual runs use 16 x64 vCPUs for up to 28 minutes because
they also test upstream. Scheduled runs retain the original upstream job.
Neither manual nor scheduled runs were replayed.

Only the pinned verification step sets `SIDERITE_PARALLEL_BUILD=1`.
The tools build uses `target/horizon/tools` so it cannot overwrite engine
outputs. Tests use Cargo's debug profile. All three groups must succeed before
staging and smoke testing. A deliberate engine compiler error in a disposable
workspace returned failure, cleaned up the checkout and published nothing.
Both hosted runs passed 612 Rust tests on each architecture and 29 Python tests.
All four archives passed checksum, architecture, revision and inventory checks.
To restore the lower-cost configuration, revert the workflow changes in
`edf00ea7ae` together, including the runner sizes and timeouts. The builder
defaults to sequential execution.

## Initial cache comparison on December 30

Each row is one successful first attempt. All four used Rust 1.101.0, Horizon
`d46e9fd29e`, the same server inputs and the same three Blacksmith 4-vCPU runners.
The PR and main commits have identical Git trees. The two test pushes temporarily
enabled the replay branch, first as a cache writer and then as a read-only consumer.

| Run | Required build | Last job | Runner minutes | Estimated USD |
| --- | ---: | ---: | ---: | ---: |
| [PR baseline](https://github.com/SideriteMC/Siderite/actions/runs/52806798263) | 21m50s | 45m18s | 67.32 | $0.414 |
| [Main baseline](https://github.com/SideriteMC/Siderite/actions/runs/52814906587) | 22m11s | 42m31s | 64.83 | $0.407 |
| [Cold push](https://github.com/SideriteMC/Siderite/actions/runs/52853230295) | 22m17s | 42m54s | 65.45 | $0.407 |
| [Warm push](https://github.com/SideriteMC/Siderite/actions/runs/52859789558) | 18m42s | 36m25s | 55.32 | $0.345 |

Relative to main, the warm push saved 3m29s to the required result and 6m06s to
the last job. Both caches hit. Restore took 4s for x64 and 10s for ARM64.
The cold push spent 8s and 20s saving about 1.31 GB and 1.29 GB respectively.
Queue time for x64 and ARM64 was 8s and 10s on both main and the warm push.
One pair cannot establish a typical speedup, hit rate or monthly savings.

Use the run's `created_at` through each job's `completed_at` for feedback.
Sum `completed_at - started_at` over the three jobs for compute. The estimates
round each job up to a minute and use [Blacksmith list prices](https://www.blacksmith.sh/pricing)
of $0.008/min for x64 and $0.005/min for ARM64, before credits and excluding
storage. Actual billing was unavailable. To inspect any row, substitute its run ID.

```sh
gh api "repos/SideriteMC/Siderite/actions/runs/$id" --jq '[.head_sha,.created_at,.run_attempt]'
gh api --paginate "repos/SideriteMC/Siderite/actions/runs/$id/attempts/1/jobs?per_page=100" --jq '.jobs[] | {name,labels,started_at,completed_at,conclusion,steps}'
```

## Coverage and rollout

The four runs each passed 612 Rust tests per architecture and the same 29 Python
tests. In an isolated Linux checkout with compiled dependencies, changing the plugin
API version from 1 to 2 failed nine tests and stopped the build before publication.
The six main and replay archives passed checksum, architecture, revision and file
inventory checks. Each contained 460 files.

Across all 53 PR runs from December 7–30 UTC, 50 succeeded, two failed and one was
cancelled. Successful required builds had a median of 26m31s and a nearest-rank
p95 of 40m49s. These runs span different workflow versions and providers.
Seven runs spent a combined 99m05s of runner time after the next revision of
the same PR arrived, an upper bound on avoidable work. Only PRs share a
concurrency group by number. Push, scheduled and manual runs remain independent.

After rollout, maintainers can compare cache hits, restore time and verification
time by architecture using the same API. If transfer costs exceed the benefit or
validation differs, remove the shared cache step. The concurrency block can be
reverted independently. No test selection rules or branch protection changes
are needed.

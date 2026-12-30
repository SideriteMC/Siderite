# Server CI measurements

On 30 December 2026, the two pinned server verification steps consumed 3,771 of the
3,890 runner-seconds on main. The workflow now reuses compiled dependencies in
`target/horizon`. The builder still creates a fresh checkout, applies the integration
patch and executes every existing test and release check on both architectures.
Only a successful push to main can populate the cache. A miss takes the full build path.
Scheduled upstream checks use their own disposable target and bypass the cache.

## Hosted comparison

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

# Final async-runtime throughput verification

The final source passes the revised **35,000,000 passes/sec** criterion with a
five-run median of **35,518,983.65 passes/sec**. All five runs report
**18,180,488 passes**. The paired saved-original median is
**37,230,014.49**; the historical original remains **38,617,543.91**.
Final manual acceptance remains open.

## Final complete sample

| Run | Elapsed | Passes/sec |
| --- | ---: | ---: |
| 1 | 507.475417ms | 35,825,357.03 |
| 2 | 526.344334ms | 34,541,053.88 |
| 3 | 508.724ms | 35,737,429.33 |
| 4 | 523.298792ms | 34,742,079.05 |
| 5 | 511.852709ms | 35,518,983.65 |

Both sub-target trials remain in this five-run sample. No run was removed,
replaced, or selectively retried. The candidate is the production persistent
async receive path, with ordinary pinning, waits, wakers, KV updates, and network
progression. No callback bypass or workload change is retained.

The final profile-driven change adds inlining attributes to existing network
progression and latency routines. Temporary process-slot borrowing and an
empty-fault fast path were reverted. Sampling output is retained in the
[verification directory](../../verification/2026-11-17-async-runtime-phase5/profile.txt);
the profiled run is separate from throughput trials.

## All complete samples

| Candidate | Candidate median | Saved-original median |
| --- | ---: | ---: |
| [Initial Phase 5 source](./) | 33,751,109.55 | 39,099,452.80 |
| [Temporary process-slot borrow; reverted](slot-borrow/) | 33,731,052.96 | 37,426,100.98 |
| [Network progression inlined](inline-network/) | 34,994,715.27 | 39,330,206.65 |
| [Temporary empty-fault fast path; reverted](empty-faults/) | 34,671,067.73 | 38,789,485.45 |
| [Final: network and latency routines inlined](inline-latency/) | 35,518,983.65 | 37,230,014.49 |

[Machine-readable trials](samples.csv) retain all 50 candidate/original runs.
Each sample has one compilation/warmup run followed by exactly five isolated
`RELEASE=on make ring` trials, then five saved-original trials. No tests or
profilers launched by this session ran concurrently with these samples.
Unrelated host activity is not controlled. Earlier complete samples that failed
the target remain visible; they are not combined with the final sample.

## Conditions and source identity

All runs use the baseline machine and pinned Nixpkgs/compiler environment:
`/nix/store/3mvbl6wb2lnf08kx93nzp5lzs5jy3186-source`, with `shellHook` unset.
The required command is `RELEASE=on make ring`. The driver still measures
`run_full_budget()`, including deferred construction and startup: 1,000
processes, seed 5, uniform latency 1–10, budget 100,000,000. Every pass still
increments KV, creates one zero-sized message, and sends it.

Final evidence:

- [Raw five candidate and five original trials](inline-latency/).
- [Machine, compiler, and start/end timestamps](inline-latency/environment.txt).
- [Candidate/original binary hashes](inline-latency/binary-sha256.txt).
- [Verified final source hashes](inline-latency/source-sha256.txt).
- [Documentation and CI hashes](inline-latency/build-input-sha256.txt).
- [Full correctness/source review](../../verification/2026-11-17-async-runtime-phase5/README.md).

Release settings and the ring driver match the saved originals byte-for-byte.
No sampler caching, RNG draw changes, KV model changes, or bandwidth formula
changes are retained. Bernoulli's safe lower bound was corrected to zero as
planned; its sampling behavior is unchanged. CI checks correctness and
compilation without imposing a portable machine-specific absolute speed gate.

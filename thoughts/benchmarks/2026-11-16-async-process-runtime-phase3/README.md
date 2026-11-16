# Phase 3: async ring performance gate

**Automated gate passed and manual review was approved on 2026-11-17, authorizing Phase 4.**

The final verified source reaches a five-run median of **35,296,307.02 passes/sec**,
above the user's revised **35,000,000** target. Every run reports **18,180,488 passes**.
The result is **91.40%** of the originally recorded
38,617,543.91 passes/sec. The earlier 80% floor was superseded by the user on
2026-11-16; it has not been used to accept the final result.

## Final acceptance sample

| Run | Raw elapsed | Passes/sec |
| --- | ---: | ---: |
| 1 | 518.298459ms | 35,077,256.52 |
| 2 | 511.707791ms | 35,529,042.79 |
| 3 | 513.69725ms | 35,391,445.06 |
| 4 | 521.602291ms | 34,855,076.97 |
| 5 | 515.081875ms | 35,296,307.02 |

The criterion is the five-run median. Run 4 is below 35 million and remains in
the sample. No trial was removed or replaced. The preceding `cold-runtime`
candidate sample measured 35,568,353.04; the final acceptance above was collected
after source cleanup, formatting, all automated correctness checks, and review.

The unchanged saved callback binary was run five times immediately afterward:
its median is **38,927,244.89 passes/sec**. This recheck does
not replace the original recorded baseline or the revised absolute target.

Evidence:

- [Five candidate runs and five original-binary rechecks](acceptance-2026-11-17/).
- [Machine/toolchain and measurement time](acceptance-2026-11-17/environment.txt).
- [Candidate and original binary SHA-256](acceptance-2026-11-17/binary-sha256.txt).
- [Verified source SHA-256](acceptance-2026-11-17/source-sha256.txt).
- [Correctness and design verification](../../verification/2026-11-17-async-runtime-phase3/README.md).

## Measurement conditions

The final sample uses the baseline Apple M3 machine (eight CPUs, 24 GiB), macOS
27.2.1 build 26B131, and the same pinned Nixpkgs/compiler environment. Rust reports
1.99.1 with LLVM 23.1.3; Cargo reports 1.99.0. The required entry point remains:

```sh
nix-shell -I nixpkgs=/nix/store/3mvbl6wb2lnf08kx93nzp5lzs5jy3186-source \
  -p cargo rustc gnumake --run 'unset shellHook; RELEASE=on make ring'
```

One compilation/warmup run precedes each complete five-run sample. The driver
still times `run_full_budget()`, including deferred process construction and
startup, with 1,000 processes, seed 5, uniform latency 1–10, and a budget of
100,000,000 jiffies. It uses the real persistent `ctx.recv().await` loop, one KV
increment, one ZST message construction, and one send per pass.

The benchmark driver and release configuration compare byte-for-byte with the
saved originals. Message representation, KV implementation, latency distributions,
RNG sampling, and bandwidth formulas are unchanged. Tests, profiling, and other
benchmarks launched by this session were not run concurrently with acceptance
trials. These conditions do not establish absence of unrelated host activity.

## Retained design

The user authorized design changes to reach 35 million. The passing implementation
includes async-runtime changes and generic topology/network representation changes:

- Contexts and slots share standard `Rc<ProcessState>` and `Rc<ExecutorState>`
  handles. State is split into a compact header and cold storage. There is no
  `Rc<RefCell<ProcessState>>` and no newly introduced unsafe code.
- Receive/event/sleep futures borrow state and the executor waker. Constructing
  or completing an ordinary wait performs no reference-count increment/decrement.
  This supersedes Phase 2's owned `'static` wait-future signatures. The process
  body still owns its context and remains one `'static` pinned future per PID.
- Receive identity comes from its pinned, non-zero, aligned address plus wait
  kind. Cancellation clears only the matching registration. Sleep wakes retain
  checked monotonic generations because stale scheduled wakes outlive futures.
- The sequential runner stores network-ready inputs directly in process state;
  arrivals that cannot satisfy a wait do not poll it or count as steps. One
  inline input slot handles the common case, with an ordered overflow queue.
- Effects use a reusable executor-local vector, preallocated for two effects.
  Sequential polling returns compact turn metadata; workers collect owned effect
  batches for transport. Full wait snapshots are only collected when needed.
- One standard `Arc<Wake>` waker per executor coalesces self-wakes during the
  current activation. Nested/custom receive and sleep wakers are retained and
  notified. Cross-thread wakes still fail with a clear diagnostic. This retains
  the simulator's narrow self-wake contract, not independent spawned host tasks.
- PID/time metadata use `Cell`, with the TLS cell reference obtained once per
  sequential run and values scoped to each constructor, poll, and future drop.
- Cold overflow insertion, custom-waker operations, and sleep/self-wake scheduling
  are separated from the common receive-and-send path.
- Dense registered PIDs index a PID-to-pool vector. Pool latency entries use one
  flat matrix and are borrowed during sampling. Network progression updates its
  event in place. The same model stages, formulas, and RNG draws still execute.

Temporary raw state pointers, custom erased-future polling, cached latency
samplers, cached-next-event dispatch, extra context service handles, and the
reusable-buffer swap experiment are **not retained**. Futures still use standard
`Pin<Box<dyn Future<Output = ()>>>`; ownership and pinning use standard Rust types.

## Complete measurement history

All raw output remains available. Rows compare each historical candidate with
the revised target; they are not all the final implementation. The interrupted
`guarded-state` sample has one completed run and one partial log and is excluded
as a whole. `guarded-state-resumed` is a separate complete five-run set.
Machine-readable results are in [samples.csv](samples.csv).

| Sample | Five-run median passes/sec | Revised target |
| --- | ---: | --- |
| [acceptance-2026-11-17](acceptance-2026-11-17/) | 35,296,307.02 | Pass |
| [arena](arena/) | 25,247,096.72 | Below target |
| [borrow-distribution](borrow-distribution/) | 33,629,088.92 | Below target |
| [borrowed-experiment](borrowed-experiment/) | 23,427,403.50 | Below target |
| [borrowed-slot](borrowed-slot/) | 24,829,258.60 | Below target |
| [boundary](boundary/) | 20,404,345.72 | Below target |
| [cached-metadata](cached-metadata/) | 30,091,935.63 | Below target |
| [cells](cells/) | 23,712,369.37 | Below target |
| [cold-paths](cold-paths/) | 24,360,305.79 | Below target |
| [cold-runtime](cold-runtime/) | 35,568,353.04 | Pass |
| [cold-state](cold-state/) | 25,555,076.00 | Below target |
| [compact](compact/) | 19,657,284.06 | Below target |
| [compact-handles](compact-handles/) | 29,916,638.03 | Below target |
| [context-executor](context-executor/) | 25,011,938.24 | Below target |
| [dense-topology](dense-topology/) | 34,472,323.57 | Below target |
| [direct-poll](direct-poll/) | 31,438,432.67 | Below target |
| [effect-swap](effect-swap/) | 33,375,690.19 | Below target |
| [effect-vec](effect-vec/) | 27,218,868.12 | Below target |
| [effects](effects/) | 22,105,974.91 | Below target |
| [erased-future](erased-future/) | 29,739,375.27 | Below target |
| [event-cache](event-cache/) | 29,175,864.92 | Below target |
| [executor-effects](executor-effects/) | 24,492,870.08 | Below target |
| [fault-path](fault-path/) | 24,951,239.82 | Below target |
| [final-owned](final-owned/) | 21,109,511.94 | Below target |
| [flat-topology](flat-topology/) | 34,822,720.09 | Below target |
| [guarded-state](guarded-state/) | Interrupted: 1 complete run(s), 2 logs | Incomplete |
| [guarded-state-resumed](guarded-state-resumed/) | 31,164,936.99 | Below target |
| [handles](handles/) | 23,085,689.03 | Below target |
| [hot](hot/) | 23,356,606.99 | Below target |
| [hot-header](hot-header/) | 32,589,177.88 | Below target |
| [hot-state](hot-state/) | 28,713,246.00 | Below target |
| [initial](initial/) | 14,117,406.15 | Below target |
| [inline-network](inline-network/) | 27,485,592.04 | Below target |
| [inline-poll](inline-poll/) | 27,022,978.59 | Below target |
| [inplace-network](inplace-network/) | 27,308,142.45 | Below target |
| [lifecycle](lifecycle/) | 28,742,354.94 | Below target |
| [local-state](local-state/) | 22,339,270.91 | Below target |
| [merged-inbox](merged-inbox/) | 31,179,976.05 | Below target |
| [metadata](metadata/) | 19,797,625.72 | Below target |
| [owned-state](owned-state/) | 34,697,378.34 | Below target |
| [packed-consumer](packed-consumer/) | 29,293,566.26 | Below target |
| [pinned-receive](pinned-receive/) | 29,013,195.62 | Below target |
| [poll-boundary](poll-boundary/) | 25,763,513.36 | Below target |
| [poll-path](poll-path/) | 23,194,283.11 | Below target |
| [poll-turn](poll-turn/) | 25,236,264.79 | Below target |
| [prepared-latency](prepared-latency/) | 34,052,045.84 | Below target |
| [root-waker-fast](root-waker-fast/) | 32,511,832.41 | Below target |
| [safe-state](safe-state/) | 34,849,751.38 | Below target |
| [shared-waker](shared-waker/) | 29,498,521.16 | Below target |
| [single-effect](single-effect/) | 31,564,335.85 | Below target |
| [specialized-loop](specialized-loop/) | 33,134,239.50 | Below target |
| [stable-state](stable-state/) | 33,363,994.05 | Below target |
| [streamlined](streamlined/) | 17,527,740.35 | Below target |
| [tagged-inbox](tagged-inbox/) | 24,685,818.26 | Below target |
| [wake-counter](wake-counter/) | 29,091,763.71 | Below target |

Sampling profiles from the earlier investigation remain in `initial/profile.txt`,
`streamlined/profile.txt`, and `cells/profile.txt`; their profiled runs are outside
acceptance measurements. Rejected candidates and unfavorable trials remain
recorded rather than being selectively retried or discarded.

## Manual checkpoint

- [x] Compare raw baseline/candidate output, interval, release settings, and machine conditions.
- [x] Verify no concurrent tests or benchmark workload ran during throughput trials.
- [x] Confirm futures and waits are the intended production path rather than benchmark-specific bypasses.

Parallel scheduling integration, unfiltered doctests, the full `make test` suite,
and final public documentation remain Phase 4/5 work. Final acceptance in Phase 5
must repeat the revised 35-million comparison after the complete migration.

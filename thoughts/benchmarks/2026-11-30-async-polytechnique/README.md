# Async virtual-time runtime: Polytechnique evaluation

## Result

The final candidate beats the `fast` bookmark on the measured sequential workloads, but **does not yet meet performance parity on the two-worker fan-out workload**. These results do not establish parity for arbitrary simulations or parallel scaling.

Final Slurm job **3986**, 2026-11-30, `SallesInfo`, exclusive node `epipactis`, Intel Xeon w3-2435. The allocation completed successfully in 70 seconds. Login was through `allemagne.polytechnique.fr`; no timings ran on the login node. `sinfo` reported the selected node idle with 0.00 CPU load before allocation. Slurm exclusivity prevents other Slurm jobs, not necessarily interactive users of these teaching machines.

Throughput in **millions of messages/passes per second**, median [minimum–maximum], six measured samples per variant after one excluded warmup:

| Workload                       |                  `fast` |         Original async |            Final candidate | Candidate vs `fast` |
| ------------------------------ | ----------------------: | ---------------------: | -------------------------: | ------------------: |
| Sequential ring                |  31.263 [31.219–31.326] | 30.051 [29.917–30.094] | **36.317 [36.118–36.477]** |          **+16.2%** |
| Sequential fan-out, end-to-end |     3.018 [2.964–3.026] |    2.947 [2.942–2.950] |    **3.115 [3.100–3.124]** |           **+3.2%** |
| Two-worker fan-out, end-to-end | **2.131 [2.114–2.306]** |    1.705 [1.652–1.767] |        1.959 [1.922–1.994] |           **−8.1%** |

The ring driver labels throughput `steps/sec`, but its numerator is passes, not async activations. Every ring invocation completed exactly **18,180,488 passes**. Every fan-out invocation retained its assertion of **9,900 received messages**. Async polls and callback steps are not interchangeable units.

## Revisions and build

- `fast`: `d7ebe976`, raw event-driven callback baseline.
- Original async: `33ef861e`, not the later moved `async` bookmark.
- Final candidate: working-copy source snapshot `94d2cd94`, above `async` / `a0e5da71`. The subsequent documentation clarification of `'static` captures does not change executable code.
- Final candidate source archive SHA-256: `9a95e60464469ce75fa6e17cf1b1512ce7874ebe1e4252ea5ae9048984762295`.
- Native Linux Rust **1.99.1**, Cargo **1.99.0**; locked dependency resolution and unchanged workspace release profile, including fat LTO and one codegen unit. No target-native compiler flags.
- Independent source and target directories per revision, on node-local `/tmp`. The official rustup bootstrap checksum was checked before execution; its hash and compiler details are in `job-3986/environment.txt`. The job installed a private toolchain without modifying the account's PATH configuration and removed node-local scratch on completion.

Root manifests, lockfiles, and ring drivers have identical hashes across revisions. Source archive, driver, and executable hashes are recorded in `job-3986/sha256.txt`. No macOS executable or build directory was transferred.

## Measurement method

[job.py.txt](job.py.txt) contains the complete cluster build, measurement, and validation procedure, retained with a text suffix because the repository ignores Python files. Run it with `python3 job.py.txt` inside the allocation. It expects `fast.tar.gz`, `async.tar.gz`, and `current.tar.gz` in its working directory and a Slurm allocation. Archives contain only the root manifests/lockfile, README, `dscale/`, and `examples/`, excluding build artifacts.

The allocation requested one exclusive node, 16 CPUs, and 20 minutes, with a deadline 22 minutes after submission. Queue state was checked explicitly; all three jobs started immediately. Builds used six Cargo jobs. No compilation or validation overlapped timing.

For each workload, run all three warmups, then the six permutations of the three variants, one executable at a time. Each variant consequently appears twice in every run-order position. Raw order, count, wall time, throughput, and CPU affinity are in [job-3986/samples.csv](job-3986/samples.csv). Round `-1` is warmup and excluded from the table.

- **Ring:** unchanged `ring` driver, 1,000 processes, seed 5, uniform latency 1–10, total budget 100,000,000. CPU affinity `{0}`. Use its internal `Instant` interval around `run_full_budget`, excluding external process startup; raw output is in `job-3986/raw.txt`.
- **Sequential fan-out:** unchanged `send_other` driver, 100 processes, seed 123, constant latency 100, total budget 10,000. CPU affinity `{0}`. One sample is 60 serial invocations, 594,000 deliveries total.
- **Two-worker fan-out:** the same driver with only `.seq_sched()` replaced by `.par_sched(ThreadNumber::Specific(2))` in a temporary additional binary. Affinity `{0,1,2}`, chosen from separate physical cores; the runtime pins its two workers within that set. One sample is eight serial invocations, 79,200 deliveries total. The coordinator remains eligible to run within the same set, rather than being independently pinned to the third core.

Fan-out measurements use Python's monotonic wall clock around prebuilt subprocesses. They **include process launch, simulation construction, KV counting, and teardown**, unlike the ring's internal interval. They are not isolated scheduler throughput or evidence of multicore scaling. The short two-worker batches have visible variability; report the full range rather than treating the median as a precise universal constant.

## Changes evaluated

- `SimulationBuilder::add_to_pool_with` accepts an async function or owned closure directly. It clones the callable for each process and invokes it inside that process's first poll. A function returns one persistent, potentially non-`Send` future.
- `add_to_pool::<P>` retains the `P::default()` construction barrier, but also enters `P::run` in its own first poll. A synchronous prefix of a function returning a future can no longer emit effects into another process's activation.
- Step-limited parallel execution rotates equal-time PID priority across reservations. Repeated single-step calls no longer always select the lowest PID.
- An empty parallel queue no longer advances execution toward a historical poll time to manufacture `Completed` results. Quiescent runs retain `NoMoreEvents` while settling their clock.
- Global and per-process event queues share `TimeQueue`: timestamp-ordered arrivals append to a deque; out-of-order arrivals use a stable heap. The parallel dispatch heap retains its allocation across passes.
- The existing sole-unicast sequential handoff remains guarded by an empty competing queue, no configured faults, unbounded bandwidth, no sender wait/self-wake, and an uninterrupted full-budget call.

### Queue ordering argument

The deque is nondecreasing. An event enters the heap only when it is strictly earlier than the deque's back. Popping compares the two fronts, and the deque wins an equal-time tie. Any equal-time deque item was inserted before a heap item at that time: after such a heap insertion, the deque back is already strictly later, so another equal-time arrival must enter the heap. Heap ties use a monotonically increasing insertion number. Thus ties preserve FIFO across both stores. Every heap item precedes the deque back, so the deque cannot become empty while the heap remains nonempty. This is why checking only deque emptiness is valid.

This is a source-level invariant argument, not an exhaustive correctness proof. The existing cancellation, zero-latency causality, positive-lookahead, owner-thread, step-reservation, and fault workload coverage remains in place. No new test cases were added.

## Validation

All commands below passed on the final candidate in job 3986, outside measurement intervals:

- `cargo test --locked --workspace --all-features`: 47 library tests, four integration tests, and three documentation tests; other binary targets had no unit tests.
- `cargo check --locked --workspace --all-targets --all-features`.
- Existing executable workloads: `bandwidth`, `broadcast`, `multidc_pingpong`, `partial_steps`, `partial_subbudget`, `steps_count`, `timers`, `fault_break_link`, `fault_isolate`, `send_other`.
- `async_echo`: replies at virtual times **9, 34, 59**, then `NoMoreEvents { steps: 13 }`.

Exit codes and full logs are retained under `job-3986/`. The harness records every validation result and continues after a failure: inspect `validation.csv`, not just the Slurm exit status. Formatting was checked locally through the project dev shell. The expensive CSV-producing heavy-broadcast sweep was not run.

### Ping-pong oracle migration

Job 3919 initially failed the old `multidc_pingpong` assertion: the expected callback count was 9,981 pings / 9,980 pongs, whereas stable async event ordering produces **9,982 pings / 9,979 pongs**. The assertion was updated only after an independent replay verified the ordering difference.

The first Ping/Pong tie-order divergence is at jiffy 671, changing which message receives the subsequent latency sample. Both simulations reach 9,981 pings / 9,979 pongs immediately below the total budget. Neither has an event at 100,000. Both execute the next event at 100,005, as required by the retained total-budget convention. The callback ordering makes that event send a Pong; FIFO ordering makes it send a Ping. Both leave three messages scheduled at 100,012, 100,012, and 100,021. This is an oracle migration for tie ordering, not permission to ignore lost or extra deliveries.

## Earlier iterations and remaining work

- [3919-samples.csv](3919-samples.csv): original heap-based candidate after the first scheduling fixes. It won the ring but lost sequential fan-out; its ping-pong assertion failed as described above.
- [3921-samples.csv](3921-samples.csv): stable deque/heap queue, with every existing test and workload passing. The final candidate additionally includes function-based registration, the completed clock-settlement fix, and dispatch-heap reuse.

Each iteration rebuilt and retimed all baselines on the same node. Compare variants **within** an allocation; do not attribute absolute differences between allocations to an individual optimization. In particular, these data do not isolate the effect of reusing the dispatcher allocation.

Remaining acceptance gap: the measured two-worker fan-out is about 8% behind `fast`. Further parallel profiling and mixed-time/dense workloads are needed before claiming general parity. A sparse ring win alone is not sufficient.

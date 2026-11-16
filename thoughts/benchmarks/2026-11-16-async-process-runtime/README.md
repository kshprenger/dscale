# Async runtime migration: Phase 1 baseline

## Progress

- [x] Read approved plan and original research; inspect callback source and workload assertions.
- [x] Capture pinned environment and preserve the original release binary outside the source tree.
- [x] Record warmup and five isolated ring trials without changing the workload.
- [x] Record `make test`, all-target/all-feature check, and all-feature test results.
- [x] Document regression anchors and named contract fixtures for later phases.
- [x] Update Phase 1 automated checkboxes in the implementation plan.
- [x] Human verification of baseline provenance and approved async contracts (user approved 2026-11-16).

Phase 1 manual checkpoint confirmed by the user on 2026-11-16. Phase 2 is authorized.

## Provenance and reproduction

Original source parent: `63ae38ab92c6b252f19129ad8d50bb50097e75a4` (callback API).
At the start of this phase the only working-copy changes were the approved plan
and original research Markdown files. No separate ticket file was supplied; the
research records the originating request and the approved plan defines the scope.
`source-revision.txt` records the parent and `source-diff.txt` is empty: source,
build configuration, drivers, and release settings match that parent. Source and
build-input SHA-256 manifests are included alongside this report.

Saved executable, outside the source tree:
`/Users/kshprenger/.local/state/dscale-baselines/2026-11-16-callback/ring`.
SHA-256: `112b60a84d2eb0d97748be2f681e6e6f4643ac977c07ae8f263b0de1b5b05a17`.
That directory also preserves `Cargo.toml`, `ring-driver.rs`, and
`ring-process.rs` for inspection. The saved executable is a local artifact,
not included in version control.

Machine: Apple M3, 8 logical CPUs, 24 GiB memory, Darwin arm64, macOS 27.2.1
build 26B131. Compiler: rustc 1.99.1 (`58cf8f9c3`, 2026-10-13), LLVM 23.1.3.
Cargo reports 1.99.0 (`5f94df478`, 2026-08-27), although its Nix package path
contains 1.99.1. Full versions, executable paths, and environment are in
`environment.txt`.

All build and verification commands used this fixed Nixpkgs store path rather
than a moving channel:

```sh
nix-shell -I nixpkgs=/nix/store/3mvbl6wb2lnf08kx93nzp5lzs5jy3186-source \
  -p cargo rustc gnumake --run 'unset shellHook; RELEASE=on make ring'
```

Use the same environment for subsequent candidates. The inherited `shellHook`
is unset inside the shell as documented in the plan. Release configuration is
unchanged: fat LTO, one codegen unit, panic abort, opt-level 3, debug information.
The warmup built/reused the original release target, after which it was copied
outside the tree before running exactly five trials. No correctness checks or
other benchmark workloads launched by this session overlapped those trials.
Background system activity was not controlled or measured.

The driver still uses 1,000 processes, seed 5, uniform latency 1–10 inclusive,
and 100,000,000 jiffies. Its clock starts immediately before
`run_full_budget()` and stops immediately afterward, including deferred
construction and startup. Each pass still modifies KV, creates `RingMessage {}`,
and sends once. Compilation is outside the interval. The output calls the
metric `steps/sec`; its numerator is passes.

## Performance results

Raw output is preserved in `ring-warmup.txt` and `ring-1.txt` through
`ring-5.txt`. Every invocation exited successfully and produced 18,180,488 passes.

| Trial | Elapsed seconds | Passes/sec |
| --- | ---: | ---: |
| Warmup (excluded) | 0.493253000 | 36,858,342.47 |
| 1 | 0.471780084 | 38,535,937.86 |
| 2 | 0.479564667 | 37,910,399.27 |
| 3 | 0.466196375 | 38,997,488.99 |
| 4 | 0.482051375 | 37,714,834.86 |
| 5 | 0.465600375 | 39,047,408.41 |

This reproduction's median is **38,535,937.86 passes/sec**. The approved
original median remains **38,617,543.91**, with the unchanged candidate floor
of **30,894,035.13 passes/sec**. This run does not replace or lower that floor.

## Correctness results and regression anchors

Checks ran sequentially after the isolated performance trials, using the same
fixed environment and `unset shellHook`. Raw output is retained; exit codes
are in `check-exit-codes.txt`.

| Command | Result | Evidence |
| --- | --- | --- |
| `make test` | Exit 0; all 10 example drivers plus Cargo tests passed | `make-test.txt` |
| `cargo check --workspace --all-targets --all-features` | Exit 0 | `cargo-check.txt` |
| `cargo test --workspace --all-features` | Exit 0; 16 unit tests and 1 MPI compile doctest passed | `cargo-test.txt` |

No existing failures were observed. `make test` retains its existing `-j11`
internal concurrency. Cargo test harnesses for example binaries execute zero
tests; the actual example assertions are exercised by `make test`.
The expensive `heavy_broadcast` sweep, memory-consumption driver, and MPI sweep
were not executed; all-target checking includes their compilation.

Existing assertions to preserve, with their unchanged source configurations:

| Source | Assertion |
| --- | --- |
| `examples/src/bin/ring.rs` | Baseline stdout: 18,180,488 passes |
| `examples/src/bin/steps_count.rs` | `Completed { steps: 100 }`, 100 reported steps, 91 passes; 10 startup callbacks and 90 message callbacks |
| `examples/src/bin/partial_steps.rs` | 181,784 total reported steps across 1,000-step chunks, both schedulers |
| `examples/src/bin/partial_subbudget.rs` | 181,784 total reported steps across 100,000-jiffy chunks, both schedulers |
| `examples/src/bin/timers.rs` | 5 pings, 5 pongs, 19 heartbeats |
| `examples/src/bin/broadcast.rs` | 49,995 received broadcasts; message handlers also assert payload 42 |
| `examples/src/bin/bandwidth.rs` | Default bounded reception < unbounded reception; sender-pool bounded reception < unbounded reception; receiver asserts `DataMessage` type |
| `examples/src/bin/fault_break_link.rs` | 3 passes, both schedulers |
| `examples/src/bin/fault_isolate.rs` | `TimeBudgetExhausted { steps: 155 }`, 50 received broadcasts, both schedulers |
| `examples/src/bin/multidc_pingpong.rs` | 9,981 pings, 9,980 pongs |
| `examples/src/bin/send_other.rs` | `pool_size * (pool_size - 1)` = 9,900 messages |
| `runners::scalable::tests::in_window_timer_is_delivered` | Sorted firings `(0,9)`, `(0,10)`, `(1,15)` under both schedulers |
| `runners::scalable::tests::window_move_does_not_skip_pending_event` | Clock advances to 10 before task at 15; global event is fed into local queue |
| `parallel_default_reads_kv_initialized_after_build` | Four constructors complete before startup; observed PID/config/seed tuples are `(pid,17,41+pid)`; second run does not repeat startup |
| `unstarted_parallel_simulation_drops_without_constructing_processes` | Drop succeeds without invoking constructors |

The 11 existing bandwidth unit tests also remain regression anchors for exact
drain time, serialization, backlog, independent PIDs, no idle capacity banking,
sustained rate, unit arithmetic, zero, and unbounded behavior. Raw test output
retains every test name.

## Named contract fixtures for implementation phases

These are planned behavior tests, not tests implemented or passed in Phase 1.
Introduce sequential tests in Phase 2, then run shared scenarios under one-worker
and multiple-worker parallel execution in Phase 4. Phase 3 retains ring anchors;
Phase 5 completes coverage and documentation.

| Proposed scenario | Expected behavior |
| --- | --- |
| `state_and_future_identity_survive_resume` | Locals and state survive awaits and run calls; construct the future once; constructors finish before startup polls |
| `effects_flush_before_pending_and_after_ready` | Send-before-receive and final sends commit exactly once at activation time |
| `sleep_buffers_messages_without_time_rewind` | Sleep from 0 to 10, receive arrivals at 3 and 5 in order at 10; no early poll; replies originate at 10 |
| `recv_preserves_public_timers` | Receive skips queued public timers; `next_event` can consume them; internal sleep wakes stay invisible |
| `unpolled_sleep_and_repoll_do_not_reschedule` | Dropping unpolled sleep creates nothing; repeated polls preserve the original deadline |
| `cancelled_sleep_cannot_affect_liveness` | Stale token neither wakes replacement waits, counts steps, advances an otherwise idle clock, nor keeps the run alive |
| `independent_sleep_tokens` | Multiple sleeps retain distinct generations and deadlines |
| `dropped_receive_preserves_messages` | Drop unregisters only that consumer; queued and future messages remain available |
| `competing_consumers_fail_clearly` | Two pending `recv`/`next_event` consumers produce a clear diagnostic |
| `receive_timeout_composes_with_poll_fn` | Receive and sleep each win in separate cases; same-time preference follows combinator poll order; dropping loser preserves messages or invalidates deadline |
| `zero_sleep_yields_and_self_wakes_coalesce` | Zero sleep yields once at the same time; repeated self-wakes request one activation |
| `unsupported_pending_fails_clearly` | Pending without supported waits or self-wake has a clear diagnostic |
| `termination_flushes_and_never_repolls` | Final poll counts once, effects flush, waits invalidate, future drops on owner thread, later inputs are discarded |
| `zero_steps_and_activation_accounting` | Zero steps polls no body; startup, final, sleep, and self-wake polls each count once; buffering and stale events count zero |
| `pause_resume_preserves_inbox_and_deadlines` | Step and sub-budget pauses retain future identity, inputs, deadlines, and boundary/status precedence |
| `quiescent_receive_and_ignored_timer` | Dormant receive and a public timer ignored by receive do not spin or imply progress |
| `parallel_step_reservations_include_drained_polls` | Completed plus reserved polls never exceed k; returned counts include drain; no uncommitted effects at return |
| `parallel_context_tracks_pid_time_seed` | Multiple processes on one worker observe their own PID, nondecreasing time, and base seed plus PID |
| `zero_latency_message_precedes_later_local_event` | Earlier unfinished poll's zero-delay send is considered before dispatching later work; Bernoulli lower bound is zero |

For manual review of the approved consuming context API: one PID starts at 0,
awaits sleep until 10, then receives two messages that arrived at 3 and 5.
That PID has two activations through the sleep resumption if both receives are
immediately ready in the second poll. Its logical time stays 10, and any sends
originate at 10. Arrival buffering contributes no steps. In the ring, every
forwarding loop instead reaches an empty receive, preserving its existing
step/pass regression totals. A returned process's final poll is an activation;
it never restarts on later arrivals or subsequent run calls.

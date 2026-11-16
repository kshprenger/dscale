# Long-Lived Async Process Runtime Implementation Plan

## Revised performance target (user approved 2026-11-16)

The user now requires a five-run median of **35,000,000 passes/sec** and permits
runtime design changes to reach it. This supersedes the original 80% floor for
Phase 3 and final acceptance; historical measurements below remain unchanged.
The ring workload, timed interval, message/KV/network behavior, correctness
contracts, and manual phase checkpoints remain in force. Owned wait lifetimes,
state layout, effect transport, and polling interfaces may be redesigned.

## Overview

Replace callback-based simulated processes with long-lived Rust futures. Processes will use an explicit context to send messages, await messages, sleep in simulated time, and receive scheduled timer events. Separate process execution from coordination and network modeling while preserving the simulator's speed.

Implementation progress is tracked by the checkboxes and adjacent verification artifacts.

User-approved decisions:

- One long-lived async body per process.
- Breaking process API changes are acceptable; migrate the repository's examples and documentation.
- Provide `recv().await`, simulated `sleep().await`, and `next_event().await` for message/timer multiplexing.
- Count completed process activations as steps, including startup.
- Keep sequential ring throughput at least 80% of the original baseline. Speedups pass.
- Follow the five phases below, with an early sequential performance gate before completing parallel migration.

## Current State Analysis

`Process` defines synchronous startup, message, and timer callbacks. Instances are boxed trait objects, and the builder stores deferred constructors. Sequential execution invokes callbacks directly; parallel workers own process instances permanently and receive callback tasks through bounded channels.

Both coordinators share `RunnerCore`, which models network progression, clocks, fault state, and effect resolution. Process functions currently buffer effects in thread-local state. The parallel worker reports those effects only when a callback returns.

Simply changing callbacks to async would be incorrect. A suspended future cannot retain an in-flight timestamp that prevents its own sleep deadline from becoming reachable. Likewise, a send followed by a receive must flush its send effects at suspension, before the entire future finishes.

### Key Discoveries

- `dscale/src/process.rs:28`: callback trait; boxed process and factory types at lines 40–41.
- `dscale/src/sim_builder.rs:88`: registration defers `Default`; `build()` assembles services and coordinators at line 265.
- `dscale/src/runners/seq.rs:126`: direct callback hot path; effect extraction follows at line 143.
- `dscale/src/services/process_access.rs:35`: TLS combines process identity, time, RNG, effects, and parallel task metadata. It imports parallel scheduler types and owns a result sender.
- `dscale/src/runners/scalable/workers.rs:75`: fixed process-to-worker assignment. Construction and the readiness barrier precede startup at lines 130–147.
- `dscale/src/runners/scalable/mod.rs:131`: one busy task per PID. In-flight timestamps constrain clock movement at line 261.
- `dscale/src/runners/scalable/mod.rs:174`: the current returned status is chosen before draining workers. Draining at line 285 can execute additional callbacks not included in that status.
- `dscale/src/services/mod.rs:48`: shared services also use TLS. Logging macros and `kv::seed()` depend on ambient process metadata.
- `dscale/src/network/latency.rs:66`: Bernoulli advertises a one-jiffy safe window despite being able to sample zero. Correct this lower bound during parallel integration.
- `dscale/src/events/mod.rs:93`: global events compare timestamps only. Do not assume identical ordering of equal-time events across schedulers.
- `dscale/src/message.rs:49`: zero-sized messages already avoid allocation. Preserve this optimization.
- `examples/src/timers.rs:18`: heartbeat and delayed-response timers coexist with message reception. A migration using only sequential receive/sleep calls would change this workload.
- `examples/src/bin/ring.rs:19`: the requested benchmark is sequential. At lines 26–38 it measures passes divided by elapsed simulation execution time, despite labeling the result `steps/sec`.

### Measured Original Baseline

Measured before implementation on 2026-11-16:

| Item | Value |
| --- | --- |
| Source parent revision | `63ae38ab92c6b252f19129ad8d50bb50097e75a4` |
| Source changes at inspection | Only the provided research Markdown file was added |
| Platform | Darwin arm64, macOS 27.2.1, build 26B131 |
| Compiler reported inside benchmark environment | `rustc 1.99.1 (58cf8f9c3 2026-10-13)` |
| Command | `RELEASE=on make ring` inside `nix-shell` |
| Workload | 1,000 processes; seed 5; uniform latency 1–10; budget 100,000,000 jiffies |
| Passes per run | 18,180,488 |
| Release configuration | Fat LTO; one codegen unit; opt-level 3; panic abort; debug info |

An initial successful run warmed compilation and reported 38,540,138.16 passes/sec. Five subsequent warmed runs were:

| Run | Elapsed seconds | Passes/sec |
| --- | ---: | ---: |
| 1 | 0.465147209 | 39,085,450.04 |
| 2 | 0.475821083 | 38,208,664.24 |
| 3 | 0.470783125 | 38,617,543.91 |
| 4 | 0.474750792 | 38,294,802.89 |
| 5 | 0.470225667 | 38,663,325.45 |

Original median: **38,617,543.91 passes/sec**.

Required candidate median on the same machine/toolchain: **at least 30,894,035.13 passes/sec**.

Compilation is outside the benchmark interval. Deferred construction and startup inside `run_full_budget()` are included. Preserve that interval, the per-pass KV modification, message creation, and send operation. This is a throughput floor, not a maximum 20% increase in elapsed time.

The first build failed because an inherited exported `shellHook` contained invalid Unicode. Unsetting that variable inside `nix-shell` allowed the unchanged project to build. The successful invocation was:

```sh
nix-shell -p cargo rustc gnumake --run 'unset shellHook; RELEASE=on make ring'
```

These are benchmark results, not a claim that the full existing correctness suite was run during planning.

## Desired End State

Users implement a consuming async process body. Process-local state and local variables survive awaits. Registration still supports multiple process types and named pools. Construction remains deferred until first execution, with all constructors complete before any startup body is polled.

Both schedulers use the same process polling and wait protocol. The sequential hot path has no worker channels, per-message task spawning, or synchronization around a process. The parallel path retains fixed worker ownership and conservative simulated-time coordination.

Verification requires the migrated ring to execute the actual async receive path and pass the throughput floor; retaining a callback-based ring does not satisfy this plan. Correctness also requires both schedulers to pass sleep, buffering, cancellation, partial execution, faults, timers, and bandwidth checks.

## What We're NOT Doing

- No legacy callback API in the finished implementation.
- No Tokio runtime, wall-clock sleep, sockets, or host I/O integration.
- No arbitrary spawned child tasks, work stealing, or future migration between workers.
- No built-in general-purpose select/join API. One receive wait combined with sleep may be composed using ordinary future polling; that narrow case must work correctly.
- No stronger cross-scheduler equal-time ordering or trace-identity guarantee.
- No change to latency distributions, bandwidth formulas, message representation, or the shared KV implementation beyond integration requirements. Correcting the unsafe Bernoulli lower bound is included.
- No new per-PID random-selection policy. Preserve existing worker-local RNG consumption for migrated workloads.
- No claim of parallel performance equivalence from the sequential ring benchmark.
- No publication, version bump, commit, or other VCS write as part of this plan.

## Implementation Approach

### Public API

Use a consuming trait method so the future owns process state rather than borrowing a separately stored process object:

```rust
use std::future::Future;

pub trait Process: Sized + Send + 'static {
    fn run(self, ctx: ProcessContext) -> impl Future<Output = ()> + 'static;
}

pub enum ProcessEvent {
    Message { from: Pid, message: MessagePtr },
    Timer { id: TimerId },
}
```

An implementation can use `async fn run(mut self, ctx: ProcessContext)`. Registration remains generic, so this trait need not be dyn-compatible. Erase the resulting future once during initialization, rather than boxing a new future for each event:

```rust
type ProcessFuture = std::pin::Pin<Box<dyn Future<Output = ()> + 'static>>;
```

Factories remain `Send`. They construct futures and their context on the owning execution thread. Futures need not be `Send`, since they never leave that thread. Explicitly document that the sequential runner containing these futures is thread-bound; do not add unsafe `Send` implementations.

`ProcessContext` exposes:

| Operation | Contract |
| --- | --- |
| `pid()`, `now()`, `seed()` | Current PID, nondecreasing logical process time, and existing base-seed-plus-PID value |
| `recv()` | Future yielding `(Pid, MessagePtr)`; consumes the oldest buffered message |
| `next_event()` | Future yielding `ProcessEvent`; consumes the oldest buffered message or public timer |
| `sleep(Jiffies)` | Future completing after simulated delay; internal wake is invisible to `next_event()` |
| `schedule_timer_after(Jiffies)` | Synchronous scheduling returning existing `TimerId` |
| Existing send/broadcast/random/pool operations | Synchronous effects with the existing destination and payload semantics |
| Typed KV access | Context methods delegating to the same shared services |

The receive futures do not return `None` merely because the simulation is temporarily quiescent. They remain suspended, and the runner can return `NoMoreEvents`. A process terminates by returning from `run`.

Use short interior-mutability borrows in context methods; never hold one across polling process futures or notifying their wakers. Following the approved Phase 3 redesign, contexts and slots share standard `Rc<ProcessState>` and `Rc<ExecutorState>` handles. Split compact process metadata from cold overflow inputs, sleep registrations, and custom wakers; use `Cell` for scalar flags, time, and generations, with `RefCell` only for mutable collections and the executor RNG/effect buffer. Do not wrap all state in `Rc<RefCell<_>>`. Receive/event/sleep futures borrow their state and executor waker rather than cloning counted handles per wait; their public lifetimes are tied to the context borrow. The consuming process future still owns its context and remains `'static`. This supersedes the Phase 2 owned-wait contract under the user's explicit design-change authorization. Permit at most one pending message-consuming wait; reject competing registrations clearly. One receive plus independent sleeps can coexist. Use pinned receive identities, monotonic sleep generations, standard library pinning/wakers, and no newly introduced unsafe code.

Retain host-side `services::kv` access for configuration after `build()` and results after a run. Process execution uses context methods. Keep ambient PID/time helpers only where needed by existing logging macros and constructor helpers, with metadata scoped to each constructor/poll; they must not carry effects or worker channels.

### Module Boundaries

```text
dscale/src/process.rs          Process API and deferred construction types
dscale/src/runtime/mod.rs      ProcessSlot, poll-once operation, poll outcome
dscale/src/runtime/context.rs  Explicit context and process-local state
dscale/src/runtime/waits.rs    Receive/event/sleep futures and registration tokens
dscale/src/events/compact.rs   Scheduler-neutral effect batch
dscale/src/runners/core.rs     Network, faults, clock, effects, run limits
dscale/src/runners/seq.rs      Inline process polling and sequential scheduling
dscale/src/runners/scalable/   Conservative coordination and worker transport
```

Keep `TaskId`, worker channels, and coordinator notification out of context/wait code. `Workers` wraps a scheduler-neutral poll outcome in its transport result. Move `CompactEventBatch` out of services into the existing effect module; do not add another abstraction layer merely to move it.

### Await, Buffering, and Time Contract

1. Startup is the first process activation at time zero.
2. A poll runs until `Pending` or `Ready(())`. Effects are committed after either result, using that activation's logical time.
3. Buffered messages are delivered through normal network/fault progression first. Arrivals alone do not execute a process or count as steps.
4. `recv()` leaves public timer events queued. `next_event()` chooses the oldest eligible message/timer. Equal-time order follows the scheduler's existing ordering; do not promise an added global tie-breaker.
5. A sleep deadline is fixed on first poll as current process time plus delay. Constructing and dropping an unpolled sleep schedules nothing.
6. Incoming messages and public timer events do not interrupt a process awaiting only sleep. They remain buffered.
7. After waking at time 10, consuming a message received at time 4 leaves `now()` at 10. Subsequent effects originate at 10. Do not expose arrival timestamps in this migration unless an existing API requires them.
8. Already-buffered receives can complete within the current activation. Thus several messages may be consumed in one step. A newly scheduled wait resumes at a scheduler-controlled activation.
9. `sleep(0)` yields once and resumes through a same-time wake event, providing cooperative progress without advancing simulated time.
10. Preserve messages and timer events across run calls. Do not recreate futures or repeat startup when resuming.

The sequential runner stores network-ready arrivals directly in the local process inbox, including while asleep; only a matching wait activates it. The parallel coordinator retains not-yet-dispatched inputs and transfers eligible buffered inputs to worker-local state when activating a process. An event at a later time must not be included in an earlier activation. Resume time is at least the process's previous logical time.

### Wait Registration, Cancellation, and Wakers

- Track each sleep with a PID, process lifetime, and unique wait generation. Multiple sleep futures require distinct tokens, not one overwritable PID deadline.
- On first poll, register the deadline and current waker. Re-polling the same future must not register another timer or reset its deadline.
- Dropping a pending sleep invalidates its token. Validate tokens before choosing live wake times and again before completing a wait. Stale entries must not wake a new wait, consume a step, or keep an otherwise idle simulation alive.
- Dropping a pending receive removes only its wait registration. Consume an inbox entry only when the receive returns `Ready`.
- Return the current active registration summary in worker results; the sequential runner can inspect local registrations and collect sleep snapshots only when needed. Apply registration/cancellation changes in their proper order, including waits created and dropped within one poll.
- A wait-ready flag must survive wake coalescing. Never depend on a single transient notification to represent readiness.
- Use a valid standard-library waker. Coalesce self-wakes during a poll into one same-time activation after `Pending`. Completed process generations cannot be reactivated.
- A future that returns `Pending` with no supported wait and no self-wake should fail with a clear diagnostic. External host-thread wakeups have no defined simulated timestamp and are outside the contract.
- Compose one receive and one sleep with `std::future::poll_fn` in a test. Dropping the losing future must preserve messages or invalidate deadlines correctly. Poll order in a user-written combinator determines its same-time preference; the simulator does not add a select policy.

### Step Counting, Termination, and Run Limits

A step is one completed activation/poll, including startup, a sleep resumption, or a supported self-wake turn. Network stages, fault events, cancelled timers, and buffering without polling do not count. A process returning `Ready(())` counts its final activation once and is never polled again. Flush its final effects, invalidate waits, discard later inputs, and drop its future on its owner thread.

`run_steps(0)` must not poll process bodies. Deferred construction may still follow the existing first-run initialization policy. For `run_steps(k)`, reserve available step slots before dispatch so completed plus in-flight reservations never exceed `k`. Include every drained completed poll in the returned count, and compute the final status after accounting for the drain. Partial-run examples using the ring should retain exact totals because that workload reaches an empty receive after each token.

Retain current time-budget boundary behavior for existing event-driven workloads: the activation that reaches the boundary counts, and subsequent execution pauses. With parallel execution, stop dispatch when the boundary is reached and drain only already dispatched polls; document that these polls can have times within the already-authorized conservative horizon. This is cooperative execution, not wall-clock preemption. No run method can interrupt user code that never yields.

Quiescence means no live pending input capable of satisfying an active wait, no live sleep, no runnable self-wake, no in-flight poll, and no future network/fault event that can create such work. A suspended receive future or a buffered public timer ignored by `recv()` does not by itself imply progress. Use existing completion-status precedence consistently and test it at empty queues, zero steps, and total/sub-budget boundaries.

### Parallel Causality

Keep fixed PID ownership and at most one executing poll per PID. Only actively executing polls belong in the in-flight timestamp index. A future suspended on receive/sleep is represented by its waits and pending inputs, not by an indefinitely executing task.

Advance conservatively over live network events, public timers, internal sleep wakes, buffered runnable inputs, and executing polls. Do not skip an earlier event merely because a later process is waiting. Dispatch later work only when possible effects from unfinished earlier polls cannot precede it; when the lower bound is zero, operate at the current safe frontier. Preserve per-PID nondecreasing time even when buffered arrivals are older than the last activation.

Change Bernoulli's conservative lower bound to zero. Add a regression where an earlier poll emits a zero-latency message while a later local event is available. Do not infer correctness merely from the existing inclusive window comparison; verify its boundary behavior with this new execution model.

### Migration Checkpoints

The phases are checkpoints within one breaking migration, not separately publishable releases. Phase 2 must update compile-dependent process implementations and worker payload plumbing when the trait changes. It establishes sequential correctness; full async parallel semantics are completed and verified in Phase 4. Do not add a permanent dual API or claim parallel readiness before that gate.

## Phase 1: Lock Down Contracts and Baseline

### Overview

Make the original behavior and throughput reproducible before changing execution machinery.

### Changes Required

#### 1. Baseline and behavioral fixtures

**Files:** this plan or an adjacent benchmark-results Markdown artifact; existing example drivers.

Record full source identity, compiler and Cargo versions, machine/CPU information, release settings, raw output, pass counts, and test outcomes. Preserve the original release binary outside the source tree for same-machine comparison; record its checksum. The measurements above remain the original floor, not a rolling baseline.

Run the unchanged correctness suite and all-feature checks. Record existing failures before attributing them to the migration. Capture exact existing ring, timer, broadcast, bandwidth, fault, and partial-run assertions.

Do not modify ring parameters or its timed interval. Do not run tests concurrently with performance trials.

#### 2. Contract fixtures

**Files:** planned `dscale/src/runtime` tests and runner tests, introduced with their implementation phases.

Translate the contracts above into named test scenarios, especially sleep buffering, stale wake cancellation, completed activations, and zero-latency causality. Keep existing assertions as regression anchors where activation counts are equivalent.

### Success Criteria

#### Automated Verification

- [x] Baseline command completes with 18,180,488 passes and five recorded throughput values.
- [x] Original release binary checksum and toolchain versions are recorded.
- [x] `make test` baseline results are recorded.
- [x] `cargo check --workspace --all-targets --all-features` baseline results are recorded.
- [x] `cargo test --workspace --all-features` baseline results are recorded.

Phase 1 evidence, raw output, regression anchors, and proposed contract fixtures:
[`thoughts/benchmarks/2026-11-16-async-process-runtime/README.md`](../benchmarks/2026-11-16-async-process-runtime/README.md).
The reproduced median is 38,535,937.86 passes/sec; the original floor remains
30,894,035.13 passes/sec. The user approved Phase 1 manual verification on
2026-11-16, authorizing Phase 2.

#### Manual Verification

- [x] Confirm the saved baseline uses the original callback source, timing interval, and release settings.
- [x] Review documented activation counting and buffered-sleep examples against the approved B API.

**Implementation Note:** After automated verification, pause for manual confirmation before proceeding. This checkpoint applies during future implementation; writing this plan does not execute a phase.

---

## Phase 2: Build the Sequential Async Runtime

### Overview

Introduce the consuming process API, context, persistent futures, waits, and scheduler-neutral polling. Establish correct single-thread execution before optimizing or completing parallel scheduling.

### Changes Required

#### 1. Process ownership and initialization

**Files:** `dscale/src/process.rs`, `dscale/src/sim_builder.rs`, `dscale/src/lib.rs`.

Replace callback trait objects with deferred factories that create `P::default()`, context, and a pinned future on the owning thread. Maintain seeds and the all-constructors-before-startup barrier. Export `ProcessContext` and `ProcessEvent`. Preserve pool assignment and builder configuration semantics.

#### 2. Context, effects, and wait futures

**Files:** new `dscale/src/runtime/{mod,context,waits}.rs`; `dscale/src/events/compact.rs`; `dscale/src/services/{mod,process_access,kv}.rs`; `dscale/src/helpers/logger.rs` as needed.

Implement the contracts above with scheduler-neutral process state and poll results. The approved Phase 3 redesign reuses an executor-local effect vector preallocated for two effects; worker transport retains owned `SmallVec` batches with the existing capacity. Move worker notification into worker transport. Retain shared-service handles and short scoped metadata for constructors/logging, but make process operations explicit context methods. Keep the existing worker-local RNG stream rather than silently introducing per-process streams.

Use the standard library for futures and wakers. No async runtime dependency is necessary. Keep existing code comments untouched and add no code comments; put migration explanation in Markdown documentation.

#### 3. Sequential polling and internal wake events

**Files:** `dscale/src/runners/seq.rs`, `dscale/src/runners/core.rs`, `dscale/src/events/mod.rs`, `dscale/src/runners/mod.rs`.

Replace direct callback dispatch with scheduler-neutral process polling. The sequential runner uses compact `ProcessSlot::poll_turn` metadata; worker `poll_once` wraps it with owned effects and wait snapshots. Add internal sleep wake representation without exposing it as a public timer event. Separate network-ready input buffering from future activation. Flush effects after every poll. Ignore cancelled wakes before they influence live scheduling or quiescence. Preserve process logical time across older buffered deliveries.

Reserve and account for activation steps consistently. Keep run methods synchronous. A dormant future must not force the loop to spin.

#### 4. Compile-dependent migration

**Files:** all existing `Process` implementations, including runner tests and `examples/src/bin/send_other.rs`; `dscale/src/runners/scalable/{workers,task}.rs`.

Mechanically convert process definitions to async bodies so the workspace compiles after the trait replacement. Convert worker construction and task payloads to process slots/poll outcomes. Do not claim parallel wait correctness yet; Phase 4 completes scheduling integration. Keep timer-driven workloads using `next_event()` to preserve their behavior. Ring migration and performance verification are the next explicit gate.

### Success Criteria

#### Automated Verification

- [x] `cargo check --workspace --all-targets --all-features` passes.
- [x] Focused sequential runtime tests pass: state across awaits, final-effect flushing, send-before-await, sleep buffering, no time rewind, zero sleep, cancellation, self-wake coalescing, termination, and quiescence.
- [x] Sequential pause/resume tests preserve future identity, inboxes, and sleep deadlines.
- [x] `run_steps(0)` executes no process body; startup and final polls count once.
- [x] One pending receive plus a sleep composes through `std::future::poll_fn`; dropping either loser has the specified behavior.
- [x] Sequential existing workload outcomes pass wherever already migrated; record any unfinished parallel checks explicitly.

Phase 2 evidence, API examples, and remaining parallel/documentation limitations:
[`thoughts/verification/2026-11-16-async-runtime-phase2/README.md`](../verification/2026-11-16-async-runtime-phase2/README.md).
All-target/all-feature checking, 36 library tests (20 new runtime tests), four
sequential integration regressions, six sequential drivers, and touched-file
formatting pass. The ring body was converted during compile-dependent migration;
Phase 3 throughput verification follows. The user approved Phase 2 manual
verification after the shared-state refactor on 2026-11-16.

#### Manual Verification

- [x] Inspect that future construction occurs once per process and no channel is used on the sequential execution path.
- [x] Inspect that no interior-mutability borrow survives a call into user code.
- [x] Review API examples for readable sequential receive/sleep workflows and message/timer multiplexing.

**Implementation Note:** After automated verification, pause for manual confirmation before proceeding. Intermediate parallel behavior is not a release candidate.

---

## Phase 3: Migrate Ring and Enforce the Early Performance Gate

### Overview

Verify the cost of the real async execution path before investing in complete parallel integration.

### Changes Required

#### 1. Async ring body

**File:** `examples/src/ring.rs`.

Express ring startup and token forwarding using the persistent receive loop. The intended body is:

```rust
async fn run(mut self, ctx: ProcessContext) {
    self.ring_size = ctx.list_pool(SOME_POOL).len();
    if ctx.pid() == 0 {
        self.pass_next(&ctx);
    }
    loop {
        let (_from, _message) = ctx.recv().await;
        self.pass_next(&ctx);
    }
}
```

Adapt `pass_next` to context operations while preserving one KV increment, creation of `RingMessage {}`, and one send per pass. Preserve zero-sized message handling.

#### 2. Benchmark driver and measurement

**File:** `examples/src/bin/ring.rs`; optional simple standard-library benchmark-report script under `scripts/` if needed for repeatable median checks.

Keep `RELEASE=on make ring` as the required entry point. Preserve process count, seed, network, budget, output metric, and interval. Do not move startup or construction outside timing. A comparison script, if added, must reject missing runs, changed pass counts, or configuration changes; it must not retry selectively until a passing sample appears.

Measure five warmed isolated runs. If performance fails, profile allocation, context borrowing, wake bookkeeping, heap work, and dispatch overhead before proceeding. First remove avoidable hot-path work; do not weaken the floor, change KV behavior, retain a callback-only ring, or add unrelated optimizations to disguise a regression.

### Success Criteria

#### Automated Verification

- [x] `RELEASE=on make ring` executes the async `recv` path and reports 18,180,488 passes in every trial.
- [x] Median of five warmed runs is at least 35,000,000.00 passes/sec on the baseline machine/toolchain.
- [x] Sequential step-count ring regression retains 100 activations and 91 passes for its existing configuration.
- [x] Sequential partial-step/sub-budget ring totals match the original 181,784 where the workload and time boundary are unchanged.

#### Manual Verification

- [x] Compare raw baseline and candidate output, timed interval, release settings, and machine conditions.
- [x] Verify no concurrent tests or benchmark workload ran during throughput trials.
- [x] Confirm the candidate's futures and waits are the intended production implementation rather than benchmark-specific bypasses.

Phase 3 evidence and retained raw five-run samples:
[`thoughts/benchmarks/2026-11-16-async-process-runtime-phase3/README.md`](../benchmarks/2026-11-16-async-process-runtime-phase3/README.md).
The final verified source measures **35,296,307.02 passes/sec** across five
warmed runs, above the revised 35,000,000 target. Every run reports 18,180,488
passes. The paired saved-original recheck measures 38,927,244.89; the original
recorded baseline remains 38,617,543.91. All 45 library/integration tests,
all-target/all-feature compilation, six example drivers, formatting, and source
review pass. The step-count and partial-run anchors hold. The implementation
uses borrowed waits, compact local state, shared executor bookkeeping, cold-path
separation, in-place network event progression, and dense/flat topology lookup.
No new unsafe code, message/KV model change, or benchmark bypass is retained.
[Design and verification details](../verification/2026-11-17-async-runtime-phase3/README.md).
The user approved Phase 3 manual verification on 2026-11-17, authorizing Phase 4.

**Implementation Note:** Pause for manual confirmation after this gate. If the floor fails, resolve it before Phase 4.

---

## Phase 4: Adapt Parallel Execution

### Overview

Integrate persistent futures and await scheduling into conservative parallel coordination, retaining fixed process ownership and safe time progression.

### Changes Required

#### 1. Worker poll transport and lifecycle

**Files:** `dscale/src/runners/scalable/{workers,task}.rs`.

Workers own process slots and perform exactly one poll per dispatched activation. Work items carry logical resume time, eligible inputs, and ready wake tokens; results carry effects, termination state, active waits, and self-wake state. Keep bounded channels and worker affinity. Drop process futures on owner threads. Preserve deferred construction/readiness tests.

#### 2. Coordinator inboxes and wakes

**File:** `dscale/src/runners/scalable/mod.rs`.

Clear busy/in-flight state when a poll ends, including `Pending`. Buffer unrelated arrivals without dispatching sleeping futures. Schedule matching message/event/sleep waits and coalesced self-wakes. Keep future network stages out of the user inbox until ready. Include live wake deadlines in time progression; exclude stale tokens.

Before dispatch, reserve step allowance. At a pause, stop new dispatch, ingest already executing polls and their effects, then construct the returned status from the actual completed count. Never drain a persistent future to completion. Preserve suspended future and mailbox state for the next run.

#### 3. Conservative frontier and zero latency

**Files:** `dscale/src/runners/scalable/mod.rs`, `dscale/src/network/latency.rs`, corresponding tests.

Apply the causality contract above to global events, per-PID pending input, live sleep wakes, and executing polls. Correct Bernoulli's minimum to zero. Test strict earlier/later causality rather than asserting unspecified equal-time trace ordering. Adapt both existing window regression tests to real async poll/wait states.

### Success Criteria

#### Automated Verification

- [x] Both schedulers pass buffering, cancellation, termination, zero-sleep, and partial-run runtime tests.
- [x] Parallel context PID/time/seed values remain correct when multiple processes share one worker.
- [x] Zero-latency causal delivery and existing in-window timer/window-movement regressions pass.
- [x] Repeated `run_steps(k)` respects reserved limits and returned counts include every drained poll.
- [x] No in-flight poll or uncommitted effect remains when a run method returns.
- [x] Dropping unstarted simulations constructs no processes; constructor KV-after-build behavior and cross-worker construction barrier remain valid.
- [x] `make test` passes, including both scheduler paths in the existing partial-run and fault drivers.

Phase 4 automated verification passes: 49 library tests, four integrations,
the MPI doctest, all ten workload drivers, all-target/all-feature checking,
and formatting/source review. The runtime contract matrix runs 20 scenarios
with each of one, two, and three workers. The user approved moving the specific
MPI doctest migration forward from Phase 5 and editing its documentation on
2026-11-17. Manual verification remains unconfirmed; the user instructed
continued implementation on 2026-11-17. Raw output and design details:
[Phase 4 verification](../verification/2026-11-17-async-runtime-phase4/README.md).

#### Manual Verification

- [ ] Inspect that sleeps release in-flight frontier constraints and do not trigger busy polling.
- [ ] Review worker shutdown and future destruction for blocked channels or cross-thread drops.
- [ ] Review safe-window boundaries, especially zero latency and public timers earlier than a sleep deadline.

**Implementation Note:** After automated verification, pause for manual confirmation before proceeding.

---

## Phase 5: Complete Migration and Verification

### Overview

Finish the public API/documentation migration, broaden regression coverage, and recheck the final throughput floor.

### Changes Required

#### 1. Complete examples and public surfaces

**Files:** `examples/src/{bandwidth,broadcast,heavy_broadcast,multidc_pingpong,timers,ring}.rs`; affected drivers; `README.md`; `dscale/src/{lib,mpi,process}.rs`; services exports and logger integration.

Review mechanically migrated examples for idiomatic long-lived state and correct awaits. Keep multi-timer examples responsive through `next_event`. Include a small direct receive/sleep example and a cancellation composition example in Markdown documentation. Migrate the MPI doctest as well as README snippets.

Remove obsolete callback dispatch, process-access effect state, and worker-channel coupling. Preserve the host KV workflow and scoped constructor/logging metadata. Document breaking signatures, activation steps, sequential runner thread affinity, worker-local futures, cooperative execution, timer buffering, and unsupported host runtime integration.

#### 2. Full verification and CI

**Files:** `Makefile`, `.woodpecker/test.yml`, new focused runtime test modules, benchmark results artifact.

Keep existing test coverage and add all-target/all-feature compilation and all-feature tests to CI using the existing toolchain. Ordinary CI does not enforce a machine-specific absolute throughput threshold. The controlled baseline-machine comparison remains the acceptance gate.

Avoid running the broad `heavy_broadcast` sweep automatically: it writes a CSV and is expensive. If parallel profiling is needed, use a bounded, separately recorded experiment; it cannot replace the ring requirement.

### Success Criteria

#### Automated Verification

- [x] `cargo check --workspace --all-targets --all-features` passes.
- [x] `cargo test --workspace --all-features` passes, including migrated MPI documentation.
- [x] `make test` passes.
- [x] New/touched Rust formatting is checked with the repository toolchain; record unrelated pre-existing formatting failures rather than rewriting untouched files.
- [x] Searches for obsolete callback implementations and worker dependencies in runtime/context code return no unintended matches.
- [x] Final isolated five-run ring comparison passes the revised 35,000,000 passes/sec target with identical pass counts.
- [x] CI configuration contains correctness/compilation checks but no misleading portable absolute-speed assertion.

Final automated verification passes: 49 library tests, four integrations,
three doctests, all ten workload drivers, all-target/all-feature checking,
documentation with broken links denied, nine compiled README snippets, and
touched-file formatting/comment review. The final complete five-run median is
**35,518,983.65 passes/sec**, with 18,180,488 passes in every trial. Two below-target
trials remain in that sample. Both inlining changes retain the same network and
sampling behavior; unsuccessful temporary optimizations were reverted. All raw
samples and final source identity are retained. Manual acceptance remains open.
[Final verification](../verification/2026-11-17-async-runtime-phase5/README.md)
and [benchmark evidence](../benchmarks/2026-11-17-async-process-runtime-final/README.md).

#### Manual Verification

- [ ] Read the final README workflow as a new user: messages, async process definition, configuration, execution, and results.
- [ ] Confirm docs cover messages buffered during sleep, cancelled timeout behavior, and the meaning of steps.
- [ ] Review final source diff for unrelated changes, newly added code comments, and accidental workload modifications.
- [ ] Review final raw benchmark output and remaining limitations before accepting the migration.

**Implementation Note:** After automated verification, pause for final manual acceptance. Publishing and VCS writes require separate explicit authorization.

## Testing Strategy

### Unit Tests

Use behavior-focused tests for the new state machine:

- State/local variables survive multiple awaits; one future is constructed per PID.
- Effects emitted before `Pending` or `Ready` are committed once.
- Sleep until time 10 with messages arriving at 3 and 5: no early resumption, ordered reception at time 10, outgoing effects at time 10.
- `recv` preserves public timers; `next_event` can subsequently consume them. Sleep wakes never leak into that event stream.
- An unpolled sleep registers nothing; repeated polls do not move its deadline.
- Cancelled sleep cannot wake a replacement sleep, consume steps, advance a quiescent run solely because of its stale entry, or keep the simulator alive.
- Dropping a receive loses no queued or later message.
- Receive/timeout composition works with either winner and with both ready at the same simulated time according to polling order.
- Multiple sleep tokens are independent; competing inbox consumers fail clearly.
- Self-wakes coalesce, zero sleeps yield, and unsupported pending states fail clearly.
- A returned future is never polled again; final effects persist and later inputs are discarded.
- Startup, completed activations, zero-step runs, and cancelled events have the specified counts.

### Integration Tests

Run the same semantic scenarios under sequential and parallel scheduling with one and multiple workers. Cover message/timer multiplexing, network delay/bandwidth, faults, zero-latency causal dependencies, deferred configuration, constructor barriers, and process termination.

Compare uninterrupted execution with repeated step/sub-budget runs using final observable state and completed activation totals where scheduling equivalence is defined. Do not compare entire equal-time traces across schedulers. Add a sleep/backlog example showing why activation counts can differ from message counts.

Retain existing numerical assertions for ring and deterministic example outcomes unless an explicitly documented approved semantic change explains a difference. Do not refresh expected values merely to make tests pass.

### Performance Verification

1. Warm compilation outside measurement.
2. Run exactly five isolated `RELEASE=on make ring` trials per candidate sample.
3. Require all pass counts and workload settings to match the original.
4. Record raw durations and printed passes/sec; compute the median, not the best run.
5. Require the median to meet the revised 35,000,000 passes/sec target. If conditions are noisy, repeat the complete comparison set and retain both sets; do not choose only favorable trials.
6. Recheck the saved original binary on the same machine if conditions changed. Keep the original recorded baseline visible. A different machine requires an explicit newly paired baseline comparison, not applying the absolute number blindly.
7. Repeat after complete migration, even if Phase 3 passed.

### Tool Invocation

Run nonstandard tools through `nix-shell`, including all Cargo, formatter, and JJ invocations. For example:

```sh
nix-shell -p cargo rustc gnumake --run 'unset shellHook; make test'
nix-shell -p cargo rustc gnumake --run 'unset shellHook; cargo check --workspace --all-targets --all-features'
nix-shell -p cargo rustc gnumake --run 'unset shellHook; cargo test --workspace --all-features'
nix-shell -p cargo rustc gnumake --run 'unset shellHook; for attempt in 1 2 3 4 5; do RELEASE=on make ring || exit; done'
```

Pin the same compiler/Cargo environment for baseline and candidate rather than relying on a moving package channel. Record actual versions inside the command environment. Defeat pagers with `jj --no-pager` for any read-only VCS inspection. Do not commit or otherwise write to VCS unless explicitly requested.

## Risks and Acceptance Limits

- The throughput floor is measured, not guaranteed by the design. The early gate determines whether context, buffering, and wake overhead are acceptable.
- Worker-local futures deliberately trade cross-thread mobility for simpler ownership and lower synchronization cost.
- Activation counts differ from callback-era counts for new sleep/backlog workloads. This is approved and must be documented precisely.
- A cooperative process can perform unbounded work in one poll. Simulated time and step budgets do not provide preemption.
- Buffered inboxes remain unbounded in this scope. A process that sleeps while senders flood it can consume memory.
- Full cross-scheduler determinism is not established by existing timestamp ordering or shared KV behavior. Preserve tested outcomes without adding a stronger claim.
- Cancellation must affect liveness as well as completion: stale timers cannot be treated as meaningful future work.
- Preserve user-authored comments when modifying Rust files. Add migration explanations to Markdown rather than introducing code comments.

## References

- Research: `thoughts/research/2026-11-16-1320-task-execution-coordinators-process-api.md`.
- Rust [Future polling contract](https://doc.rust-lang.org/std/future/trait.Future.html): pending, readiness, wakeups, and completed futures.
- Rust [Wake](https://doc.rust-lang.org/std/task/trait.Wake.html): safe waker construction.
- Rust [poll_fn](https://doc.rust-lang.org/std/future/fn.poll_fn.html): ordinary future composition without a runtime dependency.
- Rust [trait dyn compatibility](https://doc.rust-lang.org/reference/items/traits.html#dyn-compatibility): motivation for generic registration and erasing the constructed future rather than the async process trait.

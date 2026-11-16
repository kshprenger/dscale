---
date: 2026-11-16T13:20:55+01:00
git_commit: 63ae38ab92c6b252f19129ad8d50bb50097e75a4
branch: ""
repository: dscale
topic: "Task execution and structure in parallel and sequential coordinators, and the process definition API"
tags: [research, codebase, tasks, coordinators, processes, simulation, rust]
status: complete
---

# Research: Task execution, coordinators, and the process definition API

## Research Question

"tasks execution and structure on parallel and sequentials coordinators + api for user to describe processes"

The research covers component locations, callback execution in both coordinators, the public process definition API, and patterns in existing examples and tests.

## Summary

Users describe stateful simulated processes by implementing the Rust `Process` trait and registering process types in named pools with `SimulationBuilder`. The trait defines startup, message, and timer callbacks. The inspected API has no separate public task graph or process declaration language: a task is an internal execution of one process callback (`dscale/src/process.rs:28`, `dscale/src/sim_builder.rs:88`, `dscale/src/events/mod.rs:49`).

`SeqRunner` executes ready callbacks inline. `ScalableRunner` dispatches callbacks to workers within a latency-derived time window, maintains pending events per process, and permits at most one in-flight callback for each PID. Both use `RunnerCore` for network progression, faults, effects, and completion checks (`dscale/src/runners/seq.rs:74`, `dscale/src/runners/scalable/mod.rs:40`, `dscale/src/runners/core.rs:51`).

Callbacks mutate their process state and use thread-local interaction functions to schedule messages and timers. The coordinator resolves those buffered effects after callback execution. The same process implementation can run under either scheduler (`dscale/src/services/process_access.rs:51`, `examples/src/bin/partial_steps.rs:21`).

This document combines the `find_files`, `analyze_code`, and `find_patterns` research results. Findings are from static source inspection; tests and examples were not executed. The metadata command `git branch --show-current` returned an empty string, recorded literally above.

## Detailed Findings

### 1. Public API for describing processes

`Process` requires three mutable callbacks (`dscale/src/process.rs:28`):

```rust
fn on_start(&mut self);
fn on_message(&mut self, from: Pid, message: MessagePtr);
fn on_timer(&mut self, id: TimerId);
```

The process struct stores user-defined state. Callbacks return `()`; their effects consist of state mutation and scheduled events. `Pid` is a `usize`. Internally, processes are boxed as `dyn Process + Send`, and factories are deferred, one-shot constructors (`dscale/src/process.rs:21`, `dscale/src/process.rs:40`).

`SimulationBuilder::add_to_pool<P: Process + Default + Send + 'static>(name, size)` allocates sequential PIDs, saves a `P::default()` factory for each process, and adds those PIDs to both the named pool and `GLOBAL_POOL`. Reusing a pool name extends that pool (`dscale/src/sim_builder.rs:88`).

Factories execute on the first run, rather than during `build()`. Each constructor receives a prepared current-PID context and a seed derived as `base_seed + pid`. All processes are constructed before startup callbacks execute. Sequential initialization lives in `dscale/src/runners/seq.rs:50`; parallel initialization and its readiness barrier live in `dscale/src/runners/scalable/workers.rs:98` and `dscale/src/runners/scalable/workers.rs:147`.

Builder configuration includes:

- Seed and simulation time budget: `dscale/src/sim_builder.rs:120`.
- Default, within-pool, and between-pool latency: `dscale/src/sim_builder.rs:134`.
- Bandwidth: `dscale/src/sim_builder.rs:176`.
- Sequential and parallel scheduler selection: `dscale/src/sim_builder.rs:200` and `dscale/src/sim_builder.rs:206`.
- Fault intervals: `dscale/src/sim_builder.rs:212` and `dscale/src/sim_builder.rs:220`.

Sequential execution is the default (`dscale/src/sim_builder.rs:73`). `build()` completes pool-pair configuration, creates topology, network, services, and the shared core, seeds fault events, and returns `Runner::Seq` or `Runner::Par`. Missing latency coverage without a default causes a panic (`dscale/src/sim_builder.rs:265`, `dscale/src/sim_builder.rs:328`).

### 2. Messages, callback context, and scheduled effects

`Message` requires `Any + Send + Sync + Debug`; `virtual_size()` supplies a byte size for bandwidth modeling. `MessagePtr` is the shared type-erased message wrapper and exposes `try_as_type`, `is`, and `as_type` for inspecting concrete payloads (`dscale/src/message.rs:27`, `dscale/src/message.rs:41`, `dscale/src/message.rs:67`).

Callbacks access their environment through thread-local `ProcessAccess`, rather than a context argument. Its state includes PID, task ID, callback time, RNG, buffered effects, and an optional coordinator sender (`dscale/src/services/process_access.rs:35`, `dscale/src/services/process_access.rs:51`).

The public interaction functions include `schedule_timer_after`, `broadcast`, `broadcast_within_pool`, `send`, `send_random`, `send_random_from_pool`, `send_many`, and `send_other`. Context helpers include `pid()`, `now()`, and `choose_from_pool()` (`dscale/src/services/process_access.rs:161`, `dscale/src/services/process_access.rs:208`).

Interaction functions append `CompactEvent::Message { destination, message }` or `CompactEvent::Timer { id, fire_after }` to a `CompactEventBatch`, implemented as `SmallVec<[CompactEvent; 2]>`. They do not directly invoke another process (`dscale/src/events/compact.rs:21`, `dscale/src/services/process_access.rs:33`, `dscale/src/services/process_access.rs:60`).

Sequential execution extracts the batch after the callback. Parallel workers send it to the coordinator as part of `TaskResult` (`dscale/src/runners/seq.rs:143`, `dscale/src/services/process_access.rs:110`, `dscale/src/runners/scalable/workers.rs:171`).

Typed shared KV operations provide configuration and result storage through `set`, `get`, and `modify`, with a per-process seed accessor (`dscale/src/services/kv.rs:51`, `dscale/src/services/kv.rs:77`).

### 3. Task and event structures

The shared event model distinguishes faults from process events. `PidEvent::{Start, Message, Timer}` supplies callback inputs, and `TimedEvent` adds invocation time. The global queue is `BinaryHeap<Reverse<TimedEvent>>`; ordering compares invocation time without a secondary equal-time identifier (`dscale/src/events/mod.rs:35`, `dscale/src/events/mod.rs:49`, `dscale/src/events/mod.rs:64`, `dscale/src/events/mod.rs:93`, `dscale/src/events/mod.rs:104`).

Parallel execution adds these internal task structures (`dscale/src/runners/scalable/task.rs:24`):

| Structure | Contents and role |
| --- | --- |
| `TaskId` | `(Jiffies, usize)`: callback invocation time and unique identifier. |
| `PendingEvent` | A task ID and `PidEvent`, ordered by task ID in a process-local heap. |
| `TaskIndex` | A removable heap tracking in-flight task IDs. |
| `TaskResult` | Task ID, PID, invocation time, and buffered compact effects. |

`WorkItem` transports a task ID, worker-local process index, and process event to a worker (`dscale/src/runners/scalable/workers.rs:40`). These are scheduler implementation types; users define `Process` implementations rather than constructing these tasks.

### 4. Shared coordinator core

`RunnerCore` owns the clock, network, global event queue, budget, startup state, topology, faults, and per-run counters (`dscale/src/runners/core.rs:51`). Both runners use it to determine whether a process event is ready, deferred, or discarded (`dscale/src/runners/core.rs:106`).

Startup and timer events are ready directly. Messages pass through the network progression `Init → AwaitSendBandwidth → AwaitLatency → AwaitRecvBandwidth → Ready`, with bandwidth stages conditional on configuration. Deferred stages produce another timed event; broken links can discard messages (`dscale/src/events/mod.rs:27`, `dscale/src/network/mod.rs:61`).

`resolve_events()` translates callback effects into concrete timed events (`dscale/src/runners/core.rs:161`):

- A timer targets its source PID at callback time plus `fire_after` (`dscale/src/runners/core.rs:243`).
- Message destinations expand into individual recipients, explicit PID sets, all other processes, or named pools (`dscale/src/runners/core.rs:219`).
- Outgoing messages over broken links are discarded, and accepted messages enter network polling in `MessageState::Init` (`dscale/src/runners/core.rs:196`, `dscale/src/runners/core.rs:202`).
- Each generated event is offered to a runner-provided closure. A consumed event stays in the runner's local structures; an unconsumed event enters the shared global queue.

Fault events update link/isolation state on the coordinator thread. Fault processing does not count as a process execution step (`dscale/src/runners/core.rs:135`, `dscale/src/runners/seq.rs:103`, `dscale/src/runners/scalable/mod.rs:92`).

### 5. Sequential coordinator execution

`SeqRunner` holds `RunnerCore`, process instances, and deferred constructors (`dscale/src/runners/seq.rs:34`). Its first run constructs all processes and queues one time-zero startup event per PID (`dscale/src/runners/seq.rs:50`).

The sequential loop resets per-run counters and limits, checks completion conditions, and pops the earliest global event. It advances the shared clock to that event's invocation time, handles faults or network progression, then invokes a ready process callback directly (`dscale/src/runners/seq.rs:74`, `dscale/src/runners/seq.rs:100`, `dscale/src/runners/seq.rs:126`).

Before invocation it prepares PID/time context. After invocation it increments the callback step count and resolves the buffered effects into the global queue. Deferred events are requeued; discarded events execute no callback (`dscale/src/runners/seq.rs:113`, `dscale/src/runners/seq.rs:143`).

The execution path is therefore:

```text
global timed event → fault/network handling → inline process callback
                  → buffered effects → shared core → global timed events
```

### 6. Parallel coordinator execution

`ScalableRunner` holds the shared core, worker pool, safe-window width, in-flight task index, per-PID busy flags, per-PID pending-event heaps, and a suspension flag (`dscale/src/runners/scalable/mod.rs:40`).

The window width is derived from the minimum safe value across configured latency distributions. Uniform and normal distributions provide their lower bound, constant latency provides its value, and Bernoulli provides one jiffy (`dscale/src/sim_builder.rs:168`, `dscale/src/network/latency.rs:66`).

On first execution the coordinator starts workers and routes time-zero startup events (`dscale/src/runners/scalable/mod.rs:69`). Events within `invocation_time - global_now <= window_delta` enter the destination PID's local heap; later events remain in the global queue. `feed_local()` moves global events into local heaps as they enter the window (`dscale/src/runners/scalable/mod.rs:86`, `dscale/src/runners/scalable/mod.rs:116`).

`dispatch(pid)` skips suspended or busy PIDs. It processes pending events through shared readiness checks, reroutes deferred events, skips discarded events, and submits at most one ready callback for that PID. Submission records the task in the in-flight index and marks the PID busy (`dscale/src/runners/scalable/mod.rs:131`).

Process ownership is fixed across workers. Factories are distributed round-robin, and submission maps `pid` to `thread_idx = pid % k_threads` and `pidx = pid / k_threads`. A worker owns its process instances and receives work serially over a bounded channel (`dscale/src/runners/scalable/workers.rs:75`, `dscale/src/runners/scalable/workers.rs:81`, `dscale/src/runners/scalable/workers.rs:180`). Worker count is configured through `ThreadNumber::{MatchCores, Specific}` (`dscale/src/runners/scalable/thread_number.rs:18`).

A worker prepares callback context using the task invocation time, invokes the process handler, and sends its buffered effects to the coordinator (`dscale/src/runners/scalable/workers.rs:155`, `dscale/src/services/process_access.rs:143`). Different processes may execute concurrently; one process does not have concurrent callbacks.

The coordinator receives results, increments steps, resolves effects at the completed callback's invocation time, routes in-window effects locally, and sends later effects to the global queue. It removes the finished task from the in-flight index and clears that PID's busy flag (`dscale/src/runners/scalable/mod.rs:181`, `dscale/src/runners/scalable/mod.rs:223`).

Window movement considers the earliest timestamp among running tasks, local pending events, and the global queue. It advances the shared clock when that minimum exceeds the current clock. A callback's `now()` is its task time, while the coordinator maintains its own global clock (`dscale/src/runners/scalable/mod.rs:261`).

```text
global queue → window routing → per-PID pending heap → worker callback
             ← later effects ← coordinator result ingestion ← effect batch
                                  ↓
                           in-window local events
```

### 7. Execution limits, suspension, and failure paths

The public `Runner` facade forwards `run_full_budget()`, `run_steps(k)`, and `run_sub_budget(sub_budget)` to either implementation. Returned `CompleteStatus` variants are `Completed`, `TimeBudgetExhausted`, and `NoMoreEvents`, each carrying a step count (`dscale/src/runners/mod.rs:27`, `dscale/src/runners/mod.rs:48`).

Counters reset per run. A step is an executed process callback, including startup. A sub-budget deadline is capped at the total simulation budget. Shared checks compare the step count to the requested limit and the global clock to the applicable deadline (`dscale/src/runners/core.rs:253`, `dscale/src/runners/core.rs:265`, `dscale/src/runners/seq.rs:159`, `dscale/src/runners/scalable/mod.rs:167`).

The parallel runner selects its return status and then drains all still-busy tasks while suspended. Draining ingests their effects without dispatching new callbacks, preserving work for subsequent runs. The returned status's count was formed before that drain (`dscale/src/runners/scalable/mod.rs:174`, `dscale/src/runners/scalable/mod.rs:285`).

The inspected execution paths call user handlers directly. They contain no recoverable task-error result or callback `catch_unwind`. Channel disconnection and worker panic paths use `expect`/`unreachable!`; shutdown drops work senders and joins threads (`dscale/src/services/process_access.rs:120`, `dscale/src/runners/scalable/workers.rs:193`, `dscale/src/runners/scalable/workers.rs:205`, `dscale/src/runners/scalable/mod.rs:216`).

### 8. Existing process and execution patterns

The README presents the sequence of message definition, process implementation, simulation construction, and parallel scheduler selection (`README.md:11`, `README.md:35`, `README.md:62`, `README.md:93`). Executable examples provide these concrete patterns:

| Pattern | Source and behavior |
| --- | --- |
| Stateful ring | `examples/src/ring.rs:11` stores ring size; startup reads pool size; message handling forwards a token and updates a counter. Driver: `examples/src/bin/ring.rs:9`. |
| Multiple process types | `examples/src/multidc_pingpong.rs:16` and `examples/src/multidc_pingpong.rs:34` define ping and pong processes. `examples/src/bin/multidc_pingpong.rs:9` registers them in separate pools and configures inter-pool latency. |
| Timer IDs and rescheduling | `examples/src/timers.rs:18` schedules a heartbeat; `examples/src/timers.rs:50` distinguishes timers by ID; `examples/src/timers.rs:58` schedules the next heartbeat. |
| Recurring broadcast | `examples/src/broadcast.rs:13` starts a timer that broadcasts and reschedules itself. |
| Step-based resumption | `examples/src/bin/partial_steps.rs:21` uses the same setup with both schedulers; `examples/src/bin/partial_steps.rs:29` repeatedly calls `run_steps(1000)`. |
| Time-based resumption | `examples/src/bin/partial_subbudget.rs:21` uses both schedulers; `examples/src/bin/partial_subbudget.rs:30` repeatedly calls `run_sub_budget`. |
| Startup counts as a step | `examples/src/bin/steps_count.rs:18` asserts 100 steps; `examples/src/bin/steps_count.rs:21` accounts for 10 startup and 90 message callbacks. |
| Shared fault scenarios | `examples/src/bin/fault_break_link.rs:24` and `examples/src/bin/fault_isolate.rs:23` exercise sequential and parallel modes using the same process definitions. |

Composition in these examples is through message exchange, timers, and named pools of process instances. The inspected examples do not expose nested task graphs or a workflow DAG API.

Relevant inline unit tests document additional behavior:

- `in_window_timer_is_delivered` checks timer firings at `(0, 9)`, `(0, 10)`, and `(1, 15)` under both schedulers (`dscale/src/runners/scalable/mod.rs:353`).
- `window_move_does_not_skip_pending_event` checks that a global event at time 10 is fed locally before an in-flight task at time 15 advances the window past it (`dscale/src/runners/scalable/mod.rs:372`).
- `parallel_default_reads_kv_initialized_after_build` sets configuration after building and checks deferred construction and per-PID seeds (`dscale/src/runners/scalable/workers.rs:280`).
- `unstarted_parallel_simulation_drops_without_constructing_processes` checks dropping an unstarted runner (`dscale/src/runners/scalable/workers.rs:301`).

These are source assertions, not test results from this research. `Makefile:7` lists executable example targets and Rust unit tests; `Makefile:11` invokes test targets concurrently.

## Code References

- `dscale/src/process.rs:28` — User-facing process callbacks.
- `dscale/src/sim_builder.rs:88` — Process type registration and deferred factories.
- `dscale/src/sim_builder.rs:265` — Simulation assembly.
- `dscale/src/message.rs:27` — Message payload interface.
- `dscale/src/services/process_access.rs:51` — Callback context and buffered effects.
- `dscale/src/services/kv.rs:51` — Shared typed configuration/results API.
- `dscale/src/events/mod.rs:49` — Callback input events.
- `dscale/src/events/compact.rs:21` — Buffered message and timer effects.
- `dscale/src/runners/mod.rs:48` — Common runner facade.
- `dscale/src/runners/core.rs:51` — Shared event, network, fault, and clock state.
- `dscale/src/runners/seq.rs:74` — Sequential coordination loop.
- `dscale/src/runners/scalable/mod.rs:181` — Parallel coordination loop.
- `dscale/src/runners/scalable/task.rs:24` — Internal parallel task types.
- `dscale/src/runners/scalable/workers.rs:155` — Worker callback loop.
- `dscale/src/network/mod.rs:61` — Network progression.
- `dscale/src/network/latency.rs:66` — Parallel window latency bounds.
- `examples/src/bin/partial_steps.rs:21` — Shared process definition under both schedulers.

## Open Questions

- The inspection did not establish a broader equal-time execution-order guarantee. Global events compare invocation time only, while parallel pending events also carry unique task IDs (`dscale/src/events/mod.rs:93`, `dscale/src/runners/scalable/task.rs:24`).
- Runtime equivalence, performance, and the current pass/fail state of examples and tests were not measured; this document records implementation and source assertions.
- Parallel return counts describe the point when the completion status is selected. The subsequent suspended drain can ingest additional in-flight callbacks before returning; runtime totals across particular pause/resume scenarios were not measured (`dscale/src/runners/scalable/mod.rs:174`, `dscale/src/runners/scalable/mod.rs:285`).

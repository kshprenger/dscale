# Phase 2: sequential async runtime

The consuming `Process::run(self, ctx)` API now owns one persistent future per
process. `ProcessContext` exposes PID, logical time, seed, sends, pools, timers,
receive/event/sleep futures, unique IDs, and typed KV methods. Host-side KV
configuration and result access remain available through `services::kv`.

Factories remain deferred and `Send`; they construct contexts and futures on
the owning execution thread. All constructors finish before startup polling.
Futures need not be `Send`: the sequential runner is thread-bound, and parallel
workers keep each future on its construction thread. No unsafe `Send`
implementation or async runtime dependency was introduced.

`ProcessSlot::poll_once` flushes effects after `Pending` and `Ready`. It releases
all process-state borrows before invoking the future or registered wakers.
Context/wait code contains no worker task IDs, channels, or coordinator
notification. The RNG is shared locally by processes on the same executor,
preserving the existing stream consumption policy. Ambient metadata now holds
only scoped PID/time; process effects live in explicit context state.

Following the user's review, shared state uses `Rc<ProcessState>` rather than
`Rc<RefCell<ProcessState>>`. PID and seed are immutable fields; time, liveness,
and wait generations use `Cell`. Only effect batches and wait/input queues use
`RefCell`. One shared executor handle holds services and the locally borrowed
RNG. `ProcessContext` now contains one reference-counted handle instead of three,
so cloning it increments one reference count. PID/time/seed reads require no
dynamic borrow. Owned wait futures and public signatures are unchanged; no
unsafe code or locks were added.

The sequential coordinator buffers network-ready messages and public timers
until an active wait can use them. Sleep generations are validated before clock
advancement and again in the slot. Cancelled sleeps cannot advance an otherwise
idle simulation. Zero sleeps and coalesced self-wakes yield through same-time
scheduler events. Completed futures flush final effects, are dropped on their
owner thread, and cannot be polled by later input. Input buffering is distinct
from polling and does not count as a step.

## Verification

All commands used the Phase 1 pinned environment:

```sh
nix-shell -I nixpkgs=/nix/store/3mvbl6wb2lnf08kx93nzp5lzs5jy3186-source \
  -p cargo rustc rustfmt gnumake --run 'unset shellHook; COMMAND'
```

Results and raw logs are adjacent to this report:

- `cargo check --workspace --all-targets --all-features`: passed (`check.txt`).
- `cargo test --workspace --all-features --lib --tests`: passed, including
  36 library tests (20 new runtime tests) and four sequential example integration
  tests (`tests.txt`).
- `make bandwidth broadcast multidc_pingpong steps_count timers send_other`:
  passed (`drivers.txt`). Original assertions remain intact, including
  100 ring activations/91 passes, 49,995 broadcasts, and 19 heartbeats.
- New sequential integrations preserve 181,784 partial-step and partial-budget
  totals, three passes with a broken link, and 155 steps/50 receipts with isolation.
- Rustfmt checked the 26 new/touched Rust files with edition 2024 and
  `skip_children=true`, avoiding unrelated files (`format.txt`).
- Exit codes are in `exit-codes.txt`.
- After reducing shared-state borrowing, all of these checks passed again.
  The new output is in `rc-reduction-check.txt`, `rc-reduction-tests.txt`,
  `rc-reduction-drivers.txt`, and `rc-reduction-format.txt`; corresponding exit
  codes are in `rc-reduction-exit-codes.txt`. Searches confirm there is no
  `Rc<RefCell<_>>` in the runtime, sequential runner, or worker implementation.
- Source review confirmed that all existing code comments are preserved and
  no new Rust comments were added. Runtime/context/waits have no worker transport
  dependencies or unsafe `Send` implementation. The release configuration and
  ring benchmark driver compare byte-for-byte with the saved original copies.

New runtime tests exercise state and non-Send locals across awaits, constructor
barriers and seeds, zero-step execution, startup/final counts, both effect-flush
paths, sleep backlog and reply timestamps, public timer preservation, zero
sleep, independent sleeps, deadline stability, self-wake coalescing, cancellation
before/after publication, receive/timeout composition with either winner,
retained readiness and combinator preference, competing consumers, unsupported
pending diagnostics, termination, quiescence, total-budget precedence, and
coordinator/local inbox preservation over pauses.

The ring's receive loop was migrated as part of keeping all process
implementations compiling. Its benchmark driver and timed interval are unchanged.
The five-run throughput acceptance gate has not been run; that is Phase 3.

## Intermediate limitations

This is the planned Phase 2 checkpoint, not a release candidate.

- Parallel workers now construct slots and transport poll outcomes. Their
  coordinator still dispatches using the earlier event protocol. Parallel sleep,
  cancellation, termination, self-wakes, step reservation/drain accounting, and
  zero-latency causality are not yet integrated or verified. Phase 4 owns those
  changes. Existing migrated timer/constructor tests passing does not establish
  parallel async readiness.
- `make test` and unfiltered `cargo test --workspace --all-features` are not
  claimed as passing at this checkpoint. Mixed-scheduler drivers await Phase 4;
  the MPI doctest still uses the removed callbacks and awaits Phase 5.
- README and existing Rust documentation retain historical callback wording.
  Existing code comments have been preserved as instructed. The examples below
  describe the new workflow; complete public documentation migration is Phase 5.
- Existing free send/timer/random helpers now require an explicit
  `&ProcessContext` and forward to its methods. They carry no ambient effects.
  Migrated processes use context methods directly; public-surface cleanup is
  part of Phase 5.

## API examples for manual review

A direct receive/sleep workflow keeps local state across both awaits:

```rust
use dscale::*;

#[derive(Debug)]
struct Hello;
impl Message for Hello {}

#[derive(Default)]
struct Client;
impl Process for Client {
    async fn run(self, ctx: ProcessContext) {
        let destination = ctx.pid();
        ctx.send(destination, Hello);
        ctx.sleep(Jiffies(10)).await;
        let (from, message) = ctx.recv().await;
        assert_eq!(from, destination);
        assert!(message.is::<Hello>());
    }
}
```

Messages arriving while the process sleeps stay buffered. If this process wakes
at 10 and receives an older message, `ctx.now()` stays at 10. Several buffered
receives may complete in that activation, so steps count completed polls rather
than individual messages. `sleep(0)` yields once. Run limits are cooperative:
user code that never yields cannot be interrupted.

Use `next_event()` when messages and public timers must remain responsive to each
other:

```rust
impl Process for Heartbeat {
    async fn run(self, ctx: ProcessContext) {
        let mut heartbeat = ctx.schedule_timer_after(Jiffies(100));
        loop {
            match ctx.next_event().await {
                ProcessEvent::Message { from, message } => {
                    ctx.send(from, Reply(message.virtual_size()));
                }
                ProcessEvent::Timer { id } => {
                    assert_eq!(id, heartbeat);
                    ctx.broadcast(Hello);
                    heartbeat = ctx.schedule_timer_after(Jiffies(100));
                }
            }
        }
    }
}
```

This fragment assumes `Heartbeat`, `Reply`, and `Hello` are defined by the
application. Internal sleep wakes never appear as public timer events.

One receive and a timeout can be composed with ordinary standard-library
polling. Poll order determines preference when both are ready:

```rust
use std::{future::{Future, poll_fn}, pin::pin, task::Poll};

async fn receive_with_timeout(ctx: &ProcessContext) -> Option<(Pid, MessagePtr)> {
    let mut receive = pin!(ctx.recv());
    let mut timeout = pin!(ctx.sleep(Jiffies(10)));
    poll_fn(|cx| {
        if let Poll::Ready(message) = receive.as_mut().poll(cx) {
            return Poll::Ready(Some(message));
        }
        if timeout.as_mut().poll(cx).is_ready() {
            return Poll::Ready(None);
        }
        Poll::Pending
    }).await
}
```

Returning drops the losing future. Dropping the timeout invalidates its deadline;
dropping the receive unregisters its consumer without consuming a message.
Only one pending receive/event consumer is supported per process, while
independent sleep futures can coexist.

## Manual checkpoint

- [x] Inspect that each future is constructed once and the sequential path uses no channel.
- [x] Inspect that no interior-mutability borrow survives a call into user code.
- [x] Review the receive/sleep and message/timer examples above.

The user approved this checkpoint after the shared-state refactor on 2026-11-16.
Phase 3 is authorized.

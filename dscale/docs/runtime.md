## Async runtime guide

### Receive, sleep, and cancellation

Register an async function directly with `add_to_pool_with`. Each process gets its
own context and future. For example, a server can receive, pause for ten virtual
jiffies, then reply to its caller:

```rust
use dscale::*;

#[derive(Debug)]
struct Ack;
impl Message for Ack {}

async fn delayed_reply(ctx: ProcessContext) {
    loop {
        let (from, _) = ctx.recv().await;
        ctx.sleep(Jiffies(10)).await;
        ctx.send(from, Ack);
    }
}

let builder = SimulationBuilder::new().add_to_pool_with("servers", 3, delayed_reply);
```

A closure can also capture scenario configuration. The builder clones the callable
once per process; it invokes each copy in that process's first poll, not at build
time. Both the callable and its returned future must be `'static`: move owned
configuration into the closure rather than borrowing caller-local state. Only
the callable must be `Send`, not the future it returns. Use `add_to_pool::<P>`
when you prefer a named `Process` type with a constructor.

Messages and public timers arriving during sleep are buffered without interrupting
it. After waking at time 10, consuming a message that arrived at time 4 keeps
`ctx.now()` at 10. Sends then originate at 10. `recv()` leaves public timers queued;
`next_event()` consumes the oldest eligible message or timer. The order among
same-time process events is not guaranteed to match across schedulers.

`ctx.sleep_until(deadline).await` waits for an absolute virtual time. If the
deadline has already arrived, it returns in the current activation. To yield
at the current timestamp instead, use `ctx.sleep(Jiffies(0)).await`.

Wrap any simulation future in `ctx.timeout` to bound its wait in virtual time:

```rust
use dscale::*;

async fn recv_before(ctx: &ProcessContext, delay: Jiffies) -> Option<(Pid, MessagePtr)> {
    ctx.timeout(delay, ctx.recv()).await
}
```

The delay starts on first poll. The operation is polled first: if both are ready
in one activation, its result wins. This does not make an undelivered equal-time
message ready. If reception wins, the cancelled timeout cannot consume a step or
keep the simulation alive. If the timeout wins, the receive is dropped without
consuming a message. Dropping a longer operation does not undo earlier effects.
Only one pending `recv`/`next_event` consumer per process is supported; multiple
independent sleeps may coexist. Wait futures borrow their context and cannot
outlive it. Unpolled sleeps register nothing; repolling keeps the original deadline.

### Faults at the same timestamp

At a given timestamp, both runners apply link breaks and isolation starts first,
then link restores and isolation ends, before processing any network or process
work at that time. `break_link(start, end, ...)` and `isolate(start, end, ...)`
therefore affect sends and deliveries in `[start, end)`. A zero-length interval
has no effect on traffic; the builder rejects an end before the start.

Each interval ends only its own break or isolation. For example, breaks on
`(a, b)` from 2 to 6 and on `(b, a)` from 4 to 8 block both directions from
2 until 8. Isolations likewise overlap per process. Restoring the link does not
unblock it while either endpoint is still isolated. The network checks for a
fault at send and again at final delivery: a blocked message is dropped, not
retried. A fault entirely between those checks does not by itself drop a message
in transit.

### Steps and time budgets

A step is a completed poll, including startup, sleep resumption, self-wake, and
the final poll returning from `run`. Effects flush after every poll. Network
progression, faults, buffering, and cancelled wakes do not count as steps.
Several buffered receives may complete within one poll: startup sends two messages,
a receiver wakes from sleep, and both receives can finish in its single wake step.
Message counts therefore need not equal activation counts.

`run_steps(0)` polls no body, though it may perform deferred construction.
`run_steps(k)` completes at most `k` activations. All run methods preserve futures,
inboxes, and sleep deadlines for resumption. A suspended receive with no possible
future input can return `NoMoreEvents` without completing its process future.
Returning from `run` terminates that process; final effects are committed and
later inputs are discarded.

`run_sub_budget(d)` sets a deadline of `min(now + d, total_budget)` using
saturating addition. The two boundaries behave differently:

- **Partial deadline (strictly before the total):** If the next live event is
  later than the deadline, the clock advances only to the deadline and the call
  returns `Completed`, leaving the event for resumption. An event exactly at the
  deadline is eligible. Reaching the deadline does not flush all events tied
  there: a fault can be the boundary event without adding a step. If no live
  work remains before the clock reaches the deadline, the result is `NoMoreEvents`.
- **Total deadline:** When advancing from below the total, the runner can process
  the next live event **at or beyond** the total before returning
  `TimeBudgetExhausted`. For example, if the only remaining event is a wake at 12,
  a partial deadline of 10 leaves it pending; a total budget of 10 lets it poll
  at 12 and counts that poll. This rule also applies to `run_steps` and to a
  sub-budget capped at the total. Once the clock reaches the total, exhaustion
  takes precedence over `Completed`, even on a later `run_steps(0)`.

### Parallel dispatch and drain

The parallel runner can reserve polls on different processes up to the current
clock plus the safe latency window. Unfinished polls constrain clock advancement;
with a zero window, only same-time work can run alongside the earliest poll.
Lookahead never authorizes dispatch across a pending fault, or at or beyond a
deadline while the clock is still below it.

For `run_steps(k)`, each in-flight poll reserves one of the `k` steps. On pause,
the coordinator stops dispatching and waits for every reserved poll to finish.
Those polls can have different authorized timestamps. Their steps count and their
effects are committed before the call returns; work they schedule is not itself
dispatched during the drain. Step-limited calls rotate priority among equally
timed ready processes, so repeated `run_steps(1)` calls do not always select the
lowest PID.

Causality does not require a total order among independent processes: a send is
committed before its delivery can run, a process is never polled concurrently
with itself, and its virtual clock never moves backwards. Lookahead permits
independent later polls before earlier ones finish; this is not a promise that
all host-side callbacks or shared-KV accesses run in global timestamp order.
Shared KV is therefore not a causally ordered inter-process communication channel:
a later poll may write a value before an earlier poll reads it. Use modeled
messages for causal communication, or the sequential runner when shared-state
access must follow global simulated-time order.

The sequential runner is bound to its execution thread and polls inline without
worker channels. Parallel futures are constructed, polled, and destroyed on a
fixed owner worker. Futures and locals may be non-`Send`; the registered process
type remains `Send + 'static`.

Execution is cooperative: code that never yields cannot be interrupted by step
or simulated-time budgets. `sleep(0)` yields one same-time activation. Self-wakes
during a poll coalesce into one activation. Pending without a supported wait or
self-wake fails clearly. Host-thread wakeups, Tokio timers, sockets, host I/O,
spawned child tasks, and future migration are unsupported. Buffered inboxes are
unbounded. A seed does not promise identical equal-time traces or shared-KV
interleavings across schedulers.

Sending, scheduling public timers, and polling receive/sleep waits require that
context's process to be active. Using a retained context during another process's
poll or between run calls panics rather than attributing its effects to the wrong
process. Root wakers likewise identify one process and only accept wakes during
that process's activation, including runtime wait notifications. Dropping a
suspended process clears its buffered inputs and wait registrations; retained
contexts can still expose its PID, seed, and last virtual time.

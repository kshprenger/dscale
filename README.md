# DScale

[![Crates.io](https://img.shields.io/crates/v/dscale)](https://crates.io/crates/dscale)
[![License](https://img.shields.io/badge/license-GPL--3.0--or--later-blue)](LICENSE)
[![Documentation](https://img.shields.io/docsrs/dscale)](https://docs.rs/dscale)

A fast, deterministic simulation framework for testing and benchmarking distributed systems. It simulates network latency, bandwidth constraints, and process execution in an event-driven environment with support for both single-threaded and parallel execution modes.

## Usage

A simulation process can be an ordinary async function. This client sends one
probe and gives the server 20 virtual jiffies to reply. The server spends five
jiffies on each request; neither wait sleeps a host thread.

```rust
use dscale::*;

#[derive(Debug)]
struct Probe;
impl Message for Probe {}

async fn echo(ctx: ProcessContext) {
    loop {
        let (client, _) = ctx.recv().await;
        ctx.sleep(Jiffies(5)).await;
        ctx.send(client, Probe);
    }
}

let mut sim = SimulationBuilder::new()
    .add_to_pool_with("server", 1, echo)
    .add_to_pool_with("client", 1, |ctx| async move {
        ctx.send_random_from_pool("server", Probe);
        let reply = ctx.timeout(Jiffies(20), ctx.recv()).await;
        ctx.kv_set("answered", reply.is_some());
    })
    .default_latency(LatencyDistribution::Constant { value: Jiffies(2) })
    .time_budget(Jiffies(100))
    .build();
sim.run_full_budget();
```

Run `cargo run --bin async_echo` for a complete example with periodic requests.
For reusable process types, implement `Process` and register the type as below.

### 1. Define Messages

Messages must implement the `Message` trait, which allows defining a `virtual_size` for bandwidth simulation.

```rust
use dscale::*;

#[derive(Debug)]
struct MyMessage {
    data: u32,
}

impl Message for MyMessage {
    fn virtual_size(&self) -> usize {
        1000
    }
}
```

For a message without modeled bandwidth cost, use an empty `impl Message` instead
of the implementation above.

### 2. Implement Process Logic

Each process owns one async body. Its state and local variables survive awaits.
Use `ProcessContext` for messages, simulated time, timers, random selection, and KV.

```rust
use dscale::*;

#[derive(Default)]
struct MyProcess;

impl Process for MyProcess {
    async fn run(self, ctx: ProcessContext) {
        ctx.schedule_timer_after(Jiffies(100));
        loop {
            match ctx.next_event().await {
                ProcessEvent::Message { from, message } => {
                    if let Some(msg) = message.try_as_type::<MyMessage>() {
                        dscale::dscale_debug!("Received message from {from}: {}", msg.data);
                    }
                }
                ProcessEvent::Timer { .. } => {
                    ctx.broadcast(MyMessage { data: 42 });
                    ctx.schedule_timer_after(Jiffies(100));
                }
            }
        }
    }
}
```

Use `ctx.recv().await` for messages only. Use `ctx.next_event().await` when public
timers must remain responsive alongside messages. `ctx.sleep(delay).await` waits
in simulated time; it does not sleep the host thread.

### 3. Run the Simulation

Use `SimulationBuilder` to configure the topology, network constraints, and start the simulation.

```rust
use dscale::*;

fn main() {
    let mut runner = SimulationBuilder::new()
        .add_to_pool::<MyProcess>("Client", 1)
        .add_to_pool::<MyProcess>("Server", 3)
        .default_latency(LatencyDistribution::Uniform{low: Jiffies(1), high: Jiffies(5)})
        .between_pool_latency("Client", "Server", LatencyDistribution::Normal {
            mean: Jiffies(10),
            std_dev: Jiffies(2),
            low: Jiffies(5),
            high: Jiffies(20),
        })
        .default_bandwidth(BandwidthConfig::Bounded {
            inbound: PerSecond::Mb(1),
            outbound: PerSecond::Mb(1),
        })
        .time_budget(Jiffies(1_000_000))
        .name("My simulation optional name")
        .seq_sched()
        .build();

    runner.run_full_budget();
}
```

#### Parallel Execution

For large simulations, enable parallel execution to distribute process steps across multiple threads:

```rust
let mut runner = SimulationBuilder::new()
    .add_to_pool::<MyProcess>("Nodes", 1000)
    .within_pool_latency("Nodes", LatencyDistribution::Uniform{low: Jiffies(1), high: Jiffies(10)})
    .time_budget(Jiffies(1_000_000))
    .par_sched(ThreadNumber::Specific(8)) // use 8 worker threads
    .build();

runner.run_full_budget();
```

When is the parallel scheduler efficient?

1. A lot of simulated processes (at least 200-300)
2. Process polls perform enough computation to outweigh coordination costs.
3. Processes work independently with little shared-state contention.

Worker threads are pinned to distinct CPU cores when the platform supports thread
affinity.

#### Optimizations

For faster simulations we advise you to use these settings in your `Cargo.toml`:

```toml
[profile.release]
lto = "fat"           # Link Time Optimization: enables cross-crate optimizations
codegen-units = 1     # Reduces parallelism in code generation for better optimization
panic = "abort"       # Removes stack unwinding code, slightly smaller and faster binary
```

#### Distributing a Simulation Series over MPI

Enable the optional `mpi` feature:

```toml
dscale = { version = "0.8", features = ["mpi"] }
```

To sweep parameters across an MPI cluster, hand `mpi::distribute` your argument
packs and a closure that builds and runs one simulation per pack. Launch the
binary with `mpirun` — each rank runs its own slice of the packs.

```rust
use dscale::*;

fn main() {
    let pool_sizes = [3usize, 5, 7, 9];

    let results = mpi::distribute(pool_sizes, |size| {
        let mut sim = SimulationBuilder::new()
            .add_to_pool::<MyProcess>("Nodes", size)
            .within_pool_latency("Nodes", LatencyDistribution::Uniform { low: Jiffies(0), high: Jiffies(10) })
            .time_budget(Jiffies(1_000_000))
            .build();
        sim.run_full_budget().steps()
    });

    // `results` holds THIS rank's outcomes — persist them per rank.
    for steps in results {
        println!("rank {}/{}: {steps} steps", mpi::rank(), mpi::size());
    }
}
```

```sh
mpirun -n 16 --hostfile hosts ./target/release/my_sweep
```

No MPI library linkage is needed — only the launcher, which sets the rank/size
environment variables DScale reads (OpenMPI, MPICH/Hydra, and Slurm are
supported). Without a launcher the program runs the full series in one process.

#### Fault Injection

DScale supports injecting network faults into simulations. Faults are scheduled as events — you specify when a fault starts and when it ends.

```rust
let mut runner = SimulationBuilder::new()
    .add_to_pool::<MyProcess>("Nodes", 5)
    .within_pool_latency("Nodes", LatencyDistribution::Uniform{low: Jiffies(1), high: Jiffies(5)})
    .time_budget(Jiffies(1_000_000))
    // Break the link between pid 0 and pid 1 from time 100 to 500
    .break_link(Jiffies(100), Jiffies(500), 0, 1)
    // Isolate pid 2 (all links broken) from time 200 to 800
    .isolate(Jiffies(200), Jiffies(800), 2)
    .seq_sched()
    .build();

runner.run_full_budget();
```

## Async execution and migration

The consuming `Process::run(self, ctx)` replaces the three callback methods.
Calls such as `send(destination, message)` become `ctx.send(destination, message)`;
exported interaction helpers also accept `&ProcessContext` as their first argument.
Ambient `pid()` and `now()` remain for logging and constructors, not effect storage.
Logging macros retain the current process PID/time during construction, polling,
and future destruction.

`build()` defers process construction until the first run. Host code can configure
`services::kv` after building and read results after execution:

```rust
services::kv::set("received", 0usize);
let status = runner.run_steps(100);
println!("{} activations", status.steps());
```

Inside a process use `ctx.kv_set`, `ctx.kv_get`, and `ctx.kv_modify` with the same
store. Initialize it before the first run. Constructors can read host configuration
and `services::kv::seed()`; all constructors finish before any startup body runs.
`ctx.seed()` is the base seed plus PID. Random selections retain the existing
executor/worker-local RNG stream.

### Receive, sleep, and cancellation

A process can receive, pause, and reply in ordinary sequential code:

```rust
use dscale::*;

#[derive(Debug)]
struct Ack;
impl Message for Ack {}

#[derive(Default)]
struct DelayedReply;

impl Process for DelayedReply {
    async fn run(self, ctx: ProcessContext) {
        loop {
            let (from, _message) = ctx.recv().await;
            ctx.sleep(Jiffies(10)).await;
            ctx.send(from, Ack);
        }
    }
}
```

Messages and public timers arriving during sleep are buffered without interrupting
it. After waking at time 10, consuming a message that arrived at time 4 keeps
`ctx.now()` at 10. Sends then originate at 10. `recv()` leaves public timers queued;
`next_event()` consumes the oldest eligible message or timer. Equal-time order is
not guaranteed to match across schedulers.

`ctx.sleep_until(deadline).await` waits for an absolute virtual time. A deadline
at or before `ctx.now()` is immediately ready. For a relative timeout, race an
operation against the virtual clock:

```rust
use dscale::*;

async fn recv_before(ctx: &ProcessContext, delay: Jiffies) -> Option<(Pid, MessagePtr)> {
    ctx.timeout(delay, ctx.recv()).await
}
```

The delay starts on first poll. `timeout` returns `Some(output)` if the operation
finishes first, or `None` if the delay wins. The operation gets first poll when
both are ready in one activation. Dropping a pending receive does not consume a
message, and a cancelled timeout cannot consume a step or keep the simulation
alive. Cancellation does not roll back effects the operation already issued.
Only one pending `recv`/`next_event` consumer per process is supported; multiple
independent sleeps may coexist. Wait futures borrow their context and cannot
outlive it. Unpolled sleeps register nothing; repolling keeps the original deadline.

### Steps, pauses, and ownership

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

A partial time budget leaves events strictly beyond its deadline pending. The
total budget can process the first live event at or beyond its deadline before
stopping. Parallel execution drains already reserved polls before returning.
See the [runtime guide](dscale/docs/runtime.md) for boundary examples, equal-time
fault ordering, and the guarantees shared by both schedulers.

The sequential runner is bound to its execution thread and polls inline without
worker channels. Parallel futures are constructed, polled, and destroyed on a
fixed owner worker. Futures and locals may be non-`Send`; the registered process
type remains `Send + 'static`. A safe time frontier prevents unfinished earlier
polls from causing late causal delivery; zero minimum latency removes lookahead.

Execution is cooperative: code that never yields cannot be interrupted by step
or simulated-time budgets. `sleep(0)` yields one same-time activation. Self-wakes
during a poll coalesce into one activation. Pending without a supported wait or
self-wake fails clearly. Host-thread wakeups, Tokio timers, sockets, host I/O,
spawned child tasks, and future migration are unsupported. Buffered inboxes are
unbounded. A seed does not promise identical equal-time traces or shared-KV
interleavings across schedulers.

## Verification

`make check` checks all targets/features; `make test` runs full-feature tests,
documentation tests, and the existing workload drivers. CI runs both using its
existing compiler image. The expensive CSV-producing heavy-broadcast sweep is
an explicit target, not part of the automatic suite. Machine-specific throughput
acceptance is recorded separately from CI using five isolated warmed
`RELEASE=on make ring` runs; the driver reports passes/sec under its historical
`steps/sec` label.

The full API reference — `SimulationBuilder`, `ProcessContext`, the key-value
store, logging macros, and helpers — is published on [docs.rs](https://docs.rs/dscale).

## Logging Configuration (`RUST_LOG`)

DScale output is controlled via the `RUST_LOG` environment variable.

- **`RUST_LOG=[some_level]`**: Enables all `dscale_[level <= some_level]!` macros output.
- **`RUST_LOG=full::path::to::your::file::or::crate=[level],another::path=[level]`**: Filter events only for your specific file or crate.

> [!WARNING]  
> `RUST_LOG=[level > info]` only works without the `--release` flag.

## Examples

You can find usage examples [here](https://git.kshprenger.com/kshprenger/dscale/src/branch/master/examples)

## Paper

You can find paper describing algorithms behind dscale [here](https://dl.acm.org/doi/10.1145/3820355.3820386)

## Thanks to

- https://gitlab.com/whirl-framework
- https://github.com/jepsen-io/maelstrom
- https://github.com/systems-group/anysystem
- https://www.nsnam.org
- https://omnetpp.org
- https://peersim.sourceforge.net

# Phase 4 verification — ready for manual review

All Phase 4 automated criteria pass. Manual verification remains unconfirmed.
The user instructed continued implementation on 2026-11-17.

Parallel scheduling now transports one poll per activation with eligible input
and wake batches. The coordinator tracks active waits, buffers unrelated inputs,
discards cancelled wakes, reserves step allowance before dispatch, and drains
already dispatched polls before returning a status. Futures stay on their owner
worker through construction, polling, and destruction. Worker panics propagate
without leaving the construction barrier or shutdown blocked.

The conservative frontier includes executing polls and buffered/live events.
Bernoulli's minimum latency is zero. Regression tests cover a slow earlier poll
sending a zero-latency message before a later prefetched timer, and independent
positive-window execution while an earlier poll is still running.

## Completed checks

- [All-target/all-feature compilation](cargo-check.txt):
  `cargo check --workspace --all-targets --all-features` passes without warnings.
- [Full all-feature tests](cargo-test.txt):
  `cargo test --workspace --all-features` passes with 49 library tests, four
  integration tests, and the migrated MPI doctest. The runtime contract matrix
  additionally runs 20 scenarios with each of one, two, and three workers.
- [Full workload suite](make-test-after-mpi.txt): `make test` passes, including
  all ten workload drivers, library/integration tests, and documentation tests.
  Original partial-run and fault assertions remain unchanged on both schedulers:
  181,784 total partial-run activations; 155 isolation activations and 50 receipts;
  three passes with the broken ring link.
- [Formatting and source review](source-review.txt): all 30 touched Rust files
  pass formatting checks. Existing comments are unchanged except for the
  explicitly approved MPI doctest repair. No Rust comments were added.
- Runtime/context/waits contain no unsafe code, worker transport, or
  `Rc<RefCell<_>>`. Release settings and the benchmark driver match the saved
  originals byte-for-byte. [Verified source hashes](source-sha256.txt).
- Repeated limited runs assert that reported counts include drained polls, no
  poll remains in flight, and no result remains uncommitted after return.
- Shutdown tests verify suspended future destruction on the owning worker and
  propagation of constructor and polling failures without hanging.

## Resolved plan mismatch

Phase 4 requires `make test` to pass, but the MPI doctest migration is assigned
to Phase 5. The doctest in `dscale/src/mpi.rs` implements `on_start`, `on_message`,
and `on_timer`, which no longer belong to `Process`. It needs one hidden
`async fn run(self, _: ProcessContext) {}` implementation instead.

The user explicitly approved moving this specific migration forward and editing
the existing documentation on 2026-11-17. The three hidden callback methods were
replaced with the async method; all other comments remain intact. The initial
failed [make output](make-test.txt) is retained alongside the successful rerun.

## Coordination and ownership review

`Pending` ends an executing activation: its timestamp is removed immediately,
and only live sleep tokens, accepted inputs, or a coalesced self-wake can schedule
another poll. Unrelated inputs are buffered without polling. Wait snapshots
replace the previous snapshot after every poll, and stale wake heads are pruned
before moving time. Buffered input is delivered only at or before resume time;
each process's time remains nondecreasing.

Step allowance includes reserved in-flight polls. Pausing stops dispatch, drains
only those reservations, commits all their effects, and computes the returned
status from the completed count. Tests inspect empty execution/result queues and
released busy flags after every limited run. A suspended future itself is never
drained to completion.

The safe horizon is the conservative frontier plus the minimum network latency.
Global events, local events, eligible buffered inputs, and executing polls all
constrain frontier movement. Zero minimum latency prohibits later activation
while an earlier poll can still emit effects; positive latency retains independent
execution inside the safe window. Faults are applied only at the frontier, and
queued faults block affected time advancement rather than changing earlier
network decisions through premature application. Equal-time ordering is not
asserted across schedulers.

Bounded worker channels retain fixed PID ownership. At most one poll per process
can be outstanding; work/output capacity exceeds that bound. Shutdown closes all
work senders before joining, and suspended futures are destroyed on their owner
thread. Constructor/poll failures are caught on that worker and propagated to
the coordinator, releasing the readiness barrier on initialization failure.

## Environment and remaining checkpoint

Commands used the same pinned Nixpkgs as Phase 3:
`/nix/store/3mvbl6wb2lnf08kx93nzp5lzs5jy3186-source`, with `shellHook` unset.
The environment reports rustc 1.99.1 (58cf8f9c3 2026-10-13), Cargo 1.99.0
(5f94df478 2026-08-27), and rustfmt 1.10.0.

Phase 3's historical five-run median remains 35,296,307.02 passes/sec. It is not
a measurement of the Phase 4 source. The final isolated five-run check against
the 35,000,000 target remains required in Phase 5, along with public documentation
and CI migration. The broad heavy-broadcast sweep was not executed.

- [ ] Inspect that sleeps release in-flight frontier constraints and do not trigger busy polling.
- [ ] Review worker shutdown and future destruction for blocked channels or cross-thread drops.
- [ ] Review safe-window boundaries, especially zero latency and public timers earlier than a sleep deadline.

Implementation continues at the user’s instruction; manual review stays open.

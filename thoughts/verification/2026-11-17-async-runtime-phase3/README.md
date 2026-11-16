# Phase 3 verification: revised 35-million target

Automated checks pass on the final source. The five-run acceptance median is
**35,296,307.02 passes/sec**, with 18,180,488 passes in each run. Full measurements
and all earlier candidates are in the [benchmark report](../../benchmarks/2026-11-16-async-process-runtime-phase3/README.md).
The user approved Phase 3 manual acceptance on 2026-11-17, authorizing Phase 4.
The results and hashes below describe that historical Phase 3 checkpoint.

## Automated results

All commands used the Phase 1 pinned Nixpkgs/toolchain with `shellHook` unset.

- [All-target/all-feature compilation](check.txt): `cargo check --workspace --all-targets --all-features`, passed without warnings.
- [41 library tests and four integration tests](tests.txt): `cargo test --workspace --all-features --lib --tests`, passed without warnings.
- [Six example drivers](drivers.txt): `make bandwidth broadcast multidc_pingpong steps_count timers send_other`, passed.
- [Formatting and source review](source-review.txt): 28 touched Rust files pass rustfmt; existing comments are preserved and no Rust comments were added.
- The original step-count configuration retains 100 activations and 91 passes.
- Both sequential partial-step/sub-budget integrations retain 181,784 passes.
- [Source hashes](source-sha256.txt) match the source used for the final benchmark.
- Runtime/context/waits contain no unsafe code, worker transport, or `Rc<RefCell<_>>`.
- Release settings and the benchmark driver match the saved originals byte-for-byte.

The four added redesign regressions verify:

1. Multiple processes each emit more than two effects, buffer seven messages
   through sleep, consume all payloads with correct sender identity, preserve
   public timers, and flush final acknowledgments at the correct logical time.
2. Three pools with different internal/cross-pool delays preserve forward and
   reverse arrival/reply times through dense PID mapping and the flat matrix.
3. Dropping an unpolled receive/event future does not unregister another
   pending receive.
4. Cloned contexts keep PID, time, and seed metadata alive after simulation drop.

Existing tests also cover custom nested-waker notification, receive/sleep
composition and cancellation, stale wake liveness, retained readiness, input
buffering, termination, constructor barriers, seeds, and partial-run identity.

## Ownership and wait contracts for review

`ProcessContext` owns two standard local counted handles: process state and
executor state. Only context/slot cloning updates those counts; receive, event,
and sleep futures borrow their state and waker. There is no custom raw-pointer
owner or manual future erasure in the final implementation. No mutex or async
runtime dependency was added.

Wait futures now have a lifetime tied to the context borrow. They can coexist
through immutable borrows, including one receive with independent sleeps, but
cannot outlive the context. The consuming `Process::run(self, ctx)` future still
owns the context and process state, so locals and internal borrows survive awaits
inside the same pinned process future.

Receive futures are `!Unpin`. A registration uses the receive object's pinned
address with the wait kind in its low bit. Non-zero aligned object addresses
cannot collide with the empty/terminated markers. Dropping a pending future
unregisters only its own address; completing it clears the registration. A
replacement may reuse an address after the old future is dropped because no
receive ID is left in the scheduler. Sleep tokens instead use checked monotonic
generations and are validated before advancing simulated time.

The shared executor waker supports self-wakes during the current process poll;
it does not introduce independent tasks or host-runtime integration. A distinct
custom waker installed by a combinator is retained and notified before polling
its ready child. Readiness remains stored independently of wake coalescing.
Process contexts and effects belong to their owning simulated activation.

The sequential runner directly buffers only network-ready arrivals and public
timers in local process state. Waiting only on sleep does not activate for those
arrivals; a later wake reads them without moving logical time backward. Public
timers ignored by `recv` remain available to `next_event`. Internal sleep wakes
remain private. Future destruction and final-effect flushing stay on the owner
thread, and completed processes cannot be reactivated.

The topology representation now uses dense PID indexing and a flat pool matrix.
The builder already assigns dense IDs; invalid/missing entries retain a checked
failure path. Distribution sampling still calls the original implementation for
every message; prepared-sampler caching was tested and reverted.

## Remaining checkpoints

This is a Phase 3 checkpoint, not the completed migration. Parallel workers
construct futures locally and transport outcomes, but full wait-aware parallel
coordination, reservation/drain accounting, and zero-latency causality remain
Phase 4. The MPI doctest and public documentation migration remain Phase 5.
Unfiltered `cargo test --workspace --all-features` and `make test` are not claimed
as passing here.

- [x] Review benchmark conditions and raw baseline/candidate output.
- [x] Review production async path and the approved ownership/lifetime redesign.
- [x] Confirm manual verification before proceeding to Phase 4.

# Final migration verification

Implementation and automated verification are complete. The final five-run
median is **35,518,983.65 passes/sec**, above the revised **35,000,000** target.
All runs report **18,180,488 passes**. Manual acceptance is still open; no VCS
writes or publication were performed.

## Changes completed

The README now describes the consuming async process API, explicit context
operations, deferred host KV configuration, receive/sleep workflows, timeout
composition, cancellation, activation counting, partial execution, and ownership.
The ping-pong processes now express their persistent state through direct
receive loops. Timer-driven bandwidth, broadcast, heavy-broadcast, and multi-timer
examples retain `next_event()` so timers remain responsive alongside messages.
The ring's production async receive loop and workload remain unchanged.

Markdown included by Rust documentation attributes supplies the public runtime
guide and current process/timer contracts without adding or rewriting Rust
comments. The single previously approved MPI doctest repair is retained.
Historical event descriptions in preserved comments are clarified by the new
async-body documentation; the old timer callback link resolves to the public
timer event through a Markdown reference definition.

`make check` checks every target and feature. `make test` retains all existing
drivers and now runs workspace/all-feature tests. CI invokes both using the
existing Rust image, without an absolute machine-specific speed assertion or
the expensive CSV-producing heavy-broadcast sweep.

The final throughput investigation retained two profile-guided inlining
attributes on existing network progression/latency routines. It changed no
network stages, sampler behavior, RNG draws, message representation, bandwidth
formula, KV operation, benchmark interval, or ring parameter. Temporary process
borrowing and empty-fault checks were reverted.

## Final automated results

All commands used the same pinned Nixpkgs environment as the baseline, with
`shellHook` unset. Tests and profilers were not run concurrently with throughput
trials.

- [All-target/all-feature compilation](final-check.txt): `make check`, passed.
- [All-feature tests](final-tests.txt): `cargo test --workspace --all-features`,
  passed: 49 library tests, four integrations, and three doctests. The existing
  matrix runs 20 runtime scenarios under each of one, two, and three workers.
- [Complete workload suite](final-make-test.txt): `make test`, passed all ten
  drivers and workspace tests. Existing partial-run and fault anchors hold on
  both schedulers without changing expected values.
- [Rust documentation](final-doc.txt): all-feature workspace documentation
  builds with broken intra-doc links denied.
- [README code](final-readme-check.txt): all nine Rust blocks compile using
  their shared message/process definitions and a runner fixture when needed.
- [Formatting/source review](final-source-review.txt): 30 touched Rust files
  pass rustfmt; original comments are preserved except for the explicitly
  approved MPI repair. Runtime/context/waits contain no unsafe code, worker
  transport, or `Rc<RefCell<_>>`. Release configuration and the ring driver
  match saved originals byte-for-byte.
- [Obsolete API search](obsolete-api-search.txt): no callback implementations
  or unintended worker transport/shared-state patterns in the checked sources.
- [Verified source hashes](source-sha256.txt) identify this final implementation.
- [Final benchmark and all retained samples](../../benchmarks/2026-11-17-async-process-runtime-final/README.md):
  complete five-run median 35,518,983.65, including both sub-target trials.

The final paired original-binary recheck measured 37,230,014.49 passes/sec.
The original recorded baseline remains 38,617,543.91. Earlier unsuccessful
complete samples and the separate sampling profile remain recorded. The
absolute 35-million requirement was not replaced with a relative threshold.

## Final manual checkpoint

- [ ] Read the README as a new user: messages, async process definition, configuration, execution, and results.
- [ ] Confirm docs explain buffering during sleep, cancelled timeouts, and activation steps.
- [ ] Review the source diff for unrelated changes, new Rust comments, and workload modifications.
- [ ] Review raw benchmark output and the documented limitations before accepting the migration.

Phase 4's manual review remains unrecorded as requested; implementation continued
on the user's instruction. Sequential runners remain thread-bound; worker-local
futures do not migrate. Execution is cooperative, inboxes are unbounded, and
host runtimes/I/O/external wakeups are unsupported. Equal-time cross-scheduler
trace identity and parallel throughput parity are not acceptance claims.

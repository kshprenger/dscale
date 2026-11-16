# Async runtime implementation progress

- [x] Phase 1 baseline and manual approval.
- [x] Phase 2 process API, explicit context, effects, and owned wait futures.
- [x] Phase 2 process slots and sequential input/wake scheduling.
- [x] Phase 2 compile-dependent examples, worker transport, and test migrations.
- [x] Phase 2 focused runtime and sequential regression verification.
- [x] Reduce shared `Rc<RefCell<_>>` state per user review; rerun Phase 2 verification.
- [x] Phase 2 manual verification (user approved after shared-state refactor).
- [x] Phase 3 profiling, complete five-run candidate samples, and sequential regression checks.
- [x] Record the initial failed owned-wait checkpoint and revert unsuccessful experiments.
- [x] Phase 3 automated ring performance gate: final median 35,296,307.02 passes/sec.
- [x] User authorizes runtime redesign and raises the target to 35,000,000 passes/sec.
- [x] Reach the revised five-run median target without changing the workload.
- [x] Verify 45 tests, all-target/all-feature compilation, six drivers, formatting, and source review.
- [x] Phase 3 manual review of performance evidence and production runtime design.
- [x] Phase 4 parallel scheduling integration and automated verification.
- [ ] Phase 4 manual verification.
- [x] Phase 5 documentation, CI, and automated final verification.
- [ ] Final manual acceptance.

Phase 4 todo:

- [x] Worker input/wake batches and panic-safe transport/shutdown.
- [x] Wait-aware coordinator input buffering, sleep cancellation, self-wakes, and termination.
- [x] Conservative frontier, zero-latency safety, and exact step reservations/drain status.
- [x] Shared sequential/parallel runtime regressions and existing workload checks.
- [x] Formatting, source review, and verification evidence.
- [ ] Manual checkpoint before Phase 5.

The user approved the specific MPI doctest migration and documentation edit on
2026-11-17. All Phase 4 automated checks now pass, including full all-feature
tests and `make test`. The user instructed continued implementation on
2026-11-17; manual verification is not recorded as confirmed.
See `thoughts/verification/2026-11-17-async-runtime-phase4/README.md`.

Phase 5 todo:

- [x] Review and simplify migrated examples without changing workloads.
- [x] Replace README workflows and document async waits, cancellation, steps, ownership, and limits.
- [x] Include Markdown API documentation while preserving existing Rust comments.
- [x] Add all-target/all-feature compilation and full-feature tests to CI.
- [x] Complete correctness, documentation, formatting, and obsolete-API checks.
- [x] Run and record the final isolated five-run 35-million throughput comparison.
- [x] Update evidence and pause for final manual acceptance.

Final median: **35,518,983.65 passes/sec**; all five runs report 18,180,488 passes.
Final automated checks pass with 49 library tests, four integrations, three
doctests, ten workload drivers, all-target/all-feature compilation, documentation,
nine README code blocks, and formatting/source review. Manual checkboxes remain
open. See `thoughts/verification/2026-11-17-async-runtime-phase5/README.md`.

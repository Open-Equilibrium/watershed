---
name: closeout
description: "Ordered PR closeout for Watershed changes: gate, KPI reviews, autoreview, clawpatch, PR, doc_sync, certification reuse, open search-space stop."
---

Obey AGENTS.md.

# Closeout

## Order

1. Run the repository gate (`TESTING.md`, `PERFORMANCE.md`, `.github/workflows/ci.yml`).
2. When the Goal requires a whole-project review, run the [KPI reviews](#kpi-reviews).
3. Rerun the gate on the PR-ready candidate.
4. Run one `autoreview` stage, then one `clawpatch` stage for runtime package changes (otherwise record Clawpatch as not applicable); reconcile confirmed findings.
5. Open the PR (`git` skill) once reviews are clean or complete as refuted (see [Certification reuse](#certification-reuse)) and the gate covers the final candidate.
6. Run `doc_sync` against the PR, fix valid findings and CI; rerun the gate after any file change.

Before merging a large runtime PR, run a fresh read-only session with no implementation mandate.

## KPI reviews

One worker per KPI, all on one frozen candidate:

1. Behavioral Correctness: functionality, completeness, stability, regressions, error handling, meaningful test coverage.
2. Security & Integrity: trust boundaries, authentication/authorization, validation, data integrity, secrets, unsafe reachable states.
3. Concurrency & Resources: async and lifecycle correctness, races, deadlocks, cleanup, leaks, I/O and material performance.
4. Architecture & Simplicity: maintainability, modularity, duplication, dead code, dependency hygiene, readability.
5. Contracts & UX: APIs, CLI and public contracts, documentation, developer/operator usability, UI/UX and accessibility.

## Certification reuse

A clean review certifies only its freeze; after a change it carries forward only when a same-tier reviewer examines the diff and the relevant reference and effect paths and shows that none of its reviewed invariants can be affected; if unsure, repeat the relevant full review. Never reuse stale certification to save usage. Each role loops on its findings until clean; finish only when every required certification and the gate cover the final freeze. An `autoreview` stage whose latest run on the unchanged freeze leaves only findings refuted with evidence completes the stage for certification and PR readiness; report it as refuted, never as clean. Failed runs, fixes pending recheck and `BLOCKED` never complete it.

A stale, interrupted or shut-down closeout subagent invalidates its role's gate result: ignore its partial state, cached findings and status, reconcile the files it changed, then rerun the role's complete workflow.

Closeout roles return only accepted/refuted findings, changed paths, validation results, commit IDs and remaining risks; the final report names each role and the exact command or subagent result proving its clean completion at its execution point.

## Open search-space stop

A review role is in an open search space when all hold: (1) its findings are semantically equivalent variants of one bug class (quoting, wrappers, encodings, bindings, delayed execution); (2) the design has no finite, testable criterion proving the whole class handled; (3) another review would enumerate examples instead of verifying an invariant or bounded grammar.

Then the role result is `BLOCKED`, never clean, even with a green gate. Run no further review, revalidation or variant search. Keep validated fixes, drop incomplete experiments from the current run and rerun the touched-area checks. Add or update one open decision naming the boundary, why completion is unbounded, fixed and unresolved examples, options with tradeoffs, a recommendation, the decision required and a finite acceptance criterion for resuming. Resume only after the maintainer's decision is recorded through the decision flow.

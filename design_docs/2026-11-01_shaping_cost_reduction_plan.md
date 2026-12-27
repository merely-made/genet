# Shaping cold-path and memory cost reduction

> **For agentic workers:** use superpowers:subagent-driven-development. Preserve the worktree and evidence. Steps use checkbox syntax.

**Status (2026-12-26):** a paragraph now has one shaped form for all its widths and colours, kept in Livery's own arrays; see [the section on it](#one-shaped-form-per-paragraph-2026-12-26). That settles the long-buffer question. The selected cost reductions and the borrowed validation of November are in main history; a tolerance for the whole-workload cold comparison is still open. Publication reconciliation is recorded in the [archived borrowed validation plan](archive_docs/2026-11-16/2026-11-02_borrowed_shaping_validation_plan.md#publication-reconciliation-2026-11-03). Earlier isolation restrictions below describe the historical stages.

**Goal:** remove the measured cold-layout regression and make retained layout memory understood and controllable while preserving resize reuse, changed-key edits, and parallel gains.

**Architecture:** retain whole inline groups, exact builder-input equality, owner-thread DOM/source projection, and synchronous optional caller-owned workers. Diagnose costs before altering ownership or cache representation. Optimize only experimentally confirmed waste.

**Tech stack:** existing Rust/Parley/Fontique/Rayon; no dependency upgrade or replacement engine.

**Spec:** user-approved follow-up: reconcile current main, profile allocation and owner-thread costs, remove confirmed waste, and rerun preserved controls. Original semantic contract: [retained and parallel shaping plan](archive_docs/2026-11-16/2026-11-01_retained_parallel_shaping_plan.md).

## Global constraints

- Reconciled local merge `7df296b6b9274cf3512cd267c0dd5ad5534f4c59`, previous shaping head `411f47b65a5`, upstream `0cceb7e2fbc`. No shared-main merge, push or consumer repins.
- Existing exact glyph/font/source/line/paint semantics and all font invalidation, atom geometry, generation/error and cache active-result guarantees remain binding.
- Rust floor 1.97.1; default/wasm serial; caller pool only; no unsafe Send/Sync, no DOM worker ownership, no paragraph splitting.
- Preserve old binaries, scripts, raw rows, locks and failures. Source-text budget is not a heap budget. Do not infer causes from peak RSS alone or sum nested timers.
- Shared `/home/markik/Code/testing/machine-heavy.lock`; build/test scope MemoryMax=3G, MemorySwapMax=0, CPUQuota=150%, nice10, one Cargo job and test thread. Matched two-worker performance controls CPUQuota=200%, same memory/swap limits for every mode. Host swap is not disabled.
- Freeze and record reconciled dependency closure before measurement. Narrow workspace-member lock reconciliation only; preserve original lock and explain graph changes, no broad source/version churn.
- Use Terra for diagnosis/implementation and substantive review; Luna for bounded mechanical checks. The final whole-phase review uses the most capable available model under the SDD review requirement. No concurrent implementation agents.

## Review focus

1. Full exact key equality and current source slots after deduplication or sharing.
2. Cache disabled/evicting/oversized groups and active result lifetime.
3. New or replaced fonts, atom size/topology, and K7/late geometry paths.
4. Parallel execution actually admitted, bounded scratch, panic/error publication and teardown.
5. Memory budgets versus allocated and live bytes; long-edit historical retention versus current active output.

## Tasks

### Task 1: reconcile dependency closure and diagnose costs

Files: existing measurement example and diagnostic instrumentation only where necessary; `components/genet-livery/src/text.rs`, `text/cache.rs`, `text/prepared.rs`, `text/parallel.rs`; preserved controls under testing/genet. Do not implement speculative optimizations.

- [x] Confirm source merge and lock provenance; narrowly reconcile the lock for the new workspace member. Complete offline metadata still lacks unrelated sources.
- [x] Measure owner preparation, key/hash/clone, cache, layout and publication work with bounded profiling and probes. The whole cold gap remains unattributed; cumulative allocation traffic is not live payload or a CPU attribution.
- [x] Run bounded long-edit cache-off/default/capacity controls and inspect live heap and RSS high-water behavior. Retained layout vectors were identified and bounded; current output, worker/font scratch, shared resources and the total process heap are not completely accounted for.
- [x] Reproduce targeted original and reconciled controls with pinned real font bytes and matching output, including one-sample sanity. Prior-source full-matrix evidence remains source-bound.
- [x] Write and review the diagnosis and implementation briefs with source, lock, binary, script and raw-evidence provenance. The controller accepted external hashed profiler artifacts rather than committing diagnostic instrumentation; no tracked production instrumentation was introduced.

### Task 2: reduce confirmed costs

Exact files/interfaces and tests were finalized from the reviewed diagnosis and subsequent measured briefs.

- [x] Implement and independently review the selected measured cuts, with behavioral or allocation-work regressions and targeted controls where applicable. Task 2C's initial RED was a missing-API compile failure; its behavioral tests were added after implementation. The controller accepted this historical chronology exception; later tests cannot reconstruct a pre-implementation behavioral RED.
- [x] Preserve exact semantics and configurable settings in the reviewed implementation; original controls and their remaining performance limits are retained.
- [x] Run the recorded covering default/parallel tests and format/diff checks and review each selected cut. Report measured key and layout costs separately; attribution of the entire cold gap and total active-output/process memory remains incomplete.

### Task 3: qualification and documentation

- [x] Reuse the preserved balanced controls, five warmups/30 measured samples for final headline cases, real font-byte identities, matched paint and actual pool-job observations. Compare original, reconciled pre-optimization and final where needed to attribute changes.
- [x] Qualify repeated resize reuse, one-key edits, bounded direct-vector history and lifecycle controls for the exercised modes and settings.
- [ ] Establish the whole-matrix cold outcome against original; no acceptance tolerance has been decided.
- [x] Run appropriate default/parallel package and consumer/wasm gates for changed source; reuse unchanged WPT evidence with explicit source limits or rerun affected cases. Update README, original receipt and this plan with exact evidence and remaining limitations.
- [x] Final whole-phase review, one cohesive documentation fix wave, scoped re-review, clean local checkpoint and preserved worktree. Source/API/test checkpoint accepted for local retention; the separate cold-outcome condition remains open.

**Done:** the accepted control matrix shows cold performance matches original and retains resize/pool gains; additional retained memory is measured and controlled. If a result remains unmet, keep it explicit and continue diagnosis rather than claim a universal improvement.


### Qualification disposition at selected source

Source `24f743517497bec0d44316ab0794572441f70177` passed full Livery default/parallel packages (802/808, eight ignored each), 101 `genet-documents` tests and Livery wasm no-default compile. Current-source WPT, browser/GPU and platform runtime remain UNTESTED; the earlier WPT results are bound to `30901973a284c265044d649c5d3ec95095e3d7c4`. Rust 1.97.1 and sanitizer are not freshly qualified. The original receipt records the build cap, the failed mixed-face validator and byte-for-byte revalidation, the continuation's one 677-microsecond throttle, and the separate source-specific measurements.

Three CPU 0,2 cold cohorts included two independent original processes. Final cached-serial article layout versus original A/B had paired medians `-4.346/-6.719`, `-8.495/+0.089`, and `-2.621/+0.355` ms; the original A/B article medians were `-2.987/+7.815/+2.696` ms. This empirical process control leaves the cold-original goal unresolved, not proven by a universal performance claim. Small cached-serial layout comparisons favored final in these samples, and raised-cap final cached-serial resize reused all 2,048 small keys. Default direct-vector history plateaued below 32 MiB; that is not a heap or RSS bound. Task 2J also remains materially slower than 2I for atomic layout in its CPU 0 samples. Full ranges, signs, order strata, current gates, precise mode/cap distinctions and artifact hashes are in the [receipt](../../../testing/genet/design_docs/archive_docs/receipts/2026-11-01_retained_parallel_shaping_plan_receipts.md) and preserved Task 3 report. Whole-phase review and the single documentation fix wave passed scoped re-review. The checkpoint is retained locally; the cold-goal disposition remains open pending the user's acceptance criterion.

The non-headline default cold controls also remain relevant: final cached-serial minus original paired layout medians were +0.754 ms for mixed-256 (27/30 positive; both order medians positive) and +0.793 ms for single-long (23/30 positive). Each is one cohort without an original twin; neither establishes a general or causal regression. Small-2048 pool-minus-serial layout medians favored pooling in all three headline cohorts, while frame medians were +2.004/-1.082/-11.152 ms and cycle medians +8.009/+2.527/-10.861 ms. A consistent small end-to-end pool gain is not established. The cold goal remains open pending the user's acceptance criterion.

## Remaining follow-up, 2026-11-16

- [ ] Resolve the whole-workload cold-equivalence goal against the original controls with an agreed acceptance tolerance and source-bound evidence.
- [x] Long-buffer ownership: no longer needed since 2026-12-26. A width doesn't copy the shaped form any more, and tabs and justification never write into it.

Current-source WPT, browser/GPU and platform runtime, sanitizer and fresh MSRV were not qualified by the shaping publication pass; consumer repins were excluded. The historical external receipt and publication report are unavailable in this local checkout; their existing paths are retained. The historical receipt remains in Git at `0856bc77b18^`.

## One shaped form per paragraph, 2026-12-26

Until now each width laid out its own copy of Parley's `Layout`, and the cache key held whatever
Parley's builder was given: colours, wrapping, line heights, tab sizes, the sizes of inline-blocks.
With Livery's own line breaker (see the
[line breaking plan](2026-10-02_livery_line_breaking_plan.md)) none of that reaches Parley.

- **What is kept.** `ShapeWorker::shape` builds, shapes and calls `break_all_lines(None)` once, then
  reads runs, clusters and glyphs into three flat arrays (`ShapedText`, `src/text/shaped.rs`). Parley's
  `Layout` doesn't outlive that call. The arrays are shared behind an `Arc` and never written to.
- **What the key holds** (`ShapeInput`, `ShapeStyle`): the text, and for each stretch of it the font
  with its features and variations, kerning, letter- and word-spacing and orientation; the places where
  inline boxes cut the text; the base level and which baseline the line uses. An alignment, a width or a
  colour can't cause a second shaping, because the key has no place for them.
- **What a layout does.** Break opportunities, bidirectional order, breaking, alignment and placement
  read the arrays. ICU's marks for a text (grapheme clusters, and break opportunities for each pair of
  `line-break` and `word-break`) stay with the shaped form, one byte per byte of text. The gauges don't
  count them.
- **Batches.** All paragraphs of a page are collected first and shaped in one batch, so a pool sees
  them together. 2,048 different paragraphs are one batch with 2,048 misses, and measuring them for
  min-content, max-content and the final width adds none
  (`the_benchmark_fixtures_shape_every_paragraph_once_in_one_batch`).

`examples/measure_text_shaping.rs` on the M4 iMac, release, serial, Arial, whole frames in milliseconds.
Median of three rounds of medians; main is `590e56822c6`:

| Fixture | Change | main | now |
| --- | --- | ---: | ---: |
| 2,048 short paragraphs | first frame | 61.81 | 52.28 |
| 256 article paragraphs | first frame | 9.14 | 8.97 |
| 256 paragraphs of mixed scripts | first frame | 9.21 | 9.36 |
| one paragraph of 129 KB | first frame | 19.38 | 22.02 |
| 256 paragraphs with inline boxes | first frame | 24.36 | 15.90 |
| 2,048 short paragraphs, 4,096 kept | new width | 56.87 | 49.65 |
| 256 article paragraphs | new width | 7.03 | 5.82 |
| one paragraph of 129 KB | new width | 10.10 | 8.72 |
| 256 paragraphs with inline boxes | new width | 25.34 | 14.88 |
| 256 article paragraphs | one letter | 5.87 | 4.67 |
| one paragraph of 129 KB | one letter | 22.60 | 24.69 |

Only the shaping of one very long paragraph is slower, by 2.6 ms. In a profile about one of them went into
reading the arrays out of Parley; the rest isn't explained yet.

With 4,096 paragraphs kept, 2,048 short ones take nearly as long at a new width as on the first frame:
in such a page shaping is a small part of the frame. The default of 512 stays.

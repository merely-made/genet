# Drafts beside the standards work

None of this compiles as it is, and none of it belongs on `main`. What each file is for stands in
`design_docs/2026-12-26_standards_conformance_handoff.md` on `main`.

- `display.rs.draft`: `display` as an outside and an inside type, with its parser.
- `iflex.txt`: 40 pages with `inline-flex` and baselines, with Chromium's numbers in `iflex.txt.chromium.json`.
- `cascade/`: matched rules by reference and one sorted run, for phase 3 of the cascade plan.
- `generated-boxes.patch`: real boxes for `::before` and `::after`; seven of its eleven files have moved on.
- `taffy-safe-towards-end.patch`: a safe alignment that falls back to the end, for a later `genet-taffy`.
- `reviews/`: two code reviews of block layout and tables. Check each claim before changing code.

# Style fixes from the README captures

**Status (2026-12-01):** C1, S1 and S3 landed. C2 and S2 open.

Two defects showed up on real pages while taking README captures with Ortet
and Turnstone. Both are in Livery's handling of ordinary author CSS.

## Phases and done-conditions

- **C1, legacy `clip` on absolutely positioned boxes.** Done when Livery
  accepts `auto` and `rect()` with four comma- or space-separated
  `<length> | auto` edges and serializes `rect()` with commas; the paint list
  scopes an absolute or fixed box in a rectangle clip measured from the box's
  top-left border corner; boxes with any other `position` ignore the property;
  and an Ortet capture of `https://merelyllc.com/` shows no skip link.
  Landed 2026-12-01.
- **S1, statement at-rules do not end the sheet.** Done when a sheet that
  opens with `@charset "UTF-8";` keeps every rule after it, a later block-less
  at-rule is skipped with an "unsupported at-rule" diagnostic, and an Ortet
  capture of a page whose sheet opens with `@charset` is styled.
  Landed 2026-12-01.
- **S3, `@import` after `@charset`.** Done when a sheet that reads
  `@charset "UTF-8"; @import url("x.css");` has the import scanned as a
  leading import, not reported out of order. Landed 2026-12-01.
- **C2, the rest of `clip`.** Open. Hit testing and the accessibility
  projection do not consult `clip`. A descendant painted from another stacking
  step is not clipped. `css/css-masking/clip` has not been run through
  `genet-wpt`.
- **S2, statement at-rules inside groups.** Open. `parse_media_style_rules`
  and `parse_container_style_rules` still stop at a block-less statement.
  `@layer` and `@namespace` statements are skipped, not implemented.

## Findings

- 2026-12-01: merelyllc.com hides its skip link with the "visually hidden"
  idiom: `position: fixed; width: 1px; height: 1px; overflow: hidden;
  clip: rect(0, 0, 0, 0)`. `components/livery/properties.toml` carried `clip`
  under `[[unimplemented]]`, so the declaration was dropped and the box
  painted: a dark "Sk" rectangle at the top left of the page, covering the
  logo in a narrow Turnstone tile. Commit `29fba74c3fa` (2026-08-08) painted
  legacy clip from Stylo's computed value; that path left with Stylo.
- 2026-12-01: `clip-path` pushes a clip around a box and its descendants in
  `emit_node` and `emit_positioned_pseudo` (`components/genet-livery/src/paint.rs`).
  Both now call `paint/legacy_clip.rs::own_clip`, which prefers `clip-path`
  and falls back to `clip`. An absolute box with `z-index: auto` is not a
  stacking context and paints through `emit_normal_node` from
  `emit_stacking_items`, which had no clip step; it now wraps that call in
  `positioned_clip`. `clip` creates no stacking context.
- 2026-12-01: iana.org rendered unstyled. Its sheet opens with
  `@charset "UTF-8";`. `find_open_brace` in `components/livery/src/stylesheet.rs`
  returns `None` at a top-level `;`, and `parse_rule_list` answered that with
  "expected a rule block" and a `break`, dropping every later rule. Three
  local pages isolated it: the same three rules applied with no first
  statement and with a leading `@import`, and none applied behind `@charset`.
  `parse_rule_list` now skips a block-less at-rule at its semicolon.
  `@charset` is an encoding declaration, so it leaves no diagnostic.
- 2026-12-01: `scan_leading_imports` in
  `components/genet-document-resources/lib.rs` stopped at anything that was
  not `@import`, so an import behind `@charset` was left in the sheet text,
  reported as `ImportRuleOutOfOrder` and never fetched. It now steps past
  one leading `@charset` statement. Found by reading, after S1; no live page
  was seen failing on it.
- 2026-12-01: `generated_property_names_round_trip` in
  `components/livery/tests/catalog_contract.rs` fails before and after this
  work. It requires every source URL to start with `https://www.w3.org/`, and
  the `backdrop-filter` source added on 2026-11-16 cites
  `https://drafts.csswg.org/filter-effects-2/`. Not changed here.
- 2026-12-01: with S1 in, iana.org takes its sheet but its navigation stacks
  in a column, its breadcrumb paints over itself and its header logo is
  missing. Separate layout defects, not investigated.
- 2026-12-01: `components/livery/PROPERTY_SPACE.md` still lists `clip` as
  unimplemented. It is generated from the archived Stylo database and was not
  edited.

## Progress

- 2026-12-01: C1 landed: `livery/src/values/property/clip.rs`,
  `livery/tests/clip.rs`, `genet-livery/src/paint/legacy_clip.rs`,
  `genet-livery/tests/legacy_clip.rs`.
- 2026-12-01: S1 landed: `livery/src/stylesheet.rs`,
  `livery/tests/stylesheet.rs`.
- 2026-12-01: S3 landed: `genet-document-resources/lib.rs`, with the test
  `charset_ahead_of_an_import_keeps_the_import_leading`.
- Receipts: `archive_docs/receipts/2026-12-01_capture_style_fixes_plan_receipts.md`
  (the directory is ignored by git; the file is on the machine that ran them).

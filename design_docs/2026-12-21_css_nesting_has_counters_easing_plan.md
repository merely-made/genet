# CSS nesting, `:has()`, counter styles and stepped easing

**Status (2026-12-21): complete.** Four gaps that the standards review
graded ADOPT, asked for together by Mark on 2026-12-21.

## Outcome

Pages can nest style rules, select an element by what it contains, number lists in any predefined or
author-defined counter style, and step an animation. Each feature is one part of an existing model:
rules are a tree, a relational selector is an ordinary selector anchored at another element, a
predefined counter style is CSS text that the author-rule parser reads, and a step is one case of the
timing function.

## Design

### Nesting

- `css_source/blocks.rs` in Livery splits a block into declaration runs, statements and rules. Sheet
  scope and nested scope share it.
- `Stylesheet` holds a tree of `CssRule`. `reindex` flattens it to `StyleRule`s in source order, each
  carrying an `Arc<[RuleCondition]>` of the media and container conditions around it. Cascade,
  invalidation and the selector index read only the flat list.
- A nested selector keeps its authored text and binds `&` to the parent selector list. Changing a
  parent's selector rebinds its children.
- `&` shares its parent list by reference. Analysis visits each shared list once, and matching
  remembers a shared list's answer per element, so repeating `&` at every level stays cheap.
- Rules are addressed by path. `CSSGroupingRule` insertion and deletion, `selectorText`, `style` and
  `CSSNestedDeclarations` all use the same path in the script bridge.

### `:has()`

- Cadency parses the argument as relative selectors anchored at the element being tested.
- Each relational selector yields a `RelationalDependency`: the static part of its anchor compound and
  the selector it searches for. An attribute, state or text change is tested against what those
  selectors read. A structure change counts for all of them. The restyle
  then walks the ancestors of the change, and earlier siblings only when a selector leads to
  siblings, and marks the elements whose static part can be an anchor.

### Counter styles and lists

- `counter_style/predefined.css` holds the CSS Counter Styles 3 predefined styles as `@counter-style`
  rules. The registry layers user-agent then author rules over it, resolves `extends` and `fallback`,
  and sends cycles to `decimal`.
- One resolver walks the flat tree and handles author counters and the implicit `list-item` counter.
  `ol start`, `ol reversed`, `li value` and `type` are presentational hints that set the ordinary
  counter and list properties.
- `reversed()` counters need their total before the first item. The resolver measures in one walk and
  resolves in a second, and skips the first walk when no such counter exists.
- The style plane stores marker text. Inside markers join the inline content. Outside markers are
  painted beside the principal box on its first baseline. An item with no other in-flow content gets
  one line for its marker, and otherwise the marker takes no part in layout.

### Stepped easing

- `TimingFunction::Steps(count, position)` covers `steps()`, `step-start` and `step-end`.
- Easing applies between each pair of keyframes, and a keyframe's own `animation-timing-function`
  governs the interval that starts there.

## Phases

1. Selector engine, rule tree and invalidation. Done when Cadency, Livery and genet-livery tests pass
   and the nesting and selectors WPT directories have no regressed file.
2. Script access to nested rules. Done when rules can be read, inserted, deleted and edited by path
   with the CSSOM error types.
3. Counter styles, list items and markers. Done when the counter-styles and lists directories have no
   regressed file and a changed item renumbers the ones after it.
4. Stepped easing. Done when `steps()` parses, serializes and samples per keyframe interval.
5. Land. Done when package tests, clippy, the line ceiling and convergence pass, an independent review
   has been answered, and the before and after WPT results are in the receipt.

## Limits

- `@font-face`, `@keyframes` and `@counter-style` are accepted only at the top level of a sheet, as
  before for the first two. `@supports` and `@layer` are still unsupported.
- `list-style-image` is not implemented. The shorthand accepts an image and uses the type.
- `::marker` cannot be styled or given `content`.
- Outside markers are not painted in vertical writing modes, and add no overflow or hit area.
- An item whose only content is a block without text gets no line for its marker.
- `:has()` results are not cached between elements, so a sibling search over a long flat list is
  quadratic. An anchor with no id, class, type, attribute, `:root` or plain `:is()` part restyles
  every ancestor of a structure change.
- `CSSCounterStyleRule` descriptors are read-only.
- `animation-iteration-count` and transition easing are not implemented, and one keyframe animation
  runs per document, so a looping sprite animation still plays once.

## Findings

- `fde0139c084` removed source comments and with them the `/* IS_WINDOW */` placeholder that
  `timing.rs` replaced at start-up. No page script ran on `main` until `318802b657f` restored it.
- Livery listed outside markers as the default position and never painted them.
- Easing was applied to the whole animation instead of each keyframe interval.
- Retained restyles were turned off for any document with counters. They now stay on unless counter
  or marker text changed on an element outside the restyled set.

- The same commit removed the comment that `css_declarations.rs` used to find the end of a section of
  `bootstrap.js`. The test now looks for the function that follows.
- `@media all` with no feature was rejected as an empty query, and its block was dropped.
- An empty zero-height block claimed a baseline at its own edge, which moved the first baseline of the
  block around it. It now contributes none.
- Counter inheritance was changed to skip a previous sibling's counter when the parent had one of the
  same name. That is a rule the CSS Lists draft took back on 2026-03-06, and it lost WPT
  `counters-scope-001` to `-004`. Changed back on 2026-12-23: an element inherits from its previous
  sibling, or from its parent when it has none, which is what `counters-001` expects too.

## Independent review

A separate reviewer read the change before landing. Fixed from it: exponential analysis and matching
of repeated `&`, alphabetic styles at zero, empty items collapsing, `:has()` missing a class change
that differs only in case, a stray semicolon in a top-level `@media`, Chinese styles past 9999, a
second position keyword in `list-style`, coarse anchors for `:is()` and `:root`, and a counter walk on
updates with nothing to restyle.

Kept against it, because WPT says otherwise: `reversed()` starts from the last non-zero increment
(`li-value-reversed-006`), and `counter(name, none)` is invalid (`parsing/content-invalid`). Kept as
specified: `&:hover` under `:host` does not match, since the host is featureless.

## Progress

- 2026-12-21: phases 1 to 4 implemented in a worktree on `fde0139c084`. Results are in the
  local [receipt](../../../testing/genet/design_docs/archive_docs/receipts/2026-12-21_css_nesting_has_counters_easing_plan_receipts.md).
- 2026-12-22: landed. WPT screenshot tests passed went from 14 to 194 of 210 in css-counter-styles, 58
  to 99 of 140 in css-lists, 153 to 166 of 228 in selectors and 4 to 10 of 12 in css-nesting. Script
  subtests rose in every directory run and no file lost any.

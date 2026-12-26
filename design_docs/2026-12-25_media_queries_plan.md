# Media and container queries, in style sheets and for scripts

**Status (2026-12-25).** Phases 1 and 2 built. Phase 3 is open.

Livery understood `min-width: 40em` and a handful of features joined by `and`. Anything else, such
as `(width > 40em)`, `not (color)` or `(400px <= width <= 700px)`, was read as a malformed query
that never matches, so the page lost those rules. Scripts got a `MediaList` that could only be read
and a `matchMedia` whose lists were plain objects. This plan covers
[Media Queries 4](https://drafts.csswg.org/mediaqueries-4/), the size queries of
[CSS Conditional 5](https://drafts.csswg.org/css-conditional-5/#container-queries), and what
[CSSOM](https://drafts.csswg.org/cssom/#the-medialist-interface) and
[CSSOM View](https://drafts.csswg.org/cssom-view/#extensions-to-the-window-interface) give to
scripts.

## Design

**One grammar.** `livery/src/conditions.rs` reads `not`, `and`, `or`, parentheses and features for
any `Subject`, which names the features it has. The window (`media.rs`) and a container
(`stylesheet/container.rs`) are the two subjects. A new feature is one entry in a subject's list.

**Three answers.** A condition holds, doesn't hold or isn't known. An unknown feature stays unknown
through `not`, and a query that ends unknown doesn't match. This keeps `not (new-feature)` from
matching by accident.

**A media query list never fails to parse.** A malformed query becomes `not all` and leaves its
neighbours alone. An empty list matches everything.

**Conditions live beside the sheet, not in its text.** An imported sheet used to have its text
wrapped in `@media`. Its rules then sat one level too deep for `cssRules`, and its own `@import` and
`@namespace` rules were no longer at the top. Each author sheet now has one condition of its own.
`StyleSet` chains the conditions of the sheets around it (`genet-livery/src/style/sheet_media.rs`)
and Livery tests them all before any rule.

**One condition, two views.** `sheet.cssRules[0].media` and `sheet.cssRules[0].styleSheet.media`
change the same condition.

**A `MediaList` holds nothing.** It reads the condition's text each time and writes a whole new one,
so it can't disagree with the sheet.

**`matchMedia` lists are event targets** (`script-runtime-api/media_query_list.js`). The runtime
keeps a list alive only while it has a listener, and reports changes in the order in which the lists
were made.

**The screen** comes from the host with the window's own size (`WindowMetrics`). Without a host that
says so, it is as large as the window.

## Phases

### Phase 1: the grammar and the features

**Done when:** every feature of Media Queries 4 that Genet can answer works in all forms (plain,
`min-`/`max-`, one or two comparisons), and so do `width`, `height`, `inline-size`, `block-size`,
`aspect-ratio` and `orientation` of a container.

### Phase 2: scripts

**Done when:** a script can read and change the media of a sheet, an import and an `@media` rule,
list a container rule's conditions, and follow a `MediaQueryList`.

### Phase 3: what the host knows

**Done when:** `prefers-contrast`, `forced-colors`, `prefers-reduced-data` and the pointer features
follow the system or the app's settings instead of fixed answers, and Turnstone passes the screen's
size and its scale.

## Open

- `style()` and `scroll-state()` container queries stay unknown.
- `<source media>` in `picture` and the `media` of `meta name=theme-color` aren't read.
- `layer()` and `supports()` on `@import` are still refused with a diagnostic. They belong to the
  [single cascade plan](2026-12-24_single_cascade_plan.md).
- `@import url("a.css" cross-origin(anonymous))` keeps its rule, with `integrity()` and
  `referrer-policy()` in the order CSS gives, but the sheet isn't loaded. The options change how a
  sheet is asked for and which answers count, and Genet's fetcher takes only an address and a
  kind. Loading it as if they weren't there would skip a check that the author asked for. Images
  and fonts with such options still load without them.
- `SupportsCondition` has a small reader of its own with the same grammar.

## Progress

- 2026-12-25: Phases 1 and 2
  ([receipts](../../../testing/genet/design_docs/archive_docs/receipts/2026-12-25_media_queries_plan_receipts.md)).

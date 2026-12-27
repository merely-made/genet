# Genet Livery

`genet-livery` is Genet's integration path for the clean-room Livery CSS
engine. It adapts any `LayoutDom` to `cadency`'s `Element` trait, resolves a
concrete Livery style plane, lays the bounded Cambium lane out, and emits box
backgrounds, physical borders, and shared inline text runs through the neutral
`PaintList` API without importing Stylo. Text shaping uses the
MIT/Apache Parley crate directly; the MPL `netrender_text` adapter is not part
of this path.

Fullweb documents run on this path as well; the `genet-layout` and Stylo route
was deleted on 2026-08-21.

Retained motion frames can reuse laid-out boxes and shaped text when only
2D transforms and numeric z-index change on already transformed absolute or
fixed boxes. Paint and hit testing read the updated styles. This admission
requires style-only mutation batches and stable geometry, generated content,
resources and viewport; context establishment changes and active animations
keep the normal layout path. It does not cache raster output or bypass CSS
clipping and stacking order.

Incremental restyle batches share immutable HTML hints and shadow-scope facts,
and enumerate each relevant sibling group once for root ordinals and selector
identity storage. Root coalescing uses ancestor membership rather than comparing
every pair of hints. Existing conservative invalidation rules and per-element
cascades are unchanged. The [counted-work regression](tests/invalidation_work.rs)
checks sibling-batch scaling alongside full-cascade equivalence, mixed mutations,
scoped styles, and HTML hints; it makes no browser timing claim.

The retained `LiveryDocument` owns the font database, stable font resources, the
shaped paragraphs and a cached paint frame. Consecutive text and inline
elements form one paragraph. Parley shapes it; Livery breaks it into lines,
orders, aligns and places them, and gives every inline element one box per line.
`genet-documents` can register this path as the opt-in `genet.livery` static
session rung. Buckram lays out blocks, line boxes, floats, tables and grids, and
uses Taffy for flex containers. Box shadows lower into the neutral shadow
primitive before backgrounds.

## Text: one shaped form per paragraph

A paragraph is shaped once. The cache key holds what changes shaping: the text,
the font with its features and variations, kerning, letter- and word-spacing,
orientation, the base direction and where the text is cut. Widths, wrapping,
colours, line heights and the sizes of inline-blocks are not in it, so min-content,
max-content and final layouts, a resized window and a new colour all use the
same shaped form (`src/text/shape_input.rs`, `cache.rs`).

`LiveryDocument::set_text_shaping_options` takes `TextShapingOptions`: how much
to keep (by default 512 paragraphs, 4 MiB of text, 32 MiB of runs, clusters and
glyphs) and when to shape on several threads. A limit of zero keeps nothing. A
page with more paragraphs than the limit shapes the rest again at the next
change, so a host with long documents should raise it. The gauges count the
arrays of the shaped paragraphs, not keys, fonts or allocator overhead.
`text_system().shaping_stats()` reports builds, hits, misses, pool work and what
is kept; timings are off by default (`record_timings`).

Shaping is serial by default. On native targets the feature `parallel-text` and
a pool given with `set_text_shaping_pool` shape the paragraphs of one layout
together; the global pool is never used by itself. It starts at eight missing
paragraphs and 16 KiB of text, both configurable. One paragraph is one job.

Measurements and what is still open are in the
[shaping cost plan](../../design_docs/2026-11-01_shaping_cost_reduction_plan.md).

## Explicit host generic resources

A browser does not lend Parley its installed system fonts. Registering a face
under a named family called `sans-serif` does not bind the CSS generic.
`TextSystem::register_generic_font_bytes(bytes, generic)` explicitly binds the
host-selected face to `sans-serif`, `serif`, `monospace` or `system-ui`. It
returns the registered-family count or `GenericFontError::InvalidGeneric` /
`InvalidFont`; refusal preserves the existing generic mapping. Authored family
requests, weights, sizes and the cascade remain authoritative. This operation
does not install a global or system fallback.

`LiveryDocument::replace_generic_font_resources` retains the complete host
ledger and validates a replacement batch before admission. A bad late entry
cannot replace earlier bindings. Ordinary font-resource and stylesheet-driven
text-context rebuilds reapply the admitted ledger; removing a binding rebuilds
from the remaining resources. The glyph IDs and exact selected face bytes still
travel together in the normal paint font side-table.

Production hosts choose covering, licensed faces appropriate to each requested
role. A face mapped to `monospace` must be selected and qualified for fixed-width
use; assigning any available UI face to that generic proves resource delivery,
not monospace fidelity. The same applies to serif and locale/script coverage.
Mere's shared recovery delivery fixture intentionally assigns its checked-in
Roboto face to all four roles. That choice is confined to that fixture and is
not the production face-selection policy.

The no-system-font control
`text::tests::explicit_generic_font_shapes_without_system_and_invalid_replace_preserves_face`
checks actual shaping and selected bytes. The retained document control
`document::tests::generic_font_ledger_survives_rebuild_and_invalid_batch_is_atomic`
checks paint output after resource/viewport reconstruction. These are CPU font
proofs; host presentation and full composed pixels have separate receipts.

## Retained layout and paint

Each paragraph is one leaf of Buckram's tree, and its inline-blocks are children
of that leaf: the line asks for their size, places them, and takes its height
from them. The same lines give the paint geometry and the height of the parent
block. Padding and borders of inline elements take room along the line, never
across it, and are sliced where the element wraps. The visual order of a line is
kept as one paint stream, bidi runs included, while the decorations of its
elements paint first. The painter borrows the layout's text and never changes it
(`src/text/painting.rs`): each command is emitted once, with the element that owns it,
and an element's generated text is a group of its own before or after its children.

Layout keeps fractions of a pixel for what stands in a line and rounds other boxes.
The painter puts both edges of every box, and the baseline of every line of text, on
whole device pixels (`src/paint/pixels.rs`), so a host must give the scale of its
window as `Device.resolution`. Without it boxes land on whole CSS pixels. Along the
line letters keep their exact place, as in browsers, and so do vector images that a
host supplies. Hit testing and column rules use the places before rounding.

Block containers with non-visible overflow emit
axis-aware padding-box clips around their descendants; nested clips balance and
intersect through the neutral paint-list stack. Within each numeric or document
stacking context, positioned block and inline-level elements with numeric
`z-index` paint in stable negative, normal-flow, then nonnegative order while
each reordered subtree stays atomic. Numeric stacking roots flatten through
intervening ancestors into their nearest context, replaying any ancestor
overflow clips around the extracted subtree. Shaped inline commands retain
their ownership so positioned spans and atomic inline-blocks reorder without
losing shared line geometry or bidi visual order. Opacity values below one
establish an atomic level-zero context and wrap the whole subtree in a neutral
compositing layer. Non-`none` transforms on block and inline-block boxes also
establish an atomic level-zero context and emit a neutral coordinate-space
scope around the subtree. The first transform grammar supports 2D translate,
scale, and rotate functions composed around the default center origin; ordinary
inline spans remain non-transformable. The current property ratchet also
carries corner radii through neutral border commands and keeps hidden boxes in layout while suppressing their paint. The retained document
now supplies bounded viewport scrolling, pointer-events-aware hit testing,
retained link rectangles, fragment scrolling, and focus-state routing. A
host-driven opacity clock can invalidate and repaint intermediate frames through
the same retained session. Bounded `transition-property`/`transition-duration`
metadata also starts opacity, background-color, text-color, and border-top-color/
border-bottom-color
transitions from that clock; `transition: all` and explicit two- and
three-property lists interpolate those paint values together on the same clock.
Two-stop
linear-gradient backgrounds paint as an ordered neutral layer over the color
fill and share the rounded clip. Raster `data:` background URLs now lower into
the neutral image side-table and stretch to the element box. Nested scroll
containers route wheel deltas into their retained offsets, chain at their
boundaries to the viewport, and replay descendant paint through transforms.
Bounded `@keyframes` declarations animate opacity through the same retained
clock, with linear, ease, ease-in, ease-out, and ease-in-out timing functions.
Host-resolved local image bytes use the same neutral image side-table, with
bounded intrinsic tiling and position/repeat modes. Replaced `<img>` elements
now use intrinsic data/local dimensions, preserve their aspect ratio under a
bounded CSS width or height, and paint through the neutral image side-table.
The session consumes host-supplied image bytes, including remote URLs resolved
by `genet-documents`; fetch policy and caching remain outside the engine.
`genet.livery` therefore stays an explicit pin rather than the default static
route.

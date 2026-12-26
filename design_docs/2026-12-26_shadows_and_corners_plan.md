# Shadows and round corners

**Status (2026-12-26).** Phases 1 to 3 built. Phase 4 is open.

A box could have one shadow with plain lengths, and text had none. A corner had one radius, so
`border-radius: 30% 70% / 60% 40%` made the whole declaration invalid. A box with round corners
that hides what overflows cut its content off along a square. This plan covers the shadows of
[CSS Backgrounds 3](https://drafts.csswg.org/css-backgrounds-3/#box-shadow) and
[CSS Text Decoration 4](https://drafts.csswg.org/css-text-decor-4/#text-shadow-property), and the
[corners](https://drafts.csswg.org/css-backgrounds-3/#corners) of the former.

## Design

**One type for both kinds of shadow.** `Shadows<OF_BOX>` (`livery/src/values/property/shadows.rs`)
is a list. `BoxShadow` and `TextShadow` differ in what they accept: only a box has a spread and an
inset. What the author left out stays left out until the value is computed, so a script reads back
what a page says, with the name of its colour.

**The shadow of text is a picture, made once.** The renderer has no command for it, and its blur
layer blurs a texture as large as the window for every layer. So the text code draws the coverage
of a run into a small picture, blurs it there and keeps it (`text/shadows.rs`). The same letters
with the same blur share one picture. A sharp shadow is the letters again in another colour. A
shadow also belongs to the underlines of its text.

**Shadows take no colour from what casts them.** Text in a transparent colour isn't drawn, and its
shadow stays.

**The blurred shadow of a box is the renderer's, wherever it can be.** That one has the same circular
corner everywhere. A box that is round only at the top, or on one side, gets its shadow in two parts
with one kind of corner in each, and in four when all differ. The parts meet where the blur of no corner
can be seen. When there is no such place, or a corner isn't circular, the shadow is a small blurred
picture like that of text (`paint/shadows.rs`).

**Rows and cells cast shadows only while borders are separated.** Columns never do, and with
collapsed borders only the table does, as the standard says.

**The used corners are worked out in one place** (`paint/corners.rs`): percentages by width and
height, a corner with a side of zero is sharp, and all of them shrink together until they fit the
box. Borders, backgrounds, clips, outlines, pictures and the pointer take them from there.

**What a box clips, it clips along the curve of its padding edge.** That needs both axes to clip.
Pictures, canvases and frames are cut along the edge of their content.

**A pointer misses a corner that is cut off**, and meets what lies behind.

**Corners that aren't circular are sent as paths.** The renderer's clip knows one radius for each
corner.

**The inner edge of an outline follows the curve of its box**, and the outer one runs beside it.

## Phases

### Phase 1: shadows of boxes

**Done when:** lists with every kind of length are read, computed, interpolated and written again,
and drawn on boxes and the parts of tables.

### Phase 2: shadows of text

**Done when:** sharp and blurred ones are drawn behind text and its lines, over several lines and
for generated text, and a page of 2,000 shadowed lines paints again as fast as without them.

### Phase 3: corners

**Done when:** two radii are read and written in both the longhands and the shorthand, and
everything that a box draws or hides follows them.

### Phase 4: what is left

- Coloured emoji cast no blurred shadow, and a sharp one shows the emoji again.
- `::first-letter` and `::marker` can't have a `text-shadow` of their own.
- An inline box's shadow has to cover the text before it, which needs the painting order of
  inline boxes and text.
- The renderer's blur is too narrow by a factor of 1.41 (see Findings).
- A box without a size casts no shadow, though a spread gives it one. The newer rule for how a spread
  rounds small corners is missing. Both are the renderer's.
- The pieces of a box over several columns each cast a whole shadow.
- `corner-shape` and `border-image`.

**Done when:** the web tests of `css-backgrounds` and `css-text-decor` that need these pass.

## Findings

### 2026-12-26 the renderer's blur is too narrow

The blur of a box shadow in Netrender comes from Vello, which works with `erf(d / s)` where a Gaussian
blur with the deviation `s` is `erf(d / (s * sqrt(2)))`. Below a box with `box-shadow: 0 4px 18px 4px` the
shadow falls off as with a deviation of 6.4 pixels, not of 9. The pictures of text and of uneven corners have
the right one. Netrender could hand on the deviation times 1.41.

### 2026-12-26 screen readers lost what has no box

The page look gave the options of a closed drop-down no boxes, and the accessibility tree
publishes only what has a place on the page. An option has the place of its drop-down now. The
text of a `details` is read when it opens.

## Progress

- 2026-12-26: blurred shadows follow uneven corners.
- 2026-12-26: Phases 1 to 3
  ([receipts](../../../testing/genet/design_docs/archive_docs/receipts/2026-12-26_shadows_and_corners_plan_receipts.md)).

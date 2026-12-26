# Background layers and gradients

**Status (2026-12-25).** Phases 1 and 2 built. Phase 3 is open.

Genet drew one background per box: a colour, one picture, or a gradient of two colours from top to
bottom. A second layer, a radial or conic gradient, a stop with a place, or `background-clip: text`
made the whole declaration invalid, so pages lost their backgrounds. This plan covers
[CSS Backgrounds 4](https://drafts.csswg.org/css-backgrounds-4/) without borders and
[the images of CSS Images 4](https://drafts.csswg.org/css-images-4/).

## Design

**An image is a type of its own** (`livery/src/values/image.rs`): `none`, `url()`, a gradient or
`image-set()`. Backgrounds are its first user. `content`, `list-style-image`, `mask-image` and
`border-image-source` can take it as it is.

**Every `background-*` longhand is a list.** `background-image` says how many layers there are. The
others repeat or stop to fit (`CommaList::cycled`). `background-position` is a shorthand of
`background-position-x` and `-y`. The shorthand `background` is read and written layer by layer
(`property/backgrounds/layers.rs`).

**Livery works out what a gradient looks like, Genet draws it.** `Gradient::drawn` takes the size of
a tile and returns one of two things: a single colour, or a ramp of stops along a line, a ring or a
turn. Places without a number, hints, stops that go backwards, and the other colour spaces are all
settled there. Colours that mix in another space get extra stops between them, because the renderer
only mixes in sRGB.

**The renderer has one command for each kind of ramp.** Gradients that repeat within a tile use its
own repetition. A gradient tiled over a box is one command for each tile while there are few of
them, and a small picture that repeats once there are many. A turn is always sent as repeating: the
renderer measures angles from the right, so without that the part before the first angle would show
the last colour.

**The colour belongs to the last layer** and takes its `background-clip`. Neighbouring layers with
the same clip share it.

**Clips are shapes.** `border-box`, `padding-box` and `content-box` are rounded rectangles.
`text` and `border-area` are paths (`paint/backgrounds/shapes.rs`). `text` takes the outlines of the
letters and the lines of `text-decoration` from the text that is laid out already, so it also works
over several lines and for generated text.

**`image-set()` picks by the density of the screen**, which the style plane takes from the device.

## Phases

### Phase 1: values

**Done when:** every form of `background`, its longhands, all six gradient functions, colour
interpolation methods and `image-set()` are read, computed, interpolated and written again as the
standards say.

### Phase 2: painting

**Done when:** all of them are drawn on boxes, on table parts and on the canvas, with every clip,
origin, size and repetition.

### Phase 3: what is left

- Dashed, dotted and double borders count with their full width in `border-area`.
- `cross-fade()`, `element()` and `light-dark()` with two images.
- `x-start`, `y-end` and the other flow-relative words of `<position>` outside
  `background-position-x` and `-y`.
- `background-blend-mode`.
- `background-attachment: fixed` inside a transformed element, and `local` in a scroller.

**Done when:** the web tests of `css-backgrounds` and `css-images` that need these pass.

## Open

- An inline `::before` or `::after` has no box yet that could show a background.
- Letters drawn from a variable font use its default outlines, as ordinary text does
  ([font faces plan](2026-12-23_font_faces_plan.md), Phase 7).
- The other properties that take an image still have to use the type.

## Progress

- 2026-12-25: Phases 1 and 2
  ([receipts](../../../testing/genet/design_docs/archive_docs/receipts/2026-12-25_backgrounds_plan_receipts.md)).

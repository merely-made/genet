# CSS values

**Status (2026-12-24): under way.** Phases 1 to 4 are on `main`, with the font properties of
[Font faces](2026-12-23_font_faces_plan.md). Phases 5 to 9 are open. Drawing comes after them
([SVG](2026-12-23_svg_plan.md), D3).

## Outcome

Every value Livery knows goes through the same stages. It is read from tokens, with math functions
wherever the grammar allows a number, a length or another dimension. It is computed once, as the
standard defines it for that property. It moves smoothly between two values where the standard says so. It
is written back in the one form CSSOM asks for. A property or value Livery doesn't know is refused, so
`CSS.supports`, `element.style` and feature tests answer truthfully.

## Evidence

The WPT run of 2026-12-07 has 1,819 tests of parsing, serialization and computed values. They lost 1,079
points:

| Cause | Points |
|---|---|
| Invalid values are accepted | 260 |
| The property isn't known | 222 |
| Wrong computed text | 184 |
| A valid value is refused | 156 |
| Wrong canonical text | 54 |
| No `cssRules`, missing objects, unsupported pseudo-elements, others | 203 |

Genet also dropped a whole `transition` declaration when it named an easing, a delay or two durations, so
most real ones did nothing. WPT's interpolation tables (`css/support/interpolation-testcommon.js`, 345 files)
set all of these.

Reading the code found the reasons:

- Most values are split by hand and read with `parse::<f32>()`, in about 27 places. A math function works only
  where somebody added a call for it. `Length` takes none at all, so `border-width`, `tab-size`,
  `border-spacing`, `box-shadow` and `contain-intrinsic-size` refuse `calc()`.
- `em`, `rem`, `ch`, `lh` and container units survived into layout, which resolved `rem` against a fixed
  16px. Container units in `font-size` stopped the engine.
- Interpolation was written per property in several places, clamped progress to 0 and 1, and knew no colours
  outside sRGB.
- One transition ran at a time, compared against what was painted, and restarted on every DOM change.
- Text that Livery couldn't read stayed in `element.style`.

## Design

### The stages of a value

| Stage | Where |
|---|---|
| Reading from tokens | `livery/src/values/read.rs`, `numeric.rs`, `integer.rs`, `list.rs`, and each value's `read` |
| Specified text | the value's `Display` |
| Relative lengths to pixels | `ResolveViewport`, called through the generated `ComputedValues::resolve_relative_lengths_in_place` |
| The order of that, per element | `genet-livery/src/style/lengths.rs` |
| Moving between two values | `Interpolate`, implemented once per value type in `livery/src/values/` |
| Used values for scripts | `genet-livery/src/layout/used_values.rs`, written by `style/resolved_values.rs` |

`RelativeLengthEnvironment` holds what a relative length may ask for: the viewport, the two container axes,
the writing mode, the element's place among its siblings, its font and the root's font. A length that asks
for something unknown stays as it is and is noted, so a later pass can finish it once containers or fonts
have been measured. An inherited length belongs to the element that declared it: it is finished there and
copied down, so a parent's `2ch` keeps the parent's `ch` (`genet-livery/src/style/settle.rs`).

An element is computed in this order: font properties, `font-size`, `line-height`, then everything else. On
the root element `lh` and `rlh` use the initial font inside those two, and `rem` inside `line-height` is the
element's own size. `cqi` and `cqb` follow the writing mode of the element that uses them.

### Interpolation

```rust
pub trait Interpolate: Clone {
    fn between(&self, to: &Self, progress: f64) -> Option<Self>;
    fn interpolate(&self, to: &Self, progress: f64) -> Self;
}
```

`between` is `None` when the two values have no middle. `interpolate` then changes from one to the other
halfway. Progress may lie outside 0 and 1. Each type clamps its own result, because a padding can't be
negative and a margin can. Arithmetic is in `f64`, so 30% of the way from 0 to 50px is 15px and not
15.000001px.

Transform lists move function by function as long as both sides name the same kind. The rest of both lists
moves as two matrices, taken apart into translation, turn, skew, scale and perspective
(`livery/src/values/matrix_interpolation.rs`). With percentages in the list that matrix depends on the box, so
the list keeps a `TransformMix` and paint works it out. Such mixes nest at most eight deep. A side without an
inverse makes the whole value change halfway.

A property's animation class in `properties.toml` has to agree with what its values do.
`livery/tests/property_space.rs` checks that for the whole table.

### Transitions

`genet-livery/src/transitions.rs` knows nothing about documents or painting. At every style change it
compares two style planes, both without transitions, and starts, turns or ends one transition per element,
pseudo-element and property as CSS Transitions describes. Sampling writes the current values into a copy of
the plane. `LiveryDocument` uses it now. Live pages are phase 5.

### Where WPT and a draft disagree

- `linear()` with a single point is refused, and a stop with two percentages is written back as given. The
  CSS Easing draft allows the first and splits the second. WPT decides here, because browsers pass it.
- Two flat matrices are taken apart into two scales, an angle and a skew. CSS Transforms 1 still describes an
  older way with a leftover 2x2 matrix, and gives other results as soon as there is skew.
  `transform-interpolation-005.html` has the numbers. For a matrix that flips, Genet keeps the draft's rule for
  choosing the flipped axis, which WPT doesn't check together with skew.
- Transform functions print as the grammar spells them (`scaleX`). WPT's `transform-valid.html` expects ten of
  them in lower case.

## Phases

Each phase is done when its line holds.

1. **Computed lengths.** No relative length reaches layout or `getComputedStyle` once fonts and containers are
   known. `rem` follows the root element. The unit tests of `css-values` and `css-conditional` behave the same
   for `font-size`, `line-height` and other properties.
2. **Interpolation.** Every value type implements `Interpolate` once, and the rows of WPT's tables that Livery
   can read give WPT's results.
3. **Transition values and easing.** The five longhands and the shorthand read, write and expand by WPT's
   tables. Easing functions take math, and `linear()` takes points.
4. **Transitions in documents without scripts.** Several elements, pseudo-elements and properties move at once.
   They turn around midway with a shortened duration, survive DOM changes, and end when the box goes away.
5. **One style session for every page.** Pages with and without scripts use the same one, and a style change
   is one flush: update the cascade, compare, start or turn transitions, restyle what moves, lay out what
   changed. Animated values enter the cascade, so children inherit them, `em` lengths follow an animated font
   size, and containers see an animated width. The session keeps the container sizes of the last layout, so
   one container unit no longer costs a full cascade and two more layouts per frame. Used values, geometry
   and sticky boxes on live pages come from its one layout. The page's own clock drives it, and the events fire.
6. **Typed readers everywhere.** Nothing in `livery/src/values/` splits text by hand or parses a number from
   it. Math is accepted wherever the grammar has a number, integer, length, percentage, angle or time.
7. **Math expressions without limits.** Today an expression holds at most eight leaves and 24 steps, longer
   ones are refused, and there is no code left for `sign()`. Lengths made of `min()`, `max()` or `clamp()`
   don't interpolate. A division of two dimensions is worked out while parsing, with 16px fonts and a
   100px viewport. `sibling-index()` works in few places. Text such as `calc(pi * 1%)` changes when it is read
   back.
8. **Text and refusal.** Computed text exists for every shorthand, `margin`, `padding` and `inset` among them.
   `min-width: auto` reads `0px` outside flex and grid. Computed `display` is a block for floats, positioned
   boxes and flex or grid items. An unknown property or value leaves no trace in a style object.
9. **Missing properties**, each with the behaviour behind it. In order of failing WPT tests: `outline`,
   `view-transition-name`, `will-change`, `line-clamp`, `zoom`, `content-visibility`, `object-fit`,
   `image-rendering`, `mix-blend-mode`, `text-emphasis`. Built since: `outline`, `text-decoration`'s
   longhands and `text-shadow`.

## Findings

### 2026-12-23

- **Percentage padding was painted from the wrong width.** `fragment_edges` took percentages from the box's own
  border-box width. Layout had it right. A fragment now keeps the padding that layout used, and paint, hit
  testing and scripts read it from there. Inline boxes and table cells still go through the style.
- **Keyframe values were taken as written.** `em`, percentages and `currentcolor` in a keyframe are now computed
  against the element that uses it.
- **A box's used size must come from its layout.** `getComputedStyle(el).width` cleared the element's margins
  and laid the page out again, so an auto-width box with margins read too wide.
- **Layout rounds every box to whole pixels** (`round_layout` in `genet-taffy`). Browsers snap while painting.
  In WPT this costs about six points, so it can wait.
- **Text could vanish under text in the same place.** Commit `1648fa54075` skipped a positioned item without
  decorations when a later sibling with text had the same box, so stacked labels of one size showed only the
  last. It was there for `vertical-align-sub-001` and `-super-001`, whose lower text is red and shows through at
  the antialiased edges. CSS 2 appendix E paints every positioned box, so the rule is gone.
- **The viewport took overflow more than once.** Giving the root's or body's overflow to the viewport overwrote
  it in the style plane, and that ran again for every later layout. With `overflow: hidden` on `html` and
  another value on `body` both were lost, a hidden page could still scroll, and scripts read `visible`. The
  plane now records whose overflow the viewport took and what it was. The cascade does that once, incremental
  updates give it back before they walk, and `getComputedStyle` answers from the record.
- **Overflow on one axis decides the other.** `overflow-x: hidden` alone now computes to `auto` for the other
  axis, and `clip` beside a scrolling axis to `hidden`.
- **Livery's initial `animation-timing-function` is `linear`.** The standard says `ease`. This changes with the
  animation work.

### 2026-12-24

- **Math may pass through anything, a result may not.** Infinity and `NaN` are allowed inside an expression. A
  result that is `NaN` becomes 0, and lengths end at 33,554,432px either way, so layout never sees an infinite
  number. The same holds for colours, angles and times.
- **Math isn't the only way to a huge length.** `width: 3e38%`, `aspect-ratio: 1e38 / 1`, `line-height: 3e38` and
  `grid-template-rows: 1e-38fr` hold no math and still crashed layout or gave endless boxes. A probe set one
  extreme value per page: 37 of 843 pages failed. Percentages, ratios and line heights now end at the same limit
  wherever they become a length, and grid shares out space among its tracks in f64.
  `genet-livery/tests/extreme_values.rs` keeps the probe, one page per property.
- **`hsl()` and `hwb()` go to sRGB directly.** The way through XYZ lost enough to print 127 for 128.
- **A container can change its size without a restyle.** A kept layout then held lengths of the old size. It
  now compares the containers' sizes with the ones its styles were made with, and refuses.
- **What follows a flex or grid box stayed in place when that box changed its height**, on pages without
  scripts. Every layout now publishes all of its fragments, and unchanged boxes keep their identifiers.
- **Colours and opacity repaint without a layout.** A frame compares its styles with those of the last layout and
  lays out only when something other than paint changed.
- **Used margins, paddings and insets come from one place**, for relative, sticky, absolute and fixed boxes and in
  every writing mode. Percentages in a relative box's insets are taken from the content box of its container.
- **A sticky box stops at every scroll container**, `overflow: hidden` included.
- **A computed size waits for its web font.** `getComputedStyle` measured `ch` and `ex` in the fallback font when a
  page asked before the file had arrived. Whatever lays out a live page has to fetch the fonts it asked for and
  lay out again.
- **`vertical-align-sub-001` and `-super-001` fail** without the painter's old rule. That stays: red pixels at
  antialiased edges are a smaller fault than missing text.
- **`fieldset` and `dialog` are inline boxes** until pages get the standard's default styles, so they are no size
  containers yet.
- **Two limits stay for now.** Without a text system, `font-size` and `line-height` in font or container units keep
  an assumed size. `vw` and `vh` follow the device the styles were made for, not the size given to a later layout.

### 2026-12-26

- **Most math on sizes is one line between two bounds.** `LengthPercentage::linear` (`values/length/linear.rs`)
  gives layout `min()`, `max()` and `clamp()` with one percentage as a linear length, a least and a most, and
  they are exact there. What has no such form (percentages in two branches, `round()`) still goes the slower way
  through the backend's calc hook. Phase 7's new storage should keep this form cheap to reach.

## Progress

- 2026-12-23: phases 1 to 4 written and under test, together with `transform` and its individual properties,
  `transform-box`, the perspective properties and `aspect-ratio`.
- 2026-12-24: two adversarial reviews, of the values and of styles and layout, and their fixes. What they found
  and this didn't fix is in phases 5 and 7. Of the rows in WPT's interpolation tables that Livery can read,
  2,063 match and 198 differ.

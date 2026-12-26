# CSS animations

**Status (2026-12-25).** Phase 1 built. Phases 2 and 3 are open.

`animation` took one name, a duration, a delay and an easing. `infinite`, `alternate`, `both` or a
second animation made the declaration invalid, so a page's spinners and pulses stood still. This
plan covers [CSS Animations 1](https://drafts.csswg.org/css-animations-1/) with the parts of
[level 2](https://drafts.csswg.org/css-animations-2/) that need no other timeline.

## Design

**Time is apart from the page.** `genet-livery/src/animations/timing.rs` turns a time into a progress
within one pass, from delay, duration, count, direction and fill alone. It knows no element.

**Results are values for a target.** `Animations::update` follows which animations each element,
`::before` or `::after` names. `Animations::apply` writes the values of one moment into the style
plane, as transitions do. Transitions run after them on the same plane.

**Keyframes are worked out once for each change of style**, not for each frame. `var()`, `inherit`,
logical properties and relative lengths are settled against the element's own style
(`livery/src/cascade/keyframe.rs`), and again only when something was styled again.

**Several animations stack.** A later name wins, and where it has no keyframe at 0% or 100% it starts
from what the earlier ones show.

**A page rests** when every animation has ended or is paused. Then no frame is asked for.

## Phases

### Phase 1: pages without scripts

**Done when:** every value of level 1 is read, written and followed, on elements and generated boxes,
with keyframe names as words or strings, `!important` ignored and easing for each keyframe.

### Phase 2: the cascade

**Done when:** animated values are an origin of the cascade, so that children inherit them and
`!important` rules win over them. The [single cascade plan](2026-12-24_single_cascade_plan.md) builds
that origin.

### Phase 3: scripts

**Done when:** pages with scripts run animations and transitions, with `animationstart`,
`animationiteration`, `animationend` and `animationcancel`, `getAnimations()` and `Element.animate`.

## Open

- `animation-composition`, `animation-timeline` and `animation-range`.
- Custom properties in keyframes.
- Container units in keyframes take the size of the window.

## Progress

- 2026-12-25: Phase 1
  ([receipts](../../../testing/genet/design_docs/archive_docs/receipts/2026-12-25_animations_plan_receipts.md)).

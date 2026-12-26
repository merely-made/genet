# Livery

Livery is Genet's generated CSS property and cascade engine. Its property
catalog and original core began under MIT or Apache-2.0; the crate is now
licensed under MPL-2.0 as it incorporates provenance-marked Stylo harvests.

The first lane was Cambium structural UI. Fullweb documents run on Livery too
since the Stylo route was deleted on 2026-08-21. Selector parsing and matching
come from the `cadency` crate.

The catalog in `properties.toml`, 228 properties today, generates concrete property
metadata and a typed `ComputedValues`. The current ratchet adds box geometry (`right`,
`bottom`, min/max sizing, `box-sizing`, and `aspect-ratio`), corner radii,
visibility and pointer-event state, text alignment and spacing, box shadows,
background layers with every kind of gradient, bounded opacity,
background-color, text color, and border-top-color/border-bottom-color transition metadata
(including simultaneous `all` sampling and explicit two- and three-property
lists),
`@keyframes` with lists of animations, flexbox,
and a bounded grid track/placement family.
The seed value layer
covers the audited Cambium and UA
stylesheet values, including lengths, percentages, linear `calc()`, colors,
and the lane's keyword families. The bounded E2 resolver adds declaration and
shorthand parsing, selector matching, cascade ordering and inheritance, and
media evaluation on a Genet-shaped `Device`. Cambium lane integration lives in
the separate `genet-livery` crate: a `LayoutDom` adapter, concrete style plane,
and standalone Taffy box path with neutral paint emission.

## Shorthands

`properties.toml` names the longhands of every shorthand, and `form` how a shorthand is
written again from them (`shorthand_form.rs`). `[legacy_names]` gives old names such as
`-webkit-box-sizing` the property they stand for. `specified_shorthands` hands the table to
the script runtime, so `style.margin` and `cssText` need no list of their own.

## Conditions

`conditions.rs` reads the grammar that `@media` and `@container` share: features, comparisons,
`not`, `and` and `or`. A subject (`media.rs` for the window, `stylesheet/container.rs` for a
container) lists the features it has. A condition that Livery doesn't know is neither true nor
false, so `not` of it doesn't match either.

## Images and gradients

`values/image.rs` is the type of everything CSS calls an image. `Gradient::drawn` takes the size of
a tile and settles the rest: places of stops, hints, colour spaces. A renderer gets a colour, or
stops along a line, a ring or a turn. A property with a list of values holds a `CommaList`, whose
`cycled` gives the value of one layer.

## The cascade

`cascade::cascade_reporting_inheritance` makes one element's computed style from the
declarations that match it, in one run:

1. The custom properties that win are resolved against the parent's. When nothing differs,
   the element shares its parent's map.
2. For each property the winning declaration is noted by its position. No declaration is
   copied.
3. `writing-mode` and `direction` come first, because they decide which physical property a
   logical one stands for. A logical winner is then offered to its physical property, and
   the usual order decides between the two.
4. Each winner sets its property: to a value, to the initial or the parent's value, or to a
   text with `var()` in it, which is put together and parsed at this point. Parsed texts
   stay with the custom property map, so elements that share a map parse a text once.
5. When a winner says `revert`, `revert-layer` or `revert-rule`, or its text turns out to
   say so, the run looks for the strongest declaration of that property outside the origin,
   the layer or the rule. That one can roll back in turn.
6. Colours are computed last, `color` before the others, and then the two overflow values.

"The usual order" is `Priority`: importance and origin, shadow tree, cascade layer, specificity
and the position of the rule. The `style` attribute stands above all layers of its tree. The
caller says for each declaration in which tree and layer it stands.

It returns the style, the custom properties, and the set of properties that came from the
parent. Restyling uses that set to see which changes reach an element's children.

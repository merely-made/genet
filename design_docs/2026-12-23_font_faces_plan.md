# Font faces

**Status (2026-12-26): under way.** Follows the web font work in
[XML documents](2026-12-22_xml_documents_plan.md), which loads fonts by the family a rule declares. The rule
model, matching, loading on demand, the object model of a rule, the font properties and drawing on pages
are written. `document.fonts` over the same faces, `text-rendering` and synthesis in canvas text are open.

## Outcome

`@font-face` works as CSS Fonts 4 describes it. A family can be split over many files by character range,
as every Google Fonts sheet does. Weight, width and slant ranges, variable fonts, metric overrides and
per-face features take effect and are drawn, only the files a page's text needs are fetched, and a rule
reads back what it declares.

## Evidence

2,538 WPT files use `@font-face`; `css/css-fonts` passed 199 of 579 tests on 2026-12-07. An adversarial
review of the first web font commit found these gaps, all older than that commit:

- `unicode-range` is ignored. The first of several equal faces wins, so a split family shows one file and
  falls back for every other character.
- Ranges such as `font-weight: 100 900` and oblique angles are read and thrown away.
- A rule applies although its sheet is disabled, has the wrong `media`, or sits in an `@media` block that
  doesn't match.
- A font whose URL doesn't end in a font suffix never loads. A resource's kind is guessed from its URL.
- A font file that no rule names is registered under the file's own family name.
- Each arriving font unpacks and registers all of them again, about 35 ms per font.
- `font-feature-settings` belongs to the family, so the last face's value applies to all.
- `cssText` drops `format()`, `tech()` and `local()`.

Reading the code for this plan found two more:

- `font-weight` is never computed. `bolder` and `lighter` don't look at the parent (layout takes them as 700
  and 300), `getComputedStyle` answers `normal` and `bold` where it should say 400 and 700, and fractions
  and `calc()` are refused.
- Pages couldn't draw a variable font away from its default, synthetic bold or synthetic slant.
  Shaping measured with the axes, but `genet-livery` named a font for painting by its file alone, and
  `paint_list_api` had no place for axis values. Repaired on 2026-12-26, see
  [Drawing an instance](#drawing-an-instance).

## Design

### Who owns what

| Piece | Owner |
|---|---|
| Typed descriptors, parsing, `cssText` | `livery/src/stylesheet/font_face/` |
| Which rules apply (`media`, `@media`) | `genet-livery/src/style/named_rules.rs` |
| Which files a page needs | the font set, from what text asked for |
| Fetching them | the hosts: `genet-scripted`, and script-free hosts through `LiveryDocument` |
| Unpacked bytes, `local()`, collections, named instances | `genet-fonts` |
| The matching algorithm, coverage per character, synthesis | `genet-fontique` |
| Features, variations, size and metrics of a run | `genet-parley` |
| Drawing an instance of a font | `paint_list_api` and Netrender |

Matching stays in the Fontique fork because it already implements the CSS algorithm, and because every
text path reaches fonts through it.

### Data

A declared face carries its descriptors with it, in `genet-fontique`'s `face.rs`:

```rust
pub struct FaceDeclaration {
    pub weight: Option<Span>,
    pub width: Option<Span>,
    pub style: Option<FaceSlope>,       // Italic, or Oblique(Span) in CSS degrees
    pub coverage: Option<Coverage>,     // sorted, merged code point ranges
    pub features: Arc<[FontFeature]>,
    pub variations: Arc<[FontVariation]>,
    pub size_adjust: f32,
    pub ascent: Option<f32>,
    pub descent: Option<f32>,
    pub line_gap: Option<f32>,
    pub language_system: Option<Tag>,   // font-language-override
}
```

`None` for weight, width or style is `auto`: the face is chosen as if it said `normal`, and its axes are
not clamped. An installed variable font gets its ranges from its axes.

Livery keeps each descriptor as the text to read back beside its typed value. Sources are `local()` names or
URLs with their `format()` and `tech()` hints. One bad component is dropped; the descriptor is invalid only
when none is left. A rule without a family or `src` stays in the object model and declares nothing.

### Matching

For one family: narrow by width, then style, then weight, each to the nearest value any face covers. What
is left is a composite face. For each character its faces are asked from the last declared to the first,
and one answers only when both its declared range and its character map have the character. A declared
family has no further default. Its name hides an installed family of the same name, even when none of its
faces can be used.

An oblique request takes the normal face, slanted, before an italic one. The draft and WPT agree on that
while synthesis is allowed. With synthesis off, WPT (`italic-oblique-fallback.html`, csswg #9389) still
puts italic last, and the draft's step 4 doesn't. WPT's order is used for both.

With `font-synthesis-style: oblique-only`, italic text takes an upright face before a slanted one. When a
family has slanted faces only, the search starts at the default angle of 14 degrees. The draft doesn't cover
this case, WPT's `oblique-last-resort-weight-selection.html` does.

### Loading

A face whose file hasn't arrived takes part in matching as an awaited face. When text needs a character
that only an awaited face could offer, or a line needs its first available font, the font set notes the
file as wanted and shapes with the next font. A host then:

1. lays out and asks `wanted_sources()`,
2. fetches those and nothing else,
3. gives each to the ledger with `set_source`, or `set_missing` when the fetch fails, which moves the face
   on to its next source,
4. rebuilds the font set, which keeps every font already unpacked, and lays out again until nothing more is
   wanted.

What a URL looks like no longer decides anything: the rules say which resources are fonts. A source whose
`format()` or `tech()` hint names something Genet can't read is never asked for, and neither is an empty URL.
An answer, good or bad, stays until the rules change, so no file is asked for twice under one set of rules.

### Fonts of the page and fonts of the host

A page's font file is known by its URL and can be used only through a rule that names it, whether the rule
comes before or after the file. A host's font is known by the names inside it, like an installed one. The two
have separate calls: `LiveryDocument::set_font_resource` and `replace_font_resources` for the page,
`install_font` and `replace_installed_fonts` for the host. A `LiveryDocumentSession` that is given resources
back tells them apart by the font URLs its own page asked for.

### Named rules under conditions

`@font-face`, `@keyframes` and `@counter-style` are kept with the media conditions around them, the sheet's
own `media` among them. The style set follows the device: when a condition changes its answer the font set
is rebuilt.

## Phases

1. **Descriptors.** Every descriptor of the draft parsed and read back. Done when
   `css/css-fonts/parsing/font-face-*.html` pass except for what is named below as open.
2. **Matching and coverage.** Done when `css/css-fonts/variations/at-font-face-font-matching.html` and the
   `font-face-unicode-range*` and `unicode-range*` tests pass, with unit tests for each list in the draft.
3. **Metrics, features and variations per face.** Done when the `size-adjust`, `ascent-descent-override`,
   `line-gap-override` and `font-face` feature tests pass.
4. **Loading.** Done when a sheet's media and `@media` decide which faces exist, a font loads whatever its
   URL looks like, a file no text needs is never fetched, and adding one font to a page with twenty
   unpacks one.
5. **Object model.** `CSSFontFaceRule.style` with every descriptor, read and written through the same
   parser, and `document.fonts` over the same faces. Done when
   `css/cssom/{cssom-fontfacerule,insertRule-font-face,cssstyledeclaration-cssfontrule.tentative}.html` and
   `css/css-fonts/variations/at-font-face-descriptors.html` pass.
6. **Font properties.** Computed `font-weight`; `font-width` with `font-stretch` as its older name; slant
   angles in `font-style`; `font-synthesis` and its longhands; `font-optical-sizing`, `font-kerning`,
   `font-variation-settings`, `font-language-override`; the caps, numeric, East Asian and position variants;
   `text-rendering`. Done when their `css/css-fonts/parsing` tests pass and each reaches the shaper.
7. **Drawing.** A painted font is an instance: the shared file, its axis values, a skew and an emboldening.
   Done when `css/css-fonts/variations` page comparisons draw their axes and
   `font-synthesis-*` and oblique tests draw their synthesis, in pages as in canvas text.

## Drawing an instance

`text/instances.rs` names a painted font by its file and its axis values together, so two weights of
one file are two `FontResource`s that share the bytes. Text at the font's default carries no values,
as every font without axes.

The renderer makes nothing up. Where no face of the family fits and `font-synthesis` allows it, Livery
draws italics through a transform that leans on the baseline, and bold by drawing the letters twice,
the second time a little to the right, as Firefox and WebKit do. Letters in a colour one can see
through get darker where the two overlap.

## Open

- `font-display` is read and kept but doesn't time anything: text shows in the next font until a file
  arrives.
- `font-palette`, `@font-palette-values`, `@font-feature-values`, `font-size-adjust`, `font-variant-emoji`, and
  the `left` and `right` keywords the draft adds to `font-style`.
- Synthesized small capitals and synthesized super- and subscript positions.
- An element's `lang` reaches neither CSS nor the shaper, so a font's language-specific glyphs appear only
  through `font-language-override`. It needs the content language as an inherited computed value.
- A live page fetches one missing file per layout for each family in a list, and each waits for the one before
  it. Ten families that can't be found cost ten layouts. Loading has to become asynchronous first, together with
  `font-display`.
- Live pages don't list their fonts in `resource_set()`, because text asks for them after the resources are
  resolved. The retained resolution could record them as they arrive.
- A font download has no size limit of its own beyond the fetcher's.
- `document.fonts` still keeps its own list of faces and its own descriptor tables. A face from a URL never
  loads through `FontFace.load()`.
- Canvas text knows only italic, weight, width and features, and doesn't see the page's faces.
- Documents without scripts fetch every declared font up front, also files whose `format()` or `tech()` hint
  Genet can't read, which are then never used.
- A disabled sheet still declares its rules, because `disabled` isn't modelled on sheets yet.
- `local()` finds an installed font by its PostScript or full name among families whose name begins the wanted
  one. A font such as `HiraMaruPro-W4`, whose family is named otherwise, stays unfound.
- `sign()` in `calc()`, which needs the new storage of [CSS values](2026-12-23_css_values_plan.md), phase 7.

## Progress

- 2026-12-23: descriptors, matching, coverage, metrics, features and variations per face, on-demand loading
  for live pages, and named rules under conditions. `CSSFontFaceRule.style` is a `CSSFontFaceDescriptors`
  object over the same parser. Fourteen font properties, with `font`, `font-variant` and `font-synthesis`
  as full shorthands. Every setting reaches the shaper in the order the draft gives.
- 2026-12-24: `font-kerning` belongs to the run. It means `vkrn` where glyphs stand upright in vertical text and
  `kern` everywhere else. A computed length in font units waits for the web font it is measured in.
- 2026-12-24: fixes from an adversarial review. An empty `url()` in a rule and a metric override beyond the range
  of a float each hung layout for good. Long `font-feature-settings` lists cost quadratic time in every element,
  inherited or not. A file that arrived before its rule was never used, and page files that no rule could use
  were installed under their own names. The set of installed and host fonts is built once and kept.
- 2026-12-26: pages draw a variable font at its axis values, and slant or embolden where no face does. The
  axis values travel in `FontResource::axes`. The test of `genet-fonts` that finds fonts through Fontconfig
  compiles again. It is built only on Linux and still used an older `register_face`.

# genet's parley fork - patch log

This is `genet-parley 0.10.0`, a vendored copy of upstream `parley 0.10.0`.

**Published identity (2026-09-14).** The package was renamed from `parley` to
`genet-parley` so it can be published to crates.io, following the `genet-taffy`
precedent. `[lib] name = "parley"` is kept, so consumers keep writing
`parley::` and name the crate as
`parley = { package = "genet-parley", version = "0.10.0" }`. Its `fontique`
dependency was renamed the same way, to
`fontique = { package = "genet-fontique", version = "0.10.0", path = "../fontique" }`,
with every feature forward (`libm`, `std`, `system`) unchanged because the
dependency key is still `fontique`. `parley_data` and the remaining
dependencies are untouched.

`exclude = ["/tests"]` was dropped in the same change. Upstream excluded its
large snapshot suite; the only file left under `tests/` here is genet's own
`join_controls.rs` receipt, which the `[[test]]` target names, so excluding it
would have made the package unbuildable from the registry.

Both root `[patch.crates-io]` entries (`parley` and `fontique`) were removed:
the workspace dependencies now carry the `package =` rename plus an explicit
path, so the fork travels by identity rather than by redirect. That is what
`genet-livery` needs, because a registry crate cannot depend on a
`[patch.crates-io]` entry in some other workspace's root, and livery requires
the `font-diagnostic` feature and three text APIs that exist only here.

## Join controls do not select a fallback face

Parley's font-coverage pass counts U+200C ZERO WIDTH NON-JOINER and U+200D ZERO
WIDTH JOINER because both are inherited-format characters. Many fonts omit
these default-ignorable controls from `cmap`. A cluster such as `f<ZWNJ>i`
therefore selects a system fallback even when the requested face covers both
visible letters. The fallback face then supplies the run's line metrics.

The patch excludes the two join controls from coverage scoring. It does not
remove them from the segment: `shape/mod.rs` still puts every source character
into the HarfRust buffer, so the controls continue to affect joining and
ligature formation. It also excludes their hidden zero-advance clusters from
letter-spacing, keeping `a<ZWNJ>b` the same width as unligated `ab`.

Retire this fork when an upstream Parley release makes default-ignorable join
controls non-covering during fallback selection while retaining them in the
shaping buffer.

## Cluster coverage excludes non-contributing characters

In original and normalized forms, count only characters that contribute
to shaping, both in the coverage denominator and among mapped glyphs. A
variation selector must not make a face without the base glyph look complete.
An all-control cluster still accepts the selected face and retains glyph
IDs. An empty normalization result contributes no candidate. See the tests in
`src/analysis/cluster.rs`.

## Line-break data reports the line's trailing whitespace

`LineBreakData` carries `advance`, which includes trailing whitespace that
hangs past the line's end edge. A caller that places lines beside floats has to
compare only the content that must fit, but the yielded data hid the split, so
a line whose content exactly filled the band beside a float (20 monospace
glyphs in a 120px band) was measured as 126px by its hanging space and moved
below the float. The patch adds `trailing_whitespace: f32` (the line's own
`LineMetrics::trailing_whitespace`) to `LineBreakData`; `advance` is unchanged.
Livery's float-band retry in `text.rs` now compares `advance - trailing_whitespace`.

Retire this field when upstream Parley yields line metrics (or the hanging
advance) with its line-break data.

## Glyph orientation runs for vertical text

Upstream Parley lays out horizontal lines only. Genet keeps lines
one-dimensional and line-relative, and adds glyph orientation so the consumer
maps a line onto vertical axes (CSS Writing Modes 4 section 5.1, UAX #50).

- `StyleProperty::TextOrientation(TextOrientation)` sets a span's policy:
  `Horizontal` (default), `Mixed`, `Upright`, or `Sideways`. The caller folds
  the writing mode in (sideways modes pass `Sideways`).
- `src/orientation.rs` resolves each grapheme cluster: under `Mixed`, UAX #50
  `R` turns sideways and `U`, `Tu` and `Tr` stand upright (HarfRust's `vert`
  feature picks the vertical form). Grapheme extenders (Extend, ZWJ,
  SpacingMark) and format characters follow the orientation before them.
  Mongolian and Phags-pa, whose fonts draw glyphs for rotation, lie sideways
  under every vertical policy; common-script characters take the surrounding
  script, so a space between Mongolian words turns with them.
- Itemization breaks a run where the orientation or the central-baseline flag
  changes. Upright items shape `TopToBottom`; their advances come from
  `vmtx`/`VORG` or HarfRust's ascent-minus-descent fallback, and glyph offsets
  are rotated into line-relative coordinates.
- `Run::orientation()` and `Run::baseline_shift()` report the result. Upright
  runs are centred on the line (ascent = descent = half of ascent plus descent).
  Sideways runs under `Mixed`/`Upright` sit on the central baseline: the shift
  moves the alphabetic baseline toward line-under by half of ascent minus
  descent, and `GlyphRun::baseline()` includes it.
- `StyleProperty::CentralBaseline(Option<bool>)` lets the caller set the
  line's dominant baseline for every span, so a `sideways` span on a central
  line still shifts its alphabetic baseline; `None` follows the span's
  policy.
  An `upright` span on an alphabetic line keeps alphabetic box metrics and
  lifts its glyphs to its own central baseline, (ascent + descent) / 2
  above.
- Characters in `Upright` spans resolve as strong left-to-right in bidi
  analysis: CSS makes their used direction ltr.

Retire this patch when upstream Parley shapes vertical text with run
orientation.

## Receipts

- `support/patches/parley/tests/orientation.rs` proves upright runs advance by
  the vertical advance, mixed Latin turns sideways on a central baseline, and
  horizontal text is unchanged, glyph offsets hang from the vertical origin,
  mixed splits runs at orientation changes, and upright Hebrew keeps logical
  order, on Ahem.
- `support/patches/parley/tests/join_controls.rs` proves ZWNJ keeps the selected
  face and receives no letter spacing.
- `genet-livery`'s `live_shape_outside_reference_boxes_change_lines_but_not_float_placement`
  and `live_inline_lines_in_an_ordinary_wrapper_share_outer_float_exclusions`
  fail without the field's use and pass with it, on bundled Ahem metrics.
- `components/genet-livery/tests/k5d_font_feature_resolution.rs` proves that
  `fi`, `f<ZWNJ>i`, and the U+FB01 presentation ligature keep one authored
  face's line metrics, and proves join controls do not add letter spacing.

## Patch commits

Every commit that has touched this directory, newest first
(`git log --oneline -- support/patches/parley`):

| Commit | Subject |
|---|---|
| `5209012b2fb` | Restore inside list markers and explicit RTL layout |
| `f2fb66aa1c9` | livery: transform property values, hit-testing and paint receipts, plus a workspace reflow |
| `02b173a9db7` | Fix Windows symbol fallback with paired Parley and Fontique patch |
| `caa562d1e3a` | Add correlated Windows font fallback diagnostic and revise repair gates |
| `29f93579d92` | Reconcile Livery css-text behavior |
| `c36c34be0ad` | Implement Livery font feature resolution |

## Font diagnostics admit payload work only during capture

With `font-diagnostic` enabled, shaping now checks the thread-local capture
owner before constructing cluster strings, candidate lists and family strings.
Capture-off preserves font selection without building discarded events; active
capture retains the same records and RAII lifetime. A real shaping regression
uses bundled Lato with system fonts disabled and counts event construction.

The vendored builder-parity tests referenced the absent upstream `parley_dev`
font collection. They now register bundled Lato Medium/Bold; their English-text
builder-equivalence assertions remain. The existing empty-layout tab-size
mismatch reproduces with the pre-cut production source and is recorded in the
2026-10-16 architecture audit receipt, rather than skipped or normalized away.

## Complex-script dictionaries load at runtime

Upstream's `complex-scripts` feature calls ICU's `new_dictionary` constructors,
which compile the Thai, Lao, Khmer, Burmese, Chinese and Japanese segmenter
dictionaries into the binary: about 3.7 MB, 2.4 MB gzipped, in a wasm page. Here
the feature keeps the compiled non-complex rules and owns its segmenters, and a
host loads the dictionaries when text asks for them:
`segmenter_dictionaries::DictionaryBlob::new(bytes)` checks a blob once (clones
share it), `LayoutContext::load_segmenter_dictionaries` loads it, and
`LayoutContext::wanted_segmenter_dictionaries` names the groups text has met
without them. Until a group loads, its scripts break by the plain rules.

Blobs are `GSEGDIC2` followed by `[group][name length][name][kind]` entries, the
kind being a Char16 trie (`[u16 count LE][u16 LE…]`) or, since ICU 2.4 moved
Thai, Lao, Khmer and Burmese to `DictionaryBreakData::ZeroTrie`, an alphabet and
a zero trie (`[u32 count LE][u32 LE…][byte count LE][bytes]`). They are read by a
crate-local ICU data provider for the V2 dictionary markers that projects each
trie out of the shared bytes (no `icu_provider_blob`). `GSEGDIC1` blobs (Char16
tries only, written against ICU 2.3) still load. `cargo run -p genet-parley --features
complex-scripts --example export_segmenter_dictionaries -- <dir>` writes
`segmenter-southeast-asian.dict` and
`segmenter-chinese-japanese.dict` from ICU's baked data; the
`dictionaries` tests check that loaded blobs break all six scripts exactly as
the baked dictionaries do. `icu_provider`'s `sync` feature keeps
`LayoutContext` `Send`.

## One font stack with netrender

harfrust and skrifa are capped to one minor (harfrust 0.16, skrifa 0.50), as
is netrender's skrifa row; read-fonts is a lower bound (0.47) that skrifa 0.50
and harfrust 0.16 hold to one minor. The published Vello fork crates
(`netrender-vello` and `netrender-vello-encoding` 0.12.1 and later,
`netrender-glifo` 0.5.1 and later) require skrifa 0.49 or later with no cap, so
a consumer linking Genet and netrender (Knot, through genet-livery, and
Graphshell) carries one skrifa and one read-fonts while 0.50 is the newest
skrifa. When a newer skrifa or read-fonts minor is published, the forks take
it and the caps here and in netrender have to move with it, or two copies come
back (2026-12-09: removing the second copy took about 52 KB gzip off the
Graphshell viewer).

harfrust 0.13 replaced `ShaperData`, `ShaperInstance`, `UnicodeBuffer` and
`GlyphBuffer` with read-fonts' `Font` (built per variation instance through
`instance_builder`), one reusable `Buffer` and a free `shape` function. The
port in `shape/mod.rs` follows upstream `parley_engine` 0.13 for the calls
only: it keeps the default cluster level and buffer flags and sets no
pre/post context, so shaping input is what harfrust 0.12 received. A glyph
dump of 25 cases (Latin kerning and ligatures, Arabic, Hebrew, Devanagari,
Thai, CJK, Hangul, emoji ZWJ sequences, join controls, variable axes,
synthetic bold and italic, OpenType features, letter spacing, locale and
narrow wrapping) is byte-identical before and after, as are livery's paint
corpus captures, its tests and the per-test results of the CSS text, inline,
line-box, float and bidi reftest subsets.

harfrust 0.16, skrifa 0.50 and read-fonts 0.47 needed no source change. The
same comparisons against main hold for them, with a positive control: setting
`PRESERVE_DEFAULT_IGNORABLES` changes the join-control glyphs in the dump.

## Runs take what their face declares

With declared faces in the Fontique fork, shaping reads the face's
`FaceDeclaration` from the query result:

- its features and variations go before the ones the text sets, so the text wins;
- its OpenType language system replaces the one the locale implies, unless the text
  names its own;
- `size_adjust` scales the size a run is shaped at, and `ascent`, `descent` and
  `line_gap` replace the font's line metrics. `LineHeight::FontSizeRelative` keeps
  using the size the style asked for;
- a character counts as covered only when the face's own coverage has it;
- when no font has a character, the missing glyph comes from the first available
  font as CSS Fonts 4 defines it: the first whose coverage doesn't exclude U+0020;
- a cluster no loaded font covers marks an awaited face as wanted;
- a font's character map is opened only once its coverage has one of the cluster's
  characters. A family split over thousands of files asks each of them otherwise.

`StyleProperty::FontSynthesis(AllowedSynthesis)`,
`StyleProperty::FontOpticalSizing(bool)`,
`StyleProperty::FontLanguageSystem(Option<Tag>)` and
`StyleProperty::FontKerning(Option<bool>)` carry `font-synthesis`,
`font-optical-sizing`, `font-language-override` and `font-kerning`. They default
to what upstream did: synthesis allowed, no automatic optical size, the locale's
language, kerning left to the font. Kerning is a property of its own because the
feature depends on the run: `vkrn` where glyphs stand upright in vertical text,
`kern` everywhere else. A run breaks where the language system or the kerning
changes.

Retire this together with the Fontique patch it reads.

## An infinite line height doesn't stop the breaker

`BreakLines` gives up a line that is higher than `line_max_height`, which starts out
as `f32::MAX`. An infinite height exceeded that too, and `break_remaining` asked for
the same line forever. Heights are compared as at most `f32::MAX` here.

Retire this when upstream treats an unset maximum as no maximum.

## Text past 64 KiB keeps its place

Upstream stores where a cluster starts within its run as a `u16`, so in a run
longer than 65,535 bytes the later clusters wrap around and report text near
the run's start. `ClusterData::text_offset` is a `u32` here. A caret, selection
or click in a long preformatted document landed 65,536 bytes away before.

Retire this when upstream widens the field.

## A run names its axis values

`Run::normalized_coords` says where a variable font stood while it was shaped, after the font's
own mapping. A renderer that takes the values an author writes, such as `wght` 700, can't get
them back from there, and `Synthesis` holds only those that matching chose. `Run::axes` gives
all of them in the order they were applied: matching, the face's descriptors, optical size, the
author's settings.

`components/genet-livery/tests/font_instances.rs` covers it.

Retire this when upstream hands them out.

## A glyph run names its own clusters

Text in several styles is shaped as one run when only paint tells them apart,
and Parley hands it out as one `GlyphRun` per style. `run().visual_clusters()`
walks the whole shaped run each time, so Livery recorded every letter of
`one <b>two</b>` once per style, each copy further right.
`GlyphRun::visual_clusters` yields only what that glyph run paints; the letters
of a ligature stay together with its glyph.

`components/genet-livery/tests/text_clusters.rs` covers both patches.

Retire this when upstream lets a `GlyphRun` name its clusters.

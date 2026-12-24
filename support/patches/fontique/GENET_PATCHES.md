# genet's fontique fork - patch log

This is `genet-fontique 0.10.0`, a vendored copy of upstream `fontique 0.10.0`.

**Published identity (2026-09-14).** The package was renamed from `fontique` to
`genet-fontique` so it can be published to crates.io, following the
`genet-taffy` precedent. `[lib] name = "fontique"` is kept, so consumers keep
writing `fontique::` and name the crate as
`fontique = { package = "genet-fontique", version = "0.10.0" }`. The root
`[patch.crates-io] fontique` entry was removed in the same change: the workspace
dependency now carries the `package =` rename plus an explicit path, and
`genet-parley` names this fork as a sibling path dependency, so downstream Genet
consumers do not depend on a root patch entry to obtain the matching query API.

The rename is what `genet-livery` needs: livery 0.0.2 could not build from the
registry, because the text query below exists only here, and a registry crate
cannot depend on a `[patch.crates-io]` redirect.

Source: crates.io `fontique-0.10.0.crate`, SHA-256
`274fa4f0f0a926ae182c7c076c078cce8a38471d15e61a102a02cac984be9813`;
upstream source revision `1df9544bf0bd675d304001c0d0b35df2d220cd14`
(recorded in `.cargo_vcs_info.json`, which identifies upstream rather than this
patch).

## Windows codepoint fallback

Fontique's DirectWrite backend used `IDWriteFontFallback::MapCharacters`, but
called it with a representative script sample and cached the returned family
by script and locale. Common-script punctuation normalized to `Latn` could
therefore receive a Latin-sample family that did not cover the actual symbol.

The added text query is called only after Parley's authored candidates fail.
It passes the complete cluster, locale, and matching attributes to
`MapCharacters`; explicit Fontique fallback families remain first. A result is
accepted only when one mapped font covers the full UTF-16 range at scale 1.0.
Partial ranges and scaled results use the existing script fallback because the
family-only query API cannot carry their remaining-range or scale semantics.

Non-Windows targets retain Fontique's existing script-cache route. The text
route clears its cache identity, so a following same-key script query cannot
reuse text-specific families.

## Fontconfig aliases and outline fallback

The Fontconfig backend consults substitutions after registered and installed
names. It resolves a configured alias to a physical family ID, but stops at
the next family in the request. This keeps Fontconfig's implicit defaults
from shadowing subsequent CSS families. Script fallback requests scalable
outlines with default substitutions, checking the returned face because
these preferences are not hard filters. Implicit text fallback avoids color
faces with empty base outlines; explicitly named and generic emoji faces
remain available.

## Declared faces and CSS Fonts 4 matching

Upstream describes a face by single values and picks one face per family. An
`@font-face` rule declares ranges and a set of characters, and a family may be
split over many files. `src/face.rs` adds what a rule says:

- `FaceDeclaration`: weight and width as a `Span`, style as a `FaceSlope`
  (italic, or oblique with a `Span` of CSS degrees), `Coverage` (sorted, merged
  code point ranges), an OpenType language system, features, variations,
  `size_adjust` and the three line metric overrides. A field left `None` is `auto`: the face is chosen as if it
  said `normal` and its axes are not clamped.
- `Collection::declare_family(name, fonts)` declares a family from
  `FontInfo::declared(source, index, declaration)`. It hides an installed family
  of the same name; an empty list hides it with nothing.
- `FontInfo::awaited(AwaitedSource, declaration)` is a face whose file hasn't
  arrived. It takes part in matching. `Query::want_awaited(characters)` marks the
  first awaited face, among those the query passed, that covers one of the
  characters; the host reads `AwaitedSource::is_wanted`.

`src/matching.rs` is rewritten on ranges and follows the draft's order lists for
width, style and weight. Installed variable fonts take their ranges from their
axes. A declared family answers with a composite face: every face with the traits
of the last one that matched, asked from the last declared to the first, each
only for characters in both its coverage and its character map
(`QueryFont::covers`). `src/matching/tests.rs` holds WPT's order tables from
`css/css-fonts/variations/at-font-face-font-matching.html`.

An oblique request takes italic last whether or not synthesis is allowed, as WPT
does (csswg-drafts issue 9389).

`Attributes` gained `synthesis: AllowedSynthesis` and
`optical_size: Option<f32>`. `Synthesis` clamps to the declaration and then to
the font's axes, emboldens only faces below 600 without a free `wght` axis, and
slants only upright faces without `slnt` or `ital`.

`FaceDeclaration::used_size` and `line_metrics` keep every length within 2^25
pixels, the bound Livery uses for layout. Descriptors take any percentage, and an
infinite line height would keep Parley's line breaker from ever finishing.

Retire this when upstream matches by ranges and accepts per-face coverage.

## Patch commits

Earlier patch history, newest first
(`git log --oneline -- support/patches/fontique`):

| Commit | Subject |
|---|---|
| `f2fb66aa1c9` | livery: transform property values, hit-testing and paint receipts, plus a workspace reflow |
| `02b173a9db7` | Fix Windows symbol fallback with paired Parley and Fontique patch |

`02b173a9db7` introduced the Windows codepoint
fallback described above, paired with the matching Parley-side change, and
`f2fb66aa1c9` carried it through a workspace reflow. There is no
`0000-complete-fork-delta.patch` here as there is for taffy; the delta against
pristine upstream is small enough to read as a diff against the crates.io
source named in the provenance block above.

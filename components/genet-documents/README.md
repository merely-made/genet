# genet-documents

Genet's retained document sessions: Livery HTML and scripted HTML as
**session engines** (the third engine kind — spawn a session, take paint
frames, scroll, click, settle), implementing `document-session-api`.

> **Home:** [`merely-made/genet`](https://github.com/merely-made/genet), at
> `components/genet-documents`. Born 2026-07-10 in the session-engines
> plan: these types began as pelt's convenience lanes and were promoted to
> an engine-grade component; pelt is now one consumer among hosts
> (turnstone's mere, meerkat).

- `LiveryDocument` / `LiverySessionEngine` (`livery` feature,
  `genet.livery`): the owned script-free HTML implementation. It retains
  style/layout/text paint state and lowers the neutral PaintList into the same
  scene contract. It also routes bounded viewport scrolling, retained link
  rectangles, pointer hit testing, fragment navigation, focus state, text
  editing, IME composition, and structured form submission. Script-free form
  mutations reuse the retained DOM and travel through Livery restyle, Buckram
  layout, and paint. The session also exposes the retained animation clock for
  host-driven opacity frames, bounded CSS opacity/background-color/color
  transitions, and opacity-only `@keyframes` with named timing functions.
  Find searches retained text across inline formatting and soft line wraps.
  Each match carries both source endpoints so selection and copy include
  the entire phrase. Paragraphs and explicit line breaks separate matches.
  Nested scroll chaining is routed through the retained session and chains at
  its boundary. The session asks the host `ResourceFetcher`
  for CSS/DOM image URLs and feeds returned bytes into the neutral image side
  table. The bounded lane includes text color and border-top-color/border-bottom-color interpolation;
  broader transition-property lists/interpolation remain open. Livery's image gate
  covers two-stop gradients, raster `data:` URLs, host-resolved local and
  remote-looking bytes, replaced-element intrinsic sizing, and bounded
  position/repeat modes; URL policy and caching remain a host fetch/cache
  concern.
- `ScriptedDocument` sessions / `ScriptedSessionEngine<E, _>` (`scripted`
  feature): the same Livery/Buckram document path with a live DOM whose JS
  runs on Boa (or Nova on the nova rung), plus the tick + quiescence seam
  (`pump` / `settled`).
- `LocalFetcher`: the local-scheme resource fetcher (`data:`, `file://`, bare
  paths). Remote schemes are a host's to supply through
  `LocalFetcher::with_fallback`; `mere-document-lanes` provides `RemoteFetcher`
  over netfetcher and errand.

The reader and smolweb lanes (`ReaderSessionEngine`, `SmolwebDocument`,
`SmolwebSessionEngine`) and the remote fetch integration moved to
the `mere-document-lanes` crate on 2026-09-02, which itself left genet for mere
on 2026-09-03, under the platform boundary
plan (mere `design_docs/mere_docs/implementation_strategy/`
`2026-09-02_platform_boundary_and_repository_topology_plan.md`, P1): they are
application session and routing, not engine behaviour, and they leave for
Mere with that crate.

Construction seams (fetchers, cookie jars, themes) live on the engine at
registration; the spawn request stays plain data. The session wrappers are
public for hosts with richer seams. Unpublished: this crate rides genet's
in-tree components; consume it as a git dependency.

## Set paper and ink on a live Livery session

Enable the `livery` feature. After spawning, downcast the boxed session through
`session.as_any().downcast_mut::<genet_documents::LiveryDocumentSession>()`.
Apply all three inputs before the first frame and when a setting changes:

```rust
use genet_documents::LiveryDocumentSession;
use genet_livery::{Color, ColorScheme, NormalScheme, PageColors, PageDefaults};

fn apply_colors(session: &mut LiveryDocumentSession, mode: ColorScheme, enabled: bool) -> bool {
    let pair = PageDefaults {
        light: PageColors {
            paper: Color::srgb8(244, 239, 227, 1.0),
            ink: Color::srgb8(35, 33, 28, 1.0),
        },
        dark: PageColors {
            paper: Color::srgb8(22, 24, 28, 1.0),
            ink: Color::srgb8(230, 227, 220, 1.0),
        },
    };
    let mut changed = session.set_preferred_color_scheme(mode);
    changed |= session.set_normal_scheme(NormalScheme::Light);
    changed |= session.set_page_defaults(enabled.then_some(pair));
    changed
}
```

Schedule a frame when the result is true. Each setter invalidates the
document only when its value changes. The host preference drives top-level
media queries. `NormalScheme::Light` keeps undeclared scheme defaults light
on partly styled pages. `NormalScheme::HostPreference` is the original
fallback. Clearing the pair leaves the other settings intact.

`page_is_unstyled()` reports eligibility for the enabled pair. Matching any
author `color`, `background-color` or `background-image` on the root or first
HTML body disables both replacements, including inline and legacy colour
hints. A descendant-only background can still contrast poorly with inherited
ink. The link and control system colours are unchanged. A bare link can
still inherit ink: the UA sheet does not assign it `LinkText`. Iframes take
their preference from the embedding element, independently of this opt-in,
and never inherit the pair.

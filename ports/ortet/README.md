# ortet

The raw Genet host. One window, one document, no chrome.

A genet is a whole clonal colony; an ortet is the original individual it
descends from. This is the reference individual of the engine: the one headed
port that proves Genet runs with **no Mere crate in its dependency cone**.
`support/ci/check_dependency_cones.py` (`assert_ortet_cone`) witnesses that on
every CI run, with synthetic Cargo-shaped positive controls over exact moved
names and the `cambium`/`pelt` prefixes, plus a clean allowed graph. The old
live controls over `document-canvas` and `cambium-genet-winit-host` retired
when those crates moved to Mere on 2026-09-03.

See `design_docs/2026-09-03_ortet_founding_plan.md`.

## Embedding a browser canvas

After Wasm initialization, `await start(canvas, address)` returns an
`OrtetMount`. An embedder may discard the handle. Removing the canvas tears
down its listeners, surface and document when the browser delivers the DOM
mutation. Call `mount.dispose()` to release them immediately. Moving the
canvas within its document, including into a shadow tree, preserves the mount.

Wheel pixels are CSS pixels. Lines default to 16 CSS pixels and
`mount.set_wheel_line_pixels(distance)` accepts a positive finite distance.
Page units use the canvas viewport width and height. A lost surface is rebound
to the current GPU device. Device replacement retains the document. The
browser-frame fixture exercises recovery and teardown in
[`tests/web/mount_lifecycle.html`](tests/web/mount_lifecycle.html).
[`tests/web/wheel_units.html`](tests/web/wheel_units.html) measures scroll
distances from rendered pixels, including a configurable line distance.

## Host ownership

Ordinary native launch drives one document in one window. Ortet holds the
selected session engine and maps winit events onto the session's input
vocabulary. Following a link spawns a document session for the new address.
Mere owns the product's tab interface, tiles, reader, protocol routing,
profiles, history and settings. WebDriver can retain separate scripted
browsing contexts behind this one native window.

## Usage

```
ortet --url <address> [options]
ortet --webdriver <port> --engine bole|vano [options]

  --url <address>      A file path, a file:// URL, or an http(s) URL.
  --engine <name>      Session engine: livery (default), bole, or vano.
  --webdriver <port>   Listen on IPv4 loopback for Classic WebDriver clients.
  --retain-nested-paint Try retained paint for one nested scrollport.
  --retain-root-paint  Try retained root-scroll paint in native Livery.
  --size <WxH>         Window size in physical pixels (default 960x640).
  --device-pixel-ratio <n>
                       Physical pixels per CSS pixel (default: the display's).
  --frames <N>         Present N frames, then exit once any receipt condition matches.
  --artifact <path>    Write the captured frame as a PNG and print its digest.
  --authoring-guide <x>,<y>
                      Draw box-model guides and the text caret at a viewport point.
  --expect-heading <text>
                       Require an exact heading in the captured session report.
  --timeout-ms <N>     Receipt completion deadline (default 10000ms).
  --actions <list>     Drive the document once, after its first laid-out frame.
  --help               Print the usage and exit.
```

### Classic WebDriver

Build with `cargo build -p ortet --features scripted-nova` to drive Bole or Vano.
A Bole-only build uses `--features scripted`. Launch the native executable with
`ortet --webdriver 4444 --engine bole` and create a session at
`http://127.0.0.1:4444/session` using the browser name `genet`. Passing port
zero selects a free port and prints the address. A native display is required.

The driver navigates real documents, evaluates synchronous and asynchronous
JavaScript in the selected document's own realm, dispatches keyboard, pointer
and wheel actions, and returns a PNG of the frame submitted to the native
window. The document reports its CSS viewport, native outer window dimensions and native pixel ratio. Each automation tab retains its own document and input state. Script
timeouts and implicit element lookup waits use the event loop. Top-level
navigation currently loads synchronously, so a page-load timeout is reported
when the loader returns. TLS uses the native fetch configuration.
Unsupported commands return WebDriver errors, including child-frame selection,
BiDi and input from touch or pen devices.

Web Platform Tests expect one physical pixel per CSS pixel. On a display with another scale, run
them with `--device-pixel-ratio 1`: at 2, every enlarged bitmap gets a soft edge that a reference
made of plain boxes doesn't have.

Exercise this interface with an external client on a native display:

```sh
python ports/ortet/tests/webdriver.py /path/to/ortet bole
python ports/ortet/tests/webdriver.py /path/to/ortet vano
```

### `--actions`

The bounded-run driving list. A person's hands are the real check for a headed
host; `--actions` is what lets a *machine* produce a receipt for the same
gestures. It is deliberately two verbs and no more — this is not a scripting
language, and it should not grow into one.

Steps are separated by `;`, each `<name>:<a>,<b>`:

| step             | effect                                                     |
| ---------------- | ---------------------------------------------------------- |
| `scroll:<dx>,<dy>` | `scroll_at` the viewport centre, so a nested scroller under that point takes it first |
| `click:<x>,<y>`  | a pointer press and release at a logical-pixel point, which activates a link the way a mouse does |

The list runs **once**, after the first frame has laid the document out, so a
click has real geometry to hit. Whatever the actions changed is what the next
frame — and therefore the captured receipt — shows.

### `--authoring-guide`

Pass viewport coordinates in CSS pixels to inspect the element under the point.
The frame shows its margin in orange, border in yellow, padding in green and
content in blue. Over rendered text, the magenta mark is the caret mapped
back to a byte in the live DOM. The guides follow the document's transforms
and scroll offsets. Pair the flag with `--artifact` to capture the same view.

### `--retain-root-paint`

Opt in to reusing native Livery document paint when root scroll changes.
Ortet places the existing fragment at the new offset and refreshes it when
the document's paint generation changes. Pages with images, child frames,
paint layers, or active editing use the ordinary frame path.
`--timing-json` records root paint translations and renderer fragment lowerings.

### `--retain-nested-paint`

Opt in to retaining the contents of one rectangular `overflow: auto` scroller
in native Livery. The clip, its decoration and surrounding paint stay in the
outer scene while Ortet moves the content fragment. The outer page must be
at its scroll origin. Additional clips, layers, images, sticky positioning, zoom and
session overlays use the ordinary frame path. `--timing-json` records
`nested_paint_translations` and the renderer's total `fragment_lowers`.

### `--expect-heading`

An optional completion condition for a bounded receipt. Ortet reads the
selected session's engine-owned `ContentReport` and requires an exact matching
heading on the frame it captures. With `--frames`, that count is the minimum
presentation budget. Without `--frames`, `--artifact` is required and the host
sleeps until a timer or external completion wakes it. `--timeout-ms` bounds
either form. This is a completion probe for a scripted fixture, not a page
automation language.

## Accessibility

On native platforms Ortet installs `genet-winit`'s AccessKit bridge before
showing its window and publishes the Livery session's current semantic tree.
There is no accessibility command-line action syntax: platform assistive
technology sends normal AccessKit actions, which Ortet routes through the
session's existing focus, scroll, and pointer paths.

For the article fixture, probe the heading named `Ortet` and the hyperlink
named `Field notes`. The document root is preserved as the session supplies it;
Ortet does not rename it from the heading. Ortet logs
`[ortet] accessibility bridge installed` when the native adapter is live.

Windows receipt, 2026-09-05: source
`28fee14166580c19df464fa26845e2b998d9d75e` built
`debug/ortet.exe` with SHA-256
`71E3CC1F4750191128D785F6035265A80C2A1EE05905DC2881E92812D2494B1D`.
The UIAutomation probe found the Document, `Ortet`, and `Field notes`; focused
the link; re-acquired the rotated tree; invoked the link; and observed the
`Field notes` heading in `notes.html`. The probe and its logs are in
`C:/Users/mark_/Code/scratch/genet-k6-ortet-20260905/`.

## Receipts

`--frames N --artifact out.png` presents N frames, composes the last one into a
texture ortet owns, reads it back, writes the PNG, prints the frame digest, and
exits non-zero on a blank frame. That is what CI and a plan can cite; a person
looking at the window is confirmation, not the gate.

```
cargo run -p ortet -- --url ports/ortet/examples/article.html \
    --frames 3 --artifact /tmp/ortet_article.png
cargo run -p ortet -- --url ports/ortet/examples/article.html \
    --frames 3 --artifact /tmp/ortet_scrolled.png --actions 'scroll:0,240'
```

The O5 scripted acceptance runner builds one exact-source Bole/Vano binary and
runs the static input/timer/microtask, bounded timeout, delayed fetch, Worker,
and stale-session cases through the native host:

```powershell
./support/ci/run_ortet_scripted_native_receipt.ps1 `
    -ArtifactDir C:\path\to\ortet-o5-receipt
```

Each positive case writes its log, PNG, SHA-256, completion pixel and, for live
resources, ordered server events. The timeout case must exit unsuccessfully
with its configured deadline in the log.

The native WebGL receipt uses the selected Bole/Vano engine and the window's
own GPU device. It checks canvas creation, context identity across drawing-buffer
resize, and exact page/canvas/overlapping-DOM pixels at the reported display scale:

```powershell
./support/ci/run_ortet_webgl_receipt.ps1 `
    -ArtifactDir C:\path\to\ortet-webgl-receipt
```

This runner requires clean source checkouts and records dependency revisions,
lock/config hashes, and unchanged source identities before and after execution.
The supported composition path covers plain canvases with opaque, ungrouped
scene content. At high DPI the combined logical-resolution image is upscaled;
ancestor clipping, transforms, opacity groups and full WebGL conformance remain
outside this receipt.

The digest is FNV-1a over the frame's RGBA bytes (`RgbaFrame::digest`), so two
runs of the same address on the same machine agree, and a run whose content
moved does not. Every run also prints `settled at <address>`, which is the
address it *ended* on: it differs from the one it started on exactly when a link
was followed, so a navigation receipt needs nothing else to be legible.

Note that an in-page `#fragment` link never reaches the host. `genet-livery`
scrolls to the element itself and reports `ClickOutcome::Scrolled`
(`components/genet-livery/src/document/selection.rs:253`), which arrives here as
`SessionClick::Handled`. Only a cross-document href becomes
`SessionClick::Navigate` and replaces the session. Both are visible in the
receipts: the fragment run's digest moves while its address does not, and the
cross-document run's does both.

## The fixture

`examples/article.html` is a script-free article with a linked stylesheet, an
image, an in-page `#` link and a link to a second local document
(`examples/notes.html`). One receipt over it exercises fetch, layout, paint and
navigation at once. `examples/mark.png` is generated, not borrowed — a 48x48
gradient written byte by byte.

# genet

genet is a prototype web/UI engine derived from [Servo](https://servo.org) and
rebuilt around an owned Rust web stack: Livery for CSS, Buckram for layout,
pluggable script runtimes, and wgpu presentation. Servo remains upstream
reference material rather than a runtime dependency.

<p align="center">
  <img src="assets/screenshots/ortet-page.png" alt="Ortet presenting the merelyllc.com home page: one window, one document, no chrome" width="900"><br>
  <sub>Ortet, the raw host in this repository, presenting a live page through Livery and Buckram.</sub>
</p>

| | |
|---|---|
| <img src="assets/screenshots/pelt-gemini.png" alt="A Gemini capsule rendered as a native typographic document inside the Pelt workspace"> | <img src="assets/screenshots/pelt-scripted.png" alt="The scripted profile running a page whose DOM is rebuilt live by JavaScript, the engine control reading Scripted"> |
| <sub>The smolweb lane: a Gemini capsule as a native document.</sub> | <sub>The scripted profile: a live DOM driven through genet-runtime.</sub> |

The two smaller images are from Pelt, the reference browser, which now lives
in Graphshell.

## Status (2026-11-30)

Active prototype. The workspace contains the engine, shared engine contracts,
conformance harnesses and the Ortet host. Publication is set per package.

- Livery/Buckram is the sole HTML style and layout route. It owns retained
  layout, hit testing, nested scrolling, selection, resources, and scene
  production. Remote http(s) loading is on by default through netfetcher.
- Scripting is an engine-neutral seam with three working backends: Vano
  (Genet's fork of Nova, the primary native engine), Bole (Genet's fork of
  Boa: pure Rust, wasm, and the conformance oracle), and Piccolo (Lua).
- The scripted tier carries Shadow DOM, custom element reactions, dedicated
  Workers, iframes, Selection and Range, MutationObserver, XMLHttpRequest,
  WebSocket, WebRTC, and WebGL over wgpu. Each has its own plan and measured
  boundary in the documentation index. None is claimed complete.
- Networking is in the tree: `netfetcher` (Fetch) over `genet-wire` (HTTP and
  WebSocket carriage), `genet-sri` (Subresource Integrity), and `genet-rtc`
  under `genet-webrtc`. The wire crates arrived from Murm on 2026-11-08.
- Ortet is the raw host: one window, one document, no chrome, with frame
  capture and driven actions. It is script-free by default; the `scripted`
  and `scripted-nova` features add the Bole and Vano sessions. The raw web
  target remains open in its
  [founding plan](design_docs/2026-09-03_ortet_founding_plan.md).
- Pelt, the Cambium toolkit, and Workbench left this repository on
  2026-09-03 and now live in
  [Graphshell](https://github.com/merely-made/graphshell). They consume
  genet's DOM, host, layout, paint, accessibility and input contracts from
  there; the direction stays one-way.
- Consumed as the engine layer by Graphshell's host toolkit and by the
  Turnstone, Woodshed and Knot Editor apps. Rendering lowers into the sibling
  [netrender](https://github.com/merely-made/netrender) repo.

Start with the [documentation index](design_docs/DOC_README.md#current-engine-work-2026-09-07)
for current work and its next proof. New plans live in `design_docs/`; selected
engine execution plans remain in the older `docs/` corpus. Dated historical
receipts retain their original source and scope.

## Use

Builds with cargo on the pinned toolchain (`rust-toolchain.toml`) on a stock
Windows setup. The default member is `ports/ortet`, the raw engine host: one
window, one document, no chrome, and no Mere crate in its dependency cone.
Pelt, the reference browser, lives in Graphshell.

```sh
cargo build

# Script-free HTML through Livery/Buckram (file://, bare paths, http(s))
cargo run -p ortet -- --url <url-or-file>

# A self-driven receipt: present three frames, capture the last, print its digest
cargo run -p ortet -- --url ports/ortet/examples/article.html \
    --frames 3 --artifact ortet_article.png
```

The scripted sessions are opt-in features:

```sh
cargo run -p ortet --features scripted -- --url <url-or-file> --engine bole
cargo run -p ortet --features scripted-nova -- --url <url-or-file> --engine vano
```

`ortet --help` lists the window size, frame count, artifact and `--actions`
options; `ports/ortet/README.md` documents them.

```sh
cargo test --workspace                 # unit/lib tests
cargo run -p genet-wpt -- run <subset> # WPT crash-smoke, e.g. css/CSS2/floats
```

## License

genet is a derivative of Servo and is MPL-2.0 throughout: every file Mark
wrote carries Exhibit A, and Servo's files keep Servo's. Third-party code
retained under its own terms (the vendored patches, `hyper_serde`,
`malloc_size_of`, the WPT and Blink corpora) are listed in
[LICENSES.md](LICENSES.md). The one derivative that kept an upstream notice,
`meristem` from Xilem, left with Cambium on 2026-09-03; its notice obligation
travelled with it. Published crate versions keep the grant they
shipped with; MPL-2.0 ships at each crate's next functional bump.

## Local checks

Enable the commit checks with `prek install --allow-missing-config`; run
`prek run --all-files` alongside the existing local gates. Check definitions
live in `.pre-commit-config.yaml`, with source-size exclusions and exceptions
in `line-ceiling.toml`. Shared house style and rollout: `mere/design_docs/mere_docs/implementation_strategy/2026-10-30_house_style_plan.md`.

---

*This README was generated by AI and will be edited by the author upon
release.*

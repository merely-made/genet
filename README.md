# genet

Genet is an experimental web and UI engine derived from
[Servo](https://servo.org) and rebuilt around an owned Rust stack: `livery` for
CSS, `buckram` for layout, pluggable script runtimes, and `wgpu` presentation
through [Netrender](https://github.com/merely-made/netrender). Servo remains
upstream reference material rather than a runtime dependency.

<p align="center">
  <img src="assets/screenshots/ortet-page.png" alt="Ortet presenting the merelyllc.com home page: one window, one document, no chrome" width="900"><br>
  <sub>Ortet, the raw host in this repository, presenting a live page through Livery and Buckram.</sub>
</p>

| | |
|---|---|
| <img src="assets/screenshots/pelt-gemini.png" alt="A Gemini capsule rendered as a native typographic document inside the Pelt workspace"> | <img src="assets/screenshots/pelt-scripted.png" alt="The scripted profile running a page whose DOM is rebuilt live by JavaScript, the engine control reading Scripted"> |
| <sub>Smolweb document lane rendered inside Pelt.</sub> | <sub>Live scripted DOM driven through `genet-runtime`.</sub> |

(Pelt and the GUI toolkit now live in
[Cambium](https://github.com/merely-made/cambium); the host layer lives in
[Graphshell](https://github.com/merely-made/graphshell).)

## Status

Experimental prototype; active plans, WPT censuses, and per-feature boundaries
are indexed in [`design_docs/DOC_README.md`](design_docs/DOC_README.md).

- **Style and layout:** `livery` and `buckram` handle retained CSS, layout, hit
  testing, nested scrolling, selection, resources, and scene generation.
- **Script backends:** engine-neutral `script-engine-api` with three backends:
  [Vano](https://github.com/merely-made/vano) (`genet-vano`, Nova fork, primary
  native JS engine), [Bole](https://github.com/merely-made/bole) (`genet-bole`,
  Boa fork, pure-Rust/wasm JS and conformance oracle), and
  [Didgeridoo](https://github.com/merely-made/didgeridoo) (`genet-didge`,
  piccolo fork, sandboxed Lua).
- **Web platform tiers:** scripted DOM carries partial, plan-scoped
  implementations of Shadow DOM, custom elements, dedicated Workers, iframes,
  Selection/Range, MutationObserver, IndexedDB (`genet-idb`), XHR, Fetch
  (`netfetcher` over `genet-wire` and `genet-sri`), WebSocket, WebRTC
  (`genet-webrtc` over `genet-rtc`), WebAssembly in pages (`genet-wasm`), and
  WebGL over `wgpu` (`genet-webgl`).
- **Hosts:** `ports/ortet` is the minimal single-window, chrome-free host in
  this repository; `ports/genet-wpt` runs Web Platform Tests. Consumed by
  Cambium, Graphshell, Inker, Turnstone, Woodshed, Knot Editor, Cleromancy, and
  Isocosm.

## Build and run

Builds on stable Rust (`rust-toolchain.toml`, MSRV 1.97.1). `ports/ortet` is
the default member and pulls zero Mere crates:

```sh
cargo build
cargo run -p ortet -- --url <url-or-file>
cargo run -p ortet -- --url ports/ortet/examples/article.html --frames 3 --artifact ortet_article.png

# Opt-in scripted sessions
cargo run -p ortet --features scripted -- --url <url-or-file> --engine bole
cargo run -p ortet --features scripted-nova -- --url <url-or-file> --engine vano

# Tests and WPT runner
cargo test --workspace
cargo run -p genet-wpt -- run css/CSS2/floats
```

The web platform tests are in [paredros](https://github.com/merely-made/paredros),
cloned beside this repository.

Enable commit hooks with `prek install` and run `prek run --all-files`.

## License

MPL-2.0. Per-file Genet and Servo notices are recorded in
[`SOURCE-NOTICES.md`](SOURCE-NOTICES.md), and retained third-party components
and test corpora are listed in [`LICENSES.md`](LICENSES.md).

---

*This readme is periodically refreshed with an automated workflow. I edit as needed but take it with a grain of salt!*

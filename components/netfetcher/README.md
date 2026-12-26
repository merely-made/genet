# netfetcher

A portable, off-UI-thread **WHATWG Fetch** network engine for the Mere ecosystem.
It is Servo's `net` made portable: the Fetch algorithm (CORS, cookie jar, HTTP
cache, redirects, HSTS, mixed-content upgrade, CSP hooks, content-encoding,
Subresource Integrity, referrer policy) lifted off Servo's `ipc-channel` /
resource-thread coupling and exposed as a directly callable async **library**,
plus an HTTP/3 lane and a modern rustls stack.

netfetcher is a network *organ*: a sibling crate the Mere host drives on a
background tokio runtime and hands bytes back to renderers. It covers http(s),
ws(s), and data: URLs. Smolweb protocols are a separate engine
([`errand`](https://github.com/mark-ik/errand)); the host's loader actor routes
http(s) to netfetcher and smolweb schemes to errand.

**Made with AI**

- Package: `netfetcher` (single crate, not a workspace)
- Version: `0.0.0` (`publish = false`)
- Edition: 2024
- License: MPL-2.0 (lineage from Servo's `net`)
- Repository: <https://github.com/merely-made/genet>

## What it is for

The Mere host owns networking. It runs netfetcher off the UI thread (in a
fetcher-pool worker) and feeds resulting bytes to render engines. Renderers stay
byte-consuming: the JS `fetch()` binding calls netfetcher *through the host*
rather than by linking it directly into the renderer's core.

Consumers outside this repository use a `git`/`branch` dependency on it:

- Graphshell's fetch crate (`host/crates/system/fetch`, package `mere-fetch`)
  and Turnstone: page loads, favicons, feeds and downloads. The fetch crate
  routes http(s) here and smolweb schemes to errand, on a tokio runtime, and
  owns the stores for a profile.
- Inker's document lanes (`crates/system/document-lanes`): what the pages in
  the engines ask for.

In this repository:

- `ports/genet-wpt`: an **optional** dependency behind a `netfetch` feature
  (off by default), used to back the runtime's `FetchHandler` seam so `fetch()`
  and remote `static https://...` documents load over this engine.
- `ports/ortet`: a plain dependency, backing the raw host's http(s) fetch lane
  behind `LocalFetcher::with_fallback`. The genet engine components themselves
  stay byte-consuming.

The dependency direction is one-way: hosts consume netfetcher; netfetcher does
not depend on them.

## Status

Implemented and unit-tested through the planned v1 ladder, plus refinements
landed since the original increment work:

- **1** h1/h2 GET/POST over hyper + rustls; redirects (follow / error / manual);
  streaming bodies with on-the-fly `Content-Encoding` decode (gzip, deflate,
  brotli, zstd).
- **2** RFC 6265bis cookie jar; RFC 9111 HTTP cache (freshness, `Vary`, `ETag` /
  `Last-Modified` revalidation, invalidation), split by the site being visited,
  in memory or on disk.
- **3** cross-origin model: response tainting (`Basic` / `Cors` / `Opaque`),
  CORS (simple + preflight + response-header filtering, with a preflight cache),
  HSTS, mixed-content auto-upgrade, SameSite; a CSP `connect-src` hook.
- **4** HTTP/3 via Alt-Svc: kept offers and shared connections (quinn + h3, in
  `genet-wire`), with h1/h2 while a connection opens and after one fails.
- **5** WebSocket (`ws://` / `wss://`).

Refinements landed since the increment ladder (from git history):

- `data:` URL processor (WHATWG) with a minimal MIME parser/serializer.
- Subresource Integrity verification through `genet-sri`, the routine
  `<script integrity>` shares (sha256 / sha384 / sha512, strongest-present wins;
  standard or URL-safe base64).
- Referrer engine: `Referer` header computation under W3C Referrer Policy,
  recomputed per redirect hop.
- Default `User-Agent`; `Content-Length: 0` for bodyless POST/PUT; `Origin` on
  unsafe methods and on requests that read across origins, as far as the
  referrer policy lets it.
- Arbitrary HTTP method tokens (`Method::Other`).
- Opt-in `accept-invalid-certs` for local test harnesses.
- Range requests, answered from a complete kept answer when there is one, and
  cache-on-read streaming of cacheable responses.
- Compression is asked for: `gzip, deflate, br, zstd` over https and to this
  computer, `gzip, deflate` in the clear. `Accept` follows the destination.
- `Cross-Origin-Resource-Policy`, and `Clear-Site-Data` for cookies and the cache.
- A filter that may refuse a request or change its address (`RequestFilter`), asked
  again after every redirect.
- `Response::unreached` says why a request got no answer (`WireError`). A page learns only
  that it failed.
- Proxies, private name lookup and offline mode, chosen for the whole process with
  `Network::shared().choose(…)`. Offline, any kept answer is used, however old.

Native-focused. The h3 and WebSocket lanes are native-only (excluded from wasm
builds via `#[cfg(not(target_arch = "wasm32"))]`); a wasm build would bind the
browser's `fetch` / `WebSocket`.

Deferred: keeping 206 answers, `No-Vary-Search`, `stale-while-revalidate`, and
connections split by the site being visited. The WPT suites run through
`ports/genet-wpt` with its `netfetch` feature; unit tests use an offline mock
server (`mockito`), scripted transports and in-process test servers.

## Usage

```rust
let req = netfetcher::Request::get("https://example.org/".parse()?);
let cx  = netfetcher::FetchContext::permissive();
let res = netfetcher::fetch(req, &cx).await;   // real h1/h2/h3 response
```

`Request` carries Fetch-algorithm concepts rather than wire-level `http` types:
`url`, `method`, `headers`, `body`, `mode`, `credentials`, `redirect`, `origin`,
`visited_page`, `destination`, `cache`, `referrer`, `referrer_policy`, and
`integrity`. The response body is a `ResponseBody` stream of decoded chunks;
`Response::bytes` collects the whole thing. `Response::cache_state` says whether
an answer was kept or checked again.

`visited_page` is the page a person has open, and it decides whose kept answers
a request sees. Without it, and without `Destination::Document`, nothing is kept.
The host's `ResourceRequest` carries it across the engine boundary.

`destination` says what the answer is for. It sets `Accept`, splits the cache
for frames, and decides what happens to `http` addresses on an https page:
pictures, audio and video are asked for over https, anything else is blocked.

A page may not read what the network said about an opaque answer, but the host
showing a picture has to. `Response::internal_status` and `internal_headers`
give the host both.

`FetchContext::filter` is asked about every address before anything is looked up or
sent, kept answers included. A refused request is a network error, and
`Response::filtered` holds the address that was refused, which can be one that a
redirect led to. [`filter-lists`](../filter-lists/README.md) is such a filter.

`FetchContext` is the caller-owned bundle of policy and pluggable storage that
the Fetch algorithm threads through (cookie jar, HTTP cache, HSTS store, Alt-Svc
store, preflight cache, CSP checker, request filter). Storage is behind traits so the host can
back it with persona- or session-scoped partitions; the seams take `&self` and
use interior mutability, so one shared `&FetchContext` can both read and record
during a fetch and is `Send + Sync`. An `Arc` of a store is a store, so several
contexts can share one. The cookie jar, HTTP cache, HSTS store and Alt-Svc store
have `clear`. The cookie jar, HSTS store and Alt-Svc store can also forget one
site (`forget_site`, with the name `registrable_domain` gives), and the HTTP
cache a part of itself (`forget`). `InMemoryCookieJar::remove` takes one cookie
away by its `CookieId`. `third_party_cookies` says whether requests to other
sites than the visited one carry and set cookies.

`DiskHttpCache` keeps answers in a folder the host names, within a limit the
host may change at any time. Drop it, or call `flush`, before the process ends:
one thread writes the files. `SavedAltSvc` writes its file when `save` is called.
The design is in the
[page cache plan](../../design_docs/2026-12-23_page_cache_plan.md).

### Public API

Re-exported from `src/lib.rs`:

- Entry point: `fetch`.
- Request types: `Request`, `Method`, `RequestMode`, `Credentials`,
  `RedirectMode`, `CacheMode`, `Destination`, `ReferrerPolicy`.
- Response types: `Response`, `ResponseBody`, `ResponseType`, `CacheState`,
  `Internal`.
- Context and seams: `FetchContext`, `CookieStore`, `CspChecker`, `AllowAllCsp`,
  `SameSiteContext`, `RequestFilter`, `NoFilter`, `Asked`, `Verdict`.
- Storage backends: `InMemoryCookieJar`, `HttpCache`, `InMemoryHttpCache`,
  `DiskHttpCache` (native-only), `NoHttpCache`, `CacheKey`, `StoredResponse`,
  `HstsStore`, `InMemoryHsts`, `AltSvcStore`, `InMemoryAltSvc`, `SavedAltSvc`,
  `H3Offer`, `PreflightCache`, `InMemoryPreflightCache`.
- Network: `Network`, `WireError`, `CertificateFault`, `ProxyFault`, and all of
  `genet-wire` as `wire`.
- Transport seam: `Transport`, `WireRequest`, `H3Route`, `RawResponse`,
  `TransportFuture`, `NoTransport`, `BodyStream`; with the `hyper-transport` feature (default),
  `DefaultTransport` (webpki roots; it has no way to turn verification off)
  and `WireTransport`, which adapts a host-built `genet_wire` engine.
- WebSocket (feature `websocket`, native-only): `WebSocket`, `WsMessage`,
  `connect_websocket`.

## Features and the authority split

The Fetch semantics Genet owns are unconditional. The wire is behind features,
all on by default: `hyper-transport` (hyper 1 over rustls, one process-wide
pool, the transport every `FetchContext::permissive()` starts with), `h3` (the
HTTP/3 lane the default transport uses for a site that offered it) and
`websocket`. `private-names`, off by default, adds name lookup over HTTPS for a
host that offers it. A host supplies its own `Transport` through
`FetchContext::with_transport` to own connection pooling, TLS, trust anchors,
client certificates and timeouts. `cargo check --no-default-features`
builds the semantics with no transport at all; CI's dependency-cone witness
asserts that build reaches no transport crate.

## Module map

All source lives under `src/` (single-crate library, no workspace members).

| Module | Role |
| --- | --- |
| `lib.rs` | Crate root, module declarations, public re-exports. |
| `fetch/` | The Fetch entry point and main algorithm: redirects, the cache step, the network step, headers, mixed content, preflight, CORS and integrity at the end. |
| `request.rs` | The Fetch-spec `Request` type and builder. |
| `response.rs` | The Fetch-spec `Response` and the streaming `ResponseBody`. |
| `context.rs` | `FetchContext` and the pluggable policy/storage seams. |
| `transport.rs` | The transport seam: `Transport`, `WireRequest`, `RawResponse`, `NoTransport`. |
| `transport/hyper.rs` | The default transport (feature `hyper-transport`): hyper client, rustls, the h3 lane. |
| `filter.rs` | The seam for a filter that refuses requests or changes their address. |
| `cors.rs` | Response tainting, CORS simple/preflight, preflight cache. |
| `cookie_jar.rs` | RFC 6265bis cookie jar. |
| `cache.rs`, `cache/` | RFC 9111 HTTP cache: keys, rules, variants and ranges, and the stores in memory and on disk. |
| `hsts.rs` | HSTS store and upgrade logic. |
| `referrer.rs` | `Referer` computation under W3C Referrer Policy. |
| `decode.rs` | On-the-fly `Content-Encoding` decode stream. |
| `data_url.rs` | `data:` URL processing + minimal MIME parser. |
| `altsvc.rs`, `altsvc/` | Alt-Svc stores for HTTP/3 discovery, in memory and in a file. |
| `websocket.rs` | WebSocket over `ws://` / `wss://`; native-only. |

## Build, run, and test

Standard Cargo; no special toolchain, build script, or environment needed.

```sh
cargo build            # build the library
cargo build --release  # release build
cargo test             # run the test suite
```

The tests (`#[test]` and `#[tokio::test]`) run offline against `mockito`,
scripted transports and in-process test servers. HTTP/3 is tested in
`genet-wire`. There are no `[[bin]]` targets or `examples/`.

## Dependency stack

Key pins from `Cargo.toml`:

- Transport: `genet-wire`, which owns `hyper`, `rustls`, `quinn` and `h3`. Without the
  transport features only its types are used, and it brings nothing but `url`, `bytes`, `http`
  and `futures-util`.
- Page cache: `sha2` 0.11 (fingerprints and checksums), `serde` 1 and `postcard` 1
  (heads of kept answers, saved offers).
- Subresource Integrity: `genet-sri` (sha2, base64); `base64` 0.22 for `data:` URLs.
- Async: `tokio` 1 (multi-thread runtime), `futures-util` 0.3, `tokio-util` 0.7.
- Body decode: `async-compression` 0.4 (gzip, zlib, brotli, zstd).
- Cookies and dates: `cookie` 0.18, `time` 0.3, `httpdate` 1.
- Public Suffix List: `psl` 2.
- Dev: `mockito` 1, `flate2` 1 (gzip test fixtures), `tempfile` 3,
  `tokio-tungstenite` 0.30 (WebSocket test server).

## Design and plan

The full design (scope, the de-IPC extraction strategy, the dependency stack,
layering, and open questions) lives in the Mere workspace, which owns it:

> `mere/design_docs/archive_docs/2026-06-09_completed_plans/2026-05-25_netfetcher_plan.md`
> (the plan is complete).

Open question #1 (whether `Request` thin-wraps the `http` crate instead of owning
its own types) is deferred; for now netfetcher owns its Fetch types.

## License

MPL-2.0 (lineage from Servo's `net`).


Wire ownership (2026-10-14): the default HTTP/1-2-3 and raw WebSocket
connector delegate to `genet-wire`; Fetch and browser WebSocket policy remain
here. `WireTransport` adapts a host-selected engine with explicit trust and
pool partitioning. The public crate name/version, default feature names and
Fetch/WebSocket entry points are unchanged. See
`genet/design_docs/archive_docs/2026-11-03/2026-10-14_netfetcher_wire_adoption_plan.md`.

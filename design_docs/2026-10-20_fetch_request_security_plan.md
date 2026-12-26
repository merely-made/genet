# Fetch and request-security conformance

**Status (2026-11-28).** P0 and P1 are on main via `5ae8455ff15`. P2 covers
eager iframes owned by the top document. The request-policy change
(`4b78e564425`), host HTTP loader (`e1be7c7e660`), terminal response policy
(`6a91c93f556`) and later `src` navigation (`6c7959b80b0`) are on main.

The November 24 matched Fetch Metadata iframe file reached 1/18 on both
engines before and after the `src` change. Both timed out with 16 assertions
unrun. P2 still needs nested, lazy and asynchronous iframe acquisition,
the other element destinations (including image buttons), and completed
server-mode WPT files. P3 Fetch Metadata and P4 Fetch API residuals remain
open. CSP has its own lane. [Progress](#progress) records the October and
November comparisons with their exact sources and host configurations.

**2026-12-23.** Every request names the page it comes from. Until then a page could
read other sites' private answers by choosing its own referrer
([F11](#f11-the-network-layer-took-a-pages-origin-from-its-referrer-2026-12-23)).

**2026-12-24.** Requests past the host's limit wait for their turn. They failed until then
([F12](#f12-requests-past-the-hosts-limit-failed-2026-12-24)).

**2026-12-26.** Script elements, module scripts, workers and `importScripts` load as requests
of the page or worker that asks, with the mode, credentials, integrity value and referrer
policy that the standard gives them. That is the script part of P2, built as P3 and P6 of the
[page modules plan](2026-12-23_page_modules_plan.md).

**2026-12-26.** P3 is built. Requests carry `Sec-Fetch-*`, and a page load names the page whose
link, form or frame started it. Until then every page load counted as typed by the person, so a
link on another site opened a page with its `SameSite=Strict` cookies
([F13](#f13-every-page-load-counted-as-typed-by-the-person-2026-12-26)).

Mark's brief, 2026-10-20 (ledger, "Conformance targets, 2026-10-20"): asked
which conformance targets get briefed next against the 2026-09-29 Vano census
(33,824 of 144,238 subtests passing), he answered **"Fetch and request security
cluster (Recommended),WebCrypto,Component model"**. This is the first of those
lanes. Scope: `fetch`, `referrer-policy`, `mixed-content`,
`content-security-policy`, `upgrade-insecure-requests`, on the qualified
netfetcher wire adoption
([plan](archive_docs/2026-11-03/2026-10-14_netfetcher_wire_adoption_plan.md)) and the Streams
reader-backed Fetch seam ([plan](2026-11-03_streams_frontier_plan.md)). Engines:
Boa and Vano (Nova), both gated; zero lost passes on either.

Evidence lives in `Code/testing/genet/fetch-security/` (frozen runner, maps,
logs). Census source:
`Code/testing/genet/design_docs/receipts/2026-09-29_vano_wpt_census/outcomes.json.gz`.

## Findings (2026-10-20)

### F1. The census measured these directories in disk mode, which cannot pass most of them

The census ran `disk_mode: true` (`provenance.json`). Every generated
`security-features` file needs a server-side Python handler to echo what the
server saw, so disk mode fails them by construction.

| Directory | Census files (all-pass / total) | Census subtests | Files needing a handler or https |
|---|---:|---:|---|
| `fetch` | 86 / 646 | 2,016 / 7,439 | 61 non-pass files name a `.py`/`.headers` handler; 176 are `.https.`; 133 are worker variants |
| `referrer-policy` | 1 / 1,390 | 2 / 8,448 | 1,378 of 1,389 non-pass files use `security-features` handlers |
| `mixed-content` | 0 / 388 | 2 / 2,281 | 387 of 388 are `.https.` |
| `content-security-policy` | 64 / 846 | 175 / 3,748 | 330 use handlers, 218 `.https.`, 259 observe `securitypolicyviolation` |
| `upgrade-insecure-requests` | 0 / 197 | 0 / 1,000 | 197 of 197 are `.https.` |

The frozen runner's server-mode "before" maps, same box, jobs 1, subtests passed
over total (Vano / Boa), against the census:

| Directory | Census (disk, Vano) | Server mode, Vano | Server mode, Boa |
|---|---:|---:|---:|
| `referrer-policy` | 2 / 8,448 | 389 / 8,456 | 391 / 8,466 |
| `mixed-content` | 2 / 2,281 | 545 / 2,281 | 545 / 2,281 |
| `upgrade-insecure-requests` | 0 / 1,000 | 154 / 1,000 | 154 / 1,000 |
| `fetch` | 2,016 / 7,439 | 2,292 / 5,436 | 2,405 / (see map) |
| `content-security-policy` | 175 / 3,748 | 1,359 / 3,643 | 1,369 / 3,655 |

Totals differ because a file that now runs reports its subtests and a file that
times out reports fewer; compare maps, not these sums, across modes.

So the census is a floor, not a gap. A same-mode sample says the same for
`fetch`: `fetch/api/basic` scores 175/709 in the census and **309/408** in server
mode on the frozen runner (log
`fetch-security/logs/sample_fetch_api_basic_nova.log`; 36 of its 69 files error, 32 of them
`.worker.` variants that stop on "Worker cancellation is unsupported", which
is the Workers lane's residual, not this lane's). Every claim of progress here
therefore compares server-mode maps from a frozen runner and a candidate
runner, never the census.

### F2. What the runner's server lacks

The server is not the gap. This box already has everything `wpt serve` needs:
the WPT hosts entries (`www1`, `www2`, the punycode IDN host), Python 3.11,
the certificate store under `wpt/tests/tools/certs` in paredros, and `wpt serve`
answers on http 8000, https 8443/8444, ws, wss and h2 9000 (probed with `curl`
against `www1.web-platform.test` on both schemes, 2026-10-20).

What the **runner** lacks, with the evidence:

1. **No https document origin.** `ServerCtx` carries one plain-http origin
   (`ports/genet-wpt/src/net.rs`, `ServerCtx::origin`); `.https.` and `.h2.`
   files are loaded from `http://web-platform.test:8000`. A probe from that
   page reports `window.isSecureContext` as `undefined`. `PAGE_ORIGIN` is a
   process-wide `OnceLock` (`net.rs:167`), so cross-origin detection, the
   `Origin` header, `secure_context` for mixed-content and WebSocket all key on
   one origin for the whole run. Mixed-content (387/388 files), upgrade-insecure
   (197/197), 218 CSP files and 176 fetch files are `.https.`.
2. **No initial-document response headers.** `do_get_document` keeps the body,
   content type and final URL, and drops the rest (`net.rs:215`). Header-delivered
   policy (`*.http-rp` referrer-policy, mixed-content and UIR files, CSP
   `.headers` files) has no way in.
3. **No load or error events for script-created `img`, `script` or `link`
   elements.** Probes in server mode: `iframe` fires `load`; `img` (same-origin
   and cross-origin, http and https), `script` (same- and cross-origin), a
   stylesheet `link`, and an `img` that 404s fire **nothing** and the file hits
   `harness-timeout`. The runtime has `__dispatchFrameLoad` and a
   parser-script `__dispatchScriptLoadError` and no other element load path
   (`script-runtime-api/dom/bootstrap.js:5950-5958`). This is why the
   `img-tag`, `script-tag`, `script-tag-dynamic-import`, `a-tag`, `svg-a-tag`
   cases of the generated files time out (sample: `referrer-policy/gen/top.meta/always`,
   6 of 12 files `harness-timeout`).
4. `window.isSecureContext` is not defined.

### F3. A real transport defect, root-caused: https bodies without `Content-Length`

In server mode a `cors` `fetch()` or XHR to an https URL rejects with `TypeError:
Failed to read response body` / `Network Error`, while the same request over
http succeeds (sample: `referrer-policy/gen/top.meta/always/fetch.http.html` 6/12,
`xhr.http.html` 6/12; the six failures are exactly the `*-https` cases).
`wptserve` answers close-delimited HTTP/1.1 over TLS and closes the socket without
a TLS `close_notify` (`curl -v`: "server closed abruptly (missing close_notify)",
"no chunk, no close, no size"). A controlled probe with the same URL:
`?pipe=header(Content-Length,3)` over https reads fine; without it, the body read
fails. The strict check is in the wire engine (`murm-wire`'s rustls/hyper client at
the pinned `f9fe850`); netfetcher only receives the failed body stream. Browsers
and `curl` treat a close without `close_notify` on a close-delimited body as end
of body. This is a wire-adoption residual, found because the old `?wss` and plain
http paths never exercised it. The fix is in Murm, outside this repository.

### F4. Referrer policy: the engine is half there

`netfetcher::referrer` already computes the `Referer` per redirect hop for all
eight policies and honours a `Referrer-Policy` on redirect responses
(`referrer.rs`; `fetch/mod.rs`). The runtime's `fetch()` and XHR pass
`referrer` and `referrer_policy` strings from the JS `Request` through
`FetchRequest` (`ports/genet-wpt/src/net.rs:382-397`). Missing is the
**document's policy container**: the referrer policy delivered by `<meta
name=referrer>` and the `Referrer-Policy` header, inherited by `srcdoc`/`about:blank`/blob
children and workers, and the `referrerpolicy` attributes. Today `frames.rs`
tracks only the iframe attribute and `ancestor_origins` masking
(`frames.rs:994-1004`, `:216`). The runner's `ResourceRequest` for host loads
carries `referrer`/`referrer_policy` fields (`genet-host-api/lib.rs:139`) but no
production caller computes them from the document.

### F5. Mixed content and upgrade-insecure-requests

netfetcher has one blocking-split function (`fetch/mixed_content.rs`): in a
secure context an `http` target is upgraded for image/audio/video and blocked for
the rest, and HSTS upgrades first. It reads `request.origin` for "secure", so it
inherits F2.1. It has no notion of the document's CSP-delivered
`upgrade-insecure-requests` and `block-all-mixed-content`, of the `Upgrade-Insecure-Requests`
request header, or of the Mixed Content Level 2 split between "upgradable" and
"blockable". The fetch()/XHR rows are reachable with a two-directive
policy parse; the element rows are F2.3.

### F6. Content Security Policy does not exist

`grep` for `content-security-policy` or `securitypolicyviolation` over all
`.rs` and `.js` under `components/` and `ports/`: zero hits. The only hook is
`CspChecker::allows_connect` in netfetcher (`context.rs:190`), defaulting to
`AllowAllCsp`; WebSocket and fetch call it. The census's 175 passing CSP
subtests are incidental (absence-of-feature passes, per the `Node-baseURI` rule
in `DOC_README.md`). 3,748 subtests across 846 files need a parser, a
policy container, directive checks for every fetch destination, nonce/hash
matching, inline-script and `eval` checks, `securitypolicyviolation` events and
reporting. This is a lane of its own (decision D4).

### F7. Fetch Metadata and the fetch API

No `Sec-Fetch-*` header is produced anywhere (zero hits). `fetch/metadata/generated`
is 66 files and 1,613 subtests (census 0), plus 79 more in `fetch/metadata`.
The bulk of those are element loads (F2.3); `fetch()`, XHR, `navigate` and
worker cases are reachable earlier. The rest of the `fetch` directory in server
mode fails on small, separable behaviours seen in the `fetch/api/basic` sample:
`statusText` for HTTP/2 responses, `header-value-combining`, non-ASCII request
headers, URL parsing under a document charset, `keepalive`, conditional GET,
`Float16Array` bodies, plus the Workers residuals above.

### F8. Spec text

The brief says WHATWG/W3C spec text is vendored. This checkout holds no copy of
the Fetch, Referrer Policy, Mixed Content, CSP or UIR specifications outside WPT's
own tests and the `LICENSE_WHATWG_SPECS` notice (searched `docs/`, `design_docs/`,
`resources/`, `Code/src`). This plan reads behaviour from the WPT expectations and
the algorithms the existing netfetcher modules cite. Where a phase needs the
exact algorithm text, that phase's first step is to ask Mark where the text
lives (the family spec registry at `merelyllc.com/content/specs.toml` is named by
the ledger) rather than download or paste it.

### F9. P0 implementation facts (2026-10-20)

- `ServerCtx` now carries an https and an h2 origin derived from the server host
  (ports 8443 and 9000, overridable with `--server-https-base` and
  `--server-h2-base`); `origin_for` picks one from the dotted flags in the file
  name, as `wpt serve` does (`ports/genet-wpt/src/net.rs`, `serve_flag`). The page
  origin is an `RwLock` set per test before its document loads (it was a
  once-set `OnceLock`); `testharness-one` workers are one process per test, so
  the value never leaks between tests.
- `window.isSecureContext` is a global accessor beside `origin`
  (`script-runtime-api/platform.rs`): https/wss, or http/ws on a loopback host;
  an opaque origin is not. The ancestor condition for nested contexts is not
  applied (residual, named in the code comment).
- `.h2.` files stay on the plain origin by default (Mark's round-2 ruling): serving
  them from port 9000 lost `request-upload.h2.any.html` 8 passes to 1 because
  Murm's request body is buffered. `--server-h2-base` keeps the h2 origin opt-in. The
  matched capture for these five `fetch` files and one `xhr` file used the first
  candidate (`p0`), which routed `.h2.` to 9000; the final runner (`p0b`) matches the
  frozen runner on all six when run alone (8/12, 1/7, 0/5, 1/7).
- Initial-document response headers are **not** handed to the runtime in P0: the
  runtime has no consumer or API for them yet (`grep` for any header-fed document
  state: none), and a hand-over with no reader would be dead plumbing. They land
  in P1 with the policy container that reads `Referrer-Policy` and the CSP
  directives. This narrows the second half of the runner ruling to P1; the
  document fetch already has `response.headers` in hand at `do_get_document`.
- Murm: the `LenientEof` wrapper makes `murm-wire`'s own regression pass and fails
  on the unpatched source with `peer closed connection without sending TLS
  close_notify`. It adds `tower-service` (already in the lockfile at 0.3.3, pulled by
  `hyper-util`) as a direct dependency of `murm-wire`. Mark approved it; it is commit
  `a897a97e824` on Murm branch `fetch-close-notify`, based on the pinned
  `f9fe8507cf1`, in worktree `Code/worktrees/murm-close-notify`; `cargo test -p
  murm-wire --locked --offline` passes 6 of 6 with default features. Not pushed or
  merged. The candidate runner uses a local `--config patch` override that is not
  committed, so this branch builds against Murm `main` only after Mark merges it.
- Gates, all with the override and an own target directory: `genet-wpt`
  (`--features netfetch`) 94 + 1 + 1 tests pass, 2 existing ignores;
  `script-runtime-api` 1,134 pass and 10 fail across three targets
  (`cross_arena_replacement::atomic_refusal` x2,
  `forms_submission::phase_c_forms_submission_implicit_*` x6,
  `frame_arena_boundary::associated_subtree_boundary_on_*` x2). The same 10 fail
  with `platform.rs` restored to `HEAD` in the same target directory, so they
  predate this work (the first needs a minted WebGL context, which this box
  lacks); logs in `fetch-security/logs/`. The new `global_origin::secure_context`
  test passes on both engines.

## Phases

Ordered by subtests unlocked per unit of work, from the generated cases counted
in the vendored tests (referrer-policy 15,332 cases of which fetch+xhr 4,920 and
iframe/img/script 6,672; mixed-content 4,528 of which fetch+xhr 928; UIR 1,984 of which
fetch+xhr 528; CSP 2,480 generated). Every done-condition is in terms of
named directories and retained passes, measured in server mode on both engines by a
frozen runner built before the first edit and a candidate built from the lane
branch, rows compared one by one, every old pass retained, every movement
attributed.

**P0. Instrument.** (a) Capture the frozen server-mode "before" maps for the five
directories on both engines. (b) Runner: serve `.https.` and `.h2.` variants from
the https origin with a per-test page origin and `window.isSecureContext`; hand
the initial document's response headers to the runtime. (c) Murm: tolerate a
close without `close_notify` on a close-delimited body, then repin. Done when
the `fetch.http.html`/`xhr.http.html` `*-https` cases in
`referrer-policy/gen/top.meta/always` read their bodies, a probe page served over
https reports `isSecureContext` true, and the five directories' maps show zero
lost passes against the frozen runner on both engines.

**P1. Request policy for `fetch()` and XHR.** The document policy container in
the runtime: `<meta name=referrer>`, `Referrer-Policy` header, inheritance to
`srcdoc`/`about:blank`/blob children and workers, `referrerpolicy` attributes,
the `Upgrade-Insecure-Requests` request header, and the two CSP-delivered
mixed-content directives (`upgrade-insecure-requests`, `block-all-mixed-content`),
all handed to netfetcher as request policy; netfetcher's mixed-content split
brought to the Mixed Content Level 2 rules. Done when the `fetch`, `xhr` and
`websocket` rows of `referrer-policy/gen`, `mixed-content/gen` and
`upgrade-insecure-requests/gen` pass in the cases the specification defines, with
the iframe/worker rows reported separately, and the Boa/Vano maps move together.

**P2. Element subresource loads.** `load`/`error` events and requests for
script-created and parser-created `img`, `script` (classic and dynamic import),
`link rel=stylesheet`, `a`/`area`/`svg a` navigation, `iframe` documents, with the
document's request policy, destination and referrer. Done when
`referrer-policy/gen/*/img-tag`, `script-tag`, `iframe-tag`, `a-tag`,
`mixed-content/gen/*` and `upgrade-insecure-requests/gen/*` element rows pass
and no `harness-timeout` remains for a supported element, both engines. Touches
`script-runtime-api` DOM files that other lanes also edit; it lands behind the
P1 policy container.

P2 also owns [image-button resource loading](#image-button-resource-loading-2026-11-20).

**P3. Fetch Metadata.** `Sec-Fetch-Site`, `-Mode`, `-Dest`, `-User` on fetch,
XHR and the P2 loaders. Done when `fetch/metadata` and
`fetch/metadata/generated` rows for supported initiators pass.

**P4. Fetch API residuals.** The small behaviours of F7, one per finding with a
regression at the layer that owns it (netfetcher or the runtime binding). Done
when the named `fetch/api/*` files move and none loses a pass.

**P5. Content Security Policy** (own lane, D4). Parser and policy container,
then `connect-src`, `script-src` (nonce, hash, `strict-dynamic`, inline, `eval`),
`style-src`, `img-src`, `frame-ancestors`, `sandbox`, `securitypolicyviolation`,
reporting. Its own dated plan and implementing agent after Mark's ruling.

**Out of this lane**, named so nobody absorbs them silently: `SharedWorker`,
module workers and worker cancellation (the Workers lane's recorded residuals;
133 fetch files and 192 referrer-policy files are worker variants), WebCrypto and
the component model (the other two briefs), `cookies`.

## Decisions for Mark (card round 1)

D1 phase order and first landed phase; D2 runner https origin and initial
headers; D3 Murm `close_notify` tolerance; D4 CSP as its own lane (round 1). D5
home of the document policy container; D6 the Murm diff; D7 `.h2.` routing
(round 2).

P0 result against its done-conditions (server mode, matched maps, both engines):

- The `*-https` cases of `referrer-policy/gen/top.meta/always/fetch.http.html` and
  `xhr.http.html` read their bodies: 6/12 to 12/12 each on Vano, and the same across
  the generated tree (below).
- A probe page served over https reports `isSecureContext` true (unit tests
  `global_origin::secure_context_{boa,nova}` plus the 19 `.https.` mixed-content
  files that moved).
- Zero lost passes on either engine over 47,625 unchanged rows, 868 gains and 185
  non-pass changes, every row attributed; 75 raw lost rows on Vano settled by
  isolated reruns (see Progress).

### F10. P1 implementation facts (2026-10-21)

- The container is `script-runtime-api/policy.rs`. `read_request` (the one native entry
  of `fetch()` and synchronous XHR) asks it for the running document's policy, so no
  JavaScript changed. The referrer policy comes from the `Referrer-Policy` header, then
  every `<meta name=referrer>` in tree order, the last valid one winning; the two
  mixed-content directives come from `Content-Security-Policy` headers and `<meta
  http-equiv>` (a report-only header enforces nothing). The tree is read when a request
  starts, so a `<meta>` removed after it applied no longer applies (residual, in the
  module comment).
- Hand-over of the initial headers is `Runtime::set_document_response_headers`; the
  runner keeps the final response's headers in `LoadedHtmlDocument` and passes them
  through `ScriptSrcLoader::document_response_headers`. Header-delivered UIR works
  (`upgrade-insecure-requests/gen/top.http-rp` fetch and XHR pass).
- `block-all-mixed-content` is carried to netfetcher but changes no outcome: Mixed
  Content Level 2 already blocks or upgrades every `http` subresource of a secure
  context, and WPT expects optionally-blockable loads to be upgraded even under the
  directive. It is there for the CSP lane. UIR leaves a loopback host alone; the spec
  text that settles that case is not vendored (F8), so this is a stated assumption.
- netfetcher had no 4096-byte referrer cap (Fetch cuts a longer referrer URL to its
  origin). With a real policy in place 80 `referrer-policy/4K+1` cases lost passes that
  the old default policy had given by accident; the cap is now in `referrer.rs` with a
  test at the limit, and those cases pass.
- `ResourceRequest` gained two `bool` fields, `#[serde(default)]`. Every literal in this
  workspace is updated (genet-host-api, genet-documents, genet-scripted,
  script-runtime-api, ortet). **Mere and any other out-of-tree host that builds a
  `ResourceRequest` literal must add the two fields when it takes this change.**
- Gates (own target directory, local Murm override): netfetcher 98 pass; genet-host-api
  5; genet-wpt `--features netfetch` 95 + 1 + 1 (2 existing ignores); genet-scripted
  all pass; `script-runtime-api` 1,143 pass and the same 10 predating failures
  (`cross_arena_replacement`, `forms_submission::phase_c_forms_submission_implicit_*`,
  `frame_arena_boundary`); `check --tests` clean for genet-documents (all features)
  and ortet; default-features `check -p genet-wpt` clean. New tests:
  `tests/document_referrer_policy.rs` (meta spellings, header, precedence, request
  override, CSP directives, sync XHR, on both engines), `policy::tests`, netfetcher
  `upgrade_insecure_requests_upgrades_every_http_url_but_loopback` and
  `a_referrer_over_4096_bytes_is_cut_to_its_origin`, genet-wpt
  `the_initial_document_keeps_the_final_responses_headers`.

### F11. The network layer took a page's origin from its referrer (2026-12-23)

`netfetcher::Request::from_host` read the origin of a request out of its `referrer`,
and a page chooses its own referrer. Tried before the change, with a page on one site, a
server on another and `netfetcher::fetch` between them:

- `fetch(url, { referrer: '' })` left the request without an origin. netfetcher takes
  that as the host asking for itself, skips CORS, and the page read the body.
- `fetch(url, { referrer: url, credentials: 'include' })` claimed the other site's
  origin. The page read what that site shows its signed-in user.
- Writing `'navigate'` to `request.mode` after construction turned the check off too.
- `__fetch_start`, `__fetch_sync` and `__websocket_connect` were visible to pages. A
  direct `__fetch_start` call returned the body of an opaque response.
- `new Worker(url)` accepted another site's script and ran it as that site.

`ResourceRequest` has an `origin` now. The runtime fills it in from the frame tree in
`script-runtime-api/request_client.rs`, for `fetch()`, XHR, WebSocket, modules, frames,
forms and workers. An empty origin still means that the host asks for itself. `"null"`
is an opaque origin, which no CORS check mistakes for a site. A page's `referrer`
follows the Fetch standard: an address of another site becomes the page's own, and one
that doesn't parse is a `TypeError`. The natives behind these calls are gone from the
global before page script runs. A page from the network can't ask for `file:` addresses.

Hosts that build a `ResourceRequest` for a page should set `origin`. Without it they
get the old reading of the referrer.

Left open:
- Closed 2026-12-26 by the worker phase of the
  [page modules plan](2026-12-23_page_modules_plan.md): `importScripts` asked as the host. It
  asks as the worker's own site now, with same-origin credentials, and hides the errors of
  another site's scripts.
- Closed 2026-12-26 by F13: `SessionDocumentRequest` had no origin, so top-level navigations
  kept the old reading.
- Closed 2026-12-24 by the [page cache plan](2026-12-23_page_cache_plan.md): netfetcher
  served a cached response before any CORS check. Every check now runs on kept answers
  too, so iframe requests use the cache again.

### F12. Requests past the host's limit failed (2026-12-24)

`ResourceFetchPolicy` lets six fetches run at once. The bridge between a page and its host
answered every further one with a network error. A page that started twelve `fetch()` calls
or twelve `XMLHttpRequest`s together lost six of them. Browsers let them wait.

The bridge has a queue now (`genet-scripted/resource_bridge/fetch_queue.rs`), shared by a
page and its workers. A request gives its turn back as soon as its answer has arrived, not
when the page takes the answer. `FetchHandler::wait` blocks the page's thread for one answer,
and the request behind it may still be in the queue. Whatever happens to a request, a panic
in the host among them, it is answered once. `can_start` is always true for this bridge.

Ortet had the same fault from the other side. A streamed response held one of the six
permits until its end, also while it waited for the page to ask for more. A script that
blocks the parser is fetched on the page's own thread. With six images open in front of it,
each side waited for the other until the script's 15 seconds were over, and the script was
lost. A stream now holds a permit only while it is on the network. Streams also take turns
among themselves first, so a blocking fetch has at most six of their steps ahead of it.

This refines a rule of the
[architecture audit](2026-11-03_architecture_audit_followthrough_plan.md), that waiting for
admission counts against the deadline. It still does for a blocking fetch. For a stream the
15 seconds count its time on the network only. Otherwise the last images of a long page
would fail for having waited. The permits stay shared, and so does the cap on decoded bytes.

### F13. Every page load counted as typed by the person (2026-12-26)

netfetcher takes a request without an origin as the host's own, and no page load had one.
What followed from it:

- `SameSite=Strict` cookies went along when a link on another site opened a page.
- A form on another site that posts sent `SameSite=Lax` cookies too. The standard keeps those
  for GET. A web socket opened by another site's page sent all of them.
- There was no `Referer`, and `document.referrer` was always empty.
- A link or form that leads from an `https` page to an `http` address was refused as mixed
  content. That rule is for the parts of a page, not for the page a person goes to.
- A form ignored the referrer policy of its page.
- `location.reload()`, and going to the address the page already has, added a history entry.

**Who asks is one value.** `Asker` (`genet-host-api/asker.rs`) holds the origin, the referrer,
the referrer policy and whether the person did it. `Asker::link` makes it from a page and the
link's `rel` and `referrerpolicy`, `Asker::person` stands for a typed address, and the default
is nobody, such as a page opened again at the start. `Asker::request` turns it into a request
and `Asker::document_referrer` into what the opened page may read.

**It stays with the history entry.** Going back, going forward and reloading ask in the name of
whoever asked first, so reloading can't turn a visit from another site into the person's own.
`pushState` keeps it as well.

**A host passes it on.** `SessionSpawnRequest.asker` says who asks for a session's first page.
After an input that leads to another page, `DocumentSession::take_asker` says in whose name to
ask for it, and `link_asker_at` does the same for a link under the pointer, for "Open in new
tile". `ResourceRequest` replaces `SessionDocumentRequest`, which had the same fields but the
origin.

**`Sec-Fetch-*` is made in one place**, `netfetcher/src/fetch/metadata.rs`, for `https`, `wss`
and this computer's own addresses. The site is judged over every hop of a redirect. What counts
as the same site is in `same_site.rs`. For cookies and these headers the scheme counts as well
as the registrable domain, so an `http` page and the `https` one of the same name are two sites.

**A page can't be its own frame.** A frame whose address, without the fragment, is that of a page
around it stays empty, as the standard asks. Without that a page that frames itself never ends.

Known limits:

- A cookie without `SameSite` counts as `Lax`, so a web socket to another site no longer gets it.
- `Sec-Fetch-User` is sent for clicks that the host delivers. The runtime doesn't keep the
  standard's state of recent activity, and `navigator.userActivation` doesn't exist.
- A frame's `document.referrer` is what the last request showed, also after redirects. A top-level
  page that the host loaded works it out from the asker and its final address, so it doesn't know
  the hops between.
- Frames with `srcdoc` report an empty `document.referrer`.
- A script that sets the `location` of another window of its own origin asks in the name of that
  window's page. The standard names the page of the script.
- `window.open` doesn't exist. About 400 of the checks in `fetch/metadata` that still fail open a
  window with it.

## Rulings (Mark's answers, 2026-10-20; unnumbered until Mark numbers them)

Asked the phase order, with the census-versus-server-mode evidence, Mark:
**"P0 instrument, P1 fetch/XHR policy first (Recommended)"**.

Asked whether the runner serves `.https.`/`.h2.` tests from the https origin with a
per-test page origin and passes initial-document headers to the runtime, Mark:
**"Yes, both changes (Recommended)"**.

Asked who fixes the missing-`close_notify` body failure in `murm-wire`, Mark:
**"Authorise a small Murm change (Recommended)"**. The option as offered reads:
treat a close without `close_notify` as a clean EOF only for HTTP/1 close-delimited
bodies, with a `murm-wire` test, then Genet repins; the exact diff is named and
Mark's OK taken before Murm is touched. This lane holds to that.

Asked whether CSP is its own lane, Mark: **"Own lane, own plan (Recommended)"**.
This lane implements only `upgrade-insecure-requests` and `block-all-mixed-content`
behind a small policy-container seam.

Round 2, same day. Asked where the document policy container lives (referrer policy,
the two mixed-content directives, and later CSP), Mark: **"Runtime owns it, host
feeds headers (Recommended)"**. The container is per environment settings object in
`script-runtime-api`, inherited by frames and workers, filled from `<meta>` by the
runtime and from the initial response headers by a new host-called Runtime setter;
netfetcher stays a policy-taking engine. P1 builds exactly this.

Asked about the exact Murm diff (a `LenientEof` wrapper, `tower-service` as a direct
dependency of `murm-wire`, a regression that fails on the unpatched source), Mark:
**"OK, apply to Murm and repin (Recommended)"**. Applied as one commit on branch
`fetch-close-notify` in a worktree of the Murm repository (`repos/murm`'s remote
`merely-made/murm`), based on the pinned `f9fe8507cf1` that Genet resolves today. Not
pushed or merged; Mark merges as usual. Genet follows Murm by `branch = "main"` with
its lock ignored, so the repin is the supplier resolving the merged commit; no Genet
manifest changes.

Round 3, 2026-10-21. Asked how `upgrade-insecure-requests` and `block-all-mixed-content`
reach the host that sends a request, Mark: **"Two bool fields on ResourceRequest
(Recommended)"**. Implemented as `upgrade_insecure_requests` and `block_all_mixed_content`
on `genet_host_api::ResourceRequest` and `netfetcher::Request`.

Asked to confirm that `.h2.` tests stay on the plain origin (serving them from the h2
origin lost `request-upload.h2.any.html` 8 passes to 1, found by the matched
accounting, because Murm's request body is buffered), Mark: **"Keep .h2. on plain
origin for now (Recommended)"**. `--server-h2-base` stays as an opt-in. Follow-up for
Murm: stream request bodies so full-duplex h2 upload can run, then the h2 origin can
become the default.

## Image-button resource loading (2026-11-20)

The document resource collector in
`components/genet-document-resources/lib.rs` discovers `img` sources but
has no entry for `input type=image`. Extend the element image-request
lifecycle to parser-created and script-created image buttons. Resolve
`src` against the owning document's base and apply its image request policy.
Publish image availability and decoded metadata to the
[image-button sizing work](2026-09-12_css_3d_transforms_and_first_frame_plan.md#image-button-sizing-2026-11-20)
for the current source. Handle changes to `src` and `type` so stale
completions cannot become the button's current image.

Qualify successful and failed requests, source replacement, and type changes
on Bole and Vano. The
[Image Button state](https://html.spec.whatwg.org/multipage/input.html#image-button-state-(type=image))
defines the request and availability behavior. The
[IDL reflection closeout](archive_docs/2026-11-20/2026-09-07_idl_interface_table_plan.md#archival-closeout-2026-11-20)
records the setter and getter coverage that preceded this work.

## Progress

- **2026-10-20** Worktree `fetch-security` from `main` at `16b971188f3`, own
  target directory, main's `Cargo.lock` copied in (the lock is ignored; the fresh
  re-resolve is kept as `Cargo.lock.fresh-resolve`). Baseline runner built before any
  edit (dev profile, debug info off, `--features netfetch`) and frozen: SHA-256
  `073c9cae5ade1099c752283532e97901a46cd8295aee8caf3ff34d250b3a1b9c`.
  Server-mode "before" maps in progress for Vano; Boa to follow.
- **2026-10-20** P0 landed on branch `fetch-security`. Runner changes
  (`ports/genet-wpt`): `--server-https-base`, `--server-h2-base`, https origin chosen
  per test from the dotted file-name flag, per-test page origin; `window.isSecureContext`
  in `script-runtime-api/platform.rs`. Tests: `net.rs` `serve_flag`/`origin_for`
  (2 new), `global_origin::secure_context` on Boa and Vano. Gates (own target
  directory, local Murm override): `genet-wpt --features netfetch` 94 + 1 + 1 pass,
  2 existing ignores; `genet-wpt` default-features `check` clean for the touched
  code; `script-runtime-api` 1,134 pass, 10 fail in three targets that fail identically
  with `platform.rs` restored to `HEAD` (no WebGL context here, forms implicit
  submission, frame arena boundary: pre-existing, not touched); `murm-wire` 6 of 6.
- **2026-10-20** Matched accounting (`Code/testing/genet/fetch-security/`,
  `account_pre_post.py`, `accounting_post.json`): frozen runner `genet-wpt-pre`
  SHA-256 `073c9cae5ade1099c752283532e97901a46cd8295aee8caf3ff34d250b3a1b9c`
  (built from `16b971188f3` plus main's `Cargo.lock`, SHA-256 `2cb3d086e2a90bea68c2416e03b9669c14e4bf95b5ea9151b2e6449b8c6f267d`,
  before any edit); candidate `genet-wpt-p0b`
  `e1bef41b750adc27d4628070a6f2da959fb7fa1bb2eb5ac2d570e7ae649889ec` (same tree plus
  this change and the local Murm patch; lock after resolution
  `6b84c30a7030721f6ffd8c380a997f814c145c331a633028824fda44884ccfbb`). The first
  candidate `p0` (`0b99a586...`) differs only in routing `.h2.`; its Vano maps for
  directories without `.h2.` files stand for `p0b`, and the six `.h2.` files were
  rerun alone. Subtest passes, before to after:

| Directory | Vano | Boa | Files all-pass (Vano) |
|---|---:|---:|---:|
| `referrer-policy` | 389 to 720 | 391 to 739 | 34 to 73 |
| `mixed-content` | 545 to 558 | 545 to 558 | 0 to 6 |
| `upgrade-insecure-requests` | 154 to 154 | 154 to 154 | 31 to 31 |
| `fetch` | 2,292 to 2,259 (raw, see below) | 2,405 to 2,434 | 107 to 105 (raw) |
| `content-security-policy` | 1,359 to 1,359 | 1,369 to 1,369 | 52 to 52 |

  Gains: 376 + 390 referrer-policy subtest and file rows are `fetch`/`xhr` cases that
  read an https body (the Murm fix); 19 + 19 `mixed-content` rows are six
  `fetch.https.html` and `xhr.https.html` files (`top.http-rp` and `top.meta`, `opt-in`
  and `unset`) now passing from the https origin, plus 13 subtests; `fetch` gains 4 + 4
  `.https.` rows and moves 17 + 17 rows of the four
  `fetch/local-network-access/navigate.tentative.window.html` variants from harness
  error to subtest failure because `isSecureContext` is now defined (no pass involved). `upgrade-insecure-requests` and `content-security-policy` do
  not move: they need P1 and the CSP lane.

  Lost-pass settlement. The raw Vano capture holds 75 lost rows (`referrer-policy` 8,
  `fetch` 67) and the Boa capture none. Every file holding a lost or unexplained
  row was rerun alone on both frozen runners (`recheck_isolated.py`): the 8
  `referrer-policy` rows (three `4K` files) pass on the candidate and fail on the
  pre runner in isolation (the pre runner fails their https cases), so they were
  capture-time load artefacts; 46 + 10 + 2 + 2 of the `fetch` rows are in
  `redirect-referrer-override`, `redirect-mode`, `redirect-location` and
  `redirect-origin`, which end `error` (drive deadline) on both runners alone, so
  their pass counts follow wall-clock load (in an earlier, calmer isolation pass
  `redirect-mode` and `redirect-location` pass 61/61 and 55/55 on both runners); 7 are `request-upload.h2.any.html`,
  fixed by `p0b` as above. Three chains ran at once during capture, which is what
  moved those deadline-bound counts. Two Boa `request-keepalive-quota` rows are
  variance on the pre runner (three alternating repeats, `keepalive_quota_repeat.txt`).
  Nothing remains unattributed. **Limit:** `fetch` on Vano reads 2,292 to 2,259 raw;
  a rerun of this directory on a quiet machine, one chain at a time, is the clean
  figure and is worth taking before P1 measures against it.
- **2026-10-20** Open items carried: P1 (policy container, header hand-over, mixed-content
  split, Sec-Fetch seam) waits on this branch; Murm branch awaits Mark's merge, after
  which the local override is dropped and `fetch-security` is rebuilt against `main`;
  `isSecureContext` ancestor condition; Murm request-body streaming for full-duplex h2
  upload; worker variants (Workers lane) remain the largest `fetch` error source.
- **2026-10-21** Quiet-machine `fetch` figure on Vano, one runner at a time, nothing else
  running: frozen runner 2,357 of 5,459 subtests, candidate `p0b` 2,360 of 5,499 (files
  all-pass 111 to 111), one row lost that sits in `fetch/metadata/generated/element-iframe.sub.html`,
  which ends `harness-timeout` on both runners alone (twice each). So the loaded-machine
  2,292 to 2,259 was noise, and P0's `fetch` movement is **+3, no confirmed loss**.
  (Maps `quietpre_fetch_nova.json`, `quietpost_fetch_nova.json`.)
- **2026-10-21** P1 landed on branch `fetch-security`. Frozen candidate `genet-wpt-p1b`
  SHA-256 `cb79fe1b7d39bb2926d37628810d444f3edaee87418ec53a4d3e0678ec2cd908`
  (the first P1 build `p1`, `37a1f39a...`, lacks the 4096-byte cap and was used only for
  directories it cannot affect: `4K+1` exists only in `referrer-policy`). Before-maps are
  the P0 after-maps (the quiet pair for `fetch` on Vano). Subtest passes, before to after:

| Directory | Vano | Boa | Files all-pass (Vano / Boa) |
|---|---:|---:|---:|
| `referrer-policy` | 720 to 908 | 739 to 908 | 73 to 119 / 76 to 119 |
| `upgrade-insecure-requests` | 154 to 178 | 154 to 178 | 31 to 35 / 31 to 35 |
| `mixed-content` | 558 to 558 | 558 to 558 | 6 to 6 |
| `fetch` | 2,360 to 2,352 (raw) | 2,434 to 2,437 | not tabulated |
| `content-security-policy` | 1,359 to 1,359 | 1,369 to 1,369 | 52 to 52 / 60 to 60 |

  Over 48,201 unchanged rows, 507 gained and 51 non-pass changes, **zero lost passes on
  either engine and nothing unattributed**. Gains are the `fetch` and `xhr` rows under
  `referrer-policy/gen` and `generic` (document policy), the `fetch.https.html` and
  `xhr.https.html` rows of `upgrade-insecure-requests/gen/top.meta/upgrade` and
  `top.http-rp/upgrade` (24 subtests, four files per engine), and
  `fetch/api/policies/referrer-origin.html`. Boa and Vano now report the same 908 of
  8,466 for `referrer-policy`. Eleven raw Vano `fetch` rows were lost in capture and
  settled by isolated reruns: nine in `request-forbidden-headers.any.html` and two in
  `redirect-referrer-override.any.html`, both of which end in the 15 s drive deadline on
  both runners alone (`redirect-referrer-override` flipped between 128/128 and the
  deadline on each runner, `redirect_referrer_override_repeat.txt`); one Boa `request-keepalive-quota` row is the same kind of
  variance as in P0. The `fetch` rows after P1 were captured with two runner chains and a
  build active, so they are not a quiet-machine figure; a quiet rerun of
  `fetch` for both runners is the clean comparison.
- **2026-10-21** Open items carried: P2 element loads (`img`, `script`, `link`,
  `iframe`, `a` load and error events with the policy container, the next-largest block:
  the `img-tag`, `script-tag`, `iframe-tag`, `a-tag` files still end `harness-timeout`);
  workers and nested contexts inherit nothing yet (`srcdoc`/`about:blank` children and
  `Worker`/`SharedWorker` start with the default policy); WebSocket has the mixed-content
  check but not UIR; Mere's `ResourceRequest` literals.
- **2026-11-08** P2 eager iframe slice at `bd363dac818`. The runtime offers an
  opt-in request path for parser-created and script-created eager iframes in the
  top document. It carries the parent's request policy, accepts a valid
  `referrerpolicy` attribute override, and hands response headers to the child.
  The server-mode WPT adapter uses the nested iframe destination. Netfetcher
  applies cross-site cookie restrictions to every hop in an iframe redirect chain.
  Focused runtime tests passed 4/4 across Boa and Vano. Netfetcher passed 101/101.
  A localhost HTTP test passed 3/3 on each engine and verified the server's
  received referrers. Runtime and runner builds used diagnostic Bole
  `ddf4e31b`. The HTTP runner used `netfetch,image-decode` without default
  features because the resolved Murm RTC crate failed to compile.
  Receipts are in `Code/testing/genet/priorities-20261108/fetch/`.
  Open P2 work includes production host adoption, asynchronous iframe
  acquisition, nested and lazy iframes, later iframe navigations, the other
  element destinations, and matched generated WPT server-mode accounting.
- **2026-11-17** Integration on upstream `fe42f351a24` adds two P2 corrections.
  Iframe requests bypass shared HTTP cache lookup and insertion until cached
  responses can reevaluate credentials, CORS and integrity. Two regressions
  reproduced both directions of cache reuse before the fix, and ordinary fetch
  caching still passes. The WPT worker sweeps closed pull senders alongside
  completed handles. Its regression failed with a retained closed sender, then
  passed while also verifying that the live sender remains usable.
  Under the final ignored lock, netfetcher passed 99/99 and genet-sri 14/14.
  The actual runner cleanup test passed 1/1, the default-feature runner built
  with `netfetch`, and the localhost HTTP witness passed 3/3 on Boa and 3/3
  on Vano, with the received referrers retained in the server log.
  This lock resolves Bole `b9240e98` and the declared NetRender main supplier
  `7060634f`. Its SHA-256 is
  `44a39c67bcc04491e805eec21b8ee338f0429b986305000716e5c7e371f40a3f`.
  The earlier runner compile failure against the historical NetRender lock and
  the failing-first regressions remain in
  `Code/testing/genet/priorities-20261117/`, beside fresh metadata, full logs
  and `http-witness/`. The P2 residuals listed above remain open.
- **2026-11-18** The scripted URL loader negotiates a document fetch with its
  host. An acquired top-document response installs its headers before parsing.
  Parser-created and script-created eager iframes in the top document use the
  same host contract with the runtime's navigation policy. An unsupported host
  or scheme uses the legacy loader. A failed acquisition ends the load.
  Ortet and Inker's HTTP fetchers select the nested iframe destination in
  netfetcher and keep their existing request budgets. The live scripted resource
  resolver records frame owners while the runtime acquires their HTML. The
  static resolver still acquires frame HTML. Frame mutations leave retained
  stylesheet and image responses intact when their URLs coincide.

  The shared HTTP header builder omits non-HTTP(S) source URLs from `Referer`
  and omits its computed `Origin` for iframe GET and HEAD navigations. The
  initiator origin still informs cookie and mixed-content policy, including
  redirect hops. [HTTP Semantics, Referer](https://www.rfc-editor.org/rfc/rfc9110.html#name-referer)

  Graphshell's Pelt engine-load path uses Inker's fetcher via `LocalFetcher`.
  Callers supplying a body still need a response-metadata carrier. Nested and
  lazy iframe acquisition, later iframe navigations, the remaining element
  destinations and asynchronous loading are open.

  Local gates above `206d67a33e3` passed 100 netfetcher tests, six scripted
  entry-point tests spanning Boa and Vano, 18 resource resolver tests and six
  live CSSOM tests. Ortet passed 60 default-feature library tests and both
  wire tests with the scripted engines enabled. Inker `b1f011314f7` passed
  its nine HTTP tests against the local Genet graph. Inker's broader suite
  had one reader scroll failure that reproduced on clean baseline source.
  The logs are in `Code/testing/genet/priorities-20261118/`.

  Matched server-mode WPT compared `fe42f351a24` with `efef89ec882` using the
  same corpus, lock and WPT server configuration. The generated Fetch Metadata
  iframe file moved from 0/18 to 1/18 on Boa and from 1/18 to 2/18 on Vano.
  The two generated iframe referrer-policy files stayed at 0/12 each on
  both engines. All three files reached the harness deadline on both runners.
  Reports and exact assertions are in `Code/testing/genet/priorities-20261118/wpt/`.
- **2026-11-24** The host-fetched HTTP path in Pelt and Turnstone carries
  the terminal response's final URL and ordered `Referrer-Policy` and
  `Content-Security-Policy` headers with the acquired body. The scripted
  session uses the final URL as the document base, inherits the requested
  fragment when the final URL supplies none, and installs the policy before
  parsing. The host history entry retains the requested URL. Response metadata
  stays with the in-process body handoff and is cleared on body replacement.

  The HTTP completion observer can emit a progress record just before the
  terminal response. Hosts continue to account for those bytes and wait for
  terminal admission before opening the HTTP document. Smolweb can still
  present streamed prefixes.

  On Genet base `72ef547e7e2`, the prefetched-document regression reproduced
  the wrong child URL on Boa and Vano before the handoff. Both passed after it,
  along with all six URL-loader controls. Inker's page-load gate passed all 14
  tests with the published session API. The handoff reached Genet `6a91c93f556`,
  Inker `6bd98cb3`, Graphshell `decd362c`, and Turnstone `529fdc7e`. Logs are in
  `Code/testing/genet/host-response-20261124/`.
- **2026-11-24** The `src` property and `setAttribute` use the insertion HTTP
  navigation fetch for an existing eager iframe owned by the top document.
  The request uses the owner's current fetch handler and document policy.
  The child applies its response headers before parsing and retains its
  WindowProxy across replacement.
  The newest queued `src` assignment governs the attempt. An existing `srcdoc`
  takes precedence, and a sandboxed child retains an opaque origin.

  Above Genet `6a91c93f556`, all seven navigation tests and 11 scripted
  document fetch tests passed. The failing controls and matching results are
  in `Code/testing/genet/iframe-src-20261124/`.

  The generated Fetch Metadata iframe file had identical results on the
  matched pre-change and candidate runners. Boa and Vano each passed one of
  18 assertions, timed out on the same-site HTTP assertion, and left 16
  assertions unrun. Both files reached the harness deadline. The match used
  the same corpus, lock, `netfetch` runner options, and isolated WPT server.
  Nested and lazy iframe acquisition and generated WPT completion remain open.
- **2026-12-23** Requests carry their page's origin (F11). The tests are
  `script-runtime-api/tests/request_origin.rs` on both engines, three in netfetcher, and
  `a_page_cannot_read_another_site_by_changing_its_request` in
  `ports/genet-wpt/tests/fetch_netfetcher.rs`, which runs a page against a real server.
  Worker processes speak protocol version 23.
- **2026-12-24** Images, styles and fonts of a page name the page they are for, its
  referrer policy and the page being visited (`PageContext` in `genet-host-api/page.rs`),
  in the script-free engine and the scripted one, and pages from the web can't load files
  from this computer through them. `Referrer-Policy` is read from every header line and
  from `<meta name="referrer">` before the first request. Forbidden headers and methods are
  refused in Rust as well as in the page's JavaScript. An answer from another site sets
  only cookies meant for other sites. Tests: `script-runtime-api/tests/request_origin.rs`,
  `netfetcher/src/fetch/tests.rs`, `genet-documents/src/fetch.rs`.
- **2026-12-26** P3 and page loads that say who asks (F13). Tests:
  `script-runtime-api/tests/navigation_askers.rs` on both engines,
  `genet-documents/tests/navigation_askers.rs` for pages with and without scripts, and the
  unit tests of `genet-host-api/asker.rs`, `netfetcher/src/{same_site,websocket}.rs` and
  `netfetcher/src/fetch/{metadata,tests}.rs`.
  [Receipts](../../../testing/genet/design_docs/archive_docs/receipts/2026-10-20_fetch_request_security_plan_receipts.md).

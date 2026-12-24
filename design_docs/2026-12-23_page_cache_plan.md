# Page cache: netfetcher keeps answers, on disk, for the site being visited

**Status (2026-12-24).** Built. The web platform tests gained 196 passes on each script
engine and lost none
([receipts](../../../testing/genet/design_docs/archive_docs/receipts/2026-12-23_page_cache_plan_receipts.md)).
The hosts (P4) landed the same day.

Mark ruled on 2026-12-23 that Turnstone keeps a page cache on disk
(`turnstone/design_docs/2026-11-02_user_agent_taxonomy_plan.md`, D27 and row O24): one per
profile, split by the site being visited, in memory only for a private window, 320 MB to
start and set in Settings, one button that clears it together with the cookies, and an
HTTP/3 offer that lasts as long as the site states. This plan is Genet's part: the rules,
the stores and what a request must say. Graphshell opens the store for a profile, Inker's
document lanes use the same one, and Turnstone has the setting and the button.

Before it, `InMemoryHttpCache` had no size limit, kept answers under method and address
alone, and skipped every answer with a `Vary` header. No host used it but the test runner.

## Design

**The rules are ours, the text is RFC 9111.** `netfetcher/src/cache/` decides what may be
kept (section 3), which kept answer fits a request (4.1), how long it is fresh (4.2), how
to check it and what a 304 changes (4.3), and what a form or another unsafe request makes
untrue (4.4). The published crate for this, `http-cache-semantics` 3.0.0, follows the older
RFC 7234. The web platform tests in `fetch/http-cache` and `fetch/api/request/request-cache-*`
judge the result.

**A key is the visited site, the address, and two facts.** `CacheKey` holds the site of the
page a person is visiting (scheme and registrable domain), the requested address without
its fragment, whether a frame asked, and whether the request carried credentials. So two
visited sites never share an answer, and one of them can't learn what the other loaded.
The Fetch standard asks for the split by visited site (section 2.8); the tests ask for the
one by credentials.

**A request without a visited page is never kept.** A host opts in per request. A top-level
page counts as visited by itself (`Destination::Document`). Everything a page asks for
carries `ResourceRequest::visited_page`, and in Genet's engines `PageContext` fills it in.

**A request says what it is for.** `ResourceRequest::destination` is the Fetch standard's
destination: a picture, style, font, script, worker, frame and so on. The resource layer
passes it with every address, and an address used in two ways is asked for once for each,
because the two requests differ. `PageContext::request` turns it into mode and credentials:
a frame is opened as a document ("navigate"), a font is read across origins ("cors", with
credentials for its own origin only), everything else is "no-cors". netfetcher uses it for
`Accept`, for the cache's frame flag, and for mixed content: an https page's `http` pictures,
audio and video are asked for over https, and anything else over `http` is blocked.

**A request says who asks only where the standard wants it.** `fetch/origin_header.rs` sends
`Origin` when an answer is to be read across origins and with every method but GET and HEAD.
Outside "cors" mode the page's referrer policy can withhold it (`null`), and so does a
redirect through another site.

**A kept answer is checked again for who may read it.** The cache sits below redirects,
CORS, opaque filtering and integrity. Each of them runs on a kept answer as on a new one,
once per hop. `Set-Cookie`, `Strict-Transport-Security`, `Alt-Svc`, `Clear-Site-Data` and
connection fields are never kept.

**Bodies are kept decoded, after they were read to the end.** `CachingBody` copies the
decoded chunks while the page reads them. A body that breaks off, that nobody reads to its
end, or that grows over `cache_max_body_bytes` (8 MiB) is handed on and not kept.

**Three stores behind one trait.** `NoHttpCache`, `InMemoryHttpCache` (64 MiB unless a host
says otherwise) and `DiskHttpCache`. Both real ones drop the least recently used answers
first, down to nine tenths of the limit. Up to four answers that vary by request headers
are kept for one key.

**On disk, one file per key.** Its name is made of SHA-256 hashes: 32 bits each of the
visited site's domain, of the answering site's domain and of the answering host, then 160
bits of the whole key. So the files of one site can be found by their names, without
opening any. The file
starts with the mark `GNPC` and a version, then holds each variant as a checksum, a
Postcard head with the full key, and the body. A file of another version, with a wrong
checksum or with another key is removed when it is read. One thread writes. A new file is
written beside the old one and renamed over it, so a crash leaves the old answer or none.
At most 32 MiB wait for that thread; beyond that an answer isn't kept. The folder carries
a `CACHEDIR.TAG`, so backup programs can skip it, and only its owner can open it on Unix.

**Clearing counts at once.** After `clear()` nothing kept before is served and `bytes()` is
zero, while the thread is still deleting files. `forget()` does the same for a part of the
cache: everything loaded from a site or while visiting it (`CachePart::site`, for a "forget
this site" in the browser), or what one host sent while one site was visited
(`CachePart::host`). If two names share a hash by chance, an answer too many is forgotten
and fetched again.

**HTTP/3 offers belong to the visited site too.** An offer (`Alt-Svc`, RFC 7838) is
recorded under the visited site and the offering origin, for `ma` seconds or 24 hours less
the answer's age. `AltSvcStore::network_changed` drops the offers without `persist=1`, and
`clear` drops all of them, as section 9.4 of that RFC wants when cookies are cleared.
`SavedAltSvc` keeps them in a small file between runs.

**HTTP/3 connections are kept and shared.** `genet-wire` opens one in the background when
an offer is known. The request that found the offer goes over TCP meanwhile, so an offer
that doesn't work costs nobody a wait. A connection that breaks or can't be opened rests
for five minutes, then twice as long after each further failure, up to a day. A request
that may have been processed is repeated over TCP only when repeating it is safe.

**Cookies follow the visited site as well.** `FetchContext::third_party_cookies` says
whether requests to other sites than the visited one may carry and set cookies at all. It
is on in `permissive()`, because the standards and the tests expect it. Turnstone's stores
leave it off, as it was before. Where it is on, an answer to a request from another site
sets only cookies marked `SameSite=None; Secure` (RFC 6265bis draft 22, section 5.7).

**A site says who may load its files.** `fetch/resource_policy.rs` applies
`Cross-Origin-Resource-Policy` as the Fetch standard words it, to every hop, kept answers
included. It only concerns requests in "no-cors" mode. Only a single header with exactly
`same-origin` or `same-site` blocks anything.

**A site can ask for its data to be cleared.** `fetch/clear_site_data.rs` acts on
`Clear-Site-Data` (W3C draft of 10 November 2023) for `"cookies"`, `"cache"` and `"*"`, on
every hop, over https or from this computer, and only for a request that carries
credentials. `"cookies"` empties the whole registrable domain, cookies of the same answer
included. `"cache"` empties what the same host sent while the same site was visited, and the
answer itself isn't kept. The draft leaves open how a split cache is cleared. The tentative
web platform tests describe it this way.

**A browser can forget one site.** `registrable_domain` names the domain that shares
cookies. The cookie jar, the list of HTTPS-only sites and the HTTP/3 offers have
`forget_site(domain)`, which takes subdomains along, and `CachePart::site` covers the files.
A single cookie goes by its `CookieId`: name, domain, whether it belongs to one host, and
path. It holds no value, so a browser can list and remove cookies without passing their
values around.

## Phases

### P1. Rules and stores

**Done-conditions:**
- After a restart, a second visit takes fresh answers from disk and asks only about stale
  ones. A 304 makes a stale one fresh.
- The same picture used by two visited sites is fetched for each.
- An answer with `Vary` is used only for a request with the same named headers.
- An answer with `no-store` never reaches the disk, and neither does a cookie.
- The cache stays under its limit. A limit of zero turns it off and empties it.

### P2. What a page asks for

**Done-conditions:**
- Images, styles and fonts of a page and its frames reach the host with the visited page,
  the asking page, its referrer policy and the mode the standard gives them, in the
  script-free engine and in the scripted one.
- A page from the web can't load a file from this computer through any of them.
- A page's script can't set a header or a method that the standard reserves for the
  browser.
- Every request says what it is for. Frames are asked for as documents, fonts across origins.

### P3. HTTP/3 offers and connections

**Done-conditions:**
- An offer is used for the time the site states, and not after a network change unless the
  site asks to keep it.
- Requests share a connection. A broken one never repeats a form.

### P4. Hosts

**Done-conditions:** Graphshell, Inker, Mere and Turnstone use it as O24 says. Their plans
hold the details.

### P5. Web platform tests

**Done-conditions:** the directories below run on both engines before and after, in server
mode, with every lost pass explained:
`fetch/http-cache`, `fetch/api/request/request-cache-*`, `fetch/api/credentials`,
`cookies/samesite` and `referrer-policy/generic/inheritance`.

### P6. A site's own rules

**Done-conditions:**
- A picture, style, script or font with `Cross-Origin-Resource-Policy` loads only for the
  pages it names. Frames aren't held to it.
- After `Clear-Site-Data` the named cookies and files are gone, and nothing of another site
  is.

## Findings

1. **2026-12-23.** The Fetch standard's default cache mode turns into `no-store` when the
   page sets its own conditional headers, `no-cache` sends `Cache-Control: max-age=0`, and
   `no-store` and `reload` send `Pragma: no-cache` with `Cache-Control: no-cache`.
2. **2026-12-23.** Page loads were never asked for compressed. They are now:
   `gzip, deflate, br, zstd` over https and to this computer, `gzip, deflate` in the clear,
   and `identity` for a range.
3. **2026-12-23.** The old HTTP/3 lane made a connection per request, read the whole body
   before handing on its first byte, and could send a form a second time over TCP.
4. **2026-12-23.** An answer to a page's picture from another site could set any cookie for
   that site. See Design, cookies.
5. **2026-12-23.** `Referrer-Policy` was read from the last header line only. All lines count,
   and the last known policy in them wins.
6. **2026-12-23.** The forbidden request headers and methods were kept out by the page's own
   JavaScript, which the page can change (`request.headers._h`, `x._method`). They are now
   also refused in Rust (`script-runtime-api/forbidden.rs`), with F11 of the
   [fetch plan](2026-10-20_fetch_request_security_plan.md) for the origin.
7. **2026-12-24.** Loopback addresses aren't mixed content: an https page may ask
   `http://127.0.0.1` and `http://localhost`, as in the Secure Contexts standard.
8. **2026-12-24.** `h3-quinn` 0.0.10 panics when `stop_sending` is called on a stream with a
   read under way. Dropping the body stops the stream without it.
9. **2026-12-24.** Who a frame asks as follows the Referrer Policy draft, sections 8.3 and
   8.4. A document with an opaque origin (a sandboxed frame) and an `about:blank` frame send
   no referrer. A `srcdoc` frame asks as the page that embeds it and takes over its referrer
   policy, its scripts included. `script_runtime_api::frame_page` and `PageContext` hold
   these rules.
10. **2026-12-24.** Mixed content follows the page being visited, not only the asking
   document: a sandboxed or `http` frame in an https page gets no `http` pictures or scripts
   (Mixed Content draft, section 4.3).
11. **2026-12-24.** A request that itself says `Cache-Control: no-store` neither reads nor
   writes the cache.
12. **2026-12-24.** The `Origin` header went along with every cross-origin GET, pictures and
   styles included, and a form named its site even when the page's referrer policy withholds
   it. See Design, who asks.
13. **2026-12-24.** Without knowing what a request was for, an https page upgraded every
   `http` address it named. By the Mixed Content draft only pictures, audio and video are
   upgraded, and scripts, styles, fonts and frames are blocked.
14. **2026-12-24.** The test runner skips waiting time in a window (`skip` in
   `genet-wpt/src/harness.rs`), while the cache reads the real clock. Tests that let an
   answer age for three seconds can therefore only be judged in their worker variant.

## Open

- A frame shares its parent's fetch handler, so a frame's classic scripts name the top page
  as their referrer. A page from the web that is framed inside a page from this computer can
  still run classic scripts and open frames from local files. It can't read them.
- Pictures and fonts named in a stylesheet name the page as referrer, not the stylesheet.
- `Clear-Site-Data` for `"storage"` and `"executionContexts"` isn't acted on. Page storage
  belongs to the script runtime, and netfetcher has no way to reach it. `"clientHints"`
  has nothing to clear.
- When a frame navigates, the request doesn't say who asked, and it counts as a page visit:
  it uses its own part of the cache and first-party cookies (`queue_navigation` and
  `perform_navigation` in `script-runtime-api/frames.rs`). Only the first load of a frame
  names its page. `document.referrer` is always empty.
- `Refresh` headers and `<meta http-equiv="refresh">` do nothing in frames, so 54 subtests
  of `referrer-policy/generic` can't pass yet.
- A page's referrer policy follows its first `<meta name="referrer">`, not the one added or
  changed last, as the standard asks.
- Scripted engines get no session cookies from Turnstone yet. First, script must not read
  another site's stylesheet through `cssRules`, and pictures from other sites must taint a
  canvas (not checked).
- Connections aren't split by visited site, as the standard asks for next to the cache.
- Not built: keeping 206 answers, `No-Vary-Search`, `stale-while-revalidate`.
- A page opened from a link names no page it came from. It sends no `Referer`, and
  `SameSite=Strict` cookies go along although the link was on another site.
- No `Sec-Fetch-*` headers are sent. `Sec-Fetch-Site: none` stands for an address a person
  typed, so it would be wrong for a followed link until the point above is solved.

## Progress

- **2026-12-24.** P1 to P3 built, on Genet's main of that day.
- **2026-12-24.** P6 built, with what a request is for and when it says who asks.
- **2026-12-24.** P5 run on both engines. It showed two lost passes, both real (findings 9
  and 11 came out of the same run), and none after the fix. Run again with everything on the
  main it landed on: 196 passes gained on each engine, none lost.
- **2026-12-24.** P4 landed: Mere `b0e103663` (the setting), Inker `09267af`, Graphshell
  `730d92b3`, Turnstone `f4f7b38c`.

# Filter lists: checking requests against EasyList and uBlock lists

**Status (2026-12-24).** Phases 1 and 2 built. Phases 3 and 4 are open.

Turnstone's ruling D21 (Mark, 2026-12-12) asks for a "Built-in filter-list engine (adapting an
established Rust EasyList/uBO matcher) wired into netfetcher for Genet and into Inker's adapter
interception/rule-list hooks for hosted engines (naming any unfiltered path), configured by user
list URLs and O10 site toggles; rule WebExtension compatibility out". Release hardening D1 puts
badware lists on the same engine, on from the start, with an off switch. This plan holds Genet's
part. Settings, the list files and what a person sees are Turnstone's
([user agent taxonomy](https://github.com/merely-made/turnstone/blob/main/design_docs/2026-11-02_user_agent_taxonomy_plan.md), O14).

## Design

**One seam in netfetcher.** `FetchContext::filter` holds a `RequestFilter`. It hears the address,
the method, what the answer is for, who asks and which page is visited, and says `Pass`, `Block`
or `Rewrite`. The Fetch algorithm asks it at the top of each hop, before the page cache and the
network, so a kept answer and the end of a redirect are checked like everything else. WebSockets
ask it too. netfetcher knows nothing about lists.

**The lists in a crate of their own.** [`filter-lists`](../components/filter-lists/README.md)
implements the seam with [`adblock`](https://crates.io/crates/adblock), Brave's matcher
(MPL-2.0). It has no file or network access.

**Two engines instead of one.** Content lists (ads, trackers) and badware lists are compiled
apart:

- An exception in an ad list can't open a harmful site.
- The switch for a site turns off only the content lists. A person opens a harmful site with a
  separate answer, for that host, until the application ends.
- Pages themselves are held back only by badware lists. Rules such as `||example.com^` in ad
  lists would match pages too, and uBlock makes that a separate choice ("strict blocking").

**What the crate does before the matcher sees a list:**

- `adblock` reads `!#if` and `!#include` as comments, which would put rules for other browsers in
  force. The conditions are evaluated here, from uBlock's
  [description](https://github.com/gorhill/uBlock/wiki/Static-filter-syntax). Its code is GPL and
  was not used.
- Rules that hide elements are counted and left out (Phase 4).
- Hosts files and plain host names become `||host^`.
- In badware lists, a rule that names no kind of request gets `$all`, so it holds back pages too. In
  uBlock only `$doc`, `$all` and rules for a whole host do that. Here the person has said that the list
  names dangerous places, and many such lists are plain addresses (`rules.rs`, `names_no_kind`).

**A record for each visited page** says what was blocked, by which rule of which list. It starts
over when the page is loaded again.

## Phases

### Phase 1: the seam

**Done when:** a filter can refuse or change any request netfetcher makes, redirects, kept answers
and WebSockets included, and the caller learns which address was refused.

### Phase 2: the lists

**Done when:** lists in EasyList, uBlock and hosts syntax work through the seam; a badware list
holds back a page and an ad list doesn't; a site can be left out; what was blocked can be read for
each page; the cost of a check is measured at 5,000, 50,000 and 200,000 rules.

### Phase 3: rules for hosted engines

WKWebView and WebKitGTK take Apple's JSON rules, which `adblock` can write (feature
`content-blocking`).

**Done when:** the same lists give that JSON, split into the pieces those engines accept, and the
rules that can't be expressed are counted.

### Phase 4: hiding what is left behind

A blocked advertisement can leave an empty box. Element rules (`##`) would become a user style
sheet in Livery.

**Done when:** the element rules that apply to a page reach Livery as user styles, for pages
with and without scripts, and the cost for each page is measured.

## Open

- **Not read from lists yet:** `$popup`, `$csp`, `$permissions`, `$header`. `$redirect` blocks,
  since uBlock's replacement files are GPL and aren't shipped.
- **Frames.** A frame's first load is checked as a frame. A frame that navigates by itself still
  asks as a page would (the open point about frames in the
  [page cache plan](2026-12-23_page_cache_plan.md)), so only badware lists apply to it.
- A person's own rules, and ad lists that hold back pages too, need nothing new here: the
  first is another list, the second a choice in `ListFilter`.

## Findings

### 2026-12-24 the matcher

- One check costs 8 µs with 5,000 made-up rules, 15 µs with 50,000 and 26 µs with 200,000, on a
  4-core laptop. A page with 200 requests spends 3 ms on 50,000 rules. Compiling takes 42, 144 and
  649 ms, so it runs apart from the interface.
- With `debug` off, `adblock` forgets each rule's text and list. It stays on, because the list of
  blocked requests has to name both.
- Four packages are new in the lock: `adblock`, `addr`, `flatbuffers`, `seahash`.
- `adblock`'s `single-thread` feature is on by default and makes its engine unusable from several
  threads. It is off here.

## Progress

- 2026-12-24: Phases 1 and 2. 17 tests in `filter-lists`, 6 new ones in netfetcher (175 in all).
- 2026-12-24: An address that names itself as the visited page, as a feed does, is checked for harm
  only. `warning` no longer waits for the rules, so an interface can ask it. `counts` reads the two
  numbers without copying the list of addresses. 19 tests in `filter-lists`.
- 2026-12-24: Badware lists hold back pages by rules that name no kind of request, and lists of plain
  addresses work. 21 tests in `filter-lists`.

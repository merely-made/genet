# Page modules plan: module scripts, `import()`, import maps and WebAssembly modules

**Status (2026-12-23).** In progress. P1 and P2 are done; P4 and P5 are next, then P3 and P6.

Genet runs a parser-inserted `<script type=module>` of the top document and its
static imports, once. Everything else about modules on pages is missing:

- `import()` works only while the module script that calls it is being loaded.
  Later calls, and calls from classic scripts, event handlers and timers, fail.
- Module scripts that script inserts, and module scripts in frames, never run.
- There is no import map, no `import.meta.resolve`, no JSON, text or CSS module,
  and WebAssembly files can't be imported.
- A module's thrown value reaches `window.onerror` as a message string.
- Each document load evaluates a shared dependency again for every module script.

The [WebAssembly pages plan](2026-11-25_webassembly_pages_plan.md) left ES module
integration out (its D1). Mark asked for WebAssembly standards work on 2026-12-23,
and WebAssembly modules can't exist on pages without the loader this plan builds.

**Not here:**
- Module service workers, worklets and speculation rules.
- Module preloading (`<link rel=modulepreload>`): it needs preload links first.
- Content Security Policy checks on modules, which belong to that lane
  ([fetch plan](2026-10-20_fetch_request_security_plan.md), P5).

## Design

**The engine links and runs modules, Genet loads them.** `script-engine-api` gains
functions to make a module from text, list what it imports, name the module that
answers each import, link, run and look up exports, plus one handler that receives
every `import()`. The engine never resolves a specifier or fetches. Both engines
answer their own load requests from the table Genet filled in.

**The loader is Rust, in `script-runtime-api/modules/`.** Page script can't reach or
tamper with it, and the import map rules are pure data with unit tests. It follows
the HTML standard's module map: one entry per URL and module type in each document,
kept after success, dropped after a failed fetch so that a later import tries again.
A graph load walks its modules with a work list, not recursion.

**A script or module carries where it came from.** An origin is the base URL plus the
fetch options (credentials and referrer policy). Classic scripts get one too, so
`import()` in an external classic script resolves against the script's own URL. The
nonce and the parser metadata join it when Content Security Policy needs them.

**The module map goes by requested address.** Two addresses that redirect to the same
file are two modules, as in the standard. The final address is only the base for the
file's own imports.

**Hosts keep one loading interface.** `FetchHandler` gains `can_start`, so that a graph
wider than the host's limit waits for room, and `wait`, so that the parser can block on
a file that is already on its way. `ParserScriptLoader::load_module` takes the whole
request and gives back the whole response, for documents without a fetch handler.

**JSON, text and WebAssembly modules are module text that Genet writes.** The text
reads its values from a private `import.meta`. The engines need no other module kind.

**Script elements follow "prepare" and "execute" in the standard for every kind of
script.** One implementation in Rust serves the parser, `document.write`, frames and
scripts that script inserts. Blocking loads stay blocking, because the parser can't
wait for an event. Everything else starts a fetch and runs as a task.

## Phases

### P1. Engine interface

**Done-conditions:**
- `script-engine-api` has the module functions with defaults that refuse. Vano and
  Bole implement them.
- The same tests pass on both engines: a graph with a cycle, a missing export, a
  thrown value kept by identity, top-level `await`, an `import()` answered at once,
  answered later and refused, `import()` from a classic script and from a function
  that outlives its script, and a source phase import.
- Discarding a realm frees its modules.

### P2. Loader and import maps

**Done-conditions:**
- `import()` works at any time from classic scripts, modules, event handlers, timers
  and frames, and resolves against the script that calls it.
- Import maps: `imports`, `scopes`, `integrity`, several maps in one document, and
  the resolved module set. The parsing, merging and resolving rules have unit tests.
- `import.meta.url` and `import.meta.resolve`.
- A module's thrown value, and a parse error, reach `error` events as the value itself.
- `import-maps` and `the-script-element/module` in genet-wpt have maps on both
  engines. No pass is lost, and the remaining failures are listed with their reason.

### P3. Script elements

Takes up phase P1 of the [parser and script plan](2026-11-03_parser_script_frontier_plan.md)
and the script part of phase P2 in the [fetch plan](2026-10-20_fetch_request_security_plan.md).
It comes after P4 and P5, because the `conformance` branch already has event handler
attributes on every element (`onload`, `onerror`) and changes the same files. This phase
builds on that once it is on main.

**Done-conditions:**
- Inserted module scripts and module scripts in frames run.
- External scripts of every kind fire `load`, or `error` when they can't be fetched.
- Inserted external scripts load in the background: as soon as ready, or in order with
  `async = false`. They hold back the window's `load` event.
- `nomodule`, `event` with `for`, and an empty `src` do what the standard says.
- The `execution-timing`, `moving-between-documents` and `microtasks` maps lose no pass
  on either engine.

### P4. JSON and text modules

CSS modules wait for constructed style sheets, which Genet doesn't have. Until then
`"css"` is refused like an unknown type.

**Done-conditions:**
- `with { type: "json" }` and `"text"`, with the MIME type checks of the standard. An
  unknown type or attribute fails the way the standard says.
- The `json-module`, `text-module`, `css-module` and `import-attributes` maps lose no
  pass, and the remaining failures are listed with their reason.

### P5. WebAssembly modules

**Done-conditions:**
- `import * as m from "x.wasm"`, `import source`, and `import.source()`, with imports
  and exports between WebAssembly and JavaScript modules in both directions, cycles
  included.
- `WebAssembly.namespaceInstance`, `WebAssembly.AbstractModuleSource`.
- `wasm/jsapi/esm-integration` and `wasm/webapi/esm-integration` have maps on both
  engines, and the remaining failures are listed with their reason.

### P6. Workers

**Done-conditions:**
- `new Worker(url, { type: "module" })` and `import()` in classic and module workers.
- The `workers/modules` map loses no pass on either engine.

## Findings

- (2026-12-23) The HTML standard asks for the fetch when a module script is prepared,
  not when it runs. A module script moved to another document before it runs has
  already been fetched once.
- (2026-12-23) netfetcher checks `integrity`. The runner's disk files and hosts that
  only know addresses don't, so the module loader checks it itself, with the same
  `genet-sri` crate.
- (2026-12-23) A page opened by file path had a bare path as its address, and nothing
  resolves against that. Documents turn paths into `file:` addresses now.
- (2026-12-23) Vano ran the reactions of `import()` and of async generators in the realm
  the host had entered last, so their errors belonged to the wrong page. Fixed in Vano.
- (2026-12-23) `LocalFetcher` doesn't decode percent escapes, so scripts of a page in a
  folder with a space in its name can't be found. Not changed here.
- (2026-12-23) A later import map can't change how a specifier resolves once it has been
  used. The standard's steps drop a top-level rule when the used specifier is the start of
  the rule. Its own example, and three official tests, drop the rule when it covers the
  used specifier: the same text, or a prefix ending in `/`. Genet does the second, for
  top-level rules and scopes alike.
- (2026-12-23) When a file asks for a specifier that can't be resolved, every later import
  of that file rejects with the same error object. The standard's steps make a new one
  each time; an official test expects the same one.
- (2026-12-23) A failed fetch isn't remembered: importing the same address again tries
  again. That is what the standard says now. Three checks in our copy of the official
  tests still expect the opposite, and the current upstream copies have changed.
- (2026-12-23) An inserted script without `src` or text stays unstarted until it has text.
  Genet parsed an empty inserted import map and reported an error.
- (2026-12-23) Genet has no `Window` interface object. Several official tests look for one
  to tell a page from a worker, and take their worker path on Genet's pages.
- (2026-12-23) `with { type: "css" }` fails with a `TypeError`, as an unknown type does. A
  CSS module's default export is a constructed style sheet, and Genet has none:
  `CSSStyleSheet` exists there without a constructor.

## Progress

- (2026-12-23) P1 done. The interface is in `script-engine-api/modules.rs`, the shared
  tests in `script-engine-api/conformance/`, and each adapter runs them from
  `tests/modules.rs`. Both engines settle an `import()` after the same number of
  microtasks, whether it is answered at once or later. A snapshot clone of a Vano
  engine is refused while the host holds modules, as it is for live WebAssembly objects.
- (2026-12-23) The shared tests showed that the Bole adapter kept the targets of
  `WeakRef.prototype.deref()` alive when no job was queued. Every microtask checkpoint
  releases them now.
- (2026-12-23) P2 done. In `script-runtime-api/modules/`, `mod.rs` holds a document's
  module map and open loads, `graph.rs` walks a graph, `fetch.rs` asks for files and
  checks what comes back, `import_map.rs` has the import map rules with their unit tests,
  and `imports.rs` answers `import()`. `scripts/` prepares and runs module scripts and
  import maps, for the parser and for inserted scripts. The page tests are in
  `script-runtime-api/tests/modules.rs`.
- (2026-12-23) Hosts: `ScriptResourceBridge` answers module requests within its request
  limit. `ScriptedDocument` falls back to its loader where a host only knows addresses.
  The runner's disk files answer module requests with the headers and redirects they give
  `fetch()`. Tests: `genet-scripted/tests/module_fetches.rs` and
  `genet-documents/tests/local_modules.rs`.
- (2026-12-23) Older tests that changed: two addresses that redirect to one file are two
  modules (`module_graph_resolves_against_final_urls_and_inline_base` in
  `genet-scripted`), a module's file is asked for before the script runs
  (`pending_script_adoption.rs`), and pages with module scripts need an address
  (`parser_script_interleaving.rs`).

# Page modules plan: module scripts, `import()`, import maps and WebAssembly modules

**Status (2026-12-26).** All six phases are built. What still fails in the official tests,
and what it waits for, stands at the end of the progress notes.
[Receipts](archive_docs/receipts/2026-12-23_page_modules_plan_receipts.md).

Before this plan, Genet ran a parser-inserted `<script type=module>` of the top document
and its static imports, once. Everything else about modules on pages was missing:

- `import()` worked only while the module script that called it was being loaded.
  Later calls, and calls from classic scripts, event handlers and timers, failed.
- Module scripts that script inserts, and module scripts in frames, never ran.
- There was no import map, no `import.meta.resolve`, no JSON, text or CSS module,
  and WebAssembly files couldn't be imported.
- A module's thrown value reached `window.onerror` as a message string.
- Each document load evaluated a shared dependency again for every module script.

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
It comes after P4 and P5, because it builds on the event handler attributes (`onload`,
`onerror` on every element) that reached main on 2026-12-23.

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
- `importScripts` asks as the worker's own site, and hides the errors of another site's
  scripts.
- One way to run modules: the resolver functions are gone from `script-engine-api` and both
  adapters.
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
- (2026-12-23) Both engines broke a module that was running when the host linked to it.
  Bole stopped with an assertion, and Vano set the module up again and lost its values. A
  WebAssembly file and a script that import each other get there. Fixed in both engines,
  and the shared tests cover it.
- (2026-12-23) The official `wasm/webapi/esm-integration` files are older than the proposal
  in places. They expect exported globals as `WebAssembly.Global` objects, where the text
  says plain values that stay current, and a `LinkError` for a script value that is read too
  early, where it says `ReferenceError`. Genet follows the text.
- (2026-12-23) A module from another site can't change the referrer of its imports, because
  the `Referrer-Policy` header is filtered out of a CORS response before the loader sees it.
  Requests also don't say what they are for, so a server can't tell a JSON request from a
  script. P3 gives requests a destination, which settles both. (2026-12-26: it does. No page
  can read the answer to a script request, so netfetcher leaves all its headers to the loader.)
- (2026-12-23) Genet has no `innerText`. Setting it adds a plain property. Two import map
  tests write their script text that way.
- (2026-12-23) The language suite runner gave `import()` a loader only in module tests. In
  plain scripts it had none, so about 300 files on each engine failed whatever the engine
  did. Scripts load their modules through the page loader there now. A `SyntaxError` while a
  dependency loads belongs to the resolution phase, as the suite's rules say. In the module
  folders of the language suite 332 more files pass on Vano than before this work, and 310 on
  Bole. None is lost.
- (2026-12-23) About 600 short scripts and modules, run on both engines, found faults that no
  official file covers. On Vano a module whose only `await` was a top-level `for await`, and a
  block that declared a function twice, ended the page's process. A function that only
  assigned to `arguments`, or named it in some patterns, had no arguments object. On Bole a
  module that ended with `export { a }` and no semicolon was refused, and so was an async
  arrow function as the default export. A direct `eval` could not see `arguments`, and the
  computed name of a class method could not use a closure. On Vano a function declared in a
  block was not visible after the block (section B.3.2 of the language standard). All of these
  are fixed in the engines. Still open: Bole reads every `async(` as the start of an arrow
  function.
- (2026-12-23) Lists from `getElementsByTagName`, `getElementsByClassName` and `children`
  walked the whole page for every element that was read. The official harness loops over
  `getElementsByTagName("script")` whenever a check fails and the engine has `error.stack`,
  so one SVG file with 456 checks never finished on Bole, and stopped finishing on Vano when
  it got `error.stack`. A list keeps its elements now until the page's structure changes, or
  a `class` attribute for a list by class. The tests are in
  `script-runtime-api/tests/element_lists.rs`.
- (2026-12-24) The constructors of the HTML element interfaces were ordinary functions, so
  both engines read `prototype` from the new target before the checks for its definition.
  Five official checks of that order passed on Vano only because it couldn't call a proxy,
  and failed once it could. They are classes now that extend each other, so
  `Object.getPrototypeOf(HTMLDivElement)` is `HTMLElement`. The tests are in
  `script-runtime-api/tests/custom_element_reactions.rs`.
- (2026-12-24) Three files in `html/dom/render-blocking` lost 9 checks from disk and 6 from the
  test server. They ask whether a module script is still loading when the first frame comes.
  Module scripts in those pages used to never load, so the answer was yes for the wrong reason.
  Now they run, and the parser waits for them. P3 loads them beside the parser. (2026-12-26: it
  does. From disk the files are there before the first frame, so these checks fail there, and
  those that wait for the scripts to load pass.)
- (2026-12-24) Two files in `the-script-element/css-module` lost 3 checks. They passed because
  a style sheet failed as JavaScript. Now `"css"` is refused as a module type that isn't
  allowed, which is what the standard says for a page without CSS modules.
- (2026-12-23) Both adapters still have the older way in: `eval_module`, `observe_module` and
  `set_owned_module_resolver`, each with its own cache. Module tests of the language suite,
  `ScriptedDocument::evaluate_module` and `genet-scripted-worker` use it. P6 moves them to
  the page loader and removes it. (2026-12-26: gone.)
- (2026-12-24) Hosts that only load by address refuse a request that carries more than an
  address. An integrity value therefore goes only into `http` and `https` requests, and Genet
  checks all other files itself.
- (2026-12-24) A script element that waits for its file keeps its tree from being collected.
  Its `load` or `error` event comes even when nothing else refers to it any more.
- (2026-12-25) `importScripts()` asks as the worker's own site, with mode "no-cors" and
  credentials "same-origin", as the standard says. It used to ask as the host and left the
  credentials out by hand for other sites. They still get none.
- (2026-12-25) The runner drove the generated `.worker-module` variants of a test as ordinary
  pages. They start module workers now, and the variants for shared and service workers are
  left out. That is why `the-script-element` has 471 files where it had 482.
- (2026-12-26) A module graph reports the first error that arrives, which is the standard's
  present text. `choice-of-error-1` and `error-type-1` expect the older rule, the first error
  in the order of the imports.
- (2026-12-26) The runner's timers stand still while a file is loading, and `document.cookie`
  doesn't reach its cookie jar. Three files of these folders need one or the other.
- (2026-12-26) The `load` event of a window comes after its scripts, images and frames have
  loaded. It used to come too early, and 24 checks on three pages had passed because of that:
  what they wait for (`<picture>`, a refresh by `<meta>`, a change of `location.protocol`)
  doesn't exist in Genet. An image with `loading="lazy"` doesn't hold the event back.
- (2026-12-26) The runner reads scripts of other hosts from disk now. Four checks that expect a
  Content Security Policy to stop such a script fail since then, because Genet has no check on
  scripts.
- (2026-12-26) `moving-between-documents` lost 68 checks on 24 pages from the test server, and
  none from disk. The pages move a script out of a frame while it loads. It must not run then.
  They had passed because the frame ran the script before the page could look. Half of them need
  style sheets that hold back the scripts of a frame. The others move an element that the parser
  is still filling into another document, which `ScriptedDom` refuses.
- (2026-12-26) While the parser of a top document waits for a file, nothing else of the page
  runs. An `async` script that is there already runs after the `defer` script that the parser
  waits for, and `execution-timing/085.html` fails for it from the test server.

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
- (2026-12-24) What still fails in `import-maps` and `the-script-element/module`, from the test
  server: on Vano 33 files need P3, 16 need P6, 26 need something else and 1 only runs out of
  time on a busy machine. On Bole it is 36, 16, 26 and 2. Imports inside strings that become
  scripts (`setTimeout`, `eval`, `Function`), `import defer`, Content Security Policy and module
  preloading are most of the 26. The receipts have the list.
- (2026-12-23) P4 done. `modules/content.rs` decides what a response is from its MIME type and
  the `type` attribute, and makes the module.
- (2026-12-23) P5 done. `genet-wasm/src/bootstrap_modules.js` writes the text for a WebAssembly
  file, with its imports as `import` statements and its exports as bindings. A global that
  another WebAssembly file imports arrives as the global itself, not as its value. The page
  tests are `tests/module_types.rs` and `tests/wasm_modules.rs`.
- (2026-12-26) P3 done. In `script-runtime-api/scripts/`, `facts.rs` reads what an element asks
  for, `prepare.rs` decides whether and when it runs, `classic.rs` loads classic scripts,
  `execute.rs` runs both kinds, and `mod.rs` keeps the scripts that wait: for the parser, for
  the end of parsing, for their turn, or only for their file. `dom/markup_insertion/pump.rs`
  drives the parser for pages, frames and `document.write()`, and `document_load.rs` takes a
  document to its `load` event. `resource_bridge.rs` gives the runtime the same loader that
  `fetch()` has, so scripts share the page's cookies, cache and request limit. The page tests
  are in `tests/script_elements.rs`.
- (2026-12-26) P6 done. `worker/script.rs` loads a worker's script, classic or module, and
  `worker/requests.rs` lets the page ask for what the worker needs, in the worker's name.
  `modules/host.rs` is the way for hosts to run a module: `Runtime::start_module`,
  `observe_module` and `leave_module`. The resolver functions are gone from
  `script-engine-api` and both adapters. Tests: `tests/worker_scripts.rs`,
  `tests/worker_requests.rs` and `tests/host_modules.rs`. On Bole one page of `workers/modules`
  reaches the time limit, because it starts 33 workers one after the other and each needs
  almost half a second there.
- (2026-12-26) What still fails in `import-maps` and `the-script-element/module` with all phases,
  from the test server on Vano: 37 files. Seven need `innerText`. Seven run `import()` in text that
  a timer, a promise job or another window compiles. Six need a Content Security Policy for
  scripts, five module preloading, four `import defer`. Three expect an older text of the standard
  on which error of a module graph counts. Three need more from the runner: `document.cookie`
  doesn't reach its cookie jar, and its timers stand still while a page waits for a file. The last
  two want the line of an error in an inline module and a shared worker. On Bole three more files
  fail, because its messages about missing exports don't name the file.

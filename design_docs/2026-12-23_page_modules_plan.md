# Page modules plan: module scripts, `import()`, import maps and WebAssembly modules

**Status (2026-12-23).** In progress. P1 is done; P2 is next.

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
fetch options (credentials, nonce, parser metadata, referrer policy). Classic scripts
get one too, so `import()` in an external classic script resolves against the script's
own URL.

**JSON, text, CSS and WebAssembly modules are module text that Genet writes.** The text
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

**Done-conditions:**
- Inserted module scripts and module scripts in frames run.
- External scripts of every kind fire `load`, or `error` when they can't be fetched.
- Inserted external scripts load in the background: as soon as ready, or in order with
  `async = false`. They hold back the window's `load` event.
- `nomodule`, `event` with `for`, and an empty `src` do what the standard says.
- The `execution-timing`, `moving-between-documents` and `microtasks` maps lose no pass
  on either engine.

### P4. JSON, text and CSS modules

**Done-conditions:**
- `with { type: "json" }`, `"text"` and `"css"`, with the MIME type checks of the
  standard. An unknown type or attribute fails the way the standard says.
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
- (2026-12-23) Nothing in the `fetch()` path checks `integrity`, in netfetcher or in the
  runner. The module loader checks it itself. `fetch(url, { integrity })` stays unchecked
  and belongs to the fetch lane.

## Progress

- (2026-12-23) P1 done. The interface is in `script-engine-api/modules.rs`, the shared
  tests in `script-engine-api/conformance/`, and each adapter runs them from
  `tests/modules.rs`. Both engines settle an `import()` after the same number of
  microtasks, whether it is answered at once or later. A snapshot clone of a Vano
  engine is refused while the host holds modules, as it is for live WebAssembly objects.
- (2026-12-23) The shared tests showed that the Bole adapter kept the targets of
  `WeakRef.prototype.deref()` alive when no job was queued. Every microtask checkpoint
  releases them now.

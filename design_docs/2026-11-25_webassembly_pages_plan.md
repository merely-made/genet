# WebAssembly pages plan: the `WebAssembly` object in documents and workers

**Status (2026-12-23).** P1 through P10 are done. Scripted pages, iframes, replacement
documents and dedicated workers have the WebAssembly 3.0 JavaScript interface on both
engines. Calls can wait for promises (JSPI) on wasmi. Wasmtime is a second runtime behind a
cargo feature that is off by default. A `WebAssembly.Module` can be copied and sent to
frames and workers. WebAssembly files as ES modules are phase P5 of the
[page modules plan](2026-12-23_page_modules_plan.md).

What is left, with the finding that explains it:

- Shared memory needs `SharedArrayBuffer` over foreign memory in both engines. wasmi has no
  threads, and Wasmtime's interpreter has no shared memory.
- JSPI on Wasmtime needs a change in Wasmtime (18).
- The streaming calls read the whole body before they compile (12).
- The `window.open` settings-object tests remain unresolved (10).
- Seventeen Bole WPT expectation files drifted independently of Annex B and need a
  comparison on an idle machine (8).

The [open questions](#open-questions) are whether to propose a zero-page growth hook to
wasmi, and which runtime is the default. The
[archived object plan](archive_docs/2026-11-25/2026-11-22_webassembly_object_plan.md)
records the original design and standalone measurements, and the
[receipts](archive_docs/receipts/2026-11-25_webassembly_pages_plan_receipts.md) hold the
counts for P7 to P10.

**Not here:**
- **Engine-level work.** Bounding plain script on Vano or Bole.
- **A browser build of Genet,** where the page's own `WebAssembly` is the backend
  (the old plan's D2).
- **Content Security Policy** for WebAssembly (`wasm-unsafe-eval`), which belongs to the
  [fetch plan](2026-10-20_fetch_request_security_plan.md).

## Constraints

- `script-engine-api` stays engine-neutral. The hook D2 adds has a default that refuses, as
  `eval_bounded` does, and a backend built without wasm refuses rather than pretending.
- The JavaScript interface spec is the guide, and the WPT `wasm/jsapi` tests are the yardstick. The
  standalone runner's count is the baseline to match: 946 of 1066 on both engines, as of Vano
  `a739d12d` and Bole `85dd7391`.
- Vano and Bole are ours to change. Changes are additive and named here before they are made.
- Builds go through `tools/build_storage.py`, one lane per phase.

## Phases

### P1. A hook and the wiring (D2, D3, D4)

**Done-conditions:**
- `ScriptEngine` gains an install hook for `WebAssembly` that takes an optional fuel allotment. It
  refuses by default. Vano and Bole implement it when built with `wasm`.
- `genet-documents`' `scripted` and `scripted-nova` features turn on each engine's `wasm` feature
  (D3), and so does Ortet through them.
- Each scripted document session installs the object when its realm is made, with no fuel unless the
  embedder sets some (D4).
- Dedicated workers do the same.
- A document test on each engine compiles and calls a module from page script.

### P2. `wasm/jsapi` in genet-wpt

**Done-conditions:**
- genet-wpt runs `wasm/jsapi` as `.any.html` and `.any.worker.html` on both engines.
- The results are in expectation files beside the existing ones.
- The pass count on the window scope matches the standalone runner's 946 of 1066 on each engine, or
  each difference is explained in Findings.
- The standalone `wasm_jsapi` examples stay as fast checks.

### P3. Streaming compilation

**Done-conditions:**
- `WebAssembly.compileStreaming` and `instantiateStreaming` take a `Response` or a promise of one. They
  follow the spec's checks on MIME type, `ok` status and a used body, and they reject with the
  spec's errors.
- Documents and workers have them on both engines.
- `wasm/webapi` in genet-wpt has expectation files. Any subtests it can't pass are listed in Findings
  with the reason.

### P4. Freeing what script has dropped

**Done-conditions:**
- A module, instance, memory, table, global or function handle that script can no longer reach is
  released from wasmi's store, or from the handle tables that keep it alive, during the engine's own
  collection. The same goes for externref slots.
- The design comes back to Mark as a fork before it is built, where more than one shape is
  defensible.
- A test on each engine compiles and drops modules in a loop and shows that the held count stays
  bounded.

### P5. Annex B on Bole

**Done-conditions:**
- genet-bole builds Boa with `annex-b`, so Bole in Genet has `escape`, `unescape` and the rest of the
  web-compatibility annex, as Vano has.
- The `wasm_jsapi` runner no longer needs its `unescape` polyfill on Bole, and still reads 946.
- genet-bole's tests pass.
- Every Bole WPT expectation file that changes is regenerated, and each change is explained in
  Findings.

### P6. wasmi's SIMD and 64-bit memory

**Done-conditions:**
- genet-wasm turns on wasmi's `simd` and `memory64`.
- At the JavaScript boundary, `v128` behaves as the spec says: it throws a `TypeError` when it would
  cross.
- `WebAssembly.Memory` and `WebAssembly.Table` take the `address` member and use BigInt where the
  interface's 64-bit additions say to.
- The shared conformance tests cover both features.
- The `wasm_jsapi` count is re-read and recorded.

### P7. A seam under the object, and Wasmtime as a second runtime

Open question 4 described this shape. The phase adds the seam and the second runtime and
leaves the default alone.

**Done-conditions:**
- `genet-wasm`'s handle tables, import plan and natives work on neutral types over a `Runtime`
  trait. wasmi is one implementation, and nothing outside its module names `wasmi::`.
- The cargo feature `wasmtime` adds a second implementation for native hosts. It is off by
  default. An embedder chooses with `use_wasm_runtime`, and genet-wpt with `--wasm-runtime`.
- The shared tests run on each runtime a build has.
- `wasm/jsapi`, `wasm/webapi` and `wasm/core` lose no pass on either engine.

### P8. WebAssembly 3.0 in script

**Done-conditions:**
- `Tag`, `Exception` and `JSTag`; garbage-collected objects and typed references as values;
  the js-string builtins, imported string constants and the compile options that name them.
- A name appears in script only where the runtime can back it.
- The type errors that Finding 9 left open are thrown.
- The shared tests cover each of these.

### P9. Promise integration

**Done-conditions:**
- `WebAssembly.Suspending`, `WebAssembly.promising` and `WebAssembly.SuspendError` on a
  runtime that can pause a call, with several paused calls that finish in any order.
- A paused call that can never go on is let go.

### P10. Copying and sending modules

**Done-conditions:**
- `structuredClone` and `postMessage` take a `WebAssembly.Module`, and the copy keeps its
  compile options. Frames, workers and message ports of the same site get it.
- A receiver on another site gets a `messageerror` event. History, IndexedDB and transfer
  lists refuse a module.
- The `wasm/serialization` and `safe-passing-of-structured-data` maps lose no pass.

## Decisions

- **D1. Lane scope (Mark, 2026-11-25):** Evidence: the open items of the archived plan (its
  Findings 48 and 54). wasmi 2.0.3's configuration has no switch for exceptions or GC types.
  Offered: wiring, lifetime and fixes (recommended); that plus JSPI and the string builtins; wiring
  only, first. Answer: "Wiring, lifetime, fixes (Recommended)". What follows: P1 to P6. JSPI and the
  string builtins stay open (see Open questions). Outcome: new.

  Links: area Scripting · plans webassembly-pages P1, webassembly-pages P2, webassembly-pages P3, webassembly-pages P4, webassembly-pages P5, webassembly-pages P6 · summary The WebAssembly follow-up covers wiring into pages and workers, freeing, Bole's Annex B and wasmi's SIMD and 64-bit memory.

- **D2. An install hook on `ScriptEngine`:** Evidence: document sessions are generic over
  `ScriptEngine` (`components/genet-documents/src/engines/scripted.rs:42`), so a session can't
  reach an engine's inherent `install_webassembly`. Taken as the D3 wiring requires, not offered
  as a fork. What follows: one trait method with a refusing default, the same pattern as
  `eval_bounded`. Outcome: revises the archived plan's D4 and D12, which kept the trait unchanged
  while nothing generic had to install the object.

  Links: area Scripting · plans webassembly-pages P1 · summary ScriptEngine gains a refusing-by-default hook that installs WebAssembly, so generic document sessions can turn it on.

- **D3. On with scripted (Mark, 2026-11-25):** Offered: on with `scripted` (recommended); a
  separate `wasm` feature on genet-documents and Ortet; a setting for each document. Answer: "On
  with scripted (Recommended)". What follows: every scripted page sees `WebAssembly`, as in a
  browser, and the scripted build now includes wasmi. Outcome: new.

  Links: area Scripting · plans webassembly-pages P1 · summary Scripted documents get WebAssembly by default through genet-documents' scripted features.

- **D4. Unbounded unless set (Mark, 2026-11-25):** Evidence: neither JavaScript engine can bound
  plain script (archived plan, D13), so a fuel limit on wasm alone stops no hostile page.
  Offered: unbounded unless set (recommended); an allotment for each task; a fixed budget for each
  document. Answer: "Unbounded unless set (Recommended)". What follows: documents install with no
  fuel, and embedders may pass some through the hook. Outcome: new.

  Links: area Scripting · plans webassembly-pages P1 · summary Documents run WebAssembly without a fuel limit unless the embedder sets one.

- **D5. Two agents at a time (Mark, 2026-11-25):** Offered: two at a time (recommended); three;
  one. Answer: "Two at a time (Recommended)". What follows: P1 and P5 first, then P4 and P6, with
  P2 and P3 following P1. Each agent has its own worktree and build lane, and each result is
  reviewed before it lands on main. Outcome: new.

  Links: area Scripting · plans webassembly-pages P1, webassembly-pages P4, webassembly-pages P5, webassembly-pages P6 · summary The WebAssembly pages lane runs two agents at a time.

- **D6. Keepers and an idle reset (Mark, 2026-11-25):**
  - **Evidence:** Findings 11. wasmi frees nothing short of dropping the store, and Genet pins every
    wrapper, import and externref.
  - **Offered:** keepers and an idle reset (recommended); one store for each linked group; releasing
    handles only.
  - **Answer:** "Keepers + idle reset (Recommended)".
  - **What follows:**
    - Wrappers register with a `FinalizationRegistry` that releases their handles and module bytes.
      The handle tables reuse released slots.
    - Import functions and externref values are held from script, by a keeper for each linked
      group. The tracing collector then reclaims cycles, and no root is added per crossing.
    - Every buffer script can see keeps its keeper alive.
    - When no wrapper or buffer is live, the host drops its wasmi engine and store and starts fresh.
  - **What stays:** a long-lived instance still lets the store's small entries grow, and memory bytes
    are freed only at a reset.
  - **Outcome:** new; answers P4's design fork.

  Links: area Scripting · plans webassembly-pages P4 · summary Dropped WebAssembly is freed through FinalizationRegistry, keepers held from script, and a reset of the wasmi store once nothing is live.

## Open questions

1. **JSPI.** Taken up on 2026-12-23 as P9. Mark asked for standards conformance work that day and
   said "webassembly-oriented things were my first thought". This lane read that as lifting the
   limit D1 set. wasmi's resumable calls carry it.
2. **The js-string builtins.** Taken up on 2026-12-23 as part of P8, on the same reading.
3. **D7 of the archived plan.** A grow by zero pages from wasm still can't be seen. The fix needs a
   change in wasmi (Findings 1). Whether to propose that change upstream is Mark's call.
4. **One Wasm runtime.** Moved here from the live authoring plan by its D43 (2026-12-08). Wasmtime
   runs core modules, so this object could sit on it and leave one engine in the graph, and the
   features blocked on wasmi (exceptions, GC types, threads) would come with it. There is no
   backend seam today: `wasmi::` is used in five `genet-wasm` files and in six engine files under
   `script-engine-boa/wasm` and `script-engine-nova/native/wasm`, and Genet names no wasmtime. A
   page's `WebAssembly.compile` takes arbitrary bytes at run time. Graphshell's guest-runtime
   plan timed wasmi at 115 to 121 ms, Wasmtime's compiler at 44 ms and Pulley at 336 ms on its
   guests (`2026-11-21_guest_runtime_plan.md` L367). Recommended when it was raised: no swap. If
   those features are wanted, `genet-wasm` gains a backend seam with Wasmtime as a second backend
   for native hosts, and wasmi stays for a browser-hosted build. **2026-12-23:** P7 built the seam and the
   second backend. What Mark still has to choose is the default for native hosts. Finding 17
   compares the two.

## Findings

1. 2026-11-25: wasmi 2.0.3 returns early on a grow by zero (`wasmi_core` `memory/mod.rs:184`,
   `if additional == 0 { return Ok(self.size()) }`). It does this before the resource limiter's
   `memory_growing` runs, so no host hook sees the grow. The archived plan's D7 can't be fixed from
   Genet's side.
2. 2026-11-25: wasmi 2.0.3's `Config` has switches for SIMD, relaxed SIMD, multi-memory, tail
   calls, extended constants, custom page sizes and wide arithmetic, plus a `memory64` cargo feature.
   It has none for exception handling, GC types or threads. genet-wasm turns wasmi's default features
   off, so `memory64` and `simd` are off as well.
3. 2026-11-25: pages never run in the engine's main realm. `open_top_realm` goes through
   `Runtime::create_child_realm` (`components/script-runtime-api/lib.rs`), so the install hook
   takes a realm, and each window realm, iframes included, evaluates the bootstrap once. All the
   realms share the engine's one wasm store and fuel. Fuel is therefore a setter of its own
   (`set_webassembly_fuel`). Before that change, the next realm's install would reset it.
4. 2026-11-25: installing at realm creation doesn't conflict with Vano's snapshot clones. Vano
   refuses to clone only when wasm objects are live. An object that is installed but unused clones
   with a fresh store.

5. 2026-11-25: realms made inside a native callback had no `WebAssembly`. These come from
   `create_realm_from_call` in `components/script-runtime-api/frames.rs`, which makes every iframe
   realm and the document a top-level navigation opens. A second hook installs into the callback's
   realm (P1, reopened).
6. 2026-11-25: genet-wpt `wasm/jsapi`, before the frame-realm fix:
   - **Window scope:** 946 of 1072 on both engines. Every file the standalone runner reads gives the
     same count. The extra subtests are `idlharness` (it fetches `WebIDLParser.js`, and the disk mode
     has no server) and `reserved-import-names`.
   - **Workers:** 934 of 1071 on Vano and 934 of 1059 on Bole.
   - **Bole timing:** Bole's `js-string/constants` needs about 20 s, which overruns a worker's
     10-second testharness limit. Bole is recorded at `--jobs 3`, because `instantiate-bad-imports`
     flakes at 6.
7. 2026-11-25: `importScripts` evaluates each script with an indirect eval
   (`components/script-runtime-api/worker.rs:1657`). A top-level `let` or `const` in one imported
   script is therefore invisible to the next, where classic scripts share the global lexical
   environment. That costs 12 worker subtests in `wasm/jsapi` (`constructor/instantiate`,
   `instance/constructor`), and it affects every worker test that splits top-level bindings across
   scripts. The fix needs an eval of a global script from a callback that keeps the thrown value.
   `eval_from_call` turns errors into strings. This is a worker runtime bug, not a wasm one, so it is
   left open here.

   **2026-12-01:** The worker now executes each successfully loaded import as a
   classic script in its own global realm, using the callback evaluator that
   preserves the thrown JavaScript value. On Windows, the native dedicated-worker
   helper passed all 57 `constructor/instantiate` and 29 `instance/constructor`
   worker assertions on both Bole and Vano, including the 12 failures above.
   The before/after pins, the Vano baseline timeout and its no-GC control, and
   separate served lexical/throw identity controls are in
   `Code/testing/genet/worker-import-scripts/receipt.md`. Other worker findings
   remain separate.
8. 2026-11-25: Bole's `annex-b` feature turns on `boa_ast/annex-b` and `boa_parser/annex-b`, and it
   gates about 40 sites in the engine. It moved no result in the 24 Bole WPT expectation files that
   name a subset. A control run built without the feature gave the same per-test results. The
   exceptions are two `dom` files that are killed for hanging depending on load. Even so, 17 of those
   files no longer match their checked-in baselines, for reasons other than this lane. Newly passing
   HTMLCollection and `getElementsBy*` tests account for some of it, and timeouts for the rest. They
   need re-recording on an idle machine.
9. 2026-11-25: with wasmi's `simd` and `memory64` on, the standalone runner still reads 946 of
   1066 on both engines. This checkout's `wasm/jsapi` has no tests that use `address` or SIMD, so
   the new paths are covered by the shared tests in `conformance/wide.rs` alone. An i32 `Memory` or
   `Table` still takes a BigInt for `initial`, `delta` and `index`, where the spec says `TypeError`.
   No test checks this, so it is left open. **2026-12-23:** they throw now, and a shared test
   checks it.
10. 2026-11-25: WebAssembly in frame realms made no difference to genet-wpt's `wasm/jsapi`
    results.
    - **`proto-from-ctor-realm.html`:** still errors. On Nova, `bindOther.call(proxy)` throws before
      any subtest runs. On Bole, a constructor called with a `NewTarget` from another realm doesn't
      take its prototype from that realm. Neither cause is confirmed as the whole story.
    - **`functions/entry*` and `incumbent`:** these test entry and incumbent settings objects with
      `window.open`, and they are still open.
11. 2026-11-25, P4 design read:
    - **wasmi frees nothing short of dropping the store.** A wasmi 2.0.3 store's arenas have no
      remove (`wasmi_collections` `arena/mod.rs:64-190`). That covers funcs, memories, tables,
      globals, instances, segments and externrefs. The engine's `CodeMap` only grows
      (`engine/code_map/mod.rs:73-78`), so dropping a `Module` doesn't free its code. Dropping the
      store and engine is the only release.
    - **What things cost.** An instance with one page of memory costs about 65 KiB, and one without
      memory about 0.9 KiB.
    - **Genet pins everything on top of that.** The bootstrap's `funcObjects` and the entity
      `objects` maps are strong. Import functions and externref values are strong roots on the Rust
      side. Each externref that crosses into wasm adds a root and a wasmi externref
      (`script-engine-nova/native/wasm/bridge.rs:186`, `script-engine-boa/wasm/bridge.rs:141`). A
      loop calling `f(obj)` therefore grows without bound and keeps `obj` alive.
    - **`FinalizationRegistry` works on both engines as built in Genet,** so no fork change is
      needed. `script-runtime-api` already uses it with native callbacks (`fetch.rs:933`).
    - **GC differs by engine.** Vano collects only when the embedder asks: pages once per frame, and
      workers have no cadence. Bole collects on its own allocation threshold.
12. 2026-11-25: `compileStreaming` and `instantiateStreaming` live in `script-runtime-api`
    (`wasm_streaming.js`), beside `Response`. Each realm evaluates them once `WebAssembly` is
    installed. The MIME check is a case-insensitive exact match on `application/wasm`, as
    `contenttype.any.js` expects, so parameters are refused. The body is read whole through
    `arrayBuffer()`, with no true streaming.
13. 2026-11-25: genet-wpt `wasm/webapi` in disk mode reads 492 of 562 on both engines (19 of 56 files
    all-pass).
    - **Needs a server.** `abort`, `historical` and the accepting cases of `contenttype` fetch
      `incrementer.wasm`, which disk mode can't serve. The window halves of
      `wasm_stream_{compile,instantiate}_test` and their CORS cases are server-bound too.
    - **Out of scope.** `esm-integration`.
    - **Worker variants.** In workers, disk fetch works, and the ArrayBuffer, stream, blob and
      FormData cases pass. That is the evidence the checks are right.
    - **No server on this Mac.** `wpt serve` fails here: there is no `python` on PATH, it crashes
      importing `pywebsocket3` under Python 3.15, and there are no `web-platform.test` hosts entries.
      The checked-in `wasm_webapi_*` maps hold disk results. The November 28
      and 29 Windows loopback runs below cover the MIME fixture.
    - **Lost in workers, likely from Findings 7.** Three "Empty module" subtests in
      `instantiateStreaming.any.worker.html`. Not confirmed. **2026-12-23:** all 25 of its checks
      pass on both engines.
14. 2026-11-25: Vano's `FinalizationRegistry` loses a held value when exactly two cells are
    queued. The cleanup job pops one value and then tests `queue.len() == 1`. That calls only the
    popped value and drops the one left
    (`nova_vm/src/ecmascript/execution/weak_ref_and_finalization_registry.rs:96`, Vano
    `a739d12d`). The fix is `queue.is_empty()`.
    - The bootstrap works around it. Each watched object also registers a companion token that
      shares its held record, so cells always die in pairs and the record acts once.
    - Registering one target twice doesn't help, because Vano keeps one cell per target.
    - Fixed in Vano `ed1e0e5e` (Mark, 2026-11-26), with `nova_vm/tests/finalization_registry_tests.rs`,
      which checks one to four cells dying together. test262 can't force a collection, so it never
      reached this path; its 76 `FinalizationRegistry` and `WeakRef` tests are unchanged. The
      companion tokens are gone from the bootstrap.
15. 2026-11-25: with P4, the host holds no buffer object. So the engines' resize hooks find a
    resizable buffer's memory by its pointer, length and maximum (`genet-wasm` `memory.rs`,
    `resizable_memory`).
    - Boa's hook can't read the maximum.
    - Empty memories all share wasmi's dangling pointer. When two empty resizable buffers are live,
      resizing the older one resizes the newer one's memory.
    - Telling them apart needs the hook to carry a key for each buffer, which means a change in
      both forks.
    - **2026-12-23:** fixed. An empty memory's buffer points at an address that belongs to that
      memory alone, and the hook compares addresses. Both engines used to replace the address of
      an empty host buffer with a shared one, and keep it now. Resizing an empty `ArrayBuffer`
      that script had made could grow an empty Wasm memory as well, on Vano only with the same
      maximum.
16. 2026-11-25: P4's held counts, after a forced collection:
    - Modules compiled, instantiated and dropped in rounds of 50, and fresh objects passed as
      externrefs in rounds of 50, both return to zero wrappers, buffers, handles and externs. The
      idle store resets once a round.
    - One object crossing 1000 times takes one slot.
    - An import that closes over its own instance is collected.
    - A buffer keeps its memory's bytes after the `Memory` and its instance are gone.
    - Externrefs that enter a long-lived instance stay until its group dies and the store resets
      (D6).
17. 2026-12-23: what each runtime can do. wasmi 2.0.6 has no exceptions, garbage-collected types,
    typed function references or threads, and it can pause a call. Wasmtime 51 has everything in
    WebAssembly 3.0, and can't pause a call the way JSPI needs (18). So `Tag`, `Exception` and
    `JSTag` exist only on Wasmtime, and `Suspending`, `promising` and `SuspendError` only on wasmi.
    Pulley, Wasmtime's interpreter, can't use shared memories.
18. 2026-12-23: Wasmtime 51 parks a core call only through `call_async`, and that future borrows the
    whole store until it finishes. Script could then neither touch the instance nor start a second
    call. Values that a parked stack holds are scanned for garbage collection only inside component
    tasks. A thread for each call doesn't help, because the store saves and restores its state in
    stack order. Wasmtime's own stack switching runs only on x86_64 Unix. JSPI there needs an
    upstream change.
19. 2026-12-23: Wasmtime meters fuel only when its engine was made with metering on. An embedder
    that wants a budget has to set it before a page makes its first WebAssembly object. The shared
    fuel test does that now.
20. 2026-12-23: `Exception.prototype.getArg` with an index that isn't an unsigned 32-bit integer,
    such as `NaN` or `-1`, throws a `RangeError` in our copy of the official tests and a `TypeError`
    in the specification and in the current upstream test. Genet follows the specification, so
    `exception/getArg` keeps one failing check.
21. 2026-12-23: Vano's `Function.prototype.bind` and constructor check didn't accept a proxy for a
    function, so `proto-from-ctor-realm.html` (10) stopped with an error after 11 checks. Vano
    takes such proxies since the same day. All 120 checks of the file pass on both engines.
22. 2026-12-23: an official test (`share-module-cross-origin-fails.sub.html`) expects that a frame
    on another origin of the same site can't receive a module. Another one
    (`window-similar-but-cross-origin-success.sub.html`) expects that it can. The HTML standard
    groups agents by site, so Genet lets it. A page that asks for its own group with
    `Origin-Agent-Cluster` isn't told apart yet.
23. 2026-12-23: on Vano, a call into Wasm read two of its arguments again after script had run: the
    function that reaches script, and the object that marks a trap. A collection in between moves
    or frees what they point at. A page could then crash the engine, get another function in place
    of its import, or see a trap as a normal return. It showed as one check of
    `js-string/basic.any.worker.html` that failed now and then on Wasmtime. Both runtimes had it
    before this work. The call holds both values now, and a shared test collects in the middle of
    a call.

## Progress

- 2026-11-25: plan cut from the WebAssembly object plan's open items. The old plan is archived whole.
- 2026-11-25: P1 met (genet `cbe8d3ed5d5`, `57fbac97e50`).
  - `ScriptEngine::install_webassembly(realm)` and `set_webassembly_fuel` added.
  - `Runtime` installs in window realms and worker realms.
  - The `scripted` features and `genet-worker-process` turn the engines' `wasm` on.
  - Page tests pass on Boa and Nova, and a dedicated-worker test passes on Boa.
- 2026-11-25: P2 met (genet `7a175209bb8`). genet-wpt builds both engines with `wasm`, and
  `wasm_jsapi_{boa,nova}.json` pin the directory.
- 2026-11-25: P5 met (genet `beef06a1875`). genet-bole builds Boa with `annex-b`. The `wasm/jsapi`
  runner drops its `unescape` polyfill and still reads 946 of 1066 on both engines.
- 2026-11-25: P6 met (genet `f41dad83a30`).
  - wasmi's SIMD, relaxed SIMD and memory64 are on.
  - `v128` throws `TypeError` at the boundary.
  - `Memory` and `Table` take `address`, with BigInt limits for i64.
- 2026-11-25: P1 met in full (genet `e8d3da0f3a4`). `install_webassembly_from_call` gives realms made
  inside a native callback the object: iframes, and the document a top-level navigation opens.
  Iframe tests pass on both engines.
- 2026-11-25: P3 met in disk mode (genet `91e1cdd0b08`, `9f9e989a4dc`).
  - Streaming compile and instantiate run on both engines, in documents and dedicated workers.
  - Page tests cover the checks.
  - `wasm_webapi_{boa,nova}.json` record the directory in disk mode.
- 2026-11-25: P4 met (genet `07f220b41c7`).
  - Handles are released through a `FinalizationRegistry` and a free-list slab.
  - Import functions and externrefs are held by keepers in script, and buffers are recorded rather
    than held.
  - The wasmi store resets once nothing is live.
  - Conformance passes, 38 tests on Vano and 36 on Bole.
  - `wasm/jsapi` and `wasm/webapi` match their expectations on both engines, apart from Bole's
    known `js-string/constants` worker timing.
- 2026-11-26: Vano's two-cell `FinalizationRegistry` fix (Vano `ed1e0e5e`, `0fd6b2c6`). The
  bootstrap's companion tokens are removed. Conformance passes, 38 tests on Vano and 36 on Bole, and
  `wasm/jsapi` and `wasm/webapi` on Nova match their expectations.
- 2026-11-28: ran `wasm/webapi/contenttype.any.js` on Windows from
  `df4676d20c9`, using the netfetch-enabled debug runner, a 30-second drive
  deadline and one file at a time. Disk windows scored 16/22 on both engines.
  Bole's disk worker timed out without an assertion and Vano's scored 16/22.
  On HTTP, Vano's first window run passed both streaming methods for all three
  accepted spellings of `application/wasm`, bringing it to 22/22. Its repeat
  timed out after 16 passes. Bole's window timed out after two passes and
  after one on repeat. Both HTTP workers timed out before reporting a subtest
  on both runs. The same happened on the synchronous worker-location control.
  Bole requested the control's HTML wrapper. Vano also requested the worker
  wrapper script and `testharness.js`, but the server saw no request for the
  test source. Worker startup and result delivery remained open in this run.
  [First run](../../../testing/genet/wasm-webapi-contenttype-36bb2a435d4/summary.json)
  and [repeat and worker controls](../../../testing/genet/wasm-webapi-contenttype-36bb2a435d4/http-controls/).
- 2026-11-29: the Bole helper acknowledged the worker protocol on Windows and
  then exited with `STATUS_STACK_OVERFLOW` before its first script request.
  Starting the engine on an 8 MiB stack lets both helpers request the script.
  The HTTP driver now measures timers from test entry and continues polling
  live workers after serving a request. A controlled clock test covers time
  spent setting up the page before entry. The normal Cargo debug build passed
  the original `returns-same-object.any.worker.html` control on both engines.
  [Helper control](../../../testing/genet/served-workers-98661f21722/helper-start.txt),
  [corrected helper](../../../testing/genet/served-workers-98661f21722/helper-start-8mb.txt),
  and [Cargo-built HTTP runs](../../../testing/genet/served-workers-98661f21722/cargo-debug-http/).
  In that unoptimized run the MIME windows each passed 22/22. Both workers
  reached the harness timeout. Bole reported zero passes and Vano reported
  four. With the parent harness timeout scaled to four times its default
  for diagnosis, both workers delivered all 22 passing assertions over HTTP.
  [Bole trace](../../../testing/genet/served-workers-98661f21722/combined-mime-boa-profile.json)
  and [Vano trace](../../../testing/genet/served-workers-98661f21722/combined-mime-nova-profile.json).
  With only `boa_engine` and `nova_vm` built at `opt-level=2`, the same
  manifest-driven HTTP run passed twice on each engine at the original
  timeout. Worker location scored 1/1, the MIME window 22/22 and its worker 22/22.
  [Build, controls and repeat receipts](../../../testing/genet/served-workers-98661f21722/README.md).
- 2026-12-08: open question 4, one Wasm runtime, moved here from the live authoring plan (its D43),
  with the evidence and the recommendation made when it was raised.
- 2026-12-23: P7 done. `genet-wasm/src/runtime/` holds the `Runtime` trait with `wasmi/` and
  `wasmtime/` under it. An engine bridge passes plain arguments and gets plain values back, so most
  natives are written once for both engines. The shared tests run on each runtime a build has.
- 2026-12-23: P8 done. Calls that pass plain numbers no longer go through a value table. The
  `wasm_jsapi` and `wasm_webapi` pins moved up and lost nothing.
- 2026-12-23: P9 done on wasmi. A paused call keeps its instance alive and is dropped with it.
- 2026-12-23: P10 done. `structured_clone.rs` gives serializers the kind of target they write for,
  and `agent_cluster.rs` names the site of a page or worker. A frame that can't read a message gets
  `messageerror`; before, `postMessage` threw at the sender.
- 2026-12-23: a page can catch a stack overflow on Bole as a `RangeError`, as on Vano. The
  `wasm/core` tests that recurse without end need it.

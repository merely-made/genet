# IndexedDB

**Status (2026-12-14):** in progress. P1 to P6 landed on main. The separate
event-loop lane connects IndexedDB delivery to the shared listener
checkpoint. See Progress for the evidence and Findings for the earlier
WPT failures. Since 2026-12-26 a host gives pages their databases as part of
one [page storage](2026-12-26_page_storage_plan.md), which also added sizes, a
limit and forgetting a site.

Carries the IndexedDB half of the
[deferred lanes scoping](2026-09-07_deferred_web_platform_lanes_scoping.md#indexeddb-and-storage)
"IndexedDB and storage" section. Cache API, `navigator.storage` and cookie
persistence stay there; this plan fixes the storage-key and provider contract
they will share (scoping: "agree storage identity ... before a backend is
selected").

## Baseline

- 2026-12-06 census (`Code/testing/genet/wpt-census-fe59211e404/scorecard.csv`):
  `IndexedDB` 813 manifest entries, 445 observed, 2 files pass, 10 of 1,706
  assertions on Bole and 10 of 1,700 on Vano. The 2026-12-07 upstream run
  (WPT `4683b81f`) scored 0%.
- No IndexedDB interface exists. `indexedDB` is undefined in every global.
- WPT corpus: 231 entries in paredros's `wpt/tests/IndexedDB`, most `.any.js`
  (window and dedicated-worker variants), helpers in `resources/support.js`.

## What exists to build on (verified 2026-12-08)

- **Binding convention.** Web APIs live in `components/script-runtime-api`
  (package `genet-runtime`), generic over `ScriptEngine`, as a JS bootstrap that
  owns WebIDL conversions, errors and events plus Rust natives that own
  authority (`subtle.rs` header states the split). The engine API passes only
  strings, numbers and opaque values across; bytes cross as Latin-1 binary
  strings (`subtle.rs`, `__crypto_random`).
- **Structured clone.** `structured_clone.rs` serializes a value into a
  detached record `{ r, h }` (`__scSerializeRecord`) and rebuilds it in any
  realm (`__scDeserializeRecord`); `__scSerialize` / `__scDeserialize` carry it
  as JSON text. Workers already use that text on their link. IndexedDB values
  are this record.
- **Microtask checkpoint.** `Runtime::perform_microtask_checkpoint`
  (`lib.rs:1476`) already runs the custom-element and MutationObserver pumps
  around `pump_microtasks`. HTML's checkpoint step "cleanup Indexed Database
  transactions" lands here as one more pump.
- **Provider pattern.** `StorageProvider` (`platform.rs:376`) and
  `CookieProvider` are per-runtime host traits installed through `Runtime`
  setters. Neither carries a storage key; localStorage is not origin-keyed at
  the contract.
- **Workers.** `worker.rs`: a worker is its own `Runtime` in a supervised
  process (default) or a thread (trusted policy). Only strings cross. Resource
  loads are synchronous requests back to the page. IndexedDB from a worker
  takes the same route.
- **Origins.** `frames.rs:448` answers a realm's serialized origin; `"null"`
  for opaque.
- **Family storage.** `eidetic/crates/muniment` is the family persistence crate:
  an async, `?Send`, string-keyed `Backend` with redb and fjall realizations.
  It is an application store, not an ordered transactional byte store, and its
  own browser backend sits on IndexedDB.

## Architecture

Three layers, each testable alone.

### 1. `components/genet-idb`: the database engine (new crate)

Engine-free, no script or DOM dependency, `Send`. Owns every observable
semantic that is not a JS-value conversion.

- **`key`.** `enum Key { Number(f64), Date(f64), String(Vec<u16>),
  Binary(Vec<u8>), Array(Vec<Key>) }`. Strings are UTF-16 code units so lone
  surrogates survive and order is code-unit order.
  `KeyBytes(Vec<u8>)` is an order-preserving, prefix-free encoding:
  type tag (`Number 0x10 < Date 0x20 < String 0x30 < Binary 0x40 < Array 0x50`),
  numbers as sign-flipped big-endian `f64` bits, strings as big-endian code
  units and binary as raw bytes, both escaped `0x00 -> 0x00 0xFF` and ended
  by `0x00`; arrays as their elements' encodings followed by `0x00`.
  **Invariant:** `encode(a).cmp(encode(b)) == idb_compare(a, b)` for all valid
  keys, and decoding is exact. Because the encoding is prefix-free, a
  concatenation `index key ‖ primary key` orders by index key then primary key.
- **`range`.** `KeyRange { lower: Bound, upper: Bound }` over `KeyBytes`.
- **`keypath`.** `KeyPath { Null, String(Vec<u16>), Sequence(Vec<Vec<u16>>) }`
  with validity (identifier grammar), evaluation and key injection over a
  clone record (see `value`). Spec evaluation uses own properties of the
  clone plus the special identifiers (`length` on String and Array, `size`
  and `type` on Blob, `name` and `lastModified` on File), so evaluating on the
  record is exact and runs no author code.
- **`value`.** `CloneRecord`: a typed view of the structured-clone record
  (the `{ r, h }` heap with explicit back-references), parsed from the JSON
  the bootstrap emits and written back for reads.
- **`schema`.** `DatabaseMeta { name, version: u64, stores }`,
  `StoreMeta { id, name, key_path, auto_increment, next_key: u64 }`,
  `IndexMeta { id, store, name, key_path, unique, multi_entry }`. Ids are
  never reused within a database so a stale handle cannot name a successor.
- **`backend`.** The persistence seam:
  `trait Backend: Send { fn begin(&mut self) -> Box<dyn BackendTxn + '_>; }`,
  `BackendTxn { get, range(lo, hi, dir) -> iterator, put, delete,
  delete_range, commit, abort }` over plain ordered bytes. Keyspace per
  database: `meta`, `0x02 ‖ store id ‖ key` to value,
  `0x03 ‖ index id ‖ index key ‖ primary key` to empty. `MemoryBackend`
  (a `BTreeMap` with an undo log) ships in the crate and is what WPT runs use.
- **`ops`.** Store and index operations against a `BackendTxn`: add/put with
  key generator, unique-index constraint checks and multiEntry fan-out; get,
  getKey, getAll, getAllKeys, getAllRecords, count, delete, clear; schema
  changes (create, delete, rename stores and indexes; index creation
  populates and reports a constraint failure). Cursors are stateless
  positions `(key, primary key, direction, range)` so a cursor survives
  writes interleaved with its iteration, as the spec requires.
- **`schedule`.** A pure state machine per storage key and database name:
  the connection queue (open and delete requests in order), versionchange
  and blocked delivery, upgrade transactions, and transaction start rules
  (readwrite waits for earlier overlapping transactions; readonly waits only
  for earlier overlapping readwrite). Input commands, output events. No
  threads, no clocks.
- **`service`.** `IdbService`: `Arc`-shared, `Send + Sync`, keyed by
  `StorageKey { origin, top_level_site }`. Hosts hand one service to every
  agent of a profile; a host trait `BackendProvider` chooses the backend per
  storage key (memory by default). Commands and replies are serde types so
  they cross the worker link unchanged. Events for an agent (versionchange,
  blocked, transaction start) wait in that agent's outbox until its drive
  loop drains them.

### 2. `components/script-runtime-api/indexeddb*`: the binding

- **Bootstrap (JS).** The WebIDL surface: `IDBFactory`, `IDBOpenDBRequest`,
  `IDBRequest`, `IDBDatabase`, `IDBTransaction`, `IDBObjectStore`, `IDBIndex`,
  `IDBCursor`, `IDBCursorWithValue`, `IDBKeyRange`, `IDBRecord`,
  `IDBVersionChangeEvent`, `DOMStringList` use. It owns JS-value-to-key
  conversion (observable getter order, cycles, detached buffers), the
  exception order of every method, `[SameObject]` identity, request queues
  per transaction, the active flag, and event dispatch with the spec's
  exception handling (an exception in a success handler aborts).
- **Natives (Rust).** Thin: each forwards a command to the service and turns
  the reply into a string. Keys cross as Latin-1 `KeyBytes`; values as the
  clone record's JSON.
- **Timing.** Requests on a running transaction execute in order; each
  result is delivered by a task. The host dispatch walk runs a microtask
  checkpoint after each outer listener, including IndexedDB cleanup.
  A transaction created in a listener deactivates after that listener's
  microtasks; the delivering transaction remains active across the dispatch
  and enters cleanup only after it returns. An inactive transaction with
  no pending requests can then autocommit. A scripted dispatch waits for
  its caller's checkpoint.
- **Workers.** A worker runtime's natives send the same commands over the
  worker link to the page that owns the service, the route resource loads
  already take.

### 3. Hosts

Ortet and the WPT port create one `IdbService` per profile and install it on
every runtime they make. A persistent backend is a host choice (Q2).

## Edge cases the design carries

- Names and key-path strings are DOMStrings with possible lone surrogates:
  carried as UTF-16, never through lossy `String`.
- Key generator overflow at 2^53 fails the add with `ConstraintError`; an
  explicit numeric key above the current number bumps it (floored, capped).
- Aborting an upgrade transaction reverts schema, store and index names, and
  `objectStoreNames` on the live JS objects; key generators revert with the
  data.
- A connection closed while an upgrade runs aborts it with `AbortError` on the
  open request.
- Opaque origins throw `SecurityError` from `open`, `deleteDatabase` and
  `databases`.
- Worker termination aborts that worker's transactions and closes its
  connections (`worker-termination-aborts-upgrade`).

## Phases

### P1. Keys and ranges

Done when `genet-idb::key` round-trips every key kind, a property test holds
the ordering invariant over generated keys including lone surrogates, `-0`,
infinities and nested arrays, and on both engines `IDBKeyRange` and
`indexedDB.cmp` pass `idbfactory_cmp`, `idbkeyrange`, `idbkeyrange_incorrect`,
`idbkeyrange-includes`, `key_valid`, `key_invalid`, `keyorder`,
`idb_binary_key_conversion` and `key-conversion-exceptions` (window
variants).

### P2. Engine core

Done when `genet-idb` unit tests cover add/put/get/delete/clear/count/getAll*
over the memory backend, unique and multiEntry indexes, key generators
(explicit keys, overflow, revert on abort), cursor positioning under
interleaved writes, and schema create/delete/rename with abort restoring
the previous schema exactly.

### P3. Scheduler

Done when spec scenarios run as unit tests against `schedule` with no
runtime: open queueing across names, versionchange then blocked, upgrade
after close, delete waiting on open connections, and the transaction start
rules of the `transaction-scheduling-*` files expressed as command traces.

### P4. Binding on both engines

Done when the window variants of the `idbfactory_*`, `idbdatabase_*`,
`idbobjectstore_*`, `idbindex_*`, `idbcursor*`, `idbrequest*`,
`idbtransaction*`, `transaction-*`, `upgrade-transaction-*`, `keypath*`,
`keygenerator`, `value*`, `structured-clone*`, `nested-cloning-*`,
`request-event-ordering-*` and exception-order files pass on Vano and Bole,
each failing subtest named in Findings with its cause.

### P5. Agents

Done when the `.any.worker` variants of the P4 files pass, two windows (or a
window and an iframe) of one origin see each other's commits and
versionchange events, and `idb_webworkers` and
`worker-termination-aborts-upgrade` pass.

### P6. Persistence and storage keys

Done when a persistent backend (Q2) reopens committed data after a runtime
restart, an aborted transaction leaves nothing behind, a second storage key
cannot read the first's databases, deletion removes the data on disk, and
the restart test passes (Ortet stays in memory, per Q6). The `idb-partitioned-*` and
opaque-origin files pass in a served WPT run.

## Residuals named now

`back-forward-cache-*` (no bfcache), `storage-buckets.https` (Storage Buckets
API) and `serialize-sharedarraybuffer-throws.https` (SharedArrayBuffer
support). Distinguish reading cloned Blob bytes with FileReader from
fetching an object URL. The latter also exercises the URL and XHR paths.

## Questions for Mark (2026-12-08)

- **Q1. Where the engine lives.** Recommended: the new `genet-idb` crate
  above. Alternatives: a module inside `script-runtime-api` (no new crate;
  the engine then carries the runtime's dependency cone), or all in a JS
  bootstrap like structured clone (quickest; no persistence seam, no Rust
  tests, workers cannot share it).
- **Q2. Persistent backend in Genet.** Recommended: a `redb` backend behind an
  optional `genet-idb` feature (sync, transactional, ordered byte keys; redb 4
  is already in the family through muniment). Alternatives: Genet ships memory
  only and Mere adapts muniment's `Backend` (async and string-keyed, so it
  needs hex keys and a blocking bridge), or SQLite through `rusqlite`.
- **Q3. Values at rest.** Recommended: postcard of the typed `CloneRecord`
  behind a version byte (the family data-format rule; one JSON re-encode per
  read). Alternative: the clone record's JSON text verbatim (no conversion
  on reads; the at-rest format is then whatever the JS bootstrap emits).
- **Q4. Where key paths are evaluated.** Recommended: in Rust on the clone
  record, so primary-key extraction, generated-key injection and every index
  update happen inside the engine in one place. Alternative: in the JS
  bootstrap over the deserialized clone, with the engine receiving finished
  keys (closer to how Servo and Gecko bind it; index maintenance then needs
  JS per index per write).

## Decisions

- 2026-12-09 (Mark): binary data crosses the clone record through the engine
  API: a `fill_uint8_array` call beside `copy_uint8_array`, with the base64
  conversion in Rust.
- 2026-12-09 (Mark): Vano's `JSON.parse` lone-surrogate rejection is fixed in
  Vano itself.
- 2026-12-09 (Mark): the microtask checkpoint after each listener
  (`transaction-deactivation-timing`) is its own lane, outside this one.
- 2026-12-09 (Mark, Q5): framed storage is partitioned by top-level site,
  as a per-runtime setting (`StoragePartitioning`) that defaults to on.
- 2026-12-09 (Mark, Q6): Ortet stays in memory, per its charter. The
  `genet-idb` redb restart test stands as the persistence proof, and Mere
  wires `RedbProvider` into its profiles.
- 2026-12-09 (Mark, Q7): `file:` pages get storage by a per-runtime setting
  (`FileStorage`): one key, `file://`, shared by every local file unless set;
  `PerFile` keys each file by its URL without query or fragment; `Refused`
  keeps them opaque. A blank or `srcdoc` frame holding a file page's opaque
  origin takes that page's URL and so its key. Each opaque top-level page
  gives its frames a partition of their own (`^top=opaque:<runtime>.<serial>`),
  held in memory only: such keys end in `genet_idb::TRANSIENT_MARK` and the
  service keeps them in its own `MemoryProvider`, since no later document can
  name them again. A top-level `about:blank` with no creator stays refused.

## Findings

- 2026-12-08: a transaction's writes wait in an overlay and commit as one
  batch (`backend.rs`), so no backend needs undo and a single-writer store
  serves concurrent transactions on disjoint scopes. Range deletes are per-key
  tombstones today; `deleteObjectStore` and `clear` on a large store cost one
  tombstone per record until the overlay gains range tombstones.
- 2026-12-08: injecting a generated key into a value whose key path runs
  through a date, blob or buffer is refused (`keypath::can_inject`), because
  the clone record carries no own properties for those objects. The spec would
  inject; no WPT file is known to depend on it.
- 2026-12-08: a fresh resolve of `origin/main` picks `winit 0.31.0-beta.5`,
  which removed `EventLoop::run_app_on_demand` (`ports/ortet/src/shell.rs:305`),
  so the clippy hook fails on a lockless checkout. The lane builds with the main
  checkout's lock (beta.4). Not IndexedDB work; reported to Mark.

- 2026-12-08: a request's operation runs against the service as soon as its
  transaction has started, in request order, and only its result waits for a
  task. Abort drops the transaction's overlay, so running early is not
  observable; requests issued later still see earlier writes.
- 2026-12-08: "if an exception was propagated" needs the event dispatch to say
  a listener threw. The shared `evHook` now marks the event
  (`__listenerThrew`) as it reports the exception; IndexedDB reads the mark.
- 2026-12-08: IndexedDB tasks ride the agent timer queue (`setTimeout(0)`,
  captured at install), which runs a microtask checkpoint after each callback
  and has no nesting clamp, so delivery order is request order. A dedicated
  database task source can replace it without touching the bootstraps.
- 2026-12-08: the storage key is the global's origin serialization; an opaque
  origin is keyed `"null"` and is not yet refused with `SecurityError` (P6).
  Superseded 2026-12-09: an opaque origin (sandboxed frame, `data:` worker, a
  global with no URL) has no storage key and every IndexedDB entry point throws
  or rejects with `SecurityError`.
- 2026-12-09: a framed global's key is its origin plus `^top=<site>` when the
  top-level site differs, or `^cross` when the top is same-site but an
  ancestor is not (A in B in A). Sites come from the PSL (`psl`), ancestors
  from the context tree unmasked (`ancestorOrigins` masking by referrer
  policy must not move a frame's storage). `Runtime::set_storage_partitioning`
  chooses `ByTopLevelSite` (default) or `ByOrigin`; the default is on
  (Q5). A worker uses its owner's key.
- 2026-12-09: `redb_store` (feature `redb`): one file per profile, one table
  per database named by hex storage key and hex UTF-16 name, so lone
  surrogates and any key survive; `Provider::names` lets `databases()` list
  stored databases that no agent has opened.
- 2026-12-09: milestone review of P1 to P6 (Fable, over the diff) found
  eight things; dispositions:
  1. The service trusted handles: any global could name another's database,
     connection or transaction by its small integer id. Now every command's
     database must be in the caller's storage key, its connection and
     transaction the caller's, and its store or index in that transaction's
     scope (`Schedule::permits`); refusal is `InvalidStateError`.
  2. Database tasks rode page-visible `setTimeout` ids, so a clear-all-timers
     loop dropped deliveries and stalled the database. They now ride a host
     task (`__hostTask`) whose id no page holds.
  3. A worker's blocking IndexedDB call killed the worker after the resource
     timeout. It now waits until a reply, termination or a closed link, since
     the page may already have run the command.
  4. Vano's reviver and `JSON.stringify` recursed per level over values the
     heap-stack parser accepts; both now check the call depth (Vano
     `d92b6a73`).
  5. Explicit keys followed the spec's never-emptied `seen`, key paths popped
     it; Rust now follows the spec too, multiEntry included.
  6. Key-path evaluation scanned an array's properties once per element under
     the service lock; it reads them in one pass and dedupes through a set.
  7. Open: `file:` and the disk-mode `about:blank` are opaque, so IndexedDB
     refuses them; a frame under an opaque top-level shares `^top=null` with
     other such frames. Both are policy calls for Mark. Resolved the same
     day by the Q7 ruling below.
  8. `to_bytes` swallowed encode errors (now propagated); key nesting is
     capped at 1,000 in the Rust decoder, `to_key` and `keys.js`. Left as is:
     `create` commits an empty table before the first upgrade (self-healing),
     and `Object.prototype.toJSON` can corrupt only its own global's commands
     now that the service checks ownership.
- 2026-12-09: P6 residuals outside IndexedDB: `idb-partitioned-basic` and
  `-persistence` need `window.open`; `-coverage` needs `fetch_tests_from_window`
  across a cross-site frame (harness timeout in a served run); the
  opaque-origin files' SharedWorker cases need `SharedWorker`;
  `worker-termination-aborts-upgrade` needs blob URLs. Ortet stays in
  memory (Q6).
- 2026-12-09: second-run fixes worth keeping in mind: a transaction stays
  active through the microtasks its creating task or delivering listener
  queued, and goes inactive at that task's checkpoint (`__idbCleanup`, run by
  the runtime after `pump_microtasks`); `commit()` waits for every queued
  result to be delivered; a failed request of a committing transaction aborts
  it before its event; the connection's upgrade transaction is cleared as its
  `complete` or `abort` task begins, and the open request's after the event.
- 2026-12-09: results handed to script (array keys, `getAll` lists) are built
  with `defineProperty`, and the clone walk copies own enumerable elements
  only, so prototype setters and getters never run (`bindings-inject-keys-bypass`,
  `keypath-exceptions`). The clone fix is in the shared `structured_clone.rs`.
- 2026-12-09: the service writes well-formed UTF-16 JSON (lone surrogates
  escaped, as `JSON.stringify` does), because Bole's `JSON.parse` rejects lone
  surrogates in the text. Vano's `JSON.parse` (sonic-rs over UTF-8) rejects
  the escaped form too, which is a Vano spec bug: `idbindex-rename`,
  `idbobjectstore-rename-store`, `idbtransaction_objectStoreNames` (a Vano
  panic) and `string-list-ordering` fail on Vano for it.
- 2026-12-09: Vano has no `__defineSetter__` (Annex B), which WPT's
  `support.js` uses in 59 files. The runtime now supplies the four legacy
  accessor methods where the engine lacks them, next to its `escape` and
  `unescape` fallbacks.
- 2026-12-09: binary values are slow. A clone record carries bytes as base64
  built in script (byte loop, `btoa`, and the reverse on reads), which costs
  seconds per 64 KB on Vano and is superlinear there. The `getAll`, cursor,
  `nested-cloning-*`, `request-event-ordering-*` and `interleaved-cursors-*`
  timeouts on Vano, and the large ones on Bole, are this cost. Moving the
  conversion into Rust needs a byte-array seam the engine API lacks today
  (it can copy a `Uint8Array` out, not fill one). Resolved the same day:
  `ScriptEngine::fill_uint8_array` and two private natives in
  `structured_clone.rs` (`c5a32d7187e`). Superseded at the merge with main:
  main had added `write_byte_array` (Uint8Array or Uint8ClampedArray), so
  `fill_uint8_array` was dropped and the clone record writes through that.
- 2026-12-09: Vano's `JSON.parse` now reads the ECMA-404 grammar over the
  string's code points (`nova_vm` `structured_data/json_parse.rs`, Vano
  `c8c37d94`, in place of sonic-rs), so lone surrogates survive, raw or
  escaped. Genet takes Vano from git, so the fix reaches Genet's build when
  that commit is pushed; the fourth run used a local path patch.
- 2026-12-09: the JS key codec appended one code unit at a time, quadratic on
  engines that copy on concatenation; a 10,000-element array key took seconds
  and `keyorder` sat at the 30-second limit on both engines. Units now gather
  in `Uint16Array` chunks joined once (`9a7594476e0`). Null-prototype objects
  are no substitute on Vano: 90,000 index writes to one cost seconds there.
  Vano is still slow enough that `keyorder`, `idbobjectstore_getKey` and
  `idbcursor_iterating` pass only with a longer deadline on a loaded machine.
- 2026-12-09: remaining window failures on both engines after the third run:
  `key_invalid` (a Proxy of an array must be invalid; script cannot tell a
  Proxy from an Array exotic object), `transaction-deactivation-timing` (HTML
  runs a microtask checkpoint after each listener of an event dispatched from
  a task; the runtime checkpoints after the whole dispatch; its own lane),
  `string-list-ordering` on Vano (not yet traced), `nested-cloning-basic`
  blob case (no `FileReader`), `idb-binary-key-roundtrip` on Vano (one
  subtest, not yet traced), `structured-clone.any` (no `DOMMatrix`, the test
  file throws at load), `idlharness` and the `*-cross-realm-methods` files
  (not traced), and the named residuals and P5/P6 files.
- 2026-12-08: `IndexedDB/file_support.sub.html` panicked Vano's backing-object
  setter in the September census
  ([census](2026-09-06_web_platform_wpt_census.md)); recheck once `File`
  values are stored.
- 2026-12-14. The clone record already held Blob bytes. The missing
  consumer was FileReader. In `script-runtime-api/file_reader.js`, the
  owning realm schedules read events; abort invalidates pending tasks, and
  a replacement read suppresses the old completion. Only workers expose
  FileReaderSync. In `indexeddb/store.js`, detached methods now recognize
  stores and indexes via agent-private brands and dispatch to the receiver's
  implementation. Requests and transaction state stay with the owner.
  The Vano binary-key failure is missing Float16Array support, separate
  from storage or byte ordering.

## Progress

- 2026-12-08: plan written; worktree cut.
- 2026-12-08: P1 landed (`26c0fc95616`): `genet-idb::key` and `range`; the JS
  key codec, `IDBKeyRange` and `indexedDB.cmp`, matching the Rust codec byte for
  byte on Vano and Bole (`indexeddb/tests.rs`).
- 2026-12-08: P2 landed (`26c0fc95616`): clone record view, key paths, schema,
  `Backend` with per-transaction overlays and `MemoryBackend`, store writes,
  stateless cursors; 34 unit tests.
- 2026-12-08: P3 landed (`e86aac7e566`): `schedule.rs`, the connection queue,
  versionchange, blocked, upgrades and transaction start rules; 9 scenario tests.
- 2026-12-09: P4 binding on both engines: `genet-idb::service` (registry,
  provider seam, per-agent outboxes, UTF-16 JSON command wire), and the
  `IDBFactory`, `IDBOpenDBRequest`, `IDBDatabase`, `IDBTransaction`,
  `IDBObjectStore`, `IDBIndex`, `IDBCursor` and `IDBRecord` surface. WPT
  `IndexedDB` window and worker variants (worker variants error without the
  worker helper): Bole 1,254 of 1,304 subtests, Vano 1,112 of 1,168, against
  10 of about 1,700 on 2026-12-07. Not yet done: the failures named in
  Findings.
- 2026-12-09: binary values through Rust, Vano `JSON.parse`, linear key
  codec. Fourth WPT run (Vano patched to the local fix): Vano 1,202 of 1,258
  subtests (from 1,112 of 1,168), 13 files fixed, among them the renames,
  `getAll`, `request-event-ordering-*` and the `objectStoreNames` panic; Bole
  1,254 of 1,304. Bole's `keyorder` passes after the codec change.
- 2026-12-09: P5 committed (`784122fdcbc`): agents wake each other, workers
  reach the page's service over their link, departing agents detach. WPT run 6:
  Vano 2,318 of 2,453 subtests, Bole 2,307 of 2,441 (the worker-process binary
  predated the closing-flag fix; Bole's three deadline misses pass alone).
- 2026-12-09: P6: redb backend with restart, isolation, abort and delete tests;
  `SecurityError` for opaque origins (every non-SharedWorker case of the three
  opaque-origin files passes); top-level-site partitioning with Boa and Nova
  tests (`tests/indexeddb_partitioning.rs`).
- 2026-12-09: landed on main with the merge of main (`417d0cf0ff4`). WPT
  run 11: Vano 2,328 of 2,460 subtests, Bole 2,357 of 2,476.
- 2026-12-09: Q7 built: `indexeddb/storage_key.rs` owns the key (spelling,
  site, partition), `FileStorage` and the opaque partition nonce; genet-idb
  routes transient keys away from the provider. Unit tests for each spelling
  and integration tests for local files (three settings) and a frame under a
  `data:` top, on Boa and Nova.
- 2026-12-12: Event-loop lane. The runtime already checkpointed host
  events, but IndexedDB shared the timer driver without identifying its
  dispatch as a host event. The binding now invokes its private event-task
  hook around dispatch. Paired listener tests cover nested script dispatch,
  cleanup of a second transaction, and cancellation of a request error
  during the listener's microtask checkpoint.
  On the M4 at `350b1af3bab`, the pinned
  `IndexedDB/transaction-deactivation-timing.any.js` scored 4/5 in the
  window and 4/5 in the dedicated worker on both Bole and Vano:
  "microtasks ran before second listener" was false. With this change
  each engine passed 5/5 in each global. Netrender stayed at 0.3.1
  (`d1ef7b4c`).
  The 24 listener and 8 partition tests passed on Windows and the M4.
  In the M4's matched 445-file IndexedDB sweep, Bole moved from 399 to
  403 all-pass files and Vano from 394 to 396. Neither engine lost an
  all-pass file. The two timing cases improved on both; the additional
  Bole gains were previously errors and are not credited to this fix.
- 2026-12-14. FileReader for stored Blob and File values, worker synchronous
  reads, and cross-realm IDBObjectStore, IDBIndex and key range handling.

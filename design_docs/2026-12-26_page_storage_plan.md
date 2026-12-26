# What pages store

**Status (2026-12-26).** Built. What is left is under [Open](#open).

A page can keep things on the reader's computer in three ways besides cookies: `localStorage`,
`sessionStorage` and IndexedDB. Before this plan only IndexedDB did what its standard says, and no
host gave it a file. `localStorage` was one list per document that ended with the document,
`sessionStorage` didn't exist, and a frame of another site read the same `localStorage` as its page
if a host installed a `StorageProvider`, because that trait knew no storage key.

This plan covers [Web storage](https://html.spec.whatwg.org/multipage/webstorage.html), the parts of
the [Storage Standard](https://storage.spec.whatwg.org/) that ask how much there is, one file for all
of it, and what a host needs to show and clear it. It takes over the `localStorage` and
`navigator.storage` items of the
[deferred lanes](2026-09-07_deferred_web_platform_lanes_scoping.md#indexeddb-and-storage). The
databases themselves stay with the [IndexedDB plan](2026-12-08_indexeddb_plan.md).

## Design

**One crate holds what pages store.** `genet-page-storage` (`components/genet-page-storage`) has no
script engine and no DOM. A host makes one `PageStorage` per profile and hands it to every page it
opens. It has two parts:

- `Areas`: the maps behind `localStorage` and `sessionStorage`;
- the `IdbService` of `genet-idb`.

`PageStorage::in_memory(limits)` keeps nothing on disk. `PageStorage::open(folder, limits)` keeps
`localStorage` and the databases in one [redb](https://docs.rs/redb) file, so a site can be forgotten
in one step. A runtime without a host's storage makes its own in memory.

**The key is IndexedDB's.** An area belongs to the storage key that `indexeddb/storage_key.rs`
already works out: the origin, with the top site added in a frame of another site. A page without
one, such as a sandboxed frame, gets a `SecurityError`. Keys that end in `TRANSIENT_MARK` never
reach the file.

**A session area belongs to a window and a key.** `WindowId` (`genet-host-api`) is a number that the
host passes with a page load (`SessionSpawnRequest::with_window`), since each page load is a runtime
of its own and `sessionStorage` has to outlive it. A page that replaces another in the same place
keeps the number. Without one the runtime takes a new number. `Areas::copy_window` gives an opened
window a copy of its opener's area. The areas end with `close_window`.

**An area is a map in memory.** It is read from the file when a page first asks, and the page never
waits for the disk after that. Changes collect for a second and are written by one thread, in one
transaction. `flush` writes them at once, and the last handle does it when it is dropped. Keys and
values are UTF-16, so a lone surrogate comes back as it was. In the file a value has one byte in
front: 1 for UTF-8, 2 for UTF-16.

**News goes to documents, not to objects.** Every document with a storage key is listed with its key
and its window. A write puts a `Change` into the list of each other document with the same key (and
the same window, for a session area) and wakes its runtime. The runtime fires the `storage` event as
a task of its timers (`run_timers`), so a page never hears of a change in the middle of its own
script.

**Limits are the host's.** `Limits` has a number of UTF-16 units for one local area and one session
area, 5 × 2²⁰ each as the Storage Standard suggests, and a number of bytes for the databases of one
key, 2 GiB. A write above it throws a `QuotaExceededError`, and a database transaction that would go
above it aborts with one.

**What a host sees.** `PageStorage::held()` lists each storage key with its items, their size and the
size of its databases, and `held_by(key)` asks for one key. `forget(wanted)` clears the areas and
databases of every key that `wanted` accepts. `StorageKey::read` splits a key into the origin and the
site it was used inside, so a host can clear what a site has inside other sites too. An open page
hears of it: its area gets a `storage` event for a clear, and its databases close with a `close`
event. `changes()` is a number that goes up with every write and every clear, so a host lists again
only when it moved.

## Phases

### 1. Areas

Done when `genet-page-storage` has unit tests for the map operations, both limits, the news with its
exceptions (the writer, another key, another window), the copy for an opened window, lone
surrogates, a reopened file, a file that another process holds, and 100,000 writes without a wait.

### 2. The two properties

Done when `localStorage` and `sessionStorage` come from the areas on both engines, the
`StorageProvider` trait and the per-document list are gone, workers have neither property, and the
`webstorage` folder of the web tests passes except for the files that open windows.

### 3. A host's file

Done when Turnstone's own pages keep `localStorage` and databases across a restart, a page that
follows another in the same tile keeps `sessionStorage`, and each site's row in **Sites** says how
much it stores, with a button that clears it. **Forget this site** and **Clear website data**
include it.

### 4. How much there is

Done when `navigator.storage` has `estimate`, `persisted` and `persist`, and the files of the web
tests' `storage` folder that need neither the Cache API nor buckets pass.

`persist()` answers false: no host asks the reader for it yet.

## Open

- A page that a script opens starts with a copy of its opener's session area. It waits for
  `window.open`. A duplicated tile in Turnstone starts empty until then.
- `Clear-Site-Data: "storage"` can call `forget`; the [page cache plan](2026-12-23_page_cache_plan.md)
  lists it.
- Hosted engines (WebView2, CEF, Servo) keep their pages' storage themselves and don't tell a host
  how much it is.
- A database transaction is written on the page's thread. It hasn't been measured with a file.
- Storage buckets, `navigator.storage.getDirectory` and the Cache API.

## Findings

- 2026-12-26: no crate outside this repository implemented `StorageProvider`, called
  `set_indexeddb_service` or turned on `genet-idb`'s `redb` feature, so all three could change.
- 2026-12-26: `redb` knows how large a table is but not how large one site's part of it is. The
  databases keep a small table of sizes per key (`sizes.idb`), written in the same transaction.

## Progress

- 2026-12-26: plan.
- 2026-12-26: `genet-page-storage` with areas, limits, news and a file; sizes, a limit and
  forgetting in `genet-idb`; `localStorage`, `sessionStorage`, `StorageEvent`, `QuotaExceededError`
  and `navigator.storage` in the runtime. `StorageProvider`, `set_local_storage_provider` and
  `set_indexeddb_service` are gone: a host sets `ScriptedDocumentOptions::page_storage`. Turnstone
  keeps the file and shows and clears it per site (its taxonomy plan, O10). Test runs are
  in the [receipts](../../../testing/genet/design_docs/archive_docs/receipts/2026-12-26_page_storage_plan_receipts.md).

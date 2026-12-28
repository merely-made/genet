# Realms, navigation and document lifetime frontier

**Status: active, adopted 2026-11-03.** Successor to the [historical original](archive_docs/2026-11-03/2026-09-08_realms_plan.md). Review baseline `725e6c4fa30dfb1e7ea39a383ddac912374e27e7`; approved owner carry is included. Historical counts and receipts retain their recorded qualification. Adoption does not implement remaining work or decide open design questions.

## Established contract

One agent hosts a realm per browsing context; context identity is a stable WindowProxy while navigation replaces the associated realm. Same-origin checks distinguish security origin, visible document URL and effective base; opaque and sandboxed origins retain their security boundaries. Ordinary, shadow and template adoption must preserve object identity and creation-realm prototypes across source-realm disposal, including collection after the final reference. Initial blank iframe load ordering, origin and ancestor-origin snapshots, inherited about-document URLs and retained base reads have bounded recorded fixes. `components/script-runtime-api/{frames.rs,frames.js,dom/adoption.rs}`, `components/genet-documents/src/browsing_context.rs`, and `tests/{frame_realms,realm_residuals,retained_base_uri}.rs` are entry points. Historical headed G5 and WPT receipts apply only to their recorded sources, engines and hosts.

### Revised realm ruling and base separation

Mark revised the earlier one-Runtime-per-context proposal: one Runtime per agent and one realm per browsing context, with same-origin frames holding direct references and real object identity, and cross-origin access restricted through WindowProxy with `SecurityError` for forbidden members. Preserve the original ruling and its engine-specific limits.

Refined 2026-12-28 ([page processes](2026-12-28_page_processes_plan.md) D2): contexts of different sites get separate agents. This is planned, not built.

The first connected `base` selection, parent effective-base snapshots, and inherited about-document fallback are distinct from the visible document URL and security origin. Invalid, data and JavaScript base URLs use the fallback; changing a base does not change document URL or security origin. Verify the current code and the historical boundary cases before extending these contracts.

## Phase R1: synthetic and template metadata

Mark selected this slice for briefing on 2026-10-02 (line-breaking ruling 7). First reproduce `URL`, `documentURI`, and `baseURI` for `createHTMLDocument`, `createDocument`, document cloning and template-content owner documents, including adoption and retained reads after teardown. Do not assume constructor existence proves independent metadata: `dom/bootstrap.js` contains constructors but the old plan names metadata as unresolved. Done when both-engine focused controls cover all four creation paths and lifecycle cases, matched WPT movements are attributed, and base/identity regressions remain green.

The 2026-11-17 tag-name follow-through adds a concrete navigation metadata
case to the existing XML navigable work. `Document-createElement.html` uses
`/common/dummy.xml` and `/common/dummy.xhtml` in iframes and reports 41/147
passing assertions on each engine in the disk runner. Realm bootstrap assigns
HTML mode to its initial global document. Trace the response document type
through XML parsing and initial realm install, then verify the namespace and
case of `createElement()` from the iframe's document. In
`Element-getElementsByTagName-change-document-HTMLNess.html`, both engines
retain the held collection's HTML filter after adoption into an XML iframe.
A new collection then also uses the HTML filter and fails the XML-mode
assertion. Repeat both assertions after document type reaches the realm.
Keep the constructed and `DOMParser` cases as controls.

Use `domparsing/xml-serialization.xhtml` as a top-level XHTML control when
the navigation path carries the response MIME type, XML decoding and final
URL into the active document. The WPT testharness currently skips XHTML
files. The DOM node-model integration test evaluates this fixture's original
inline script against an XHR response document. A navigated run must also
exercise CDATA script loading and the active document's URL and MIME type.

R1 progress, 2026-12-23: the response's content type now picks the parser of a
frame or an in-page navigation and sets the new document's type and MIME type
([XML documents plan](2026-12-22_xml_documents_plan.md),
`components/script-runtime-api/tests/xml_navigables.rs`). The disk runner no
longer skips XHTML files. The metadata of documents made by script is unchanged.

## Phase R2: retained documents and inherited bases

Reproduce mutations through retained retired documents separately from already-landed reads, and history restoration of inherited effective bases independently of visible URL/security origin. Done when the selected lifecycle semantics preserve authority and isolation, same-origin/opaque-origin controls and borrowed getters remain correct, and both engines pass focused teardown, navigation and history controls with matched WPT accounting. Preserve borrowed Location entry-realm attribution and lazy-frame activation as separate lifecycle checks.

### R2 progress, 2026-12-10

Ruling (Mark, 2026-12-10, via the canvas thread): a removed or navigated-away document's DOM store stays alive while script still references its nodes, and every reachable node keeps working, `ownerDocument` and `baseURI` included. HTML's "destroy a document" stops scripts and tasks; it never deletes nodes. This answers the retired-mutation question below: a retired document is an ordinary detached tree, mutable like any other.

- `dom/retained.rs`: at teardown (`run_pending_teardown`, and a child navigation's `release_navigation_realms`) the store moves from `AgentState::hosts` to `retired_hosts` instead of being dropped. The canonical reflectors of its pinned nodes move to a surviving *custody* realm, whose dead-reflector drain and opaque-root policy then cover them; a node never reflected before is minted there too, and recorded in `relocated_reflectors` so later moves and adoption find that one reflector. Custody must be same-origin with the retired document, because it builds wrappers for the document's nodes with its own intrinsics: the realm running the teardown, else the top realm, else any surviving same-origin realm; with none, the store is dropped. A store retired earlier moves again if its custody realm retires; with no survivor it is dropped. A top-level navigation retains nothing: it reuses the outgoing host cell and leaves no realm to hold a reference.
- Owner lookup (`owner_host`) searches live stores, then retired ones. The opaque-root policy never roots a retired document's nodes: its connected nodes form one detached component rooted at the document node, so any wrapper keeps the document and its other wrappers alive, and none is immortal.
- Mutation-observer and custom-element flushes, and their recording flags, cover retired stores, so an observer on a retained node keeps firing.
- Freeing: the GC tick sweeps each retired store against its pins and drops the store once its last pin retires.
- Wrappers keep the prototypes they were created with, from the discarded realm; nothing invalidates them. New wrappers for a retired document's nodes get the custody realm's prototypes, since the document's own realm is gone. Spec says the node document's relevant realm; recorded as a known difference.
- A retained `about:srcdoc` or `about:blank` document keeps the about base URL it snapshotted at creation; a later change to the parent's base does not reach it. Its own `<base>` still resolves against that snapshot.
- A destroyed context drops the host's hold on its `WindowProxy` control (`FrameState::drop_window_proxy`), and `cancelRealm` deletes the realm's WebGL lifetime record. Both pinned the discarded realm for the agent's life.
- Verification: `genet-runtime` suite green on both engines (`tests/retained_base_uri.rs`, `tests/retained_documents.rs`: removal, child navigation, a cross-origin remover with a same-origin survivor, post-retirement identity through adoption, mutation observers on retained nodes). `html/canvas` unchanged per file on Vano and Bole against the same-machine baseline: 2,681 of 3,699 files all-pass, 3,860 of 5,570 subtests.
- Realm collection, 2026-12-10 (Mark: "fix bole and vano"). Both engines now collect a discarded realm, and `discarded_realm_collectable_*` and `freed_*` run un-ignored. What held the realm:
  - Bole: prototype transitions on a shared shape were keyed by the prototype object, so the root shape rooted every prototype ever set through it. They are now keyed by address; the target shape holds the prototype, so a live entry's address is not reused.
  - Vano: the prototype-to-shape table marked its values, and the agent-wide property lookup caches marked their shapes and prototypes. Both are weak now; a cache slot whose shape or prototype died is cleared. `Agent::gc`, the collection that runs during script, rooted every realm in the heap; it now roots only realms the embedder holds through `RealmRoot`.
  - Genet: five slots a realm's bootstrap leaves on the shared agent state for its own later scripts (`eventTask`, `eventHasListeners`, `reportException`, `geometry`, `makeStringList`) kept the last realm installed alive. Realm setup now deletes them (`BOOTSTRAP_HANDOFFS`), and `cancelRealm` does too for a realm whose setup failed. The agent-wide window map held each realm's global strongly; it now holds them through `WeakRef`, so a discarded window a script still holds still resolves as a target. The Nova glue pinned a module graph's realm as a raw heap index across a load; since a collection during the load can now compact realm indices, it pins the registry entry instead.
  - Verification: `genet-runtime` and `genet-vano` suites green; Vano test262 matches its baseline; `html/canvas` identical per file on Vano and Bole (2,681 of 3,699 files all-pass).
  - Known remaining case in Bole: a shape's `previous` chain is strong, so after `setPrototypeOf` back and forth an old prototype stays reachable from the newer shape. No test reaches it yet.

## Phase R3: remaining security and navigation surfaces

`document.domain` remains a named same-origin-domain/agent-cluster question. Inventory current behavior and decide the security model before changing it. Separately assess `pageswap`, Navigation API, `beforeunload` cancellation, `window.open`, form and link-click navigation, JavaScript/blob/data URL navigation and Location exotic-object behavior. Done for each selected slice means explicit owner and threat/lifecycle boundary, both-engine origin and sandbox refusal/positive controls, and a matched relevant WPT comparison. A completed slice does not close the other navigation surfaces.

## Phase R4: delegated gates and integration

Live canvas context adoption retains its explicit refusal until the canvas/WebGL owner moves producer and storage together and proves identity and pixels. Parser scheduling (`execution-timing/112`, external modules and stream async/defer) belongs in the parser frontier. Scripted accessibility action dispatch and stale-target revalidation belong to the session owner; G5 proves projection only. Capture replay belongs to the capture owner; identity translation is not complete replay. Server-mode inherited fetch counts, range/charset throughput, and glyph-digest instability remain named measurement/host gates: attach route, source, viewport and scale and retain raw controls; do not convert a timeout or digest variance into a semantic pass.

## Questions and qualification

Which retired-document mutations are authorized, and what is their lifetime/authority boundary? What ownership and policy govern `document.domain` and navigation surfaces? These are questions for a scoped future slice, not new rulings. Earlier return-hop wrapper loss, classic external scripts after navigation, discarded Location, retired resource release, initial blank load, ancestorOrigins, window.origin and about URL/base separation were subsequently fixed in the original; do not revive their earlier historical markers. Opaque-root timing has passing isolated guards and a separate aggregate variability qualification, not a fresh failure or fresh pass.

## Owner carry and additional base/security controls, 2026-11-03

The approved working-tree carry in the original assigns historical legacy-charset iframe navigation/parsing, XML navigable parsing and the XML `document.open()` exception to iframe/Realms and parser owners. R1/R3 and parser P2 must first identify the exact cases and current source behavior; do not assume the old gaps remain. The original's final base phase also calls out direct external host DOM mutation followed by journal drain before synchronization, absent `base.href` reflection, incomplete cross-origin History URL-rewrite and Worker constructor security checks, and server-substituted WPT resources. R2/R3 must inventory these separately, with mutation-journal, URL/security, worker and server-mode controls as applicable. These are historical boundaries requiring current verification, not newly reproduced failures.

## Adoption record

Mark approved all eight reviewed cuts on 2026-11-03: "Yep". The original is archived whole; the reviewed technical scope, historical qualifications and open decisions are retained.

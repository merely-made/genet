# DOM node model — fragment insertion, CDATA, doctypes, and the attribute surface

**Completed 2026-11-30.** The six original pieces landed on 2026-09-07. Base commit
`ddee26ef559` (Selection and Range). The September census recorded its maps at
`Code/testing/genet/wpt-ledger/2026-09-07_dom_node_model/`.

This lane closes the core DOM residuals the
[MutationObserver](../2026-11-16/2026-09-07_mutation_observer_plan.md) and
[Selection and Range](../2026-12-07/2026-09-07_selection_range_plan.md) plans named and left
to Mark: `DocumentFragment` insertion (which changes core insertion semantics),
`CDATASection` and real `DocumentType` nodes (which `dom/common.js` floors two
census directories on), the `ParentNode` / `ChildNode` mixins, `normalize`,
`outerHTML`, attributes with real namespaces as `Attr` nodes, a `cloneNode` that
keeps every node kind, `DOMParser` / `XMLSerializer`, and the `Node-baseURI`
regression.

## What the lane is

These six sections describe the September implementation in landing order.
The [follow-through](#follow-through-on-the-original-residuals) records the
subsequent changes to storage, parsing, collections and ranges.

### 1. `DocumentFragment` insertion moves the fragment's children

`appendChild` / `insertBefore` / `replaceChild` of a fragment inserted the
fragment **node** and left its children where they were. The DOM's "insert a
node into a parent before a child" says the fragment contributes its children:
they are removed from the fragment first, then inserted under the parent.

The fix is one function at the bootstrap's own insertion path,
`insertNodeInto(parent, node, ref)` in `dom/bootstrap.js`, not in the arena. The
call site is where the live-range steps, the custom-element connect/disconnect
steps and the observer grouping already live, and the arena's `append_child` /
`insert_before` stay exactly as Livery's `DomMutation` consumer expects them.

The record shape falls out of the arena's existing coalescing group: inside one
`moBeginGroup()` the per-child removals merge into **one** `childList` record on
the fragment (`removedNodes` = all children, both siblings null, because the
first removal has no previous sibling and the last has no next), and the
per-child inserts merge into **one** record on the parent. That is exactly the
two records the spec queues. `insertNodeInto` returns before opening the group
when the fragment is empty, matching the spec's "if count is 0, then return".

Two hand-rolled workarounds went away with it: `Range`'s
`appendFragmentChildren` is now one `appendChild`, and `Range.insertNode`'s
fragment branch is one `insertBefore`.

### 2. `CDATASection` and real `DocumentType` nodes

`NodeKind` gains `CdataSection`; `Doctype` already existed but nothing minted
one in the scripted arena, and `createDocumentType` fabricated an
`HTMLUnknownElement` named `!doctype`.

- `layout-dom-api` gains `NodeKind::CdataSection` and a defaulted
  `LayoutDom::doctype_data(id) -> Option<DoctypeView>` carrying name, public id
  and system id. `text()` could not serve: a doctype has three strings and a
  generic tree copier needs all three.
- `genet-scripted-dom` gains `create_cdata_section` and `create_doctype`. The
  doctype's name lives in `text` — which is what the html5ever serializer
  already reads for a doctype — and the two external identifiers ride in the
  node's `attrs` under reserved `__publicId` / `__systemId` keys. A doctype is
  not an element and never reaches the cascade, so no per-node storage is added
  for a kind a document has at most one of.
- `genet-static-dom` implements `doctype_data` over its existing
  `StaticNodeKind::Doctype`. It never produces a `CdataSection`: html5ever has
  no CDATA, and xml5ever's tokenizer emits a CDATA section's contents as
  characters.
- The stats counter folds `CdataSection` into `text`, because `CDATASection` is
  a `Text` in the DOM's own hierarchy and `engine-observables-api`'s
  `DomNodeKindStats` (outside this lane) has no separate field.
- `nodeType` 4 and 10, `nodeName` `#cdata-section` and the doctype's own name,
  `nodeValue` for CDATA and processing instructions, and HTML serialization of
  both (a CDATA section serializes as its character data, since HTML has none;
  a processing instruction now serializes through html5ever's
  `write_processing_instruction` rather than vanishing).
- `document.doctype`, `DOMImplementation.createDocumentType` minting a real
  node, `createDocument` accepting one, and `document.createCDATASection` with
  the HTML-document `NotSupportedError`.
- `new Document()` mints an **XML** document, which is what makes
  `createCDATASection` legal on it. `dom/common.js` does exactly this.

### 3. `ParentNode` and `ChildNode`

`append` / `prepend` / `replaceChildren` were absent; `before` / `after` /
`replaceWith` / `remove` existed on `Element` only and looped over their
arguments. Both mixins now run the spec's "convert nodes into a node" — a lone
node stays itself, a string becomes a text node, and two or more become one
`DocumentFragment` — which is a single insert each, now that inserting a
fragment moves its children. `replaceWith` and `after` use the spec's viable
sibling (the nearest sibling that is not itself being inserted). `ChildNode`
lands on `Element`, `CharacterData` and `DocumentType`; `ParentNode` on
`Element`, `Document` and `DocumentFragment`.

### 4. `normalize`, `outerHTML`, `Attr` / `NamedNodeMap`, `cloneNode`

- **`Node.normalize`** drops empty exclusive `Text` nodes and merges each
  contiguous run into its first node, walking **live** rather than over a
  snapshot (the merge removes siblings as it goes; a snapshot walk hands
  `removeChild` a node that already left). The merge goes through `appendData`
  and the removal through `removeChild`, so the live-range steps at the mutation
  funnel see a real replace-data and a real removal.
- **`outerHTML`** reads through a new `__getOuterHtml` sink over the arena's
  existing `outer_html`. The setter fragment-parses in the parent's context and
  swaps the element for the result inside one group, so an observer sees one
  `childList` record. No parent, or a `Document` parent, is
  `NoModificationAllowedError`.
- **Attributes carry a real namespace.** `set_attribute` already keyed on a
  `QualName`; the bootstrap was passing the *qualified* name as a null-namespace
  local. New sinks `__setAttributeNS` / `__getAttributeNS` /
  `__removeAttributeNS` store and read `(namespace, prefix, local)`, and
  `__getAttribute` / `__removeAttribute` now match on the **qualified** name,
  which is what the DOM's "get an attribute by name" says. So
  `setAttributeNS(XLINK, 'xlink:href')` and `getAttribute('xlink:href')` name
  the same attribute from opposite directions, and a `MutationRecord`'s
  `attributeNamespace` is the namespace rather than `null` — the observer's
  record already encoded `name.ns`, it was always empty.
- **`Attr` is a JS view, not an arena node.** Attributes are a column on their
  element, so an `Attr` binds `(ownerElement, namespace, localName)` and reads
  and writes through the element; that is what "live" means for every test that
  reads `attr.value` after a `setAttribute`. A detached `Attr` from
  `createAttribute` owns its own value until `setAttributeNode` binds it. Views
  are cached per element, so `getAttributeNode('x') === getAttributeNode('x')`.
  `Element.attributes` is a `NamedNodeMap` proxy over
  `__attributeRecords`, with `item` / `getNamedItem(NS)` / `setNamedItem(NS)` /
  `removeNamedItem(NS)`, indexed and named access, plus `getAttributeNames`,
  `hasAttributes`, `hasAttributeNS`, `getAttributeNode(NS)`,
  `setAttributeNode(NS)` and `removeAttributeNode`.
- **`cloneNode`** copies namespaced attributes through
  `setAttributeNS`, and gained the CDATA, processing-instruction and doctype
  cases. Separately, `clone_into` — the static-to-scripted copy behind
  `load_dom` — now carries **every** node kind rather than elements and text
  only, so a parsed document's comments, PIs and `<!DOCTYPE>` reach the live
  document. That is what makes `document.doctype` non-null on a real page and
  what gives `MutationObserver-characterData`'s Comment and PI cases a node to
  observe.

### 5. `DOMParser` and `XMLSerializer`

`__parseDocument(source, kind)` builds a whole new `Document` **in the same
arena** through the static tier's parsers and copies it in with `clone_into`.
HTML uses html5ever. For the four XML types, roxmltree checks well-formedness.
Genet also checks the original tag and attribute names when a prefix could be
empty or reserved. If roxmltree reports the built-in `xml` prefix as unknown,
oxml checks the entire decoded document with its default limits, including
256 levels of element nesting. On success, xml5ever builds the tree from the
original source. On failure, the host returns `undefined` and DOMParser
constructs a `parsererror` document. Both kinds of document expose the
requested MIME type through `contentType`.
`XMLSerializer.serializeToString` is a pure-JS walk (CDATA sections, PIs,
comments and the doctype included) rather than a second Rust serializer, because
html5ever's is an HTML serializer.

XHR's `responseXML` uses this parser and caches the resulting document.
It caches `null` for a failed parse. Both engines passed all seven malformed
inputs in the November 29 [XHR run](../../2026-09-07_xhr_plan.md#progress).

### 6. `Node-baseURI`

`Node.prototype.baseURI` did not exist at all. `dom/nodes/Node-baseURI.html`
asserts `node.baseURI === document.URL` nine times, and it scored 4 of 9 while
**both** sides were `undefined`. `document.URL` was defined on 2026-08-26 by
`dfd42ebfa59` ("Add retained text fragment activation"), two days after the
`dom_boa.json` baseline was pinned on 2026-08-24; from that commit the four
element subtests compared a real URL against `undefined` and the file scored 0.
The four "passes" in the checked baseline were never real.

`baseURI` is now the node document's base URL — `document.URL`, overridden by
the first `<base href>` resolved against it — for every node, attributes
included. With `createAttribute` and `getAttributeNode` from piece 4, the file
is 9 of 9, and that one entry is repinned. Nothing else in `dom_boa.json` was
touched.

## Findings from the September census

1. **A false pass is a pin, not a score.** The `Node-baseURI` regression was not
   a regression: defining `document.URL` correctly turned four
   `undefined === undefined` passes into four honest failures. The pin recorded
   the false state for two weeks. When a subtest asserts `a === b` and neither
   side is implemented, it passes; when the census reports a directory going
   *down*, check for a newly-defined name on one side of an equality.
2. **The arena's coalescing group already had the spec's fragment record
   shape.** Nothing new was needed for the two-record shape: opening a group
   around N removals and N inserts merged them per target, and the merge's
   previous/next-sibling rule (first record's previous, last record's next) is
   the spec's. The observer machinery was built one lane earlier for
   `replaceChild` and fit unchanged.
3. **`getAttribute` matches a qualified name, not a local name.** The old store
   put the whole qualified name in the local slot with a null namespace, which
   made `getAttribute('xlink:href')` work by accident and
   `getAttributeNS(XLINK, 'href')` work by ignoring its namespace argument.
   Giving attributes real namespaces means the *by-name* lookups have to compare
   `prefix:local`, or every namespaced attribute becomes unreachable from the
   non-NS methods. Both `__getAttribute` and `__removeAttribute` were changed in
   the same pass.
4. **`normalize` cannot walk a snapshot.** The first version took
   `rawChildNodes` once and then removed merged siblings, so the loop later
   handed `removeChild` a node it had already detached — `NotFoundError` on both
   backends. Any DOM algorithm whose body removes siblings has to walk live.
5. **xml5ever recovers.** At the September checkpoint it produced a root
   for an unclosed `<r>`. The November 29 well-formedness check lets
   DOMParser report that error and XHR return `null`.
6. **`new Document()` is an XML document.** `dom/common.js` builds its CDATA
   sections from one, and until `Document` was constructible the whole file
   threw before its first subtest — this was the *second* floor under
   `dom/ranges`, behind `CDATASection` itself. The directory went from 14 files
   still erroring to 1 once the constructor landed. This is the "one missing
   name floors a directory" principle firing twice in the same file.
7. **A missing method can hide an interpreter wall.** Six
   `dom/nodes/NodeList-static-length-getter-tampered-*` files were `fail` only
   because `fooRoot.append(...)` threw immediately. With `append` present they
   ran the authored loops and timed out. One exceeded 400 seconds on Boa.
   The [NodeList follow-through](#follow-through-on-the-original-residuals)
   covers the change to indexed reads and the paired runs.

## September census before and after

Exact `genet-wpt testharness` maps, disk mode, `--engine boa --renderer livery
--jobs 8 --timeout 90`. Both runners are release builds from this lane's own
target directory (`C:/t/lane9-target`); `pre` was built from `ddee26ef559`
**before** the first edit, per the working principle.

| Runner | SHA-256 |
|---|---|
| `pre` | `de2c1f9a2ae226c80c02173b63f90409eb3971a2e9d3bbd8696af0e3bc07784c` |
| `post` | `4dab5a9f775642df1749c3e0732c698ef9025b4d13167f798d020a765f2b4dbb` |

| Directory | files (pre → post, all-pass) | errored | subtests (pre → post) |
|---|---|---|---|
| `dom` | 173 → **209** | 45 → 28 | 2,995/7,098 → **43,961/53,909** |
| `dom/ranges` | 10 → **15** | 15 → **1** | 24/186 → **35,466/41,701** |
| `dom/nodes` | 83 → **108** | 10 → 10 | 2,360/5,663 → **6,491/9,431** |
| `html/dom` | 27 → 28 | 58 → 55 | 42,311/59,971 → 42,313/59,979 |
| `html/semantics/interfaces.html` | 0 → 0 | 0 → 0 | 298/438 → **435/438** |
| `custom-elements` | 5 → 6 | 25 → 24 | 2,095/3,827 → 2,122/3,832 |
| `xhr` | 64 → 64 | 28 → 28 | 282/1,191 → 282/1,191 |
| `selection` | 12 → **31** | 13 → 13 | 28,582/33,621 → **30,573/33,789** |
| `html/syntax` | 8 → **17** | 63 → 63 | 2,425/7,953 → **2,673/7,953** |

Aggregate status movements (`diff.txt`):

| Movement | Files |
|---|---|
| `fail → pass` | 84 |
| `error → pass` | 2 |
| `no-results → pass` | 10 |
| `error → fail` | 47 |
| `no-results → fail` | 8 |
| `fail → error` | 12 |
| `no-results → error` | 2 |
| **pass → anything** | **0** |
| subtest delta | **+82,944** |

`dom` and `dom/nodes` overlap (`dom` contains `dom/nodes` and `dom/ranges`), so
the per-directory movement counts double-count those files; the table is per
measured directory, as the census runs them.

### Every backward movement, explained

There is **no pass-to-fail movement at all**. Fourteen files move from a
non-passing status to `error`, in two groups:

1. **Six `dom/nodes/NodeList-static-length-getter-tampered-*` files,
   `fail → error`** (twelve counts, from `dom` and `dom/nodes` both). These are
   throughput tests: `makeStaticNodeList(100)` then five million NodeList index
   reads. They were `fail` because `fooRoot.append(...)` did not exist and threw
   on the first line. With the `ParentNode` mixin the September run reached
   the real scans and hit the 90 s lane timeout. One scan also exceeded 400 s.
   Item 1 in the follow-through records the subsequent implementation.
2. **`dom/ranges/Range-mutations-dataChange.html`, `no-results → error`** (two
   counts). It reported nothing before because `dom/common.js` aborted. It now
   runs, and at `--timeout 400` it finishes in 107 s with **2,328 of 2,808
   subtests passing**. At the lane's 90 s budget it is killed. A timeout budget
   artifact on a file that gained 2,328 subtest passes, not a defect.

The forward movements land where the plan predicted: `dom/ranges` unfloors
(residual 1 of the Selection and Range plan), the four
`dom/nodes/MutationObserver-*` files all go `fail → pass` (residuals 1-6 of the
MutationObserver plan), `html/semantics/interfaces.html` goes 298 → 435 of 438
because the `useParser` variant now has a `DOMParser` to run through, and
`html/syntax`'s `outerHTML` and `innerHTML` fragment-serializing files pass on
the new `outerHTML`.

The September `xhr` disk census did not move. The runtime suites covered the
parser wiring. The November 28 server run passed both basic XML assertions on
both engines and exposed the malformed-input failures above.

## Follow-through on the original residuals

1. **Static and live NodeList.** A static query materializes its indexed
   properties once. Property reads follow the object's prototype chain,
   including author changes to the instance or its prototype. A live
   `childNodes` list reads its owner's current children by index.
2. **Attribute identity.** The arena gives an observed attribute a node ID.
   Attached attributes read from the element's ordered attribute list.
   Detachment preserves value and identity. Adoption and collection follow
   the ownership edge while DOM tree traversal continues to visit children.
   A live range can sit at offset zero in an attribute. The StaticRange
   constructor rejects an attribute endpoint with `InvalidNodeTypeError`.
   XPath's `@*` selects ordinary attributes. Namespace declarations stay
   available through the DOM and are excluded from the XPath attribute axis.
3. **DOMParser error documents.** On November 29 the served error-document
   fixture went from 15/21 to 21/21 on both Boa and Nova. The parser now rejects
   leading colons in names and declarations of `xmlns:xmlns`. The error document
   preserves each of the four XML MIME types.
   [Before and after](../../../../../testing/genet/domparser-error-document-40c100f10f8/summary.json).
   The separate `<xml:x/>` regression also passes on both engines. DOMParser
   resolves the implicit `xml` prefix on root and nested elements, preserves
   `xml:lang`, and returns a parser error for undeclared or misbound prefixes.
   [Before](../../../../../testing/genet/xml-element-prefix-b269d5b9bfa/before.log)
   and [after](../../../../../testing/genet/xml-element-prefix-b269d5b9bfa/after.log).
4. **XML namespace serialization.** The serializer carries in-scope
   bindings down each branch. It reuses an available prefix or generates
   one, keeping shadowed bindings and occupied prefix names out of the choice.
5. **Element creation (2026-11-17).**
   `createElement()` preserves case in XML and XHTML, and chooses the
   namespace for each of those modes. The [Realms frontier](../../2026-11-03_realms_frontier_plan.md#phase-r1-synthetic-and-template-metadata)
   owns propagation of the response document type into navigated realms.
6. **Document mode (2026-09-25).** The
   arena keeps each document's mode, set by its parser or carried from the
   parsed source, and layout and `compatMode` read it.
7. **Fragment parsing.** The `outerHTML` setter uses the parent's namespace
   and fragment context. XML replacement resolves in-scope namespaces and
   validates the fragment before replacing any child.
   A detached element is left alone. A document parent rejects replacement.
   Scripts inserted by the setter remain inert.
8. **Text normalization.** Empty exclusive Text nodes are removed. Each
   surviving text node receives one character-data replacement for its run.
   Live boundaries in the merged
   siblings and at the intervening parent offsets move to the surviving
   text before removal. Offsets count UTF-16 code units.
9. **Response document handling.** Both engines pass all 24 checks on XHR
   document properties, including the `document.all` prototype. The collection
   supports live indexed and named lookup, including calls such as
   `document.all(name)`. Boa and Nova pass all 41 checks in the
   [HTMLAllCollection fixture](../../../../../testing/genet/htmlallcollection-98661f21722/summary.json).
   The engine-created collection carries the legacy HTMLDDA slot. Bole's
   `for…in` follows the collection's prototype when visiting inherited
   members. [XHR results](../../2026-09-07_xhr_plan.md#progress).
10. **Interface class strings.** `DOMParser.prototype` and
    `XMLSerializer.prototype` expose their interface names through
    `Symbol.toStringTag`.

### Attribute mutation and live collection carry (2026-11-17)

**Qualified-name setter follow-through (2026-11-20).** `setAttribute()` now
updates the first attribute with the requested qualified name. The existing
attribute keeps its namespace, prefix and live `Attr` identity. Built-in
content-attribute writes use the null namespace. The focused pre-fix control
reproduced the extra attribute and incorrect observer namespace on Bole and
Vano. `Element-setAttribute.html` moved from 1/2 to 2/2 on both engines, and
`MutationObserver-attributes.html` and `reflection-forms.html` held at
42/42 and 8271/8271 on both. The DOM node-model and CSS declaration suites
passed all 24 tests. The runner and raw maps are retained in
`Code/output/genet-setattribute-qualified-name/`.

**Live `HTMLCollection` interface (2026-11-20).** Live element queries now
return collections with an `HTMLCollection` prototype, read-only indexed
properties, non-enumerable named properties and ordinary expando properties.
Named lookup uses IDs and the `name` attribute of HTML elements. The backing
query still supplies fresh elements on each access. On base `a66c252ea2e1`,
the Document and Element `getElementsByTagName` WPTs moved from 12/18 to 18/18
and from 13/19 to 19/19, respectively, on both Bole and Vano. The
`dom/collections` comparison moved from 29/53 to 48/53 on both engines with
zero regressions. A focused control
reproduced duplicate own keys before the fix when an element ID matched an
index and passed after the fix on both engines. The DOM node-model,
cross-arena adoption and tag-name/window-globals runtime suites passed all
60 tests. The runners and result maps are retained in
`Code/output/genet-htmlcollection/`.

**Netrender recheck (2026-11-21).** On base `a81e40e9882` with Netrender
`0.2.0` at `4f00a4553`, `Document-getElementsByTagName.html` passed 18/18
and `Element-getElementsByTagName.html` passed 19/19 on both Bole and Vano.
The runner, lockfile resolution and assertion maps are retained in
`Code/output/genet-htmlcollection/netrender-pin/`.

**Namespace-aware tag queries (2026-11-21).** Document and Element
`getElementsByTagNameNS` return live collections of descendants in tree order.
The filter uses case-sensitive local names and namespace URIs, supports
wildcards in either argument, and treats an empty namespace as null. On base
`f5d19426cf0`, the dedicated Document and Element WPTs moved from 0/14 to
14/14 and from 0/16 to 16/16 on both Bole and Vano. `dom/nodes/case.html`
moved from 265/285 to 285/285. The original `getElementsByTagName` WPTs
held at 18/18 and 19/19. All eight `HTMLCollection` WPTs now pass, at
45/45 on each engine. The full `dom/collections` run is 50/53, with three
existing `NamedNodeMap` failures. The cross-arena and tag-name runtime suites
passed all 38 tests, including argument conversion, receiver checks and
collection liveness across adoption. The namespace-query and collection WPTs
repeated the same results on `ad6dac98799` after the Netrender requirement
changed, with the lockfile still resolving `0.2.0`. The runners and assertion
maps are retained in `Code/output/genet-get-elements-by-tag-name-ns/`.

**`NamedNodeMap` own properties (2026-11-21).** `Element.attributes` now
exposes the live attribute list as enumerable indices followed by visible,
non-enumerable qualified names. When a qualified name repeats, its named
property resolves to the first attribute. The owner is stored in a private
slot. On base `3e8e878fd47`, the three supported-property-name assertions passed on Bole
and Vano, bringing `dom/collections` to 53/53 on each engine. The eight
`HTMLCollection` files passed all 45 assertions. The method and cross-document
`NamedNodeMap` fixtures passed 8/8 and 2/2 on each engine. The separate
custom-elements reactions fixture reproduced its baseline arena lookup panic
before any assertions on both engines. The DOM node-model and cross-arena
runtime suites passed all 50 tests. The runners and assertion maps are
retained in `Code/output/genet-namednodemap/`.

## Gates

All green on 2026-09-07, genet `ddee26ef559` (and re-verified over
`d8e7ee8bf0b`, below) plus this lane's working tree.

- `cargo test` for every touched crate: `layout-dom-api`, `genet-static-dom`,
  `genet-scripted-dom`, `script-runtime-api` (227 tests, including the new
  16-test `tests/dom_node_model.rs` across both backends), `genet-livery`,
  `genet-scripted` — 0 failed.
- `cargo check --workspace --features genet-wpt/netfetch` — clean.
- `cargo clippy` on the touched crates, `--all-targets` — no warning in any
  touched file (two pre-existing `cmp_owned` warnings in
  `genet-scripted-dom/lib.rs` fixed in passing).
- `cargo fmt` on the touched crates.
- `cargo run -p genet-idl-interface-table -- --check` — `is current`.
- Both checked reftest baselines (`css/mediaqueries`, `css/css-position`,
  Boa/Livery) — `unexpected=0`.
- `cargo run -p ortet -- --url ports/ortet/examples/article.html --frames 3
  --artifact C:/t/lane9-ortet.png` — 3 frames, digest `0x6377ba8a6bf4dbc9`.
- `pre` and `post` census over `dom`, `dom/ranges`, `dom/nodes`, `html/dom`,
  `html/semantics/interfaces.html`, `custom-elements`, `xhr`, `selection` and
  `html/syntax`, both from this lane's own runner builds. Maps, driver, diff and
  digests under
  `Code/testing/genet/wpt-ledger/2026-09-07_dom_node_model/`.

## Progress

- **2026-09-07** — Lane landed. `pre` runner built from `ddee26ef559` before the
  first edit and its census taken; the six pieces implemented in order; `post`
  runner rebuilt from the final tree and its census taken twice with identical
  results. 151 forward file movements, 14 backward-to-`error` movements both
  attributed and neither from a passing status, zero pass-to-fail, +82,944
  subtest passes over nine directories. `dom/nodes/Node-baseURI.html` repinned
  in `ports/genet-wpt/expectations/testharness/dom_boa.json` from 4/9 `fail` to
  9/9 `pass`; nothing else repinned.

- **2026-11-30**. Closed the remaining node-model work on Bole and Vano. Each
  engine passed 339 of 343 assertions in the served run. All six static
  NodeList tampering fixtures completed. The four XML serializer differences
  and the separate XHTML runtime results are documented in the
  [verification receipt](../../../../../testing/genet/dom-node-model-8d3ab6653a6/2026-09-07_dom_node_model_plan_receipts.md). Top-level XHTML navigation
  belongs to the [Realms frontier](../../2026-11-03_realms_frontier_plan.md#phase-r1-synthetic-and-template-metadata).
  The [standards ledger](../../2026-09-07_standards_to_features_ledger.md#dom-node-model-qualification)
  records the fixed-budget census boundary.

## September integration history

Another session committed `d8e7ee8bf0b` ("crypto: take randomness from the
operating system, not an in-tree cipher") while this lane was running. It swept
in this lane's uncommitted `components/script-runtime-api/Cargo.toml` edit (the
`genet-static-dom` promotion from dev-dependency to dependency, which
`DOMParser` needs) under its own message. The remaining changes were still
in the working tree at that checkpoint. Both census runners predate that commit, so the `pre`/`post`
comparison is internally controlled; none of the nine measured directories
exercises `crypto`. The gates above were re-run against the tree with
`d8e7ee8bf0b` in it and are green.

## A decision that is Mark's

`ports/genet-wpt/expectations/testharness/dom_boa.json` and
`dom_nodes_boa.json` are checked baselines
(`support/wpt/check-testharness-baselines.ps1`) last pinned on 2026-08-24. They
were already stale before this lane — the MutationObserver and Selection/Range
lanes moved files in `dom` without repinning — and this lane moves roughly two
hundred more. Repinning them wholesale is a separate, deliberate act; this lane
touched exactly the one entry it was asked to.

# Members that scripts expect

**Status (2026-12-26).** Phases 1 to 3 are built. Phases 4 to 6 are open.

A script that calls `row.closest('table')` or reads `form.elements.name` fails on the first line in
an engine that lacks them, and with it the rest of the page. On 2026-12-26 a comparison of Genet
with the interface files of the web platform tests (`tests/interfaces/*.idl`) found 126 interfaces
in windows with missing members, and more interfaces missing altogether. This plan adds them in the
order in which everyday pages use them. What Genet can't do yet gets an honest answer: a permission
that nobody can grant is `denied`, a dialog that no host shows is dismissed.

## Design

**One folder per scope.** `components/script-runtime-api/dom/members/` holds the members of nodes
and elements, one file per subject (`nodes`, `tables`, `forms`, `values`). They run right after
`dom/bootstrap.js` and get what they need from it through a kit object (`kit.js`), which is taken
away again before a page's script runs. `components/script-runtime-api/window/` holds the members of
the window and the navigator, installed by `window_members.rs` after everything that they build on.

**Lists are live and come from the tree.** Table rows, form controls and options are collected by
native calls (`dom/members.rs`, `genet-scripted-dom/forms/lists.rs`) and kept until the tree
changes. `form` and `select` elements are proxies, because the standard gives them named and indexed
properties (`form.email`, `select[0]`).

**Numbers and dates have one reading.** `genet-scripted-dom/forms/numbers.rs` converts the value of
an input to a number or a date and back, and steps it. Validation uses the same parser.

**A host says two things.** `Runtime::set_page_hidden` for a page that nobody sees, and
`GeometryHandler::resize_box` for the boxes that `ResizeObserver` reports.
`Runtime::update_observations` runs both kinds of observers after a layout, resize observers first,
and replaces `update_intersection_observations`.

**One name.** `genet_host_api::USER_AGENT` is what requests send and what `navigator.userAgent`
says. Before, requests introduced themselves as `serval netfetcher` and pages read `genet`.

**Idle time is estimated from what is planned.** `requestIdleCallback` runs when no task is due. A
period ends after 50 ms, before the next timer, or after a sixtieth of a second when a frame waits.

## Phases

### 1. Tables, nodes and lists

`closest`, `checkVisibility`, `lookupNamespaceURI`, element siblings of text, the lists of
`document`, and all members of tables, sections and rows. Done when the web platform tests of
`html/semantics/tabular-data` pass but for the named leftovers.

### 2. Forms

`form.elements`, controls by name with their past names, `RadioNodeList`, `HTMLOptionsCollection`,
the members of `select`, `option`, `fieldset`, `output`, `progress` and `datalist`, `valueAsNumber`,
`valueAsDate`, `stepUp` and `stepDown`. Done when both engines give the standard's answers for each
of them, and a control that a script adds shows up in the lists.

### 3. Window, navigator and history

`navigator` with getters on its prototype, `permissions.query`, `sendBeacon`, replaceable window
sizes, bars, `visualViewport`, `screen.orientation`, `requestIdleCallback`, `reportError`,
`ResizeObserver`, `document.hidden` with its event, and a `History` interface. Done when a page can
use them on both engines, frames see their own, and workers don't see `History`.

### 4. Dialogs, popovers and the top layer

`showModal`, `show`, `close`, `requestClose`, `showPopover`, `hidePopover`, `togglePopover`,
`popovertarget`, `commandfor`, `CloseWatcher`, `::backdrop`, and content that lies above everything
else, in the order in which it was opened. Done when a modal dialog is painted last, takes the
focus, keeps clicks and focus away from the page behind it, and closes with Escape.

### 5. Text and editing attributes

`innerText`, `outerText`, `inputMode`, `enterKeyHint`, `translate`, `spellcheck`, `draggable`,
`contentEditable` as attributes that reflect, and `dataset` as a `DOMStringMap`.

### 6. Interfaces that answer honestly

Media elements that support no format, `ElementInternals`, constructable style sheets, `CSS.escape`,
`EventSource`, `PromiseRejectionEvent`, `Location`, compression streams, `URLPattern` and the
others that the comparison lists.

## Not here

- The `SVG…` interfaces belong to the conformance work on Genet.
- The members of the window are own properties of the global object, as the standard wants, but many
  of them are plain values instead of accessors. That needs a pass over the whole interface.
- `navigator.userActivation`, `window.open` and real popups belong to the plan for opened windows.
- `navigator.clipboard`, `share` and web locks need a host's consent or a lock manager.

## Findings

- 2026-12-26: the web platform test for bars wants `toolbar.visible` to be false once a frame is
  gone. The standard's text of 2026-12-23 says true. Genet follows the test.
- 2026-12-26: `window.closed` of a removed frame turned true only after the frame's teardown task.
  It is true as soon as the frame leaves the page.
- 2026-12-26: `idlharness.js` takes a global whose prototype is `Object.prototype` for a ShadowRealm
  and then expects most interfaces to be missing. Without a `Window` object Genet passed about 1,200
  checks by lacking things.
- 2026-12-26: reporting a thrown plain object called its getters to find a message. The message is
  read without calling them.

## Progress

- 2026-12-26: plan, phases 1 to 3. Test runs are in the
  [receipts](../../../testing/genet/design_docs/archive_docs/receipts/2026-12-26_everyday_members_plan_receipts.md).

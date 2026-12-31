# Members that scripts expect

**Status (2026-12-30).** Phases 1 to 6 are built. Phase 7 is open.
The console, document creation, token lists and traversal passed both engines and the paired web tests.

A script that calls `row.closest('table')` or reads `form.elements.name` fails on the first line in
an engine that lacks them, and with it the rest of the page. On 2026-12-26 a comparison of Genet
with the interface files of the web platform tests (`tests/interfaces/*.idl`) found 126 interfaces
in windows with missing members, and more interfaces missing altogether. This plan adds them in the
order in which everyday pages use them. What Genet can't do yet gets an honest answer: a permission
that nobody can grant is `denied`, a dialog that no host shows is dismissed.

## Design

**One folder per scope.** `components/script-runtime-api/dom/members/` holds the members of nodes
and elements, one file per subject (`nodes`, `tables`, `forms`, `texts` and so on). They run right after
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

**The DOM knows what lies on top.** `genet-scripted-dom/top_layer.rs` holds the open modal dialogs
and popovers of every document in the order in which they were opened, and `LayoutDom::top_layer`
hands the list to whoever lays out, paints or tests a point. An element that leaves the document
leaves the list. Focus asks the same list which dialog blocks the page.

**Everything around an open dialog is out of its reach.** The box tree gives an element in the top
layer the window as its containing block and starts its subtree afresh, so no ancestor clips,
scrolls, moves or fades it. Livery gives it and its `::backdrop` a box each, paints them after the
page (`paint/top_layer.rs`), and tests them first when a pointer comes. The backdrop's box follows
the element's own, because the first box of an element is the one that gets measured.

**What cuts and scrolls a box follows its containing blocks.** `paint/scopes.rs` keeps three sets of
clips and scroll offsets while it walks the tree: for boxes in the flow, for absolute ones and for
fixed ones. `placement.rs`, `intersection.rs`, `translated_geometry.rs` and the scroll sums in
`scroll_geometry/carriers.rs` go by the same chain, so painting, hit testing and `getClientRects`
agree. A fixed box is painted in a window scope, which a retained paint list can shift when only
the page has scrolled.

**Closing is one mechanism.** Dialogs, popovers and `CloseWatcher` objects put a watcher on one
stack (`dom/members/close_watchers.js`). Escape goes to the group on top. A page gets one more group
for each activation by the person, so it can't hold somebody back with an endless row of dialogs.

**`innerText` is read from styles, not from boxes.** `genet-livery/src/text/rendered.rs` walks the
flat tree with the computed styles and collapses white space, changes letters, separates blocks,
rows and cells as the page shows them. It needs no layout, so a script that reads `innerText` in a
loop pays for styles only. The walk starts at the nearest block around the element, because a space
at the edge of an inline element shows or doesn't show depending on what is beside it. An element
that isn't rendered answers with its `textContent`, as the standard says.

**Opening a `details` belongs to the DOM.** `genet-scripted-dom/details.rs` closes the others of a
group as soon as one opens, also when the parser or a script inserts several at once: the first in
the tree stays open. The `toggle` events follow at the next checkpoint. An index of the open ones
with a name keeps this free for pages that have none.

**The keyboard goes to a popover from its button.** The top layer remembers which element opened a
popover. The tab order (`genet-events/focus.rs`) puts the popover's content right after that element,
wherever it stands in the tree. A `dialog` can have the focus, but the tab key passes it unless the
page gave it a `tabindex` or made it editable.

**A fragment has one target.** `layout_dom_api::fragment_target` finds the element for `#name`. The
script runtime opens every closed `details` and every `hidden=until-found` around it, scrolls to it
and gives it the focus (`Runtime::go_to_fragment`). Links, `location` and hosts all go there.

**`scrollIntoView` takes effect at once.** `genet_livery::bring_into_view` works out the new offsets
of all scrollers around an element, and the call sets them before it returns, so a script that reads
`scrollTop` on the next line gets the new value.

**Hints are answered from the attributes.** `translate`, `spellcheck`, `contentEditable` and their
relatives (`dom/members/hints.js`) say what the page asked for. Genet has no spelling checker and
no editor for page content yet, and the attributes don't pretend to either: they are the page's
wishes, which the standard defines apart from what a browser does with them.

**A custom element can be a form control.** `genet-scripted-dom/internals.rs` keeps what an element
said through `ElementInternals`: its value, its validity, its states and what it is for assistive
technology. Submission, `form.elements`, labels, `:disabled`, `:invalid` and `:state()` read it from
there, so they treat it like a built-in control. The DOM notes when such an element gets another form
or is disabled, and the script runtime turns the notes into `formAssociatedCallback` and
`formDisabledCallback` among the other reactions.

**What a script says and what an attribute says are kept apart.** `element.role` and the `aria…`
members of an element write attributes. The same members of its internals are defaults, which count
only where the attribute is missing. Elements given directly (`ariaLabelledByElements`) are kept as
links, so they need no ids. `LayoutDom::default_attributes` and `LayoutDom::linked_elements` hand both
to the accessibility tree.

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

Commands of buttons (`commandfor`), the exclusive groups of `details` and `navigator.userActivation`
came with it, because they share the same steps.

### 5. Text and editing attributes

`innerText`, `outerText`, `inputMode`, `enterKeyHint`, `translate`, `spellcheck`, `draggable`,
`autocapitalize`, `autocorrect`, `writingSuggestions`, `contentEditable`, `isContentEditable`,
`accessKeyLabel`, and `dataset` as a `DOMStringMap`. Done when `innerText` gives what the page
shows for blocks, tables, lists, kept white space and hidden parts, and each hint follows its
parent or its form as the standard says.

### 6. Custom elements as form controls

`attachInternals`, `ElementInternals`, `CustomStateSet` with `:state()`, the form callbacks, and `role`
and the `aria…` members on elements and on internals. Done when a custom element is submitted,
validated, disabled, reset and labelled like an `input`, and the accessibility tree says what its
internals say.

### 7. Interfaces that answer honestly

Media elements that support no format, constructable style sheets, `EventSource`, `PromiseRejectionEvent`, `Location`, compression streams, `URLPattern` and the
others that the comparison lists.

### Console and DOM members in the browser standards handoff

The window and worker share the console implementation. The host keeps a bounded
list of lines and drops its oldest tenth when full. Document creation, token lists,
writable `nodeValue` and traversal live with the other DOM members. The tests
cover missing arguments and removal of a node that an iterator in another
same-origin frame has reached.

## Not here

- The `SVG…` interfaces belong to the conformance work on Genet.
- The members of the window are own properties of the global object, as the standard wants, but many
  of them are plain values instead of accessors. That needs a pass over the whole interface.
- `window.open` and real popups belong to the plan for opened windows.
- Pages without scripts don't open dialogs or popovers: `popovertarget`, `commandfor` and
  `method=dialog` are answered by the script runtime.
- A click on a link to a fragment that the host delivers goes to the target, but doesn't change the
  page's address or its history yet.
- A popover that moves to another document while it is shown isn't followed.
- `document.execCommand` doesn't exist.
- `backdrop-filter` on `::backdrop` isn't painted.
- A stacking context pushes the clips around its own box around all of its content. A fixed box
  inside such a context is still clipped by them.
- A fixed box without insets stands where it would stand in the page before any scrolling. What the
  page had scrolled when the box was laid out isn't taken off.
- Sticky boxes stay in place in documents that Livery holds itself, not yet in pages with scripts.
- `navigator.clipboard`, `share` and web locks need a host's consent or a lock manager.
- `innerText` knows neither `text-transform` on `::first-letter` and `::first-line` nor the letters of
  Turkish, because Livery doesn't.
- `isContentEditable` ignores `designMode`, which Genet doesn't have. Nothing on a page can be
  edited except form controls.

## Findings

- 2026-12-26: the web platform test for bars wants `toolbar.visible` to be false once a frame is
  gone. The standard's text of 2026-12-23 says true. Genet follows the test.
- 2026-12-26: `window.closed` of a removed frame turned true only after the frame's teardown task.
  It is true as soon as the frame leaves the page.
- 2026-12-26: `idlharness.js` takes a global whose prototype is `Object.prototype` for a ShadowRealm
  and then expects most interfaces to be missing. Without a `Window` object Genet passed about 1,200
  checks by lacking things.
- 2026-12-26: a box with `position: fixed` scrolled away with the page, and any positioned box was
  clipped and scrolled by all its ancestors in the tree, also by those that don't hold it. Two older
  tests had expected that. Both are changed.
- 2026-12-26: percentages in the sizes of a positioned box with content are taken from its parent
  instead of its containing block. A dialog with the default `max-width: calc(100% - 6px - 2em)`
  therefore shrinks inside a narrow element. The conformance work on Genet repairs the solver.
- 2026-12-26: a click beside a dialog asked for box positions while the page's state was borrowed,
  and the page crashed. Only a test in a laid out page could find it.
- 2026-12-26: reporting a thrown plain object called its getters to find a message. The message is
  read without calling them.
- 2026-12-26: the parts of `location` (`hash`, `search`, `pathname` and so on) had no setters, so
  `location.hash = 'x'` did nothing. An older test did just that and expected the page's address to
  stay as it was. A request inside Genet names the page with its fragment, and the fragment goes
  when the `Referer` header is made (`genet-host-api/referrer.rs`).
- 2026-12-26: `scrollIntoView` waited for the next frame. Web tests read the offsets right after the
  call and saw no scrolling at all.
- 2026-12-26: five web platform tests about popovers and dialogs contradict the standard's text of
  2026-12-23 (`popover-light-dismiss-hint`, `popover-types-with-hints`,
  `popover-open-in-beforetoggle`, one check of `dialog-form-submission`,
  `dialog-close-via-attribute.tentative`). Genet follows the text.
- 2026-12-26: `new X()` ran the constructor of a custom element twice. The wrapper of the fresh
  element upgraded it before the constructor that was already running had finished. Found because
  the second run may not attach internals again.

- 2026-12-30. The first realm's removal hooks called its native traversal code
  after navigation. `dom/members/traversal.js` now installs hooks in each realm
  while sharing iterator state across the agent. Origin checks stay in place.

## Progress

- 2026-12-26: plan, phases 1 to 3, then phases 4 and 5. In Turnstone's window a popover, a modal
  dialog and a fixed bar behave as described, and Turnstone's own panes look as before. Test runs
  are in the
  [receipts](../../../testing/genet/design_docs/archive_docs/receipts/2026-12-26_everyday_members_plan_receipts.md).
- 2026-12-26: repairs for what the web platform tests found in phase 4: groups of `details`, tab
  order, `autofocus`, inert parts, listeners with a `signal`, fragments, `scrollIntoView`, the parts
  of `location` and `CSS.escape`.
- 2026-12-26: phase 6.

- 2026-12-30. Focused console, worker, document, token list and traversal tests passed on both engines. The paired web tests gained passes in all four relevant subsets and lost none.

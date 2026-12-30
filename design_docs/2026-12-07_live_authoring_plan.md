# Live document authoring

**Status (2026-12-30): Genet implementation landed. Byte windows on the local source owner landed. Cross-host integration and
the outstanding qualification checks below remain open. Rulings D1 to D48 stand.**
Successor to the
[2026-12-05 plan](archive_docs/2026-12-07/2026-12-05_live_authoring_plan.md),
which is archived whole. That file holds the 28 rulings in Mark's words, five
passes of findings, and the comparisons with HyperCard, Decker, Djot, Makepad,
WIT and the markup dialects. This plan keeps the rulings as a digest, the
contracts as the rulings left them, the feature targets, the lanes and the
open questions. A new ruling is recorded in [Decisions](#decisions) and
takes the next key, `live-authoring D49`. Checkpoints that return to Mark are listed in
[Open design questions](#open-design-questions).

## Outcome

Use the running document to author the document. Selecting a rendered object
reveals its source, its properties, and the handler that actually receives an
action. Edit its markup, styling, values, or behavior in place. Apply the edit
without remounting the document, inspect the result, undo it, and save what was
authored. Selection, focus, and retained values survive compatible changes.
The same source can still be opened without authoring tools.

The document owner controls source and durable data. Genet supplies the live
document, input and action boundaries, layout, and source-to-rendered mapping.
The product host supplies the inspector, editor and console, and submits
transaction requests to the document owner. Ortet can exercise the Genet
contract without becoming the production editor. Knot's document effects,
source custody, and grants stay with their owner. Lanes that land in
Graphshell or Inker are named here as dependencies and run under those
repositories' own plans.

## Rulings

A digest of `live-authoring D1` to `D48`, each as it stands after the rulings
that refined it. The records of D1 to D28, with Mark's words, outcomes and
`Links:` lines, exist once, in the archived plan's Decisions section; D29
on are in [Decisions](#decisions) below. A lane brief quotes the record.

Source and Save:

- **D1.** For a source-backed app the Djot, HTML, CSS and script files are
  the authored originals. A live edit patches them in their own formats.
  Bytes outside the confirmed edit ranges stay identical, including spelling,
  formatting, BOM and line endings.
- **D2.** Save is the document owner's call. The owner names the
  authoritative representation when the document opens: source-backed apps
  patch their files, structured documents save their tree. Edit, undo and
  Save address that representation.
- **D6.** Each source adapter lives with the parser it tracks. Genet owns
  the HTML, CSS and script adapters. Inker's `nematic` and `illume` own Djot,
  Markdown and the smolweb formats. The splice crate and the adapter trait
  sit in Genet's `components/shared`, and Knot consumes both.
- **D5, D17, D46.** HTML byte ranges come from a source-patched html5ever
  vendored by Genet as a path library, with its upstream release revision
  recorded and no separate publication. It reports each token's start and end
  in the primary stream and each attribute's name and value ranges, and leaves
  tokenization unchanged. Turnstone, Inker and Knot get it through Genet.
- **D18.** The first token whose extents differ between the live parse and
  the script-free parse ends their join. Pieces after it carry no range and
  are edited through source only. Nothing rejoins.
- **D21.** An element with no `data-key`, `data-tabkey` or `id` has session
  identity from its piece and positional identity after reopen. Save and
  reopen guarantees cover keyed objects. The owner can write a `data-key` on
  request, as a setting that is off by default.
- **D34.** Inline `style` declarations get pieces from A2's ranges, offset
  by B1's attribute-value piece. A3's occurrence is a sheet occurrence or an
  inline one.
- **D35.** An element the tree builder implied refuses attribute and
  structural edits until an explicit `WriteTag` writes its tag into the
  source. An insertion after an implicitly closed element writes its end tag
  first.
- **D41.** Djot lowers straight into a `LayoutDomMut` in `nematic`, carrying
  `illume`'s ranges, with Djot attributes passed through verbatim.
- **D44.** CommonMark and GFM files carry no bindings; they are edited as
  text and blocks.

Applying a change:

- **D3, D13.** Every source change reaches the live tree by one path: diff a
  script-free parse of the old revision against one of the new, translate
  the diff through a parsed-to-live map, and apply it through `LayoutDomMut`
  behind one session capability that takes a source revision. Visual edits,
  typed source edits, undo, external file changes and conflict rebase share
  it. `HostMutationOp` stays the vocabulary of handlers and mods.
- **D30.** What a script or handler changed is marked: a removal or move
  per node, an attribute or text write per field. Reconcile skips a marked
  field, reports the skip, and applies the node's other fields. A value a
  handler wrote stays live unless the owner's Save keeps it.
- **D19, D26.** A listener rebind swaps the callable. Later dispatches call
  the new function and the trace records a generation per call. Work the old
  function already scheduled runs its old closure, unmarked. The slot
  answers to every function it has held for `removeEventListener` and for
  `addEventListener`'s duplicate check.
- **D20.** Authoring reads sit on their own trait, reached by one
  `DocumentSession` method. The functions underneath take a `ScriptedDom`.
- **D47, D48.** Genet and Netrender own perspective-correct painting and the
  matching authoring coordinates together. An affine match to today's paint
  or a perspective guide over orthographic paint does not qualify.

Handlers:

- **D4, D8, D27, D29.** The non-JavaScript binding is qualified on Didgeridoo,
  our Lua fork and always called that, and on a Wasm guest. Lil and Python
  are weighed through the contract those two share. The engine directories
  keep their upstream names (`script-engine-boa`, `-nova`, `-piccolo`), and
  so do their library targets; packages and prose say Bole, Vano and
  Didgeridoo. The fork's own packages are `didgeridoo` and
  `didgeridoo-util`, imported as `didgeridoo::`.
- **D7, D11, D22, D31.** Handlers outside JavaScript run on the Command
  contract: synchronous, budgeted, fresh state per call, every write a
  command the host applies, and a verdict of cancel, stop and stop-immediate,
  the flags `genet-events` already reports. There is no delegate case.
  Capture and bubble is the one dispatch model. A handler keeps nothing
  between calls; what it must remember is an attribute, a form value or an
  owner record. JavaScript keeps Embed. The `Binding` record carries a
  `contract` field so an owner-granted Embed handler can be added later.
- **D10.** The handler contract lives host side, in the `mere:script` world.
  Genet supplies the dispatch seam, the trace and the reads, and defines no
  handler types. The handler lanes land in Graphshell and Inker.
- **D9, D28, D43.** A Wasm handler is a `document-core` component on Wasmtime in
  Graphshell's `document-host`, which is also where native components are
  admitted. Genet's wasmi stays the backend of its `WebAssembly` object
  only, and Ortet cannot show a Wasm handler. Declared state for
  re-evaluated page JavaScript is outside this plan, and whether Genet
  keeps one Wasm runtime belongs to the WebAssembly pages plan.
- **D32, D36, D37.** A binding is an attribute on its element,
  `data-on-<action>="[module#]entry"` (`data-oncapture-<action>` for
  capture), with the module from the nearest `data-handlers` when omitted. A
  module is a logical name the owner admits. It travels with the element and
  is inert in other browsers; Djot carries it as an attribute. Bindings
  register under `Owner(2)` through a binding map in `genet-events`, and
  reconcile keeps the registry in step.
- **D15, D33, D45.** A nested action is a command in the batch that raises
  it, followed by commands that apply only if it was not canceled. The host
  runs the nested dispatch while applying the batch. A handler is called
  once. A turn walks capture and bubble, then applies the collected batches
  in invocation order, then runs the activation default if not canceled.
  `genet-events` returns after the walk so the caller orders the two.
- **D38, D39.** `document-core` widens in place at `mere:script@0.2.0`:
  target and binding on the event, the eight mutations, the three-flag
  verdict, the expected revision, and commands `mutate`, `raise` with a flat
  `gated` count, and `emit` for an application action.
- **D24, D25.** A handler has no style command and returns no source patch.
  It toggles classes or sets the `style` attribute, and its writes are live
  state. Stylesheet and source edits come from the editor through the owner.
- **D14, D23.** Authored handlers run on the script-free session, which
  gains event dispatch through `genet-events`. The scripted session takes
  host mutations over A10's write path and registers handlers through its
  `foreign` invoker, so a handler can run beside page JavaScript (lane B12).

Frames:

- **D12, D16.** An authored application frame is an HTML and CSS source file
  with slots, edited through this plan's splices, reconcile path and
  handlers. Cambium parses it into the `ScriptedDom` it already drives and
  mounts Meristem output into its regions. There is no embedded session.
- **D40.** Frame handlers are `Owner(2)` listeners in Cambium's registry,
  run by its foreign invoker; the frame host applies their batches after the
  walk, mutations to the frame and emits to the application's `ActionSink`.
- **D42.** Frames live in a library crate beside Tabard, as folders of a
  `frame.toml` and raw source files, reading theme values as `--tabard-*`.

## Decisions

Rulings made since this plan was cut, in Mark's words. D1 to D28 are in
the archived plan.

- **live-authoring D29. The Lua fork's packages are `didgeridoo` (Mark,
  2026-12-08):** told that the fork still published package `piccolo`,
  Mark said "didgeridoo, not piccolo". Asked how deep the rename goes, he
  chose "Package and library"; asked about the two names downstream of
  D27, "Turnstone feature to `lua`"; asked about the local checkout,
  "Rename the folder". Outcome: *refines* D8. The fork's packages are
  `didgeridoo` and `didgeridoo-util` at 0.3.3, imported as `didgeridoo::`
  and `didgeridoo_util::`, and its checkout is `Code/crates/didgeridoo`.
  Genet's library target stays `script_engine_piccolo`, with its directory
  (D27). Turnstone's Cargo feature for Lua control scripts is `lua`.
  Links: area Authoring · amends live-authoring D8 · draws on live-authoring D27 · summary The Lua fork's packages and library paths are didgeridoo; D27's directory and library names stay.

- **live-authoring D30. Handler writes are marked per field (Mark,
  2026-12-08):** asked how reconcile treats values a handler wrote, given
  that D25 marks a handler's writes as script changes and D3's mark is per
  node, so every node a D11 handler writes refuses reconcile, Mark chose
  “Mark per field, live wins”. Outcome: *refines* D3 and D25. A removal or
  move by a script or handler marks the node, as D3 says. An attribute or
  text write marks that field only. Reconcile skips a marked field, reports
  the skip, and applies the node's other fields. Save writes source only; a
  value a handler wrote stays live unless the owner keeps it (D2).
  Links: area Authoring · amends live-authoring D3 · amends live-authoring D25 · draws on live-authoring D11 · summary Reconcile skips only the fields a script or handler wrote.

- **live-authoring D31. A handler answers with the DOM's three flags (Mark,
  2026-12-08):** asked what a handler returns, given that
  `genet_events::InvokeResult` keeps `canceled`, `stop_propagation` and
  `stop_immediate` apart and that under D22 a handler on a button inside a
  clickable card cannot stop the card's listener without canceling
  activation, Mark chose “The three DOM flags”, and then, shown D22, “Three
  flags, amends D22”. Outcome: *refines* D22. A handler's verdict is those
  three flags. D22's removal of the delegate case stands, and handing an
  action on is still D15's raise. Capture and bubble is the one dispatch
  model; a handler inherited from an enclosing scope is a listener on an
  ancestor.
  Links: area Authoring · amends live-authoring D22 · draws on live-authoring D14 · summary A handler answers cancel, stop and stop-immediate.

- **live-authoring D32. A binding is an attribute on its element (Mark,
  2026-12-08):** asked where a non-JavaScript binding is written, given that
  `<script>` is ruled out, the source must open without authoring tools, and
  the plan named no syntax, Mark chose “Attribute on the element”. Outcome:
  *new*. A binding is an attribute naming an action and an entry in a
  module the owner admits (illustratively `data-on-click="clear"`). It
  travels when the element is cloned or moved and is inert in other
  browsers. Djot carries it as a block or inline attribute. **Edit binding**
  opens that attribute. Reconcile treats a changed binding attribute as a
  listener change and adds, removes or retargets its registration in
  `genet_events::Registry`. The attribute's spelling and the module
  reference are open.
  Links: area Authoring · draws on live-authoring D3 · draws on live-authoring D7 · summary A binding is an attribute on its element; reconcile keeps the listener registry in step.

- **live-authoring D33. Batches before the default (Mark, 2026-12-08):**
  asked when the host applies the batches handlers return, given that
  JavaScript's writes land during the walk and before the default, Mark
  chose “Batches, then default”. Outcome: *refines* D15. A turn walks
  capture, target and bubble, honouring each handler's flags as it returns.
  It then applies the collected batches in invocation order, each D15 raise
  a synchronous sub-turn whose gated commands apply only if it was not
  canceled. Last, it runs the activation default if the outer event was not
  canceled. Legacy pre-activation, such as a checkbox's toggle, still
  happens before the walk and is restored on cancel.
  Links: area Authoring · amends live-authoring D15 · summary Collected batches apply in invocation order before the activation default.

D34 to D45 answer the eleven open questions and one fork found while
researching them. Mark asked for a Fable subagent's recommendations, their
citations were checked in the code, and each question was put to him with
its evidence (2026-12-08). D38 to D40 and D42 are Graphshell's to carry,
D41 Inker's and D43 the WebAssembly pages plan's.

- **live-authoring D34. Inline `style` takes A2's ranges over the value
  (Mark, 2026-12-08):** asked how inline `style` gets source pieces, given
  that `Specificity::INLINE` outranks every author rule but `!important` and
  one splitter, `parse_declaration_syntax`, serves sheets and inline alike,
  Mark chose “A2's ranges over the value”. Outcome: *new*. A2's range pass
  returns ranges relative to its input; the sheet caller adds the rule's
  base, the inline caller the base of B1's attribute-value piece. B2's
  character-reference map covers attribute values. Inline declarations use
  the CSS piece roles with `file` set to the HTML file. A3's occurrence is
  `Sheet { sheet_id, occurrence } | Inline { node, occurrence }`. Under D30
  the `style` attribute is one field.
  Links: area Authoring · draws on live-authoring D1 · draws on live-authoring D30 · summary Inline style declarations get pieces from A2's ranges offset by B1's attribute-value piece.

- **live-authoring D35. Implied elements refuse, and `WriteTag` is explicit
  (Mark, 2026-12-08):** asked what an edit on an element with no start-tag
  piece does, given that about 55% of WPT `.html` files have no `<body`
  text, Mark chose “Refuse, explicit WriteTag”. Outcome: *new*. B1 gives
  each parsed element an origin, `Token` or `Implied { reason }`, and an
  `implied_end`, the start of the token that closed it. An attribute or
  structural edit on an implied element is refused with reason
  `implied-element`. A separate `WriteTag` intention inserts the start tag,
  and the end tag where needed, as a visible part of the patch. An insertion
  after an implicitly closed element writes its end tag at `implied_end`
  first. Text edits inside are unaffected.
  Links: area Authoring · draws on live-authoring D1 · summary An implied element refuses edits until an explicit WriteTag writes it.

- **live-authoring D36. Bindings are `data-on-<action>` (Mark,
  2026-12-08):** asked how D32's attribute is spelled, given that Djot
  attribute keys allow only letters, digits, `:`, `_` and `-` and HTML
  lowercases attribute names, Mark chose “data-on-<action>”. Outcome:
  *refines* D32. `data-on-<action>="[module#]entry"` binds for target and
  bubble, `data-oncapture-<action>` for capture, one binding per attribute.
  Action names are lowercase ASCII letters, digits and `-`, raised actions
  included. With no module, the nearest ancestor-or-self
  `data-handlers="<module>"` supplies it, and that element is the binding's
  authored scope. A module is a logical name the owner's admission table maps
  to an artifact, a contract and grants; the source names no file or
  language. An unresolved name leaves the binding listed, inert, with a
  diagnostic. Bindings register under `Owner::AUTHORED`, `Owner(2)`.
  Links: area Authoring · amends live-authoring D32 · summary A binding is data-on-<action>="[module#]entry" under Owner(2).

- **live-authoring D37. The binding map lives in `genet-events` (Mark,
  2026-12-08):** asked where the engine-neutral binding map goes, given that
  B5 waited on B4 for it, Mark chose “genet-events, with B5”. Outcome: *new*.
  `genet-events/bindings.rs` holds `BindingKey`, `BindingSlot { target,
  owner, token, event_type, capture, generation }` and `Bindings` with bind,
  retarget, unbind and `lookup(owner, token)`. A token is never reused within
  a mount and a generation only rises. B5 lands it; B4 extends it to
  `Owner::SCRIPT`. B5 no longer waits on B4.
  Links: area Authoring · draws on live-authoring D19 · draws on live-authoring D36 · summary The engine-neutral binding map is a genet-events module landed by B5.

- **live-authoring D38. `document-core` widens in place, at
  `mere:script@0.2.0` (Mark, 2026-12-08):** asked how the handler world
  widens, given that WIT value types are not recursive and `view-node`
  carries no attributes, Mark chose “Widen in place, @0.2.0”. Outcome:
  *applies* D10. `event` gains `target: option<node-id>` and `binding:
  option<string>`, and its payload is `list<u8>`. `mutation` grows to
  `HostMutationOp`'s eight cases with a `new-node` variant. `handle-event`
  returns a verdict of D31's three flags, the expected revision and a list of
  commands. `command` is `mutate(mutation)` or `raise { action, payload,
  gated: u32 }`, where `gated` counts the following commands that apply
  only if the raise was not canceled. `view-node` gains attributes. Fresh
  state per call and no `net` are host and grant policy. Graphshell's to
  carry.
  Links: area Authoring · draws on live-authoring D10 · draws on live-authoring D15 · draws on live-authoring D31 · summary document-core widens in place at mere:script 0.2.0, with a flat gated raise.

- **live-authoring D39. A frame handler emits actions as a command (Mark,
  2026-12-08):** asked how a frame handler reaches the application, Mark
  chose “An emit command”. Outcome: *new*. `command` gains
  `emit(action-envelope)`, reusing `app-core`'s envelope, with no `actions`
  import. The host applies it at the turn boundary through the
  application's `ActionSink` with ring classification; a refusal goes to the
  trace. A handler without an application grant that returns `emit` has its
  batch refused as an unoffered command. Graphshell's to carry.
  Links: area Authoring · draws on live-authoring D7 · draws on live-authoring D38 · summary A frame handler reaches the application through an emit command.

- **live-authoring D40. Cambium runs frame handlers through its foreign
  invoker (Mark, 2026-12-08):** asked how Cambium routes input to a frame
  handler, given that its `Routing::invoke` already hands non-Cambium
  listeners to a `foreign` invoker in the same walk, Mark chose “Foreign
  invoker”. Outcome: *new*. The component that parses the frame registers
  bindings under `Owner::AUTHORED` in Cambium's registry through D37's map,
  driven by B3 when a binding attribute changes. Its invoker, installed with
  `set_foreign_invoker`, runs the handler and returns the flags. After the
  walk the frame host applies batches in invocation order: mutations to the
  frame's `ScriptedDom`, emits to `ActionSink`. Cambium passes the event
  payload to the foreign invoker. Graphshell's to carry.
  Links: area Authoring · draws on live-authoring D16 · draws on live-authoring D37 · draws on live-authoring D39 · summary Frame handlers are Owner(2) listeners run by Cambium's foreign invoker.

- **live-authoring D41. Djot lowers straight into `LayoutDomMut` (Mark,
  2026-12-08):** asked which lowering carries `illume`'s ranges into a
  Genet DOM, Mark chose “Direct to LayoutDomMut”. Outcome: *new*. A
  `nematic` module (`knot/djot/dom.rs`, feature `dom`) lowers jotdown's
  offset events into any `LayoutDomMut` and returns each node's pieces
  (`DjotBlock`, `DjotInline`, `DjotAttr`, `DjotPrefix`). Elements follow
  jotdown's own HTML rendering. Djot attributes pass through verbatim, so
  `data-key`, `data-on-*` and `style` arrive as DOM attributes. It
  implements Genet's adapter trait so B3 diffs two lowered trees unchanged.
  `illume` gains per-pair attribute ranges. Inker's to carry.
  Links: area Authoring · draws on live-authoring D6 · draws on live-authoring D36 · summary Djot lowers to a DOM in nematic, carrying illume's ranges.

- **live-authoring D42. Frames get a library crate beside Tabard (Mark,
  2026-12-08):** asked where a frame library lives, given that Tabard stores
  CSS as JSON strings D1's splices cannot address, Mark chose “New crate
  beside Tabard”. Outcome: *new*. A crate under `host/crates/system/`, named
  in a naming round, owns a directory of frame folders. Each holds a
  `frame.toml` (id, name, built-in or user source, entry HTML, sheets,
  declared regions, handler module names) and raw `.html` and `.css` files.
  Interchange is the folder. A frame reads theme values only as `--tabard-*`
  custom properties. The store issues file keys and revisions on Tabard's
  snapshot-compare-and-lock pattern. Graphshell's appearance plan carries
  it.
  Links: area Authoring · draws on live-authoring D12 · summary A frame library is a crate of frame folders beside Tabard.

- **live-authoring D43. One Wasm runtime moves to the WebAssembly pages plan
  (Mark, 2026-12-08):** asked what becomes of the question, given D9 and no
  backend seam in `genet-wasm`, Mark chose “Move it to the Wasm plan”.
  Outcome: *applies* D9. Closed here. The WebAssembly pages plan carries it
  with the recommendation recorded: no swap; if exceptions, GC or threads
  are wanted, `genet-wasm` gains a backend seam with Wasmtime as a second
  backend for native hosts, and wasmi stays for a browser-hosted build.
  Links: area Authoring · draws on live-authoring D9 · summary The one-runtime question belongs to the WebAssembly pages plan.

- **live-authoring D44. CommonMark carries no bindings (Mark,
  2026-12-08):** asked whether strict CommonMark or GFM gets separate
  binding metadata, Mark chose “No; close it”. Outcome: *applies* D31 and
  D32. Bindings exist where the source has attributes: HTML and Djot. A
  CommonMark or GFM file is edited as text and blocks and carries none.
  Links: area Authoring · draws on live-authoring D31 · draws on live-authoring D32 · summary CommonMark and GFM files carry no bindings.

- **live-authoring D45. `genet-events` splits dispatch from activation
  (Mark, 2026-12-08):** asked how B5 applies batches before the default,
  given that `genet_events::dispatch` calls `invoker.activate` itself right
  after the walk, Mark chose “Split dispatch”. Outcome: *refines* D33.
  `genet-events` gains a call that returns after the walk with its outcome.
  The caller applies the collected batches, then runs activation. The
  existing `dispatch` stays as a wrapper, so current callers are unchanged.
  Cambium can use the same call.
  Links: area Authoring · amends live-authoring D33 · summary Dispatch returns after the walk so the caller applies batches before activation.

- **live-authoring D46. Vendor html5ever in Genet (Mark, 2026-12-12):**
  after checking the latest release and the local Taffy precedent, Mark ruled:
  “Vendor html5ever as a Genet path library under support/patches, recording its upstream revision. No separate publication.”
  Outcome: *refines*. The cached html5ever 0.40.1 release records upstream
  `d7232d746d3112f08926d169591576bd12fe2fdf`, with crates.io checksum
  `456a1a377e608e555d22ddab27ac0114bc7a7b4199078108e34c2aeae6c9b130`.
  Retain the upstream dual license and crates.io `markup5ever`.
  Links: area Authoring · amends live-authoring D5 · amends live-authoring D17 · summary Vendor html5ever in Genet and record the upstream release revision.

- **live-authoring D47. Qualify painted perspective with the guides (Mark,
  2026-12-12):** “Include Netrender and fix the painted perspective and guide
  coordinates together.” Outcome: *refines* D20. The [Genet transforms
  plan](2026-09-12_css_3d_transforms_and_first_frame_plan.md#deliberate-exclusions)
  intentionally stopped at an affine approximation. Genet's flat boundary
  also dropped the homogeneous row before Netrender saw it. This lane extends
  both owners. Paint and authoring
  queries share the same homogeneous plane math through `paint_list_api`.
  Links: area Authoring · amends live-authoring D20 · summary Painted perspective and authoring guides must agree across Genet and Netrender.

- **live-authoring D48. Project the element surface (Mark, 2026-12-13):**
  “1, but also, i don't mind change if 2 happens to be meaningfully better”.
  Outcome: *refines* D47. Use one projected surface for text, images and
  shapes across Classic, sparse GPU and sparse CPU. The GPU paths reuse
  the rendering device. The CPU path remains device-free. Provider changes
  remain possible if they offer a material advantage. See
  `netrender/netrender-notes/2026-12-13_perspective_plan.md` for the tradeoff.
  Links: area Authoring · amends live-authoring D47 · summary Project the element surface consistently across the three backends.

## Contracts

The names below describe responsibilities, not crate names or a frozen API.

| Record | Required information and ownership |
| --- | --- |
| Authored object | Owner-supplied document/object key, authored scope, and location in a specific source revision. A location may describe a block, markup/token range, style declaration, or component definition. A range is revision-scoped; an object key is not. |
| Live mapping | Mount generation and Genet `NodeId` mapped to an authored key plus instance key where needed. Generated output maps to a producer and source block/template with an optional stable item key. The authoring surface never guesses a source address from a selector, visible label, or DOM child index. Ambiguous or external output can be inspected without offering a misleading write. |
| Binding | Owner-issued binding key, authored scope (the `data-handlers` element, D36), action kind, registration site (the `data-on-<action>` attribute), handler definition, required host capabilities and the contract it runs on (D7). The installed callback maps back to that binding for its mount and handler generation. |
| State | Source is markup, styles, scripts, definitions, and authored defaults; durable values are typed, schema-versioned data with an explicit owner; live state includes the execution heap, derived output, focus, selection and layout. Writes say which store they address. Retention across a patch is distinct from persistence across a reopen. |
| Edit | File patches or tree operations against an expected revision, with updated mappings, diagnostics, and one undo unit. Saved-value changes are separately journaled by their owner. Undo covers the authored change; external effects already performed by a handler keep their own history. |

### From a selected object to the handler definition

Resolve the live selection through its mount, node and instance key to the
authored object. For the selected action, show the applicable bindings. For an
observed dispatch, record which bindings actually ran, in order, including
cancellation, stopped propagation, a raised nested action (D15) and the host
default. Link nested
dispatches to the invocation that started them. A binding listed for inspection
is not evidence that its callback ran.

At installation the adapter associates the mount, callback owner, token and
handler generation with the authored binding and resolved entry point. If the
same callable is registered twice, the listener registration identifies which
binding fired. Capture that identity during invocation so later edits cannot
change the meaning of a recorded trace.

Each binding has two owner-resolved addresses. **Edit binding** opens the
registration or authored action slot. **Edit handler** opens the definition
of the callable that was installed. Each address includes its owner, artifact
and revision, plus a file span or a stable tree object and field. The two
addresses can coincide for inline code, or point to different artifacts for
an imported function. A shared definition identifies its affected bindings
and instances. Re-resolve against the current revision before editing.
Generated callbacks can lead back to an identified factory or template,
labelled as such. A host default, compiled export without a source map, or
ambiguous origin remains inspectable with the reason editing is unavailable.

In the draft editor, selecting **Clear draft** opens the button's markup.
For its click, **Edit binding** opens the registration on the button and
**Edit handler** opens `clear`. If `clear` raises `beforeclear` and the
document listener cancels it, that nested event points to `protect` and its
own registration. A handler bound on an enclosing element opens the
definition in that scope. The live registry's
[owner and callback token](../components/genet-events/registry.rs#L35)
identify the invocation; the binding map supplies its editable origin, the
binding attribute on the element (D32).

### Save for a structured owner (D2)

Apply edits to the owner's versioned object-and-block tree using stable keys
and fields. Save submits a snapshot of that working tree with the expected
durable revision. Reopen from the acknowledged tree; HTML or Djot exports
are derived views. A revision conflict or failed write leaves the edits dirty.
An acknowledgement for an older snapshot leaves later edits pending. App data
with a separate owner follows that owner's save protocol.

### Source-preserving writeback (D1)

Keep raw file bytes in the source owner's working buffers. Each file has an
owner-issued key, a current working revision and the last acknowledged durable
revision. Each source address carries the file key, the working revision, an
authored object key, and the exact lexical pieces that supply the editable
property. A piece describes its grammatical role and an original-byte range.
Decoded text, DOM UTF-16 offsets, visual selections, and byte ranges are
different coordinates, joined by an explicit mapping. Do not let a decoder's
replacement character become a silent edit to malformed source.

The shapes below are illustrative, not compile-ready.

```rust
struct SourceFileKey(u64);   // issued by the owner, stable across revisions
struct SourceRevision(u64);  // one file's working revision
struct AuthoredKey(Box<str>); // owner-supplied, outlives every revision

enum PieceRole {
    HtmlTagName, HtmlAttrName, HtmlAttrValue { quote: Quote }, HtmlText,
    HtmlCharRef, HtmlComment, HtmlRawText,
    CssPrelude, CssDeclName, CssDeclValue, CssPriority,
    ScriptBody, DjotBlock, DjotInline, DjotAttr,
    DjotPrefix, // a container prefix inside a block's lines
}
/// A run of original bytes, before decoding, with its grammatical role.
struct Piece { file: SourceFileKey, bytes: Range<usize>, role: PieceRole }

struct SourceAddress { revision: SourceRevision, object: AuthoredKey, pieces: Vec<Piece> }

struct Splice { bytes: Range<usize>, expect: Box<[u8]>, replace: Box<[u8]> }
struct Patch { file: SourceFileKey, base: SourceRevision, splices: Vec<Splice> }
```

Invariants an adapter and the splice code are tested against:

- Pieces of one file are sorted and disjoint, and pieces plus the gaps between
  them cover `0..len` exactly.
- Decoding a piece's bytes by its role gives the value the tokenizer produced
  for it. Where the tree stores something else (a dropped duplicate
  attribute, a stripped leading newline, merged foster-parented text, an
  adjusted foreign name), the piece says so and names the reason.
- A patch's splices are sorted, disjoint and inside the file, each `expect`
  equals the bytes at its range in `base`, and the result is the original
  slices between splices with each `replace` in place.
- A patch whose every `replace` equals its `expect` writes nothing.
- A piece outside every splice keeps its identity in the next revision, with
  its range shifted by the length changes before it.
- After the first token whose extents differ between the live parse and the
  script-free parse, pieces carry no range and name the reason (D18). Their
  objects are edited through source only. Nothing rejoins later.
- An object with no `data-key`, `data-tabkey` or `id` is identified by its
  piece within a session and by position after reopen (D21). The owner may
  write a `data-key` on request; that setting is off by default.

Carry provenance from the parser through lowering, rather than matching the
finished trees. A source token may feed several live instances, and a live
node may have distinct markup, style, and behavior owners. Associate ranges
with the parser operation that actually consumed them; parser recovery may
create or relocate nodes without introducing a new writable origin. HTML
ranges come from vendored html5ever (D5, D17, D46): each token's start and end in
the primary stream and each attribute's name and value ranges, in decoded
text. A5's map takes them to file bytes.

The inspector issues a typed intention such as set text, set attribute,
replace declaration value, replace handler body, insert or move a block. An
adapter resolves it to one or more byte splices against the working revision.
Each splice carries a range, expected old bytes, and replacement bytes; ranges
must be in bounds, aligned to the encoding and grammar, and nonoverlapping.
Coalesce or order insertions at the same location before validation. Preview
the actual diff, including any necessary delimiter or indentation changes.
Assemble the candidate by copying original slices unchanged between the
splices. A no-op produces zero writes. An explicit source-editor operation may
replace a larger selected region; the visual editor does not silently escalate
its scope to a whole block, rule, or file when a narrower edit fails.

- **HTML:** carry authored token provenance through tree building. For an
  existing attribute, replace its value in the context of its original quoting
  and escaping, or visibly widen the patch if quoting has to change. A parser-
  inserted element is not a source token, and one rendered text run can draw
  from several pieces or entities. A move must resolve to authored siblings
  or an explicitly selected source container, not just adjacent layout boxes.
  An element the tree builder implied refuses attribute and structural edits
  until an explicit `WriteTag` writes its tag (D35).
- **Djot/Markdown:** patch the native text, attribute, list marker, directive,
  or block boundaries in the declared dialect. A shared link definition is a
  different edit from changing one link use. Preserve nesting, continuation
  prefixes, and fence spelling; if a replacement would close its fence, show
  both delimiter changes or refuse the inline operation. Generated output
  offers the original block, template, or authorized data value as its target.
  Djot reaches a live DOM through `nematic`'s lowering (D41). A CommonMark
  or GFM file has no attributes and so carries no bindings (D44).
- **CSS:** point at the winning or explicitly selected authored declaration,
  including file or inline host, rule, nesting, and duplicate occurrence.
  Editing a shared rule shows that scope; making a local override is a
  different operation. A computed value from inheritance, a shorthand, or
  `var()` is not a writable declaration. Offer its real sources or an
  explicit override. Keep untouched comments, escapes, and priority tokens.
  An inline `style` declaration has the same pieces as a sheet's, inside its
  attribute value (D34).
- **Scripts:** direct source edits and handler-body replacements go to the
  authored script file or embedded region, with mapping from the host script
  context. Recompile for preview; never derive source from a callable or its
  bytecode. An embedded HTML script replacement must not end its host raw-text
  region early. Source may be edited as text even where its adapter cannot
  identify a safe semantic subrange.

Reparse the candidate with the real format parser and check that the intended
property changed on the intended object. Report effects beyond that scope,
such as a shared rule change or reparenting after a structural edit. The source
diff is the write boundary even when many projected nodes change. Mark a
successful preview as applied but unsaved. Keep invalid source drafts visible
with diagnostics and the last good preview; do not label them applied.

Save freezes a working revision, checks the owner's expected durable revision,
and commits that snapshot through the owner. A conflict reports the changed
source and retains local edits; reapplying an edit must resolve its authored
target and regenerate its patch against the newly observed version.
For local files, stage replacement bytes on the same volume and use the
owner's durable replacement protocol with conflict detection and recovery.
An atomic rename is not a compare-and-swap against arbitrary external writers;
state exactly what the receiving owner can guarantee, and do not claim that
watcher notifications serialize external saves. Acknowledge files by revision:
edits made while a save is in flight stay dirty, unchanged files are untouched,
and a failed file stays dirty even if another owner acknowledged its own file.
Undo after a save creates a new working revision and needs a new save.

### Prepare and apply

Derive a candidate source revision and mapping, compile changed handlers, check
imports and state compatibility, and prepare the live patch. Initialization
that runs code during preparation has a staging context, without live writes
or external effects. Keep the last good mount usable if any part fails. Apply
at a document turn boundary: publish the mapping, live tree changes, and handler
table as one revision, then retire replaced handlers. A revision mismatch refuses
or returns a conflict to the source owner; it must not bind the edit to a newly
reparsed node at the old offset. Undo, redo, and source-file updates use the same
path as visual edits. Save commits the authored files or tree through the
document owner. Durable values are committed through their own owners. Each
owner acknowledges the revision it committed. A refused or failed write stays
dirty; the UI does not imply atomicity across independent owners.

Per-instance values stay with their instance. Reordering instances must not
exchange them, which is why reconcile moves a node and does not rebuild it. A
schema change to an owner's durable values must migrate them, reset them
under the owner's policy, or refuse the candidate. Focus and selection
survive when still valid; removal or incompatibility takes the host's normal
focus fallback. A rebind changes what later dispatches call (D19). A timer or
promise the old handler already scheduled runs its old closure and is not
marked. A rebound listener slot remembers every function
it has been bound to, held weakly (D26): `removeEventListener` with any of
them removes the listener, and `addEventListener` with any of them is a
duplicate. An unrelated source edit does not invalidate pending work on
unchanged bindings.

### Source changes against a tree scripts have changed (D3, D13)

The sections above assume the live tree is what the parser built. Once a
script has run, it is not: nodes have been added, moved and removed, and a
reparse of the candidate source cannot be compared with the live tree
directly. The plan needs one stated mechanism for this, because visual edits,
typed source edits, undo, an external file change and a conflict rebase all
arrive at it.

Keep the script-free parse of the current working revision beside
the live tree, each parsed node holding its pieces and the live `NodeId` it
produced. To apply a candidate revision:

1. Parse the candidate with scripts off into a scratch arena.
2. Diff the two parses. Match by authored key, then by piece identity carried
   across the splices, then by position among same-named siblings. The output
   is a list of tree operations over parsed nodes.
3. Translate each operation through the parsed-to-live map into
   live-tree operations. A mark, set by any mutation that is neither the
   parser's nor reconcile's, tells what a script or handler has changed
   since. A removal or move marks the node, and an operation on it is
   reported as not applied, with that reason. An attribute or text write
   marks that field only: reconcile skips it, reports the skip, and applies
   the node's other fields (D30). A changed binding attribute also adds,
   removes or retargets its listener (D32). The source change stands either
   way. The operations are applied through `LayoutDomMut` (D13),
   which can move a node and returns the ids of the nodes it makes.
4. A typed intention is the same path with the diff predicted in advance. The
   predicted operations must equal the diff of the reparse, or the edit is
   refused.

Undo is a reconcile to the previous source revision. Cost: a second tree
per source-backed document. A changed script body is never re-run by this
path. Replacing behavior has three sizes, and the plan's retention language
should name which one it means each time:

| Size | What is replaced | What survives |
| --- | --- | --- |
| Markup or style patch | Nodes, attributes, declarations | Everything the DOM and the script heap hold |
| Listener rebind | The callable behind one `(Owner, token)` | The heap, other listeners, pending work on unchanged bindings |
| Script re-evaluation | A whole script or module | Nothing the old evaluation held. Declared state for page JavaScript is outside this plan (D28) |

This plan builds the first two sizes. An authored handler keeps nothing
between calls (D11), so the third concerns page JavaScript only.

### Dispatch and host access

Use normal `DocumentSession` input and hit targets. Authoring selection consumes
author-mode input before application actions. In run mode an action is
dispatched through `genet-events` with capture and bubble, on the script-free
session (D14) and on the scripted one (D23), so a handler bound on an
enclosing element receives it on the way. The path is resolved for that turn.
A handler gets an opaque target and a typed payload and answers with cancel,
stop and stop-immediate (D31); passing an action to another scope is a raised
action (D15). The batches it returns apply after the walk, in invocation
order, before the activation default (D33).
Browser pre-activation, cancellation/restoration, text-edit and submission
ordering stay observable through the browser adapter. Do not suspend a
cancelable action while waiting for an asynchronous answer; later work enters
as a separate turn. Avoid holding document storage borrows while invoking
guest code.

Move checked access to text and form data, mutations, geometry, native focus,
and document wakeups behind the shared document host. Keep JS object identity,
realm rules, Promise jobs and script-element classification in the web adapter.
Any Lil, Python or Component Model adapter binds to host operations rather than
pretending to implement the JavaScript surface. Keep precise DOM text across the
boundary; a guest with a narrower text type must use an explicit projection or
refuse an unsupported conversion. The [audit repair](archive_docs/2026-12-07/2026-12-03_engineering_audit_repairs_plan.md)
is the regression baseline for text and name identity.

Admit executable bindings through the document owner, not a new meaning for an
ordinary web `<script>` tag. A selected-object console sees the same bounded
context as an authored handler. It has editable access only under authoring
authority. A component links only approved imports and gets only the handles
the owner grants. A runtime budget controls scheduling; it is not evidence of
process confinement. The native main document's containment remains a separate
assurance boundary from the audited worker process.

### Script contracts

Three contracts already exist in the stack. They differ in what the guest
holds while it runs, and that is what decides which languages fit.

| Contract | Exists as | Guest holds | Guest returns | Writes happen |
| --- | --- | --- | --- | --- |
| Evaluate | Inker's `BlockEvaluator`; `script-didge`'s `LuaEvaluator` | Source text and an operation budget | Output to render | Never |
| Command | `script-didge`'s command lane over `hest::batch`; Graphshell's `document-core` world, hosted on Wasmtime by `document-host` | The offered command set and a context | A batch of `(id, argument bytes)`, or of id-targeted mutations at an expected revision | After return, by the host, which rechecks authority |
| Embed | `script_engine_api::ScriptEngine`: Bole, Vano, and Didgeridoo's engine backend | Live reflectors, synchronous host calls, realms, promises | Anything | During the call, by the guest |

Embed is the web's contract and JavaScript needs it. It is also why handler
replacement, staging and retention are hard: the guest holds live objects
and a heap between calls. Command has none of those problems, and D4's two
engines both reach it with code that exists.

For authored handlers outside JavaScript (D7, D10; shapes illustrative).
By D10 the contract's home is the `mere:script` world, so these Rust shapes
describe what the widened `document-core` carries and Genet defines none of
them. The `Binding` record carries a `contract` field, so an owner-granted
Embed handler can be added later without changing records:

```rust
struct HandlerCall<'a> {
    binding: BindingKey,        // owner-issued, from the Binding record
    action: &'a str,            // "click", "beforeclear"
    target: TargetHandle,       // opaque, valid for this call only
    payload: &'a [u8],          // host-owned schema, as hest's argument bytes
    read: &'a dyn DocumentRead, // text, attribute, form value, geometry of granted handles
}
struct Verdict { cancel: bool, stop: bool, stop_immediate: bool } // InvokeResult's flags (D31)
enum Command {
    Mutate(HostMutation),
    // `gated` counts the commands after it that apply only if not canceled;
    // WIT value types are not recursive, so the list stays flat (D38).
    Raise { action: Box<str>, payload: Box<[u8]>, gated: u32 },
    Emit(ActionEnvelope), // an application action, through ActionSink (D39)
}
struct HandlerReturn { verdict: Verdict, expected: Revision, commands: Vec<Command> }
```

- The call is synchronous and budgeted and cannot suspend, which is the
  rule under Dispatch and host access. Later work is a new call.
- Reads are synchronous host operations on handles the owner granted. Every
  write is a command applied by the host at the turn boundary, so each one
  is in the trace and in the undo unit without the guest's help.
- Preparation "without live writes or external effects" becomes: run the
  handler and do not apply its batch.
- A verdict is the three flags `genet-events` reports (D31) and has no
  delegate case (D22). Handing an action to another scope is a `Raise`.
- No command changes style (D24). A handler toggles a class or sets the
  `style` attribute through `Mutate`.
- A handler returns no source patch (D25). Its batch is live state, marked
  per field as a script change (D30).
- A handler with a fresh state per call has no heap to retain. Rebinding it
  is replacing a compiled chunk or module, and the third row of the
  replacement table does not arise for it.
- Nested dispatch (D15): `clear` returns a batch holding a command that
  raises `beforeclear`, followed by the commands that wipe the draft, which
  apply only if `beforeclear` was not canceled. The host runs the nested
  dispatch while applying, as a child of that batch in the trace. The
  handler is called once and cannot re-enter dispatch. A trace is the same
  as the JavaScript version's when its events, their order, targets and
  verdicts match; where the nested span hangs differs. Batches apply in
  invocation order, before the outer default (D33).

How each engine reaches it:

| Engine | Path | New code |
| --- | --- | --- |
| Didgeridoo | `script-didge`'s command lane, run host side as Graphshell's `command-packs` does today, held to the widened world's shapes (D10): read functions, a returned verdict and document mutations | Small; the sandbox, limits, grant checks and fresh state per call exist |
| Wasm | A `document-core` component on Wasmtime through Graphshell's `document-host` (D9), with the world widened by what D7 adds. | The world's additions and their host half; an instance per call or a reset between calls (D11) |
| Lil | An interpreter with `eval`, a few host functions and a list return | A new interpreter, with no DOM surface to build |
| Python | The same three needs | A new engine dependency, with its licence and one-version review |
| JavaScript | Embed for web content. An authored JavaScript handler may also be called through Command | None for Embed |

A language that can evaluate, call a few host functions and return a list
fits Command. Only a language that must hold live objects needs Embed.

Against `document-core` as it stands, D7's handler call adds five things: a
target node and a binding key on the event, a verdict on the return,
attribute mutations, a `contract` field on the binding, and fresh state per
call as a host policy (D11). D15 adds a sixth: the command that raises an
action and gates what follows. `document-core` adds one thing to the sketch
above: `HandlerReturn` should carry the revision its batch expects. They
widen `document-core` in place at `mere:script@0.2.0` (D38), with `emit`
for frames (D39). Graphshell carries the change.

Genet's part under D10 is three seams and no handler types:

- **Dispatch.** A host registers a callback for a binding key. `genet-events`,
  wired into the script-free session (D14), calls it synchronously during
  dispatch with the action name, the target as a `HostTarget::Node` id and
  the payload bytes, and takes back cancel, stop and stop-immediate (D31).
  The callback cannot re-enter dispatch; a nested action is a gated command
  the host raises while applying the batch (D15). Batches collected in the
  walk apply after it, in invocation order, before the activation default
  (D33): `genet-events` gains a call that returns after the walk, the caller
  applies batches and then runs activation, and `dispatch` stays as a
  wrapper (D45). `Invocation` carries no payload, so the invoker holds the
  turn's payload. Bindings are kept in `genet-events`' binding map under
  `Owner(2)` (D36, D37). The scripted session's existing `foreign`
  invoker is the same seam for a page with JavaScript (D23, lane B12).
- **Trace.** A4's record of each invocation, which is what makes a
  Didgeridoo run and a Wasm run comparable with the JavaScript one.
- **Reads and writes.** A7's reads on their own trait (D20), and
  `apply_host_mutations` for the batch the host applies at the turn
  boundary: on the script-free session today, on the scripted one after B12.

The world's mutation list is behind what Genet already applies. `mutation`
has four cases and a new node is a `{kind, text}` block. `HostMutationOp`
has eight: it adds `SetAttribute`, `RemoveAttribute`, `RemoveLastChild` and
`AppendNode`, and `HostNewNode` makes an element with a tag and class, a
text node or a comment. Catching the world up to that is the first
widening; a handler that cannot set an attribute cannot toggle a class or
set `hidden`.

A batch of mutations changes the running tree and is gone on reload. A
durable edit is a `Patch` against a source file at a base revision, which
reaches the tree by reconcile. A handler returns only the first (D25); the
second comes from the editor through the owner.

### Frames as documents (D12, D16)

An authored application frame is a source file: HTML for structure, CSS for
layout, custom elements for the regions an application fills. It is edited
while the application runs, by the same path as any other document here.

| Part | Supplied by | State today |
| --- | --- | --- |
| Frame source and its edits | This plan: splices (D1), reconcile (D3) | Lanes A1 to B3 |
| Regions the application fills | Slots in declarative shadow roots (`shadowrootmode`), which the parser builds with no JavaScript | Exists; the component model plan's P2 is the JavaScript upgrade path and is not needed |
| Content inside a region | Cambium, which lowers Meristem view structure into Genet's DOM and custom-leaf seams (`cambium/design_docs/cambium_docs/technical_architecture/2026-09-03_cambium_architecture.md`) | Cambium drives a `ScriptedDom` directly; the frame file is parsed into that tree (D16), which is new |
| Theme | Tabard seeds and modes as custom properties (`--tabard-font-*` today) | Tabard holds no layouts; frames live in a library crate beside it (D42) |
| Behaviour | Authored handlers on the Command contract (D7, D10, D11), run by Cambium's foreign invoker (D40) | Application actions are an `emit` command (D39) |

Invariants:

- Region content is the application's, not the frame's. It has no pieces in
  the frame's source, so reconcile treats it as it treats script-made nodes:
  never matched, never removed, and carried when its region moves.
- A frame holds no application state (D11). Replacing a frame's source or a
  handler loses nothing the application did not put in the document.
- A frame handler reaches the application through actions, the envelope
  `app-core` already emits, returned as an `emit` command (D39), and never
  through Cambium's own types.

What Cambium must host, each a dependency in Graphshell and not a Genet
lane: parsing a frame file into the `ScriptedDom` it drives (D16), under an
owner that issues file keys and revisions; mounting Meristem view output
into named regions; calling reconcile's core on that tree when the file
changes; routing input to a frame handler and its actions back to the
application; and exposing the frame to authoring reads.

## Feature targets and done-conditions

### Byte tools on the local source owner (2026-12-30)

Applies D1, D2 and graphshell:common-authoring D2/D6 in
`graphshell/design_docs/graphshell_docs/implementation_strategy/2026-12-29_common_authoring_plan.md`.
Expose Ortet's local owner to other hosts without depending on the display stack.
Capture grant windows against that working instance. Lower only window-relative
splices, recovering expected bytes from the private preimage. Refuse stale
bases, access outside the grant, opened-again files and overlapping edits.
Verify a compiled byte tool through the Graphshell adapter. Report the working
revision separately from the existing durable save acknowledgement.

### Source mapping and live editing

- Exercise Save and reopen through both owners. For files, check the intended
  splices and untouched bytes. For a structured tree, check stable object keys
  and changed fields after reopening, including a save racing a later edit.
  These hold for keyed objects. An unkeyed element is identified by its
  piece within a session and by position after reopen (D21).
- Inspect the protected and unprotected draft actions. In both cases the click
  resolves to `clear`; only the protected case records cancellation by `protect`.
  Verify separate registration and definition targets, an inherited definition,
  and a replaced handler whose old trace cannot open an unrelated definition.

- From rendered HTML and block-produced output, the inspector resolves the exact
  authoring owner and displays the relevant source, style origin, and behavior.
  A generated item either resolves to its source/instance or is read-only with
  an explanation. Hidden or unrendered authored objects remain discoverable in
  the source/object view.
- Visual source edits and source-text edits apply to the same running session.
  Editing a shared definition updates its mounted instances without exchanging
  per-instance values; source save/reopen and undo/redo preserve identities and
  unrelated source. Concurrent source edits conflict instead of being overwritten.
- Verify byte equality outside confirmed splices for real Djot, HTML, CSS and
  script files, including comments, quote choices, entities, mixed line
  endings, BOMs and legacy encodings. Reopen with the normal parser and verify
  the intended semantic change. Check a repeated save produces no write,
  stale-byte/target mismatch, unsupported encoding, overlapping edits,
  an unmappable generated node, and an edit arriving during an in-flight save.
  For any qualified Markdown dialect, check nested blocks, shared reference
  definitions and embedded regions without changing dialect on save.

### Runtime-neutral interactive document host

- A native authoring session handles pointer, keyboard, accessibility activation,
  focus, IME/text edits, forms, links, and layout through normal host entry points
  in a build that does not activate Bole or Vano. A keyboard or accessibility
  action has the same authored destination as its pointer counterpart.
- Bole and Vano retain existing event, form, text/selection, DOM identity and
  `WebAssembly` behavior. Compare matched existing WPT expectations on both;
  native authored-action tests separately assert lookup, raised actions,
  stopped propagation and default ordering. Include canceled checkbox restoration, refused `beforeinput`, and
  removed-target controls.

### Live replacement, execution, and custody

- Apply valid handler and style edits without a remount, recover from invalid
  source, and trace where a handler came from in the live inspector or console.
  Test active text composition, an unchanged sibling's pending timer, a replaced
  handler's delayed completion (which runs its old closure, D19), duplicate
  instance keys, incompatible saved
  data, and closing then reopening the same source.
- An interpreted adapter and a contract-driven guest can consume the same
  document actions without changing the authored object model. For a Component
  Model adapter, check refused imports, stale resources, trap and cancellation,
  and explicit state compatibility. A render-only document and a derived-only
  block cannot acquire write authority through either path. Genet qualification
  is separate from a receiving editor's product integration.

## Lanes

Each lane is sized for one subagent with a mechanical done-condition. The
model column is the cheapest tier expected to finish it; lanes marked opus
carry design judgment and are not for a cheaper agent. Lanes that share a
crate run one after another. At most three run at once, each in
`Code/worktrees/genet-<lane>` with target `C:\t\cargo-targets\genet-<lane>`,
and nothing reaches `main` before its gates pass in that checkout.

Every brief carries: D1 and D2 quoted from the archived plan; its done-condition from the table;
the current source and licence policy from `LICENSES.md`, with no downloads;
the 600-line ceiling and the rule that excepted files do not grow; `cargo
check` before tests, no `--locked`, at most three cargo builds; no new
design docs; a screenshot through Ortet when the change is visible; and stop
and return at any choice with more than one defensible answer.

| Lane | Model | Touches | Needs | Done when |
| --- | --- | --- | --- | --- |
| A1 Splice code (D6) | haiku | new crate in `components/shared` | none | The `Patch` invariants above hold under property tests, including BOM, mixed line endings, multi-byte boundaries, same-offset insertions and stale `expect`; a no-op patch reports zero writes. No Genet dependency. |
| A2 CSS source ranges | sonnet | `livery`: new module beside `stylesheet.rs`, `css_comments.rs` | none | Every rule and declaration records original-byte ranges for prelude, name, value and priority, mapped through the comment edits. Over the 588 WPT `.css` files and Livery's fixtures the ranges are sorted, disjoint and in bounds, and each value slice reparses to the stored declaration. Livery's suite keeps its count with zero new failures. The comment map covers `/**/` replacements and comments inside a value. A shorthand keeps one authored range for the declarations it expands to, and custom properties are covered. The range pass sits in `parse_declaration_syntax` and returns ranges relative to its input, so the sheet caller and the inline `style` caller each add their own base (D34); a test covers an inline value with a comment and a character reference. |
| A3 Cascade explanation | sonnet | `livery/src/cascade.rs` callers, `genet-livery` query module | A2 | `MatchedDeclaration` carries a declaration occurrence, `Sheet { sheet_id, occurrence }` or `Inline { node, occurrence }` (D34). A query returns, for a node and property, the ordered candidates, the winner and each loser's reason. Tests cover origin, specificity, order, `!important`, inheritance, a shorthand and `var()`. Computed values unchanged. Layers wait on `@layer` parsing, which no rule parser has. A shorthand's candidates point at its one authored occurrence. |
| A4 Dispatch trace | sonnet | `genet-events`: new module | none | A wrapping `Invoker` records order, `(Owner, token)`, phase, target, cancel and stop for each listener, links a nested dispatch to the invocation that started it, and records the activation default. Tests cover capture and bubble order, `once`, removal during dispatch, cancel and a nested cancel. Existing dispatch tests unchanged. |
| A5 Encoding byte map | sonnet | `genet-scripted-dom`: new module beside `html_encoding.rs` | none | Decoding also yields a decoded-offset to original-byte map. UTF-8 without errors is the identity map. A malformed sequence maps to its original bytes and is marked not editable. Replacement text encodes back in the document's encoding or the edit is refused. Covered for UTF-8 with BOM, UTF-16 LE and BE, windows-1252 and Shift_JIS. |
| A6 Stylesheet replace | sonnet | `genet-scripted`, `genet-documents`: new modules; one capability method | A2 | A host replaces one author sheet's text by sheet key on a live session. Focus, form values, scroll and timers survive. A draft with a structural error (an unclosed block, string or comment, or a declaration newly broken at the edit site) leaves the last good sheet applied and returns diagnostics; recorded unknown or unimplemented properties do not count. A `<style>` text change from B3 and an external sheet edit go through one `StyleSet::replace_author_sheets` path keyed by sheet id and owner node. Shown on both scripted engines and the script-free Livery session. |
| A7 Authoring reads (D20) | sonnet | `document-session-api`: new module with the trait and one accessor; lane impls | none | A separate trait, returned by one `DocumentSession` method or nothing, gives the node under a point as a `HostTarget::Node` id, a node's margin, border, padding and content quads after transforms, and the DOM text position under a point. Quads, caret and text position go through the flat tree (slot, shadow root, host), nested scroll and the full 4x4 transform with perspective division, and match paint. The text position is in DOM text, through a display-to-DOM map in `genet-livery` covering white-space collapse, soft hyphens and `text-transform`. The functions underneath take a `ScriptedDom` and are callable with no session. `DocumentSession` gains no other method. |
| A8 File owner for Ortet | haiku | `ports/ortet`: new module | none | A local-file owner issues file keys and revisions, stages on the same volume, refuses a save whose expected revision is stale, acknowledges per file, and writes nothing for an unchanged file. Tests cover a stale revision, a failed write beside a successful one and an edit made during a save. |
| A9 Mutation cost at authoring sizes | haiku | none (measurement) | none | Ortet `--mutate --timing-json` at 500, 2,000 and 10,000 elements for one attribute, one text and one child mutation, on the Livery session, the only one that takes host mutations today. One Findings line with the work per mutating frame at each size. |
| A10 Engine writes on a scripted page (D13) | opus | `genet-scripted`: new module | none | A write the engine makes for reconcile on a page with JavaScript queues mutation-observer records, runs custom-element reactions, re-evaluates a changed `<style>`, and leaves dirty form-control state alone when a default attribute changes. One test for each on Bole and on Vano. |
| B1 HTML token ranges (D5, D17, D18) | sonnet | vendored html5ever 0.40.1 path library under `support/patches/html5ever` (D46); `genet-scripted-dom`: new module | A5 | Every start tag, end tag, attribute name, attribute value, text run, character reference, comment and raw-text body the tokenizer consumes from the primary byte stream has a `Piece`. `document.write` input and parser-inserted elements have none. Each parsed element records its origin, `Token` or `Implied { reason }`, and an `implied_end`, the start of the token that closed it (D35). Offsets hold across `reclaim_input` and interleaved `document.write`: each queued chunk carries its primary-stream base, or none. The vendored library keeps crates.io `markup5ever`. Over the 73,135 WPT `.html` files pieces tile each file and decode to the tokenizer's values; a piece whose tree value differs carries the reason. After the first token whose extents differ between the live and script-free parses, pieces carry no range and name the reason; a test writes an unclosed tag through `document.write`. The WPT parsing directories show zero `pass -> anything else`. |
| B2 HTML text map | sonnet | `genet-scripted-dom`: new module | A5, B1 | A DOM text byte offset maps to a source byte and back across character references and newline normalization, in text and in attribute values (D34). One rendered run built from several pieces resolves each caret position to one piece. With A7's display-to-DOM map, a shaped position under indented, collapsed or transformed text reaches the right source byte. |
| B3 Reconcile (D3, D13) | opus | `genet-scripted-dom`: new modules for the core over `LayoutDomMut`; one capability method in `document-session-api`; session wiring | A1, B1; A10 for a scripted page | The four steps under "Source changes against a tree scripts have changed", applied through `LayoutDomMut` with the script-change mark per node for moves and removals and per field for attributes and text (D30). A changed `data-on-*`, `data-oncapture-*` or `data-handlers` attribute binds, retargets or unbinds through D37's map (D32, D36). An attribute or structural edit on an implied element is refused with reason `implied-element`, and a `WriteTag` intention writes the tag visibly; an insertion after an implicitly closed element writes its end tag first (D35). Shadow roots and template contents reconcile in place as extra child lists. A `<script>` reconcile inserts or changes enters the runtime's `already_started` set. A before-remove hook lets a host park a region before its enclosing element goes. The core takes a `ScriptedDom` and needs no session, so Cambium can call it. Tests cover a script-removed node, a script-moved node, a reordered keyed list that keeps per-instance form values through a move, a handler-written class kept beside an inspector class edit, a region parked through a removal and its undo, and a typed intention whose prediction disagrees with the reparse. |
| B4 Listener rebind and binding map (D19, D26) | opus | `script-runtime-api/events.rs` and the listener bootstrap in `lib.rs`, `genet-events` | A4, B5's binding map (D37) | `genet-events`' binding map covers `Owner::SCRIPT` listeners per mount and handler generation. Rebinding swaps the callable in place on Bole and Vano. The next dispatch calls the new function, and A4's trace records the generation of each call. A timer the old function scheduled runs its old closure. After a rebind, `removeEventListener` with the old or the new function removes the listener and `addEventListener` with either is a duplicate; a function that has been collected leaves no entry. An old trace cannot open the new definition. |
| B5 Event dispatch on the Livery session (D10, D14) | opus | `genet-documents`: new module beside `engines/livery.rs`; `genet-events` | A4 | The script-free session dispatches click, input, `beforeinput`, change and submit through `genet-events` with capture and bubble. `genet-events/bindings.rs` holds the binding map (D37): bind, retarget, unbind and lookup, a token never reused within a mount, a generation that only rises. Bindings register under `Owner::AUTHORED`, `Owner(2)`, from `data-on-<action>` attributes (D36). A host registers a callback for a binding key and gets the action name, target node id and payload, held by the invoker for the turn since `Invocation` has none, and returns cancel, stop and stop-immediate (D31). `genet-events` gains a call that returns after the walk; the session applies batches in invocation order, then runs activation, and `dispatch` stays a wrapper with its tests unchanged (D33, D45). A stop on a button keeps an ancestor's listener from running without canceling activation. A canceled checkbox click restores, and a canceled `beforeinput` leaves the text. A callback that re-enters dispatch is refused. A4's trace records each call. Existing Livery interaction tests keep their results. No handler types are defined in Genet. |
| B6 Widened handler world (D10) | set by Graphshell | `graphshell/host/crates/script/wit/world.wit` and `document-host`, under Graphshell's own plan | none | Outside this repository. `document-core` widens in place at `mere:script@0.2.0` (D38). The event carries a target node, a binding key and a byte payload. The return carries a verdict of cancel, stop and stop-immediate (D31), the expected revision and commands: `mutate` over every `HostMutationOp` case with `HostNewNode`'s three node kinds, `raise { action, payload, gated }` (D15), and `emit(action-envelope)` (D39). `view-node` carries attributes. It has no style command (D24). |
| B7 Didgeridoo handlers (D4, D10, D11) | set by Graphshell and Inker | `command-packs`, `script-didge` | B5, B6 | Outside this repository. The draft-editor case runs with `clear` and `protect` in Lua on a Livery session in a host above Genet. The trace has the same events, order, targets and verdicts as the JavaScript version's from A4 (D15). A handler that exceeds fuel, string or heap limits returns no batch. |
| B8 Wasm handlers (D9, D11, D15) | set by Graphshell | `document-host` | B5, B6 | Outside this repository. The same case as a `document-core` component on Wasmtime, with an instance per call or a reset between calls. Same trace. A trap, an unoffered command and a stale handle each return no batch. |
| B9 Guides in Ortet | sonnet | `ports/ortet` | A7 | Ortet paints the selected node's box model and the caret from A7's reads in the document's frame. Screenshot under a CSS transform. |
| B10 Djot adapter (D6) | set by Inker | `inker/crates/nematic` (`illume`, `nematic`), under Inker's own plan | A1 | Outside this repository. Named here as a dependency: a `nematic` module (`knot/djot/dom.rs`, feature `dom`) lowers jotdown's offset events into a `LayoutDomMut`, with elements as jotdown's HTML rendering makes them and Djot attributes passed through verbatim, and implements Genet's adapter trait (D41). `illume` gains per-pair attribute ranges. Djot pieces from `illume`'s ranges satisfy the piece invariants, container prefixes are pieces of their own, a multi-line splice writes continuation prefixes from the enclosing containers, and the splice crate is taken from Genet. |
| B11 Frame hosting (D12, D16) | set by Graphshell | Cambium, under Graphshell's own plan | B3's core, B5, B6 | Outside this repository. Cambium parses a frame file into the `ScriptedDom` it drives under an owner that issues file keys and revisions, the frame library crate beside Tabard (D42), and mounts Meristem view output into named regions. The frame owner registers bindings under `Owner(2)` through D37's map; a foreign invoker installed with `set_foreign_invoker` runs each handler and returns its flags; after the walk the frame host applies batches in order, mutations to the frame and emits to `ActionSink`; Cambium passes the event payload through (D40). A frame's CSS is replaced while the application runs and its regions keep their content. `OwnedLayout` takes its sheets from the document (`ResolvedDocumentResources::discover`, `StyleSet::cambium_resources`), so a frame's `<style>` and shadow-scoped sheets apply. A region survives removal of its enclosing element through B3's before-remove hook. |
| B12 Authored handlers beside page JavaScript (D23) | opus | `genet-documents`: new module beside `engines/scripted.rs`; `ScriptInvoker`'s `foreign` invoker in `script-runtime-api/events.rs` | A10, B5 | The scripted session applies a host mutation batch through A10's write path, so observers, custom-element reactions, style and form state behave as A10's tests require. A host callback registered for a binding key is called through `foreign` in the same capture and bubble walk as the page's listeners. A handler's cancel is visible to page JavaScript as `defaultPrevented`, and a re-entrant call is refused. A4's trace records each call. Tests on Bole and on Vano. |

## Open design questions

None in the original Genet scope. D34 to D45 closed the previously listed
eleven and one fork found while researching them (2026-12-08). Graphshell
carries D38, D39, D40 and D42, and Inker D41, under their own plans; the
WebAssembly pages plan carries D43. A lane brief still stops and returns at
any choice with more than one defensible answer.

## Findings

- 2026-12-30. Ortet's local owner has separate working and durable revisions.
  File keys and revision numbers can repeat in another owner. Its working
  allocation distinguishes those cases even when all the bytes match.

- **B1, current WPT source census** (2026-12-13). All 69,460 tracked HTML
  fixtures tile the file in 21,179,831 pieces. The fixed tokenizer has zero
  bounds or overlap failures and zero unmapped fields; the broken control
  had 83,558 unmapped fields across 5,466 files. An independent value audit
  over 9,594,457 tokenizer callbacks found zero mismatches for checked raw
  or normalized characters, names, literal attribute portions, comments and
  reference delimiters. It did not independently decode entities. These
  checks are separate from comparing browser testharness outcomes.
- **B1, direct stock parser comparison** (2026-12-13). Over the encoded
  inputs in all 63 `html5lib` fixtures, the stock and tracked parsers emitted
  identical trees for 1,560 documents in three input modes (primary input,
  one written chunk, scalar writes) and 192 context/namespace fragments:
  4,872 trees, zero divergences. The comparison includes node kinds,
  namespaces, names, attributes, text, children, template and shadow branches,
  and quirks mode. The paired broken control exposed one changed result.
  This bypasses the JS harness and does not count its timeouts as passes.
- **B1, matched Bole parsing tests** (2026-12-13). Stock `9d7c70970d3` and the
  authoring candidate ran the same 219 WPT variants with six workers and a
  30-second case limit. Both had 17 whole-test passes; the initial runs
  reported 189 stock and 188 candidate errors, mostly worker deadlines.
  Six variants had passing assertions on one side and a worker deadline
  on the other. With one worker and a 120-second case limit, both builds
  passed all six and all 59 named assertions. No stock pass was lost after
  replay. The shared errors still have no pass evidence.
- **B1, previously passing assertions** (2026-12-13). A separate in-process
  Bole comparison covered the 45 parsing files with earlier passing results.
  Only `html5lib_innerHTML_tests_innerHTML_1.html` lost passes under the
  four-second drive deadline. With the same 120-second drive deadline on
  each side it passed all 81 assertions on both. Including that replay,
  both retained the same 39 whole-file passes and 2,932 named passes.
  Four files had failures and two exceeded the deadline on both builds.
- **B3, source-backed sessions** (2026-12-13). The owner supplies a file key
  and revision alongside the spawn body. The session resolves its own
  parser-to-live identities, accepts only that mount and the current
  revision, and applies `Patch` plus transported opening-tag identities.
  Rejected predictions never reach the live tree. A before-remove hook can
  park a region by its live handle; the core typed entry stays usable on
  `ScriptedDom`. The owner, rather than the engine, handles file persistence.
- **B4, listener lifetime** (2026-12-13). The alias table in
  `components/script-runtime-api/event_target.js` uses weak keys. In
  `tests/authoring_rebind.rs` the two callback globals are cleared after a
  rebind. Following a real Promise job and forced collection on Bole and
  Vano, a weak reference loses the old function but still returns the
  replacement. That replacement can remove the live registration.
- **A9, headed Ortet mutation cost** (2026-12-13). Median work per frame,
  attribute / text / child: 500 elements **0.459 / 0.510 / 0.598 s**, 2,000
  **3.677 / 2.566 / 2.557 s**, 10,000 **40.727 / 34.810 / 33.679 s**. Each of
  the nine runs applied one write on all 20 measured frames. In the
  instrument used for the captures the child stream missed an initial
  removal in warmup; the stream now starts with the paired append. These
  are unoptimized headed Grid fixtures, not release throughput. Timing JSON
  is under `Code/testing/genet/authoring-20261212/`.
- **Paint and authoring coordinates share projective space** (2026-12-13).
  The headed Ortet fixture uses `perspective(160px) translateZ(42px) rotateY(45deg)`
  on a box with an image and text. A 480 × 360 capture at 1.5× display scale
  shows the margin, border, padding, content and DOM-text caret guides. At
  device pixel (161, 273) the box fill is RGB (213, 88, 71) both with and without
  the guides; the old affine six-cell control gives paper RGB (245, 243, 236).
  See `Code/testing/genet/authoring-20261212/ortet-projective-authoring.png`
  and `ortet-affine-negative.png`. The projective renderer is Netrender
  `47aacf552`. This establishes geometry, not a comparative speed claim.

Facts the lanes stand on. Each was read in the tree on the date given, in
the archived plan's passes, and every Genet citation was re-read for this cut
on 2026-12-07 at `19968816590`. The Graphshell and Inker lines were read at
Graphshell `185c00cf` and not re-read. How each fact was found, and the
corrections along the way, are in the archived plan. Lines dated 2026-12-08
come from a second review Mark pasted, each claim re-read at `1ab65677f92`
(Genet) and in the Graphshell and Inker checkouts that day. All held. The
review had two details wrong: its example DOM text is 21 bytes, not 23, and
a host-side `already_started` set already exists.

### Sessions and writes

- **Host mutations work on the script-free session only** (2026-12-06).
  `apply_host_mutations` is implemented by `LiveryDocumentSession`
  ([livery.rs](../components/genet-documents/src/engines/livery.rs#L2433)).
  The scripted session takes the trait default, `SessionError::Unsupported`
  ([session_engine.rs](../components/shared/document-session-api/src/session_engine.rs#L1206)).
  A host write on a scripted page bypasses the `[CEReactions]` wrappers, so
  A10 must queue mutation-observer records, run custom-element reactions,
  re-evaluate a changed `<style>`, and tell a default-attribute edit from
  dirty form state.
- **`HostMutationOp` has eight cases and cannot move a node** (2026-12-06):
  `SetAttribute`, `RemoveAttribute`, `AppendChild`, `RemoveLastChild`,
  `SetText`, `Remove`, `AppendNode` and `InsertBefore`. Every insertion
  mints a node, `HostNewNode::Element` is a tag, a class and text, and
  `HostMutationReport` returns three counts and no new ids.
  `ScriptedDom::move_before` exists
  ([lib.rs](../components/genet-scripted-dom/lib.rs#L2325)) and records one
  `DomMutation::Moved`.
- **Nothing records which nodes a script changed** (2026-12-06).
  [`capture.rs`](../components/genet-scripted/capture.rs#L5) is a file
  writer gated on `GENET_DOM_CAPTURE_DIR`. `ScriptedDom`'s in-memory
  mutation list is drained at the end of each painted frame
  ([livery.rs](../components/genet-scripted/livery.rs#L905)), the parser's
  insertions go through the same stream, and
  `DomMutation::CharacterDataChanged` carries no old text. B3 adds its own
  mark per arena node.
- **A host mutation rebuilds the document's geometry** (2026-12-05). The
  [3D transforms plan](2026-09-12_css_3d_transforms_and_first_frame_plan.md)
  measured 6.01 s of work per mutating frame at 50,000 elements. No number
  exists at authoring sizes, which is lane A9.
- **`DocumentSession` has 55 methods and hands out no sub-capability**
  ([session_engine.rs](../components/shared/document-session-api/src/session_engine.rs#L955),
  counted 2026-12-06).
- **Livery's text position is in display text, not DOM text** (2026-12-08;
  corrects the 2026-12-05 line "half of the mapping exists").
  [`text_position_at_point`](../components/genet-livery/src/layout/query.rs#L766)
  and [`caret_rect`](../components/genet-livery/src/layout/query.rs#L755)
  use offsets into `text_values`, the string Livery shaped
  ([text.rs](../components/genet-livery/src/text.rs#L4151); cluster ranges
  at L2888). `append_inline_text` (L6870) collapses white space, and
  `transform_text` (L6909) drops soft hyphens and applies `text-transform`,
  which can change byte length (`ß` to `SS`). Only password fields keep an
  offset map (`PasswordOffsets`, L1185). For `<p>\n    Hello\n    world\n</p>`
  the DOM text is 21 bytes and the shaped text 12. Both a display-to-DOM leg
  and a DOM-to-source leg are missing. `client_rects(node)` backs script
  geometry ([livery.rs](../components/genet-scripted/livery.rs#L2418)), and
  `DocumentSession::inspect` returns a
  [`ContentReport`](../components/genet-render/src/inspect.rs#L5).
- **Authoring geometry ignores transforms, shadow trees and 3D**
  (2026-12-08). `caret_rect` and `text_position_at_point` pass an identity
  closure over raw fragments. `element_geometry` walks `dom.parent`
  ([placement.rs](../components/genet-livery/src/placement.rs#L127)), which
  ends at a shadow root and takes a slotted child straight to its host.
  `LayoutDom` has `flat_children`, `assigned_slot` and `shadow_host`
  ([lib.rs](../components/shared/layout-dom/lib.rs#L254)) and no flat
  parent. `spec_matrix`
  ([placement.rs](../components/genet-livery/src/placement.rs#L299)) keeps
  the 2D affine part of the 4x4 and drops perspective.
- **A `<style>` edit has no path into the Livery session's style set**
  (2026-12-08). `apply_dom_mutations`
  ([document.rs](../components/genet-livery/src/document.rs#L392)) restyles
  against the existing `StyleSet`, and `replace_resource_bytes` refuses a
  changed stylesheet graph
  ([livery.rs](../components/genet-documents/src/engines/livery.rs#L1597)).
  `StyleSet::replace_author_sheets`
  ([style.rs](../components/genet-livery/src/style.rs#L407)) is the entry A6
  and B3 can share, keyed by `AuthorStylesheet`'s `sheet_id` and
  `owner_node`.
- **Removing a region's enclosing element destroys its content**
  (2026-12-08). `ScriptedDom`'s remove frees the subtree, which is why
  Cambium parks retained mounts in a hidden node
  (`cambium/crates/cambium/cambium/src/retained_mount.rs` L33). The
  frames invariant "carried when its region moves" does not cover the region
  itself being removed.

### HTML source

- **html5ever 0.40.1 comes from crates.io and reports a line number only**
  (2026-12-05, 2026-12-06). `TokenSink::process_token(token, line_number)`
  is all a sink receives. Only `genet-scripted-dom` and `genet-static-dom`
  name the crate in Genet. Upstream pull request 745 would add one start
  offset per token; it was stalled under a changes-requested review when
  read on 2026-12-05.
- **html5ever never sees file bytes** (2026-12-06). `decode_html_document`
  ([html_encoding.rs](../components/genet-scripted-dom/html_encoding.rs#L56))
  strips the BOM and decodes to an owned `String` before `push_source`
  ([parser.rs](../components/genet-scripted-dom/parser.rs#L617)) feeds the
  tokenizer, and `split_after_tags` cuts that string further when custom
  elements are active. Token offsets are in decoded UTF-8, so B1 needs A5.
- **A token's bytes do not always decode to what the tree stores**
  (2026-12-06). The tree builder drops a duplicate attribute, strips the
  first newline of `pre`, `textarea` and `listing`, merges foster-parented
  text across a table row into one node (`append_parser_text`,
  [parser.rs](../components/genet-scripted-dom/parser.rs#L393)), adjusts
  foreign attribute names, and merges attributes from a stray `html` or
  `body` tag. Preprocessing folds carriage returns into line feeds and the
  tokenizer turns NUL into U+FFFD. One DOM text node can hold pieces that
  are not adjacent in the file.
- **The token-extent join can be lost partway through a file**
  (2026-12-06). A script that writes an unclosed tag or `<!--` through
  `document.write`, or defines an element with `disabledFeatures:
  ['shadow']`, leaves the live parser in a different state from the
  script-free parse for the rest of the primary stream. D18 rules what
  follows.
- **The tree sink receives no ranges** (2026-12-05).
  [`ScriptedTreeSink::create_element`](../components/genet-scripted-dom/parser.rs#L298)
  gets parsed names and attributes, without token ranges or quote spelling.
- **Token offsets must survive `reclaim_input`** (2026-12-08). With custom
  elements defined, the driver feeds a tag at a time, and `reclaim_input`
  ([parser.rs](../components/genet-scripted-dom/parser.rs#L732)) takes
  unread chunks back out of html5ever's queue, interleaved with
  `document.write` chunks. A count of bytes popped, upstream pull request
  745's approach, drifts there. `layout-dom-api` re-exports `markup5ever`'s
  names ([lib.rs](../components/shared/layout-dom/lib.rs#L23)) and
  `xml5ever` uses crates.io `markup5ever`, so the vendored library must keep the registry copy.
- **Reconcile on a scripted page must not start scripts** (2026-12-08).
  `parser_created_scripts` covers the parse only
  ([parser.rs](../components/genet-scripted-dom/parser.rs#L92)). The runtime
  keeps an `already_started` set in `host.markup`
  ([markup_insertion.rs](../components/script-runtime-api/dom/markup_insertion.rs#L109),
  L345).
- **Shadow roots are attached once** (2026-12-08). A second root is refused
  where one exists ([parser.rs](../components/genet-scripted-dom/parser.rs#L533)),
  so reconcile must work inside an existing root and a template's existing
  contents rather than rebuild them.
- **Implicit elements and omitted end tags have nothing to splice**
  (2026-12-08). `<html>`, `<head>`, `<body>` and `<tbody>` made by the tree
  builder have no pieces, and `<p>a<p>b` has no end-tag pieces.
- **Authored keys come from three attributes** (2026-12-06). Taproot's
  `authored_key` reads `data-key`, `data-tabkey` or `id`
  ([lookup.rs](../components/taproot/lookup.rs#L120)).

### CSS source

- **Livery records no source positions** (2026-12-05).
  [`parse_rule_list`](../components/livery/src/stylesheet.rs#L1555) walks a
  byte cursor over the comment-stripped copy and drops the offsets.
  [`StyleRule`](../components/livery/src/stylesheet.rs#L746) keeps
  `selector_text` and `declaration_text`.
  [`MatchedDeclaration`](../components/livery/src/cascade.rs#L1509) carries
  origin, layer, specificity, `source_order` and `source_url`, with no sheet
  key or declaration occurrence.
- **The comment map is not deletions only** (2026-12-06).
  [`css_comments`](../components/livery/src/css_comments.rs#L13) builds a
  list of edits, and a removed comment is sometimes replaced by `/**/`
  ([L24](../components/livery/src/css_comments.rs#L24)). A comment can sit
  inside a value.
- **A stored declaration has no one-to-one authored occurrence**
  (2026-12-06). A shorthand expands at parse into several declarations and
  custom properties are kept in a separate list
  ([cascade.rs](../components/livery/src/cascade.rs#L1389)). Inline `style`
  never reaches `Stylesheet`. No rule parser reads `@layer`: every rule is
  `CascadeLayer::Unlayered`
  ([stylesheet.rs](../components/livery/src/stylesheet.rs#L1660)).
- **Inline `style` outranks every author rule but `!important`, and no lane
  maps it** (2026-12-08). It carries `Specificity::INLINE`
  ([cascade.rs](../components/livery/src/cascade.rs#L1504)).
- **CSS parsing never fails as a whole** (2026-12-08). Unknown and
  known-unimplemented properties are recorded as `DeclarationErrorKind`
  ([cascade.rs](../components/livery/src/cascade.rs#L1421)) on sheets that
  are otherwise fine, so "invalid sheet" cannot mean "has diagnostics".

### Events and listeners

- **Dispatch is engine-neutral already** (2026-12-05).
  [`genet-events`](../components/genet-events/dispatch.rs#L58) walks the DOM
  event path through an `Invoker`, and its registry identifies a listener by
  [owner and token](../components/genet-events/registry.rs#L35). The
  [event dispatch plan](2026-10-17_native_event_dispatch_plan.md#7-phase-0-1-and-2-results)
  records the split.
- **Rust never holds a JavaScript listener** (2026-12-06). Listener
  functions live in realm-private WeakMaps keyed by wrapper and id
  ([lib.rs](../components/script-runtime-api/lib.rs#L3351)), and the `__ev`
  hooks are deleted from the global at bootstrap. `genet-events` holds
  `(Owner::SCRIPT, token)`. Nothing carries a listener generation, and
  nothing ties a timer or a promise reaction to the listener that scheduled
  it. Rebinding needs a new native-to-script hook.
- **No session has both halves a handler needs** (2026-12-06).
  `genet-documents` does not depend on `genet-events`, and
  `LiveryDocumentSession` handles clicks and forms itself
  ([livery.rs](../components/genet-documents/src/engines/livery.rs#L1354)):
  it applies host mutations and cannot dispatch. The scripted session
  dispatches and cannot apply them. Its `ScriptInvoker` carries
  `foreign: Option<Rc<RefCell<Box<dyn Invoker>>>>`
  ([events.rs](../components/script-runtime-api/events.rs#L240)), called for
  listeners that are not `Owner::SCRIPT` in the same capture and bubble
  walk, with a re-entrant call skipped by `try_borrow_mut`.
- **`dispatch` runs activation itself, and an invocation has no payload**
  (2026-12-08). `genet_events::dispatch` calls `invoker.activate` right
  after the walk ([dispatch.rs](../components/genet-events/dispatch.rs#L160)),
  and `Invocation` (L37) carries listener, dispatch id, targets, phase and
  passive, with no payload. D45 splits the walk from activation. Cambium's
  layer carries no payload either and its walk sets `activation_event:
  false` (`cambium/crates/cambium/cambium/src/events.rs` L237,
  `runner.rs` L245).
- **Only two listener owners exist** (2026-12-08): `Owner::SCRIPT`,
  `Owner(0)` ([registry.rs](../components/genet-events/registry.rs#L30)),
  and Cambium's `CAMBIUM_OWNER`, `Owner(1)`. D36 takes `Owner(2)`.
- **A listener reports three separate flags** (2026-12-08).
  `InvokeResult` ([dispatch.rs](../components/genet-events/dispatch.rs#L51))
  carries `stop_propagation`, `stop_immediate` and `canceled`. D31 keeps
  them apart for authored handlers.
- **Native form operations exist** (2026-12-05):
  [form edit](../components/genet-scripted-dom/forms_editing.rs#L103) and
  [implicit submission](../components/genet-scripted-dom/forms_submission.rs#L169).

### Engines

- **Three engines sit behind `script_engine_api`** (2026-12-05,
  2026-12-06): Bole, Vano and Didgeridoo, whose
  [backend](../components/script-engine-piccolo/lib.rs#L5) is the package
  `genet-didge`. The fork (`Code/crates/didgeridoo`, remote
  `merely-made/didgeridoo`) publishes packages `didgeridoo` and
  `didgeridoo-util` 0.3.3 since `862a3fe` (2026-12-08, D29), taken by git
  in Genet, Inker, Knot and Isocosm. Lua's `_VERSION` still reads
  `piccolo`, and the fork's golden-script test compares against it.
  Neither Lil nor Python has an engine in the tree.
- **wasmi is built with core-Wasm features only**
  ([`genet-wasm`](../components/genet-wasm/Cargo.toml#L11), 2026-12-05), and
  `graphshell:guest-runtime D13` closes it for guests.

### Graphshell and Inker

- **The Command contract for documents exists as a world** (2026-12-06).
  `graphshell/host/crates/script/wit/world.wit` (package
  `mere:script@0.1.0`, 723 lines) defines `document-core` (L242). The guest
  imports `log`, `caps`, `net` and `document-host.inspect(query)`, and
  exports `activate`, `handle-event(event) -> result<apply-batch,
  turn-error>` and `deactivate`. `apply-batch` (L107) is an expected
  revision and a list of mutations, applied atomically. `mutation` (L98) has
  four cases: `set-text`, `remove`, `insert-before` and `append-child` of a
  `{kind, text}` block. `event` (L78) is two strings. There is no verdict.
  `graphshell/crates/graphshell-endpoint/wit/world.wit` is a byte-identical
  copy.
- **A host for it runs on Genet's DOM** (2026-12-06).
  `graphshell/host/crates/script/document-host` owns a Wasmtime 51 engine
  and one store per script, with a memory cap, an epoch deadline and a
  per-turn fetch budget. `src/dom_view.rs` applies mutations through
  `LayoutDomMut`, checking `is_live` first. `src/page.rs` maps a reparsed
  copy to the page by a parallel walk (`PageLink`, L61) and refuses a turn
  when the page's mutation count moved by anything but the mod's own
  replays, which is the case D3 must handle.
- **Cambium drives a `ScriptedDom` and dispatches through `genet-events`**
  (2026-12-06). `cambium-rootstock` depends on `genet-scripted-dom`,
  `genet-livery`, `sprigging` and `meristem`, and not on `genet-documents`.
  Its listeners live in a `genet_events::Registry` under `CAMBIUM_OWNER`
  (`cambium/crates/cambium/cambium/src/events.rs`). Slots project
  through declarative shadow roots, which the parser builds with no
  JavaScript ([parser.rs](../components/genet-scripted-dom/parser.rs#L511)).
- **Cambium reads no `<style>` element** (2026-12-08). `OwnedLayout` builds
  `StyleSet::cambium(sheets)`
  (`cambium-rootstock/src/owned_layout/construction.rs` L40), so every sheet
  has `owner_node: None`. Cambium's own mount probe says so and uses
  `ResolvedDocumentResources::discover` with `StyleSet::cambium_resources`
  instead (`mount_probe_tests.rs` L15).
- **Tabard holds no layout** (2026-12-06).
  `cambium/crates/system/tabard` turns Tinct seeds into DTCG tokens
  and a Livery stylesheet, with a theme library store and portable JSON.
- **Inker has the Djot ranges and no DOM lowering** (2026-12-05,
  2026-12-06). `inker/crates/nematic/illume` builds range-carrying Djot
  blocks and trees from Jotdown's offset events. `nematic` lowers Djot
  (`src/knot/djot.rs`, jotdown 0.10) to Inker blocks laid out on
  `document-canvas`, not to a Genet DOM. Knot splices exact Djot slices in
  `knot-editor/crates/knot-sync/src/knot/djot_merge.rs`. Inker already
  depends on `layout-dom-api` and `genet-scripted-dom`.
- **Djot container prefixes sit inside a paragraph's bytes** (2026-12-08).
  In `> * hello\n>   world` the prefix `>   ` lies inside the paragraph.
  `illume`'s `Div` and `TreeNode` are nested containers (`blocks.rs` L17,
  `tree.rs` L56), and `container_tree` drops inline spans, table rows and
  cells and description-list parts. Nested ranges are a tree over pieces
  and do not break the tiling invariant by themselves; a container prefix
  needs a role of its own, and a multi-line splice must write continuation
  prefixes from the enclosing containers.
- **WIT cannot nest a command list** (2026-12-08). `world.wit` notes that
  value types are not recursive (L53) and `view-node` holds `kind` and
  `text` only (L55), so the earlier `Raise { then: Vec<Command> }` sketch
  had no WIT form; D38 uses a flat `gated` count.
- **Djot attribute keys are narrow** (2026-12-08). jotdown 0.10 accepts
  letters, digits, `:`, `_` and `-` in a key (`attr.rs` L866), which is why
  D36's names use `-` only. `nematic` drops raw HTML from Markdown
  (`markdown.rs` L143), so Markdown has no authored HTML region to bind.
- **Didgeridoo has a command lane** (2026-12-05). Inker's `script-didge`
  (`crates/script/didge/src/command.rs`) runs a script that calls
  `command(id, bytes)` against a set the host offered and returns a
  `hest::batch::Batch`, in a fresh Lua state under fuel, string and heap
  limits.
- **Wasmtime 51's `Config` has switches for threads, GC and exceptions**
  (2026-12-06). Whether Pulley supports each was not checked.

### Line ceiling

Nine files a lane would touch are over the 600-line ceiling (measured
2026-12-07): `genet-scripted/livery.rs` 3,717, `genet-scripted/document.rs`
4,862, `session_engine.rs` 1,816, `stylesheet.rs` 1,934, `cascade.rs` 1,894,
`parser.rs` 1,012, `html_encoding.rs` 883,
`genet-documents/src/engines/livery.rs` 3,180 and `scripted.rs` 866. New
code goes in new modules; a lane does not grow an excepted file.

## Progress

- 2026-12-30. Moved Ortet’s local file authority into
  [genet-source-owner](../components/shared/source-owner/src/lib.rs), still
  exported as `ortet::local_source`. The [byte grant](../components/shared/source-owner/src/grant.rs)
  checks exact working identity and recovers absolute offsets and preimages
  before committing through the same edit operation. Common proposal binding
  belongs to Graphshell so neither the file owner nor source-splice loads Wasmtime.

- 2026-12-13: The Genet host APIs, parser and style ranges, staged file
  writes, cascade queries, dispatch tracing, listener updates, live source
  edits and projected guides landed on main. For an embedding example see
  [the live session tests](../components/genet-documents/tests/live_authoring.rs);
  for the guide controls see [Ortet](../ports/ortet/README.md#--authoring-guide).
  Scripted editing ran on Bole and Vano. The stylesheet checks cover edits
  to admitted sheets; loading newly introduced external sheets was not
  independently verified. B6–B8 and B10–B11 remain with Graphshell and Inker.
- 2026-12-12: A1 passed its six tests, including 2,048 generated patch cases,
  and landed on main. The A4, A5 and A8 runtime-independent gates passed in
  the lane checkout; their commit hooks were not complete in that pass.
  D46 changes B1's source custody to a vendored path library. D47 extends
  A7/B9 to the actual painted perspective path in Netrender.

- 2026-12-07: cut from the 2026-12-05 plan under `DOC_POLICY` section 8, on
  Mark's word ("sure"). The old plan moved whole to
  `archive_docs/2026-12-07/` with its 28 decision records. This plan
  carries the digest, the contracts rewritten to the rulings, the feature
  targets, lanes A1 to B12 and eight open questions. Every code citation
  carried over was re-read at `19968816590`. No lane has been cut.
- 2026-12-08: D29 recorded. The Lua fork's packages became `didgeridoo`
  and `didgeridoo-util` (`didgeridoo` `862a3fe`), and `genet-didge`
  follows. The question on the fork's package name is closed; seven
  remain. `script-engine-api`'s `value.rs` no longer names rhai.
- 2026-12-08: sixth pass. Mark pasted a second review; every code claim was
  re-read and held, with two small corrections. Recorded D30 (handler writes
  marked per field), D31 (the DOM's three flags, amending D22), D32
  (bindings are attributes) and D33 (batches before the default). Corrected
  the text-mapping finding and A2, A6, A7, B1, B2, B3, B5, B6, B10 and B11.
  Opened inline `style`, implicit elements, the binding attribute's spelling
  and where the binding map lives. A first recording against the archived
  plan from a stale base was dropped before it reached `main`.
- 2026-12-08: the open questions answered. A Fable subagent recommended an
  answer to each of the eleven and found one more fork; its citations were
  checked in the code and Mark took every recommendation. Recorded D34 to
  D45, carried them into the contracts, the frames section and lanes A2,
  A3, B1 to B6, B10 and B11, and moved the one-runtime question to the
  WebAssembly pages plan (D43). No question is open.

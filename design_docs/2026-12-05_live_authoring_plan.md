# Live document authoring

**Status (2026-12-05): proposed for review.** The host and editor changes below
are unimplemented. This plan does not select an authoring file format, script
engine, or component runtime.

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
source custody, and grants stay with their owner. This plan does not assign
work to another repository.

## Findings (2026-12-05)

- [The JS-free Livery session](../components/genet-documents/src/engines/livery.rs#L1354)
  handles hit testing, focus, link navigation and submission. [The scripted
  click path](../components/genet-scripted/livery.rs#L1240) asks the script
  runtime about activation before deciding link behavior. The native
  [form edit](../components/genet-scripted-dom/forms_editing.rs#L103) and
  [submission](../components/genet-scripted-dom/forms_submission.rs#L169)
  operations already exist. Share those operations and the host protocol
  around them. Preserve observable browser ordering in the browser adapter.
- [`genet-events`](../components/genet-events/dispatch.rs#L58) already walks
  the DOM event path through an engine-neutral `Invoker`. JS-backed callback
  storage and invocation are in [the runtime binding](../components/script-runtime-api/events.rs#L5).
  [The prior event dispatch plan](../docs/2026-10-17_native_event_dispatch_plan.md#7-phase-0-1-and-2-results)
  records the split. There is no reason to extract the event algorithm again.
- [Livery can frame the shared arena](../components/genet-scripted/livery.rs#L834)
  without a VM argument, although `SharedHost` still carries browser state.
  [The scripted pump](../components/genet-scripted/document.rs#L1870) mixes
  resource completion, timers, worker and browser work, and collection.
  [`DocumentSession`](../components/shared/document-session-api/src/session_engine.rs#L955)
  already supplies a host-facing session boundary. Extend or compose there;
  do not give the authoring UI direct access to a VM or to renderer resources.
- The [arena-qualified identity](../components/genet-scripted-dom/lib.rs#L107),
  [DOM serialization](../components/genet-scripted-dom/serialize.rs#L216), and
  [mutation capture](../components/genet-scripted/capture.rs#L5) describe live
  nodes and their changes. They do not identify the source tokens that authored
  an element or the write that should enter source history. Taproot's
  [authored-key metadata](../components/taproot/lookup.rs#L18) can carry an
  address supplied by its owner; it does not allocate authoring identity.
- The [Knot evaluation record](archive_docs/2026-09-02/2026-06-12_knot_evaluation_export_plan.md#boundary-ruling)
  keeps `BlockEvaluator` thin and evaluation output derived. Inker moved to
  Mere; this is architectural precedent, not a dependency on the historical
  Genet paths. The lesson is to keep a block's source, execution authority,
  and rendered result separate.
- [Genet's page Wasm](2026-11-25_webassembly_pages_plan.md) is the JavaScript
  `WebAssembly` API backed by a shared [wasmi store and bridge](../components/genet-wasm/src/lib.rs#L5).
  It does not provide native Component Model admission or an authoring API.
  The Genet plan named [component model](2026-10-20_component_model_plan.md)
  concerns HTML custom elements, a different use of the term.

## What each precedent contributes

| Precedent | What it contributes | Where it stops |
| --- | --- | --- |
| [HyperCard](https://hypercard.center/HyperTalkReference/hypertalkbasics/The-message-passing-order) and [Decker](https://beyondloom.com/decker/decker.html#the-listener) | Select a live object and inspect its authored behavior. Resolve through named scopes with explicit delegation. Evaluate from the selected context. | This is an authoring and dispatch model. It neither needs nor implies a particular VM. |
| [Djot](https://djot.net/) and Knot blocks | A named source block can produce rendered output with provenance. A click on output can select the block that owns it, even if output is regenerated. | An evaluator feeding derived output stays a value-in/value-out operation. Attaching an interactive handler, or writing durable state, is a separate capability. |
| [Makepad](https://github.com/makepad/makepad) | Apply source updates against a running view. Retain state owned by compatible objects instead of restarting their whole session. | Hot application of source is distinct from deciding which owner can write the original document. Genet needs both for visual editing and Save. |
| [Wasm Component Model and WIT](https://component-model.bytecodealliance.org/design/wit.html) | A typed import/export contract for a compiled component. It can describe event payloads, result variants, a checked host resource, and an explicit snapshot or migration operation. | Wasm runs code; WIT describes the boundary. Neither supplies source provenance, handler lookup, undo, state migration, or the authority to use an import. WIT is a possible adapter contract, not the authoring schema or a prerequisite for Python or Lil. |

## Proposed contracts

The following names describe responsibilities, not new crate names or a frozen API.

| Record | Required information and ownership |
| --- | --- |
| Authored object | Owner-supplied document/object key, authored scope, and location in a specific source revision. A location may describe a block, markup/token range, style declaration, or component definition. A range is revision-scoped; an object key is not. |
| Live mapping | Mount generation and Genet `NodeId` mapped to an authored key plus instance key where needed. Generated output maps to a producer and source block/template with an optional stable item key. The authoring surface never guesses a source address from a selector, visible label, or DOM child index. Ambiguous or external output can be inspected without offering a misleading write. |
| Binding | Authored scope/key, action kind, source artifact and entry point, required host capabilities. A prepared handler token additionally carries an installed generation. Display the real resolution path: directly owned, inherited, or host default. |
| State | Source is markup, styles, scripts, definitions, and authored defaults; durable values are typed, schema-versioned data with an explicit owner; live state includes the execution heap, derived output, focus, selection and layout. Writes say which store they address. Retention across a patch is distinct from persistence across a reopen. |
| Edit | Source operations plus expected revision, with the resulting source map, diagnostics, and one undo unit. Saved-value changes are separately journaled by their owner. A source transaction cannot claim to undo network, file, or app effects already performed by a handler. |

### Prepare and apply

Derive a candidate source revision and mapping, compile changed handlers, check
imports and state compatibility, and prepare the live patch. Initialization
that runs code during preparation has a staging context, without live writes
or external effects. Keep the last good mount usable if any part fails. Apply
at a document turn boundary: publish the mapping, live tree changes, and handler
table as one revision, then retire replaced handlers. A revision mismatch refuses
or returns a conflict to the source owner; it must not bind the edit to a newly
reparsed node at the old offset. Undo, redo, and source-file updates use the same
path as visual edits. Save commits authored source and separately owned durable
values through their owners, never a dump of the live DOM or guest heap. Each
owner acknowledges the revision it committed. A refused or failed write stays
dirty; the UI does not imply atomicity across independent owners.

Retain state by compatible object, instance, and field identity. Reordering
instances must not exchange their values. A schema change must migrate declared
state, explicitly reset it under the owner's policy, or refuse the candidate.
Focus and selection survive when still valid; removal or incompatibility takes
the host's normal focus fallback. A delayed completion checks the mount and
handler generation that scheduled it, so removal, replacement, undo and close
cannot accidentally apply it to a new handler. An unrelated source edit does not
invalidate pending work on unchanged bindings.

### Dispatch and host access

Use normal `DocumentSession` input and hit targets. Authoring selection consumes
author-mode input before application actions. In run mode, the browser adapter
can keep DOM dispatch, and an authored action can resolve its own named scope
chain. Resolve the chain for that turn, pass an opaque target and typed payload,
and distinguish explicit delegation from refusal of a default. Browser
pre-activation, cancellation/restoration, text-edit and submission ordering stay
observable through the browser adapter. Do not suspend a cancelable action
while waiting for an asynchronous answer; later work enters as a separate turn.
Avoid holding document storage borrows while invoking guest code.

Move checked access to text and form data, mutations, geometry, native focus,
and document wakeups behind the shared document host. Keep JS object identity,
realm rules, Promise jobs and script-element classification in the web adapter.
Any Lil, Python or Component Model adapter binds to host operations rather than
pretending to implement the JavaScript surface. Keep precise DOM text across the
boundary; a guest with a narrower text type must use an explicit projection or
refuse an unsupported conversion. The [audit repair](2026-12-03_engineering_audit_repairs_plan.md)
is the regression baseline for text and name identity.

Admit executable bindings through the document owner, not a new meaning for an
ordinary web `<script>` tag. A selected-object console sees the same bounded
context as an authored handler. It has editable access only under authoring
authority. A component links only approved imports and gets only the handles
the owner grants. A runtime budget controls scheduling; it is not evidence of
process confinement. The native main document's containment remains a separate
assurance boundary from the audited worker process.

## Feature targets and done-conditions

### Source mapping and live editing

- From rendered HTML and block-produced output, the inspector resolves the exact
  authoring owner and displays the relevant source, style origin, and behavior.
  A generated item either resolves to its source/instance or is read-only with
  an explanation. Hidden or unrendered authored objects remain discoverable in
  the source/object view.
- Visual source edits and source-text edits apply to the same running session.
  Editing a shared definition updates its mounted instances without exchanging
  per-instance values; source save/reopen and undo/redo preserve identities and
  unrelated source. Concurrent source edits conflict instead of being overwritten.

### Runtime-neutral interactive document host

- A native authoring session handles pointer, keyboard, accessibility activation,
  focus, IME/text edits, forms, links, and layout through normal host entry points
  in a build that does not activate Bole or Vano. A keyboard or accessibility
  action has the same authored destination as its pointer counterpart.
- Bole and Vano retain existing event, form, text/selection, DOM identity and
  `WebAssembly` behavior. Compare matched existing WPT expectations on both;
  native authored-action tests separately assert lookup, delegation, and default
  ordering. Include canceled checkbox restoration, refused `beforeinput`, and
  removed-target controls.

### Live replacement, execution, and custody

- Apply valid handler and style edits without a remount, recover from invalid
  source, and trace where a handler came from in the live inspector or console.
  Test active text composition, an unchanged sibling's pending timer, a replaced
  handler's delayed completion, duplicate instance keys, incompatible saved
  data, and closing then reopening the same source.
- An interpreted adapter and a contract-driven guest can consume the same
  document actions without changing the authored object model. For a Component
  Model adapter, check refused imports, stale resources, trap and cancellation,
  and explicit state compatibility. A render-only document and a derived-only
  block cannot acquire write authority through either path. Genet qualification
  is separate from a receiving editor's product integration.

## Open design question

Which source has final say when a visual edit is saved?

- **Source files (Recommended).** HTML/Djot, CSS, and scripts remain the authored
  originals. Stable keys and source-aware patches allow text and visual tools to
  edit the same originals; edits that cannot be mapped back refuse or return to
  the owning template. This commits to preserving untouched source tokens.
- **Structured document.** A versioned object-and-block tree is the authored
  original. Visual changes are direct and source views use its grammar; general
  HTML/CSS import/export is a projection and need not round-trip hand formatting.

This choice fixes save and undo semantics. It does not select a runtime or
change the planned document host boundary. Runtime selection and native Wasm
component admission remain open, including whether an existing host can supply
that adapter.

## Progress

- 2026-12-05: drafted from the current Genet source, the architecture audit,
  and the HyperCard, Decker, Djot, Makepad and WIT comparisons. No implementation
  or new runtime qualification performed.

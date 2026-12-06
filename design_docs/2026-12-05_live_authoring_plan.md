# Live document authoring

**Status (2026-12-05): the document owner chooses what Save writes; host and editor design proposed.**
Source-backed owners patch their files. Structured owners save their tree. Implementation, adapter
qualification, script engine selection, and component admission remain open.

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

## Decisions

- **live-authoring D1. Source files (Mark, 2026-12-05):** “yeah, source files. i
  want to be able to edit the running document and have save write back to the
  actual djot/html/css and scripts without rewriting the parts i didn't touch.”
  Outcome: *new*. For source-backed apps, Djot, HTML, CSS, and script files are the authored originals.
  A live edit patches those originals in their existing formats. A saved
  document model or DOM serialization cannot replace them. Bytes outside the
  confirmed edit ranges stay identical, including spelling, formatting, BOM and
  line endings where present. A tree or index may be derived for editing.
  Links: area Authoring · summary Source-backed apps preserve untouched source bytes.

- **live-authoring D2. Owner-defined Save (Mark, 2026-12-05):** “let’s make Save the document owner’s call. source-backed apps patch their files, structured docs save their tree.”
  Outcome: *refines* D1. The owner identifies the authoritative representation
  when opening the document. Edit, undo and Save address that representation
  even when a different language runs the handler or a different view displays it.
  Links: area Authoring · amends live-authoring D1 · summary Each owner saves its authoritative files or tree.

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
- [`ScriptedTreeSink::create_element`](../components/genet-scripted-dom/parser.rs#L298)
  receives parsed names and attributes, without original token ranges or quote
  spelling. [HTML decoding](../components/genet-scripted-dom/html_encoding.rs#L51)
  returns decoded text and the chosen encoding, not a source-byte map. Livery
  [removes CSS comments before parsing](../components/livery/src/stylesheet.rs#L490)
  and [can report a winning declaration's source URL](../components/livery/src/cascade.rs#L1675),
  but a URL does not identify an occurrence or a writable byte range. The
  editor needs source provenance supplied before normalization. Do not recover
  it by matching tag names, computed values, or the serialized DOM.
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

## What the markup changes

Source-preserving editing is a property of the adapter, not of the syntax.
All source-backed formats keep their own original bytes. A read/render adapter
alone is insufficient: an editor adapter must map a rendered operation back
to source and be able to validate the resulting parse. The choice of syntax
mainly affects which object roles and durable keys can be expressed inline.

| Original source | What it can put in the document itself | What Genet would need to account for |
| --- | --- | --- |
| [CommonMark](https://spec.commonmark.org/0.31.2/) / [GFM](https://github.github.com/gfm/) | Headings, lists, block quotes, links and code fences; standard GFM extensions add tables, task-list items, strikethrough and extended autolinks. | Neither grammar has general inline/block attributes or a generic named container for grouping several prose blocks. Raw HTML is available in the grammar, but raw HTML blocks are not arbitrary Markdown containers and host rendering policies vary. Ordinary prose/list edits still round-trip. Persistent named scopes would need explicit metadata, a declared extension, or a suitable HTML region. A generated heading slug is not a durable key. |
| [Djot](https://github.com/jgm/djot/blob/main/doc/syntax.md) | Inline and block attributes, IDs/classes, spans and fenced divs containing markup. Also includes footnotes, tables, definition lists, math and additional inline styles. An authored ID can name a region independently of its heading text. | It is a different dialect, not a drop-in CommonMark superset. Plain Markdown tooling will not interpret all of these constructs. Attributes can carry references to behavior, but they do not define execution or grant authority. |
| [Pandoc Markdown](https://pandoc.org/MANUAL.html#divs-and-spans) / [MyST](https://mystmd.org/guide/syntax-overview) | Pandoc has attributed fenced divs and spans; MyST has named block directives with arguments/options and inline roles. These can express comparable object or component boundaries. | The author must select the dialect and extension set. Syntax that looks like Djot or CommonMark is not a guarantee of the same parse. Directive and filter output has provenance, not an automatic inverse edit. |
| [AsciiDoc](https://docs.asciidoctor.org/asciidoc/latest/blocks/) | Blocks can carry attributes and may contain other blocks; includes and substitutions can generate a document from several sources. | Resolve an edit to the included original or the substitution definition. A view expanded from several originals is not itself an editable original. |
| HTML/CSS | Full element, form and component structure, names and attributes, real cascade and stylesheet ownership. | Longer prose source, but direct authority for HTML-native surfaces. Generated nodes, shared CSS rules, and parser repairs still require provenance. |
| [MDX](https://mdxjs.com/docs/what-is-mdx/) / [Typst](https://typst.app/docs/reference/syntax/) | MDX can embed JSX components and expressions; Typst can construct rich documents via markup and code. | MDX couples those expressions to the JS toolchain. Typst has its own layout and code semantics. Both are useful comparisons for produced content; neither is a neutral interchange format for editable HTML. |

[Jotdown's Djot events](https://docs.rs/jotdown/latest/jotdown/struct.Parser.html#method.into_offset_iter)
and [pulldown-cmark's Markdown events](https://docs.rs/pulldown-cmark/latest/pulldown_cmark/struct.Parser.html#method.into_offset_iter)
offer source offsets. They are inputs to a provenance map, not a writeback
solution. For example, a Jotdown event may span a line with a blockquote prefix;
its enclosing byte range is not necessarily the range that an inline edit can
replace. Publish an adapter's editable operations rather than promise that every
rendered byte has an inverse. Opening a different dialect is explicit; Save is
not conversion to that dialect. Even ordinary spelling can mean something
different: a single asterisk pair gives strong emphasis in Djot and ordinary
emphasis in CommonMark. Readable source is not necessarily portable source.

## Proposed contracts

The following names describe responsibilities, not new crate names or a frozen API.

| Record | Required information and ownership |
| --- | --- |
| Authored object | Owner-supplied document/object key, authored scope, and location in a specific source revision. A location may describe a block, markup/token range, style declaration, or component definition. A range is revision-scoped; an object key is not. |
| Live mapping | Mount generation and Genet `NodeId` mapped to an authored key plus instance key where needed. Generated output maps to a producer and source block/template with an optional stable item key. The authoring surface never guesses a source address from a selector, visible label, or DOM child index. Ambiguous or external output can be inspected without offering a misleading write. |
| Binding | Owner-issued binding key, authored scope, action kind, registration site, handler definition and required host capabilities. The installed callback maps back to that binding for its mount and handler generation. |
| State | Source is markup, styles, scripts, definitions, and authored defaults; durable values are typed, schema-versioned data with an explicit owner; live state includes the execution heap, derived output, focus, selection and layout. Writes say which store they address. Retention across a patch is distinct from persistence across a reopen. |
| Edit | File patches or tree operations against an expected revision, with updated mappings, diagnostics, and one undo unit. Saved-value changes are separately journaled by their owner. Undo covers the authored change; external effects already performed by a handler keep their own history. |

### From a selected object to the handler definition

Resolve the live selection through its mount, node and instance key to the
authored object. For the selected action, show the applicable bindings. For an
observed dispatch, record which bindings actually ran, in order, including
delegation to another scope, cancellation and the host default. Link nested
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

In the Python draft editor, selecting **Clear draft** opens the button's markup.
For its click, **Edit binding** opens the registration on the button and
**Edit handler** opens `clear`. If `clear` dispatches `beforeclear` and the
document listener cancels it, that nested event points to `protect` and its
own registration. A Lil handler inherited from an enclosing authored scope
opens the definition in that scope. The live registry's
[owner and callback token](../components/genet-events/registry.rs#L35)
identify the invocation; the proposed binding map supplies its editable origin.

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

Carry provenance from the parser through lowering, rather than matching the
finished trees. A source token may feed several live instances, and a live
node may have distinct markup, style, and behavior owners. Associate ranges
with the parser operation that actually consumed them; parser recovery may
create or relocate nodes without introducing a new writable origin.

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
- **Djot/Markdown:** patch the native text, attribute, list marker, directive,
  or block boundaries in the declared dialect. A shared link definition is a
  different edit from changing one link use. Preserve nesting, continuation
  prefixes, and fence spelling; if a replacement would close its fence, show
  both delimiter changes or refuse the inline operation. Generated output
  offers the original block, template, or authorized data value as its target.
- **CSS:** point at the winning or explicitly selected authored declaration,
  including file or inline host, rule, nesting, and duplicate occurrence.
  Editing a shared rule shows that scope; making a local override is a
  different operation. A computed value from inheritance, a shorthand, or
  `var()` is not a writable declaration. Offer its real sources or an
  explicit override. Keep untouched comments, escapes, and priority tokens.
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

- Exercise Save and reopen through both owners. For files, check the intended
  splices and untouched bytes. For a structured tree, check stable object keys
  and changed fields after reopening, including a save racing a later edit.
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

## Open design questions

- Whether to support persistent named behavior scopes in strict CommonMark/GFM
  through separate metadata, or to offer them only where the declared source
  dialect or an authored HTML region can express them. Finding or editing
  ordinary Markdown text does not need that decision.
- Which runtime supplies native component admission and whether it is an
  existing host capability. D1 does not pick a guest language or require WIT.

## Progress

- 2026-12-05: drafted from the current Genet source, the architecture audit,
  and the HyperCard, Decker, Djot, Makepad and WIT comparisons. No implementation
  or new runtime qualification performed.
- 2026-12-05: recorded D1, specified source byte splices and save/reopen
  invariants, and compared what different markup dialects can express.
- 2026-12-05: recorded D2 and specified how the inspector resolves a running
  handler to its registration and editable definition.

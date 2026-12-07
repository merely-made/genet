# Live document authoring

**Status (2026-12-07): superseded by the [2026-12-07 live authoring plan](../../2026-12-07_live_authoring_plan.md),**
which carries the lanes, the contracts and the open questions. This file is
archived whole and holds the rulings `live-authoring D1` to `D28` in Mark's
words. Its last working status follows.

**Status (2026-12-06): the document owner chooses what Save writes; host and editor design proposed.**
Source-backed owners patch their files. Structured owners save their tree. Implementation, adapter
qualification, script engine selection, and component admission remain open.
A second pass on 2026-12-05 checked every citation against the tree, recorded
what the plan had missed, and added lanes. D3 to D8 followed. A third pass on
2026-12-06 found Graphshell's `mere:script` worlds and its Wasmtime host for
them. D9 to D12 followed: Wasm handlers are components on Wasmtime, the
handler contract lives host side in `mere:script`, a handler keeps no state
between calls, and authored app frames are documents this plan edits. The
handler lanes now land in Graphshell and Inker. A fourth pass the same day
recorded a review against the tree: several lanes rested on things the code
does not do, and their corrections are marked. D13 to D16 followed:
reconcile writes inside the engine, the script-free session gains event
dispatch, a nested action is a gated command, and a frame parses into
Cambium's own tree. A fifth pass researched the open questions, and D17 to
D24 followed on 2026-12-07: the html5ever fork's base and wiring, ranges
after a lost token join, what a rebind commits to, where authoring reads
live, identity for unkeyed elements, the verdict's cases, handlers beside
page JavaScript, and style from a handler. D25 to D28 the same day: a
handler returns no source patch, a rebound slot answers to old and new
functions, the engine directories keep their names, and two questions
closed as answered. Checkpoints that return to
Mark are listed in [Open design questions](#open-design-questions).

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

- **live-authoring D3. Reconcile only (Mark, 2026-12-05):** asked which apply
  path the plan commits to once a script has changed the live tree, Mark chose
  “Reconcile only”. Outcome: *new*. Every source change reaches the live tree
  by diffing a script-free parse of the old revision against one of the new
  and translating the diff through a parsed-to-live map. Visual edits, typed
  source edits, undo, external file changes and conflict rebase share it.
  Links: area Authoring · draws on live-authoring D1 · summary One reconcile path applies every source change.

- **live-authoring D4. Didgeridoo and Wasm (Mark, 2026-12-05):** “point of
  order: didgeridoo is our piccolo fork and we should use and say that. i am
  also interested in wasm just as a point of principle. i think those two and
  then considering the other two and what sort of clean contract(s) can be
  drawn between all these scripting engines”. Outcome: *new*. The
  non-JavaScript binding is qualified on Didgeridoo and on a Wasm guest. Lil
  and Python are weighed through the contract those two share, in
  [Script contracts](#script-contracts).
  Links: area Authoring · summary Didgeridoo and Wasm qualify the non-JavaScript binding.

- **live-authoring D5. Own html5ever patch fork (Mark, 2026-12-05):** asked
  where HTML byte ranges come from, Mark chose “Own patch fork”. Outcome:
  *new*. A patch-only fork of html5ever 0.40 under `mark-ik` reports each
  token's primary-stream start and end and each attribute's name and value
  ranges. Tokenization is unchanged. The live parse and D3's script-free
  parse share the token extent as their join.
  Links: area Authoring · draws on live-authoring D1 · draws on live-authoring D3 · summary A patch-only html5ever fork supplies HTML byte ranges.

- **live-authoring D6. Adapters with their parsers (Mark, 2026-12-05):** asked
  where the source adapters and the splice code live, Mark chose “With their
  parsers”. Outcome: *new*. Genet owns the HTML, CSS and script adapters.
  Inker's `nematic` and `illume` own Djot, Markdown and the smolweb adapters.
  The splice crate and the adapter trait sit in Genet's `components/shared`.
  Knot consumes both. Djot work is an Inker dependency of this plan.
  Links: area Authoring · draws on live-authoring D1 · summary Each source adapter lives with the parser it tracks.

- **live-authoring D7. Command contract, field reserved (Mark, 2026-12-05):**
  asked which contract authored handlers use, Mark chose “Command, contract
  field reserved”. Outcome: *new*. Didgeridoo, Wasm, Lil and Python handlers
  run on Command: synchronous, budgeted, fresh state per call, every write a
  host-applied command. JavaScript keeps Embed. The `Binding` record carries
  a `contract` field so an owner-granted Embed handler can be added later.
  Links: area Authoring · draws on live-authoring D4 · summary Non-JavaScript handlers return commands the host applies.

- **live-authoring D8. Say Didgeridoo (Mark, 2026-12-05):** “Update the name
  to the fork's, though. Saying piccolo is misleading.” Outcome: *refines*
  D4. This plan names the engine Didgeridoo. How far the name goes into crate
  and package names is in Open design questions.
  Links: area Authoring · amends live-authoring D4 · summary The Lua engine is called Didgeridoo.

- **live-authoring D9. Wasm handlers are components on Wasmtime (Mark,
  2026-12-06):** asked where a Wasm handler runs, given
  `graphshell:guest-runtime D13` and Graphshell's `document-host`, Mark chose
  “Component on Wasmtime”. Outcome: *refines* D4. A Wasm handler is a
  `document-core` component in Graphshell's `document-host`. Genet's wasmi
  stays the backend of its `WebAssembly` object only. Ortet cannot show a
  Wasm handler; a host above Genet does.
  Links: area Authoring · draws on graphshell:guest-runtime D13 · amends live-authoring D4 · summary Wasm handlers run as document-core components on Wasmtime in Graphshell.

- **live-authoring D10. The handler contract lives host side (Mark,
  2026-12-06):** asked where the handler contract lives, Mark chose “Host
  side, in mere:script”. Outcome: *refines* D7. The widened `document-core`
  world is the contract for Wasm and Didgeridoo handlers alike. Genet adds
  the dispatch seam, the trace and the reads, and defines no handler types.
  The handler lanes land in Graphshell and Inker.
  Links: area Authoring · amends live-authoring D7 · summary The handler contract is the mere:script world; Genet supplies dispatch, trace and reads.

- **live-authoring D11. No handler state between calls (Mark, 2026-12-06):**
  asked what an authored handler keeps between calls, Mark chose “None;
  state lives in the document”. Outcome: *applies* D7. What a handler must
  remember is an attribute, a form value or an owner record it reads back.
  Reloading a handler is swapping its code.
  Links: area Authoring · draws on live-authoring D7 · summary An authored handler keeps nothing between calls.

- **live-authoring D12. Frames are documents (Mark, 2026-12-06):** asked
  whether this plan takes on authored application frames, Mark chose “Frames
  are documents, in this plan”. Outcome: *new*. An authored frame is an HTML
  and CSS source file with custom elements and slots, hosted by Cambium and
  edited through this plan's splices, reconcile path and handlers unchanged.
  See [Frames as documents](#frames-as-documents-d12).
  Links: area Authoring · draws on live-authoring D1 · draws on live-authoring D3 · summary An authored app frame is a document this plan edits.

- **live-authoring D13. Reconcile applies inside the engine (Mark,
  2026-12-06):** asked what D3's reconcile applies its changes through,
  given that `HostMutationOp` cannot move a node or return new ids, Mark
  chose “Inside the engine”. Outcome: *refines* D3. Reconcile runs against
  the DOM through `LayoutDomMut`, behind one session capability that takes a
  source revision. `HostMutationOp` stays the vocabulary of handlers and
  mods and grows only by what they need.
  Links: area Authoring · amends live-authoring D3 · summary Reconcile writes through the DOM's own mutation interface, not HostMutationOp.

- **live-authoring D14. The Livery session gains event dispatch (Mark,
  2026-12-06):** asked which session runs a document whose only behaviour
  is authored handlers, Mark chose “Livery gains event dispatch”. Outcome:
  *new*. `genet-events` is wired into the script-free session. Authored
  handlers run there. A page with JavaScript does not get them until the
  scripted session takes host mutations, which this ruling does not ask for.
  Links: area Authoring · draws on live-authoring D10 · summary Authored handlers run on the script-free session, which gains dispatch.

- **live-authoring D15. A gate in the batch (Mark, 2026-12-06):** asked how
  a Command handler raises a nested action, Mark chose “A gate in the
  batch”. Outcome: *refines* D7. A batch can hold a command that raises an
  action, followed by commands that apply only if it was not canceled. The
  host runs the nested dispatch while applying, as a child of that batch in
  the trace. A handler is still called once and cannot re-enter dispatch.
  Links: area Authoring · amends live-authoring D7 · summary A nested action is a gated command the host raises while applying the batch.

- **live-authoring D16. A frame parses into Cambium's own tree (Mark,
  2026-12-06):** asked how Cambium hosts an authored frame, Mark chose “Into
  Cambium's own tree”. Outcome: *refines* D12. A frame file is parsed into
  the `ScriptedDom` Cambium already drives, and Meristem output mounts into
  its regions. Source ranges and reconcile therefore work at the
  `ScriptedDom` level, which D13 gives.
  Links: area Authoring · amends live-authoring D12 · draws on live-authoring D13 · summary A frame is parsed into the tree Cambium drives; there is no embedded session.

- **live-authoring D17. The html5ever fork starts at 0.40.1 and is a direct
  dependency (Mark, 2026-12-07):** asked where D5's fork starts and how it is
  wired, given that a `[patch]` applies only in the workspace that declares
  it, Mark chose “0.40.1, direct git dep”. Outcome: *refines* D5. The fork is
  cut at the 0.40.1 release commit under `mark-ik`, and Genet's manifests
  name it by branch. Turnstone, Inker and Knot get it through Genet. A second
  html5ever goes on the watch list wherever another crate pulls the crates.io
  one.
  Links: area Authoring · amends live-authoring D5 · summary The html5ever fork is cut at 0.40.1 and named directly in Genet's manifests.

- **live-authoring D18. After the token join is lost, the rest is unmapped
  (Mark, 2026-12-07):** asked what happens to source ranges once a script
  leaves the live parser in a different state from the script-free parse,
  Mark chose “Rest is unmapped”. Outcome: *new*. The first token whose
  extents differ ends the join. Every piece after it carries no range and
  names the reason, and those objects are edited through source only.
  Everything before it keeps its ranges. There is no attempt to rejoin.
  Links: area Authoring · draws on live-authoring D5 · summary Pieces after the first divergent token carry no range.

- **live-authoring D19. A rebind changes future dispatches only (Mark,
  2026-12-07):** asked what B4 commits to, given that nothing ties a timer
  or a promise reaction to the listener that scheduled it, Mark chose
  “Future dispatches only”. Outcome: *new*. Rebinding swaps the callable. The
  next dispatch calls the new function, and the trace records a generation
  for each call. A timer or promise the old function already scheduled runs
  its old closure, unmarked. No engine is patched for this.
  Links: area Authoring · summary Rebind swaps the callable for later dispatches and leaves scheduled work alone.

- **live-authoring D20. Authoring reads are a separate trait behind one
  accessor (Mark, 2026-12-07):** asked where A7's reads live, given 55
  methods on `DocumentSession` and Cambium reading a `ScriptedDom` with no
  session, Mark chose “Separate trait, one accessor”. Outcome: *new*.
  `DocumentSession` gains one method that returns the reads or nothing. The
  functions underneath take a `ScriptedDom`, so Cambium calls them without a
  session.
  Links: area Authoring · draws on live-authoring D16 · summary Authoring reads sit on their own trait, reached by one DocumentSession method.

- **live-authoring D21. An unkeyed element has session identity, positional
  after reopen (Mark, 2026-12-07):** asked how an element with no
  `data-key`, `data-tabkey` or `id` is identified, Mark chose “Session
  identity, positional after”. Outcome: *new*. Within a session it is
  identified by its piece; after reopen, by its position in the parse. Save
  and reopen guarantees hold for keyed objects only. The owner can write a
  `data-key` on request, as a setting that is off by default.
  Links: area Authoring · draws on live-authoring D1 · summary Unkeyed elements keep identity for a session; reopen guarantees cover keyed objects.

- **live-authoring D22. `Verdict::Delegate` is dropped (Mark, 2026-12-07):**
  asked whether the delegate case stays, Mark chose “Drop it”. Outcome:
  *refines* D7. A verdict is proceed or cancel. Handing an action to another
  scope is D15's raise command, traced as a child dispatch.
  Links: area Authoring · amends live-authoring D7 · draws on live-authoring D15 · summary A handler's verdict is proceed or cancel.

- **live-authoring D23. Handlers beside page JavaScript get a lane (Mark,
  2026-12-07):** asked whether authored handlers on a page with JavaScript
  get a lane, Mark chose “A lane in this plan”. Outcome: *refines* D14. The
  scripted session takes host mutations over A10's write path and registers
  handlers through the existing `foreign` invoker. The lane is B12.
  Links: area Authoring · amends live-authoring D14 · draws on live-authoring D13 · summary The scripted session gains host mutations and authored handlers, after A10.

- **live-authoring D24. No style command (Mark, 2026-12-07):** asked how a
  handler changes style, Mark chose “No style command”. Outcome: *new*. A
  handler toggles classes or sets the `style` attribute with the operations
  that exist. A stylesheet change is a source edit through the owner (A6).
  `HostMutationOp` does not grow for style.
  Links: area Authoring · draws on live-authoring D7 · summary Handlers change style through classes and the style attribute only.

- **live-authoring D25. A handler returns no source patch (Mark,
  2026-12-07):** asked whether an authored handler may also return a source
  patch, Mark chose “No, live state only”. Outcome: *applies* D11. A
  handler's writes change the live tree and are marked as script changes
  under D3. Durable edits come from the editor through the owner. What a
  handler wrote is lost on close unless the owner's Save keeps it (D2).
  Links: area Authoring · draws on live-authoring D11 · draws on live-authoring D2 · summary A handler's writes are live state; only the editor makes source edits.

- **live-authoring D26. After a rebind, old and new functions both match
  (Mark, 2026-12-07):** asked which function `removeEventListener` matches
  and `addEventListener` treats as a duplicate once a slot has been rebound,
  Mark chose “Old and new both match”. Outcome: *refines* D19. A rebound
  slot remembers every function it has been bound to, held weakly. Removing
  any of them removes the listener, and adding any of them again is a
  duplicate.
  Links: area Authoring · amends live-authoring D19 · summary A rebound listener slot answers to every function it has held.

- **live-authoring D27. The engine directories keep their names (Mark,
  2026-12-07):** asked what happens to `components/script-engine-boa`,
  `-nova` and `-piccolo`, whose packages are `genet-bole`, `genet-vano` and
  `genet-didge`, Mark chose “Leave all three”. Outcome: *refines* D8. A
  directory names the upstream engine it adapts. Packages and prose use
  Bole, Vano and Didgeridoo.
  Links: area Authoring · amends live-authoring D8 · summary Engine directories keep upstream names; packages and prose use ours.

- **live-authoring D28. Two questions closed as answered (Mark,
  2026-12-07):** asked whether to close the questions on declared handler
  state and on native component admission, Mark chose “Close both”. Outcome:
  *applies* D9, D10 and D11. Native components are admitted by Graphshell's
  `document-host` on Wasmtime. Declared state for re-evaluated page
  JavaScript is outside this plan.
  Links: area Authoring · draws on live-authoring D9 · draws on live-authoring D10 · draws on live-authoring D11 · summary Component admission is Graphshell's Wasmtime host; declared JavaScript state is out of scope.

## Findings (2026-12-05)

- [The JS-free Livery session](../../../components/genet-documents/src/engines/livery.rs#L1354)
  handles hit testing, focus, link navigation and submission. [The scripted
  click path](../../../components/genet-scripted/livery.rs#L1240) asks the script
  runtime about activation before deciding link behavior. The native
  [form edit](../../../components/genet-scripted-dom/forms_editing.rs#L103) and
  [submission](../../../components/genet-scripted-dom/forms_submission.rs#L169)
  operations already exist. Share those operations and the host protocol
  around them. Preserve observable browser ordering in the browser adapter.
- [`genet-events`](../../../components/genet-events/dispatch.rs#L58) already walks
  the DOM event path through an engine-neutral `Invoker`. JS-backed callback
  storage and invocation are in [the runtime binding](../../../components/script-runtime-api/events.rs#L5).
  [The prior event dispatch plan](../../2026-10-17_native_event_dispatch_plan.md#7-phase-0-1-and-2-results)
  records the split. There is no reason to extract the event algorithm again.
- [Livery can frame the shared arena](../../../components/genet-scripted/livery.rs#L834)
  without a VM argument, although `SharedHost` still carries browser state.
  [The scripted pump](../../../components/genet-scripted/document.rs#L1870) mixes
  resource completion, timers, worker and browser work, and collection.
  [`DocumentSession`](../../../components/shared/document-session-api/src/session_engine.rs#L955)
  already supplies a host-facing session boundary. Extend or compose there;
  do not give the authoring UI direct access to a VM or to renderer resources.
- The [arena-qualified identity](../../../components/genet-scripted-dom/lib.rs#L107),
  [DOM serialization](../../../components/genet-scripted-dom/serialize.rs#L216), and
  [mutation capture](../../../components/genet-scripted/capture.rs#L5) describe live
  nodes and their changes. They do not identify the source tokens that authored
  an element or the write that should enter source history. Taproot's
  [authored-key metadata](../../../components/taproot/lookup.rs#L18) can carry an
  address supplied by its owner; it does not allocate authoring identity.
- [`ScriptedTreeSink::create_element`](../../../components/genet-scripted-dom/parser.rs#L298)
  receives parsed names and attributes, without original token ranges or quote
  spelling. [HTML decoding](../../../components/genet-scripted-dom/html_encoding.rs#L51)
  returns decoded text and the chosen encoding, not a source-byte map. Livery
  [removes CSS comments before parsing](../../../components/livery/src/stylesheet.rs#L490)
  and [can report a winning declaration's source URL](../../../components/livery/src/cascade.rs#L1675),
  but a URL does not identify an occurrence or a writable byte range. The
  editor needs source provenance supplied before normalization. Do not recover
  it by matching tag names, computed values, or the serialized DOM.
- The [Knot evaluation record](../2026-09-02/2026-06-12_knot_evaluation_export_plan.md#boundary-ruling)
  keeps `BlockEvaluator` thin and evaluation output derived. Inker moved to
  Mere; this is architectural precedent, not a dependency on the historical
  Genet paths. The lesson is to keep a block's source, execution authority,
  and rendered result separate.
- [Genet's page Wasm](../../2026-11-25_webassembly_pages_plan.md) is the JavaScript
  `WebAssembly` API backed by a shared [wasmi store and bridge](../../../components/genet-wasm/src/lib.rs#L5).
  It does not provide native Component Model admission or an authoring API.
  The Genet plan named [component model](../../2026-10-20_component_model_plan.md)
  concerns HTML custom elements, a different use of the term.

### Second pass (2026-12-05)

Each line was read in the tree on this date.

- **HTML byte ranges cannot come from the dependency as it stands.** html5ever
  0.40.1's `TokenSink::process_token(token, line_number)` passes a line number
  and nothing finer; `TreeSink` receives `set_current_line`. Carrying
  provenance "from the parser through lowering" therefore means changing or
  replacing the tokenizer. Ruled as D5.
- **Genet has no Djot parser; Inker has two.** `ENGINE_NEMATIC_KNOT_DJOT` in
  [engine ids](../../../components/shared/document-session-api/src/engine_ids.rs#L65)
  is a name only. The lightweight formats are parsed in Inker:
  `inker/crates/nematic/nematic` lowers Djot, Markdown, gemtext and the rest
  of the smolweb to Inker `Block`s (`src/knot/djot.rs`), and
  `inker/crates/nematic/illume` already builds range-carrying Djot blocks and
  trees from Jotdown's offset events (`src/blocks.rs`, `src/tree.rs`). Knot
  takes `illume` from Inker and splices exact Djot source slices at block
  boundaries in `knot-editor/crates/knot-sync/src/knot/djot_merge.rs`. Inker
  and Knot both already depend on Genet's shared crates
  (`document-session-api`, `layout-dom-api`, `genet-scripted-dom`). Nematic's
  Djot output is an Inker document laid out on `document-canvas`; it is not a
  Genet DOM. D1 names Djot first and this plan assigns no work outside Genet.
  Ruled as D6. (The first writing of this line searched Mere, Knot and Graphshell
  and missed Inker.)
- **html5ever conforms; positions are outside the standard.** The WHATWG
  tokenizer defines tokens and never asks an implementation to keep where
  they came from, so a conforming parser may drop that.
- **Upstream byte tracking is stalled and too coarse** (read through `gh`,
  2026-12-05). html5ever issue 734 and pull request 745 are open. 745 adds
  `set_current_byte(offset)` behind a `source-positions` feature: one offset
  per token, the token's start, with no end and nothing per attribute. It
  counts bytes consumed from `BufferQueue` and leaves callers to correct for
  `push_front`, so script-written input is counted unless the caller
  retreats. It is 648 added lines over 20 files, bundles an unrelated
  `xhtml-self-closing` feature, conflicts with `main`, and carries a
  maintainer's changes-requested review ("looks pretty invasive") from
  2026-06-30; the maintainer's last word, 2026-09-23, was an intention to
  look again. It does not supply D1's attribute-value ranges even if merged.
- **`html5gum` has the spans and lacks the tree-builder path** (same read).
  0.9.2, MIT, pushed 2026-12-01. `Span<usize>` is a byte range over its
  reader's input. A custom callback receives separate spans for tag start,
  attribute name, attribute value, text, comment and doctype; its default
  emitter merges an attribute's name and value into one span. Its
  `tree-builder` feature targets html5ever 0.29 where Genet uses 0.40,
  discards every span, passes a constant line number, leaves script
  suspension as a `TODO`, and reaches `todo!()` on escaped script data. Using
  it under a scripted document means writing our own bridge to html5ever
  0.40's tree builder, including the pause for `document.write`.
- **Token extent is the join D3 needs.** D3 keeps a script-free parse beside
  the live tree with each parsed node tied to the live node it produced. If
  the live parse and the script-free parse run the same tokenizer and both
  report a primary-stream byte extent per token, the extent joins them. A
  second tokenizer used only for the script-free parse leaves the live side
  without that key.
- **Two more script contracts exist beside the engine seam.** Inker's
  `BlockEvaluator` (`inker/crates/inker/inker/src/document/evaluate.rs`)
  evaluates a fence to output under an operation budget. Inker's
  `script-didge` implements it on Didgeridoo and adds a command lane
  (`crates/script/didge/src/command.rs`): a script calls `command(id, bytes)`
  against a set the host offered and the result is a `hest::batch::Batch`
  (`graphshell/crates/hest`), "data, never execution or permission". Each
  call runs in a fresh Lua state under fuel, string and heap limits.
- **Livery records no source positions.** [`parse_rule_list`](../../../components/livery/src/stylesheet.rs#L1555)
  walks a byte cursor over the comment-stripped copy, so offsets exist at
  parse time and are dropped. [`css_comments`](../../../components/livery/src/css_comments.rs#L12)
  already builds the list of removed ranges, which is the stripped-to-original
  offset map. [`StyleRule`](../../../components/livery/src/stylesheet.rs#L746) keeps
  `selector_text` and `declaration_text`. [`MatchedDeclaration`](../../../components/livery/src/cascade.rs#L1509)
  carries origin, layer, specificity, `source_order` and `source_url`, with no
  sheet key or declaration occurrence. The `source_url` there exists to
  resolve a winning image URL against its sheet's base; it is narrower than
  the first pass implied.
- **A live patch path already exists on the script-free session and is
  expensive.**
  [`apply_host_mutations`](../../../components/shared/document-session-api/src/session_engine.rs#L1206)
  takes `HostTarget::Node(u64)` or an id with set/remove attribute, set text,
  append, insert and remove operations, and Ortet drives it with `--mutate`
  and `--timing-json`. The [3D transforms plan](../../2026-09-12_css_3d_transforms_and_first_frame_plan.md)
  measured any host mutation as a full-document geometry rebuild: 6.01 s of
  work per mutating frame at 50,000 elements after its lane F. No number
  exists for authoring-sized documents. There is no host seam to replace a
  stylesheet's text or to rebind a listener.
- **Half of the visual-to-source text mapping exists.**
  [`text_position_at_point`](../../../components/genet-livery/src/layout/query.rs#L766)
  returns a node and a byte offset in its DOM text, and
  [`caret_rect`](../../../components/genet-livery/src/layout/query.rs#L755) goes
  back. The missing leg is DOM-text byte to source byte across character
  references, newline normalization and the document encoding.
- **An inspector substrate exists.** `DocumentSession::inspect` returns the
  [`ContentReport`](../../../components/genet-render/src/inspect.rs#L5) Mere's
  content pane and Pelt's inspect tile read. `client_rects(node)` backs
  script geometry in [the scripted lane](../../../components/genet-scripted/livery.rs#L2418).
- **A non-JavaScript engine is already behind the script seam.** Didgeridoo
  (`merely-made/didgeridoo`) is our Lua engine. Its
  [engine backend](../../../components/script-engine-piccolo/lib.rs#L5) implements
  `script_engine_api` with host functions, node reflectors and a host-promise
  bridge. The backend's crate and the fork's package still carry the upstream
  name; see the open question on how far the rename goes. Neither Lil nor Python has an engine
  in the tree.
- **wasmi is built with core-Wasm features only** (`std`, `stable`,
  `validate`, `auto-dispatch`, `simd`, `memory64` in
  [`genet-wasm`](../../../components/genet-wasm/Cargo.toml#L11)). Whether wasmi can
  host a Component Model guest was not checked here; the third pass below
  found it already ruled.
- **Nine of the ten Genet files a lane would touch hold line-ceiling
  exceptions** (3,717 lines in `genet-scripted/livery.rs`, 4,862 in
  `genet-scripted/document.rs`, 1,816 in `session_engine.rs`). New code goes
  in new modules; a lane does not grow an excepted file.

### Third pass (2026-12-06): Graphshell's script worlds

Read at Graphshell `185c00cf`. The second pass looked for script contracts
in Inker and `hest` and missed Graphshell's script host.

- **The contracts already exist as Component Model worlds.**
  `graphshell/host/crates/script/wit/world.wit` (package `mere:script@0.1.0`,
  723 lines) defines `app-core` (L227), `document-core` (L242), `block-guest`
  (L390), `parser-guest` (L441), `viewer-guest` (L483), `authority-guest`,
  `causal-authority-guest`, `projection-provider`, `settings-provider` and
  `app-settings`. A world lists what the guest is handed (imports) and what
  it answers (exports); an interface a world does not import is unreachable.
  `graphshell/crates/graphshell-endpoint/wit/world.wit` is a byte-identical
  copy, published to dependants' build scripts through `links` metadata.
- **`document-core` is the Command contract for documents.** The guest
  imports `log`, `caps`, `net` and `document-host.inspect(query)`, which
  returns a copied snapshot of the whole document or one subtree. It exports
  `activate`, `handle-event(event) -> result<apply-batch, turn-error>` and
  `deactivate`. `apply-batch` (L107) is an expected revision and a list of
  mutations, applied atomically. `turn-error` (L112) is a revision conflict,
  an unknown node or a refusal. `node-id` is a `u64` whose comment matches it
  to Genet's `NodeId`.
- **A host for it runs on Genet's DOM today.**
  `graphshell/host/crates/script/document-host` (3,015 lines) owns a Wasmtime
  51 engine and one store per script, with a memory cap, an epoch deadline
  and a per-turn fetch budget (`src/script.rs`). `src/dom_view.rs` projects a
  live `ScriptedDom` into view nodes and applies mutations through
  `LayoutDomMut`, checking `is_live` first. Graphshell depends on
  `genet-scripted-dom`. Nothing in Genet names `mere:script`.
- **D3's parsed-to-live map has a working precedent.**
  `document-host/src/page.rs` runs a mod on a copy of the page: `inner_html`
  reparsed into a fresh `ScriptedDom`. `PageLink` (L61) maps copy nodes to
  page nodes by a parallel walk and refuses when kind, tag, text or child
  count differ. Each turn is translated into `HostMutation`s applied through
  a `PageSurface` (L33). A turn is refused when the page's mutation count
  moved by anything but the mod's own replays (L102). D3 needs more than
  this: it must keep working after a script has changed the page, which this
  path refuses.
- **wasmi is closed for guests.** `graphshell:guest-runtime D13` (Mark,
  2026-11-23, "Close it (Recommended)"): no Canonical ABI layer is built for
  wasmi, guests stay components on Wasmtime, and wasmi remains only the
  backend of Genet's `WebAssembly` object, which needs core modules. D12
  keeps the browser's own engine as the web route, with Wasmtime on Pulley as
  a working second. The plan is
  `graphshell/design_docs/graphshell_docs/implementation_strategy/2026-11-21_guest_runtime_plan.md`.
- **`document-core` is narrower than D7's handler call.** Its mutations
  (L98) are `set-text`, `remove`, `insert-before` and `append-child` of a
  `{kind, text}` block. It has no attribute operation, where
  `HostMutationOp` has `SetAttribute` and `RemoveAttribute`. Its `event`
  (L78) is two strings, `kind` and `payload`, with no target node and no
  binding key. It returns no verdict, so a handler cannot cancel or
  delegate. The guest may hold state between `activate` and `deactivate`,
  where D7 asks for fresh state per call. It has one thing D7's sketch
  lacked: the expected revision on the batch.

### Fourth pass (2026-12-06): a review against the tree

Mark supplied a review of this plan made against Genet, Graphshell and
Inker. Each claim below was re-checked in the code before it was recorded,
and all of them held. Corrections are marked on the lanes; the choices they
open are in Open design questions.

- **Host mutations work on the script-free session only.**
  `apply_host_mutations` is implemented by `LiveryDocumentSession`
  ([livery.rs](../../../components/genet-documents/src/engines/livery.rs#L2433))
  and nowhere else. The scripted session takes the trait default,
  `SessionError::Unsupported`
  ([session_engine.rs](../../../components/shared/document-session-api/src/session_engine.rs#L1206)),
  which Ortet reports as `mutation_unsupported`. Turnstone's live
  `PageSurface` says so in code: "a page binding is made only on a Livery
  session" (`turnstone/src/mod_projects/page.rs`). The second pass's "a live
  patch path already exists" and the third pass's precedent for D3's map are
  both true only of pages with no script. Wiring it into the scripted session
  is engine work: a host write bypasses the `[CEReactions]` wrappers, so it
  must queue mutation-observer records, run custom-element reactions,
  re-evaluate a changed `<style>`, and tell a default-attribute edit from
  dirty form state.
- **`HostMutationOp` cannot move a node, insert a subtree or report what it
  made.** Every insertion mints a node. There is no reparent of an existing
  `NodeId`, though `ScriptedDom::move_before` exists
  ([lib.rs](../../../components/genet-scripted-dom/lib.rs#L2325)) and records one
  `DomMutation::Moved`. `HostNewNode::Element` is a tag, a class and text.
  `HostMutationReport` returns three counts and no new node ids, and targets
  resolve against the tree as it was before the batch. A reordered keyed
  list that keeps form values (B3) and a region carried when it moves (D12)
  both need a move.
- **`capture.rs` is not the record D3's third step named.** It is a file
  writer gated on `GENET_DOM_CAPTURE_DIR`, absent in a normal run.
  `ScriptedDom`'s in-memory mutation list is drained at the end of each
  painted frame ([livery.rs](../../../components/genet-scripted/livery.rs#L905)),
  and the parser's own insertions go through the same stream as a script's.
  `DomMutation::CharacterDataChanged` carries the node and no old text. D3
  needs a record of its own: a mark per arena node, set by any mutation that
  is neither the parser's nor reconcile's. The capture journal cannot invert
  a change, so it is not an undo source. Under D3, undo is a reconcile to the
  previous source revision.
- **html5ever never sees file bytes.** `decode_html_document`
  ([html_encoding.rs](../../../components/genet-scripted-dom/html_encoding.rs#L56))
  strips the BOM and decodes to an owned `String` before `push_source`
  ([parser.rs](../../../components/genet-scripted-dom/parser.rs#L617)) feeds the
  tokenizer, and `split_after_tags` cuts that string further when custom
  elements are active. Token offsets are in decoded UTF-8, so B1 needs A5's
  map.
- **A token's bytes do not always decode to what the tree stores.** The tree
  builder drops a duplicate attribute, strips the first newline of `pre`,
  `textarea` and `listing`, merges foster-parented text across a table row
  into one node (`append_parser_text`,
  [parser.rs](../../../components/genet-scripted-dom/parser.rs#L393)), adjusts
  foreign attribute names, and merges attributes from a stray `html` or
  `body` tag (`add_attrs_if_missing`, L453). Input preprocessing folds
  carriage returns into line feeds and the tokenizer turns NUL into U+FFFD.
  One DOM text node can hold pieces that are not adjacent in the file.
- **The token-extent join can be lost partway through a file.** A script
  that writes an unclosed tag or `<!--` through `document.write`, or that
  defines an element with `disabledFeatures: ['shadow']`, leaves the live
  parser in a different state from the script-free parse for the rest of the
  primary stream. From that token on the two parses do not share extents.
- **CSS ranges are harder than A2 and A3 assumed.** A removed comment is
  sometimes replaced by `/**/`
  ([css_comments.rs](../../../components/livery/src/css_comments.rs#L24)), so the
  map is not deletions only, and a comment can sit inside a value. A
  shorthand expands at parse into several declarations, and custom
  properties are kept in a separate list
  ([cascade.rs](../../../components/livery/src/cascade.rs#L1389)), so a stored
  declaration has no one-to-one authored occurrence. Inline `style` never
  reaches `Stylesheet`. No rule parser reads `@layer`: every rule is
  `CascadeLayer::Unlayered`
  ([stylesheet.rs](../../../components/livery/src/stylesheet.rs#L1660)).
- **Rust never holds a JavaScript listener.** Listener functions live in
  realm-private WeakMaps keyed by wrapper and id
  ([lib.rs](../../../components/script-runtime-api/lib.rs#L3351)), and the `__ev`
  hooks are deleted from the global at bootstrap. `genet-events` holds
  `(Owner::SCRIPT, token)`. Rebinding needs a new native-to-script hook and a
  rule for what `removeEventListener(oldFn)` does afterwards. Nothing ties a
  timer or a promise reaction to the listener that scheduled it, so B4's
  completion condition cannot be met in the crates it names.
- **No session has both halves a JavaScript-free handler needs.**
  `genet-documents` does not depend on `genet-events`, and
  `LiveryDocumentSession` handles clicks and forms itself: it applies host
  mutations and cannot dispatch. The scripted session dispatches and cannot
  apply them. Its `ScriptInvoker` already carries
  `foreign: Option<Rc<RefCell<Box<dyn Invoker>>>>`
  ([events.rs](../../../components/script-runtime-api/events.rs#L240)), called for
  listeners that are not `Owner::SCRIPT` in the same capture and bubble
  walk, with a re-entrant call skipped by `try_borrow_mut`. B5 builds on
  that hook.
- **The draft-editor case does not run on Command as specified.** In
  JavaScript, `clear` dispatches `beforeclear` in the middle of its own call
  and branches on the result. A Command handler cannot re-enter dispatch,
  the world has no command that raises an action or gates the commands
  after it, and a nested dispatch run after the handler returns gives a
  sequential trace where JavaScript's is nested. B5's recut also dropped
  `Verdict::Delegate`, which has no meaning in a capture and bubble walk.
- **Cambium does not host document sessions.** `cambium-rootstock` depends
  on `genet-scripted-dom`, `genet-livery`, `sprigging` and `meristem` and
  drives a `ScriptedDom` directly; it does not depend on `genet-documents`.
  Component model P2 is the JavaScript `customElements.define` upgrade path,
  which a frame without JavaScript never uses. Slots already project
  through declarative shadow roots (`shadowrootmode`,
  [parser.rs](../../../components/genet-scripted-dom/parser.rs#L511)).
- **An unkeyed element has no identity across a reopen.** Taproot's
  `authored_key` reads `data-key`, `data-tabkey` or `id`
  ([lookup.rs](../../../components/taproot/lookup.rs#L120)). An element with none
  of them has nothing in the file's bytes that outlives close and reopen.
- **Six more touched files are over the line ceiling:** `stylesheet.rs`
  1,934, `cascade.rs` 1,894, `parser.rs` 1,012, `html_encoding.rs` 883,
  `genet-documents/src/engines/livery.rs` 3,180 and `scripted.rs` 866.

### Fifth pass (2026-12-06): facts behind the open questions

- **Cambium already dispatches through `genet-events`.** Its listeners live
  in a `genet_events::Registry` under `CAMBIUM_OWNER`
  (`graphshell/host/crates/cambium/cambium/src/events.rs`), the walk is
  `genet_events::dispatch` (`runner.rs` L271), and a click goes
  `runner.dispatch_click` then `default_prevented`
  (`cambium-rootstock/src/input.rs` L125). An authored handler is one more
  owner in the same registry, on Cambium's tree and on the Livery session
  alike.
- **Genet's Lua backend is already the package `genet-didge`.** Only its
  directory is `components/script-engine-piccolo`. The fork's own package is
  `piccolo` 0.3.3 with upstream's `repository` field, taken by git in three
  manifests (Genet, Inker, Knot). crates.io also carries a `piccolo` 0.3.3.
- **html5ever 0.40.1 comes from crates.io** and only `genet-scripted-dom`
  and `genet-static-dom` name it in Genet. Turnstone, Inker and Knot resolve
  0.40.1 too. A `[patch]` applies only in the workspace root that declares
  it, so a fork Genet's code relies on must be a direct dependency.
- **`DocumentSession` has 55 methods** and hands out no sub-capability;
  `inspect` returns an optional report.
- **Nothing in the event code carries a listener generation.**
- **Inker already depends on `layout-dom-api` and `genet-scripted-dom`.**
  Nematic's Djot module (`knot/djot.rs`, jotdown 0.10) lowers to Inker
  blocks, not to a DOM.
- **Wasmtime 51's `Config` has switches for threads, GC and exceptions**
  (`config.rs` L1040, L1124, L1478). Whether Pulley supports each was not
  checked.
- **Tabard holds no layout.** `graphshell/host/crates/system/tabard` turns
  Tinct seeds into DTCG tokens and a Livery stylesheet, with a theme library
  store and portable JSON.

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
[owner and callback token](../../../components/genet-events/registry.rs#L35)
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
the host's normal focus fallback. A rebind changes what later dispatches call
(D19). A timer or promise the old handler already scheduled runs its old
closure and is not marked. An unrelated source edit does not invalidate pending
work on unchanged bindings.

### Source changes against a tree scripts have changed (D3)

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
   live-tree operations. A mark per arena node, set by any mutation that is
   neither the parser's nor reconcile's, tells a parsed node whose live node
   a script has since removed or reparented. An operation on such a node is
   reported as not applied, with that reason. The source change stands
   either way. The operations are applied through `LayoutDomMut` (D13),
   which can move a node and returns the ids of the nodes it makes.
4. A typed intention is the same path with the diff predicted in advance. The
   predicted operations must equal the diff of the reparse, or the edit is
   refused.

Cost: a second tree per source-backed document. A changed script body is
never re-run by this path. Replacing behavior has three sizes, and the plan's
retention language should name which one it means each time:

| Size | What is replaced | What survives |
| --- | --- | --- |
| Markup or style patch | Nodes, attributes, declarations | Everything the DOM and the script heap hold |
| Listener rebind | The callable behind one `(Owner, token)` | The heap, other listeners, pending work on unchanged bindings |
| Script re-evaluation | A whole script or module | Only state the handler declared, migrated or reset under the owner's policy |

"Retain state by compatible object, instance, and field identity" above
describes the third size only. No engine in the tree has declared handler
state, so that row has no implementation path yet.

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

### Script contracts

Three contracts already exist in the stack. They differ in what the guest
holds while it runs, and that is what decides which languages fit.

| Contract | Exists as | Guest holds | Guest returns | Writes happen |
| --- | --- | --- | --- | --- |
| Evaluate | Inker's `BlockEvaluator`; `script-didge`'s `LuaEvaluator` | Source text and an operation budget | Output to render | Never |
| Command | `script-didge`'s command lane over `hest::batch`; Graphshell's `document-core` world, hosted on Wasmtime by `document-host` (third pass) | The offered command set and a context | A batch of `(id, argument bytes)`, or of id-targeted mutations at an expected revision | After return, by the host, which rechecks authority |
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
enum Verdict { Proceed, Cancel }
struct HandlerReturn { verdict: Verdict, commands: Batch }
```

- The call is synchronous and budgeted and cannot suspend, which is the
  rule under Dispatch and host access. Later work is a new call.
- Reads are synchronous host operations on handles the owner granted. Every
  write is a command applied by the host at the turn boundary, so each one
  is in the trace and in the undo unit without the guest's help.
- Preparation "without live writes or external effects" becomes: run the
  handler and do not apply its batch.
- A verdict has no delegate case (D22). Handing an action to another scope
  is a `Raise`.
- No command changes style (D24). A handler toggles a class or sets the
  `style` attribute through `Mutate`.
- A handler returns no source patch (D25). Its batch is live state, marked
  as a script change under D3.
- A handler with a fresh state per call has no heap to retain. Rebinding it
  is replacing a compiled chunk or module, and the third row of the
  replacement table does not arise for it.
- Nested dispatch (D15): `clear` returns a batch holding a command that
  raises `beforeclear`, followed by the commands that wipe the draft, which
  apply only if `beforeclear` was not canceled. The host runs the nested
  dispatch while applying, as a child of that batch in the trace. The
  handler is called once. Illustrative:
  `enum Command { Mutate(HostMutation), Raise { action, payload, then: Vec<Command> } }`.
  A trace is the same as the JavaScript version's when its events, their
  order, targets and verdicts match; where the nested span hangs differs.

How each engine reaches it:

| Engine | Path | New code |
| --- | --- | --- |
| Didgeridoo | `script-didge`'s command lane, run host side as Graphshell's `command-packs` does today, held to the widened world's shapes (D10): read functions, a returned verdict and document mutations | Small; the sandbox, limits, grant checks and fresh state per call exist |
| Wasm | A `document-core` component on Wasmtime through Graphshell's `document-host` (D9), with the world widened by what D7 adds. The core module on wasmi this plan first proposed is withdrawn | The world's additions and their host half; an instance per call or a reset between calls (D11) |
| Lil | An interpreter with `eval`, a few host functions and a list return | A new interpreter, with no DOM surface to build |
| Python | The same three needs | A new engine dependency, with its licence and one-version review |
| JavaScript | Embed for web content. An authored JavaScript handler may also be called through Command | None for Embed |

A language that can evaluate, call a few host functions and return a list
fits Command. Only a language that must hold live objects needs Embed.

Against `document-core` as it stands, D7's handler call adds five things: a
target node and a binding key on the event, a verdict on the return,
attribute mutations, a `contract` field on the binding, and fresh state per
call as a host policy (D11). `document-core` adds one thing to the sketch
above: `HandlerReturn` should carry the revision its batch expects. Whether
these widen `document-core` or become a new world beside it, and what
version `mere:script` takes, returns to Mark in Graphshell.

Genet's part under D10 is three seams and no handler types:

- **Dispatch.** A host registers a callback for a binding key. `genet-events`,
  wired into the script-free session (D14), calls it synchronously during
  dispatch with the action name, the target as a `HostTarget::Node` id and
  the payload bytes, and takes back proceed or cancel. The callback cannot
  re-enter dispatch; a nested action is a gated command the host raises
  while applying the batch (D15). The scripted session's existing `foreign`
  invoker is the same seam for a page with JavaScript, unused until that
  session takes host mutations.
- **Trace.** A4's record of each invocation, which is what makes a
  Didgeridoo run and a Wasm run comparable with the JavaScript one.
- **Reads and writes.** A7's reads, and `apply_host_mutations` for the batch
  the host applies at the turn boundary.

Under D11 the third row of the replacement table above concerns page
JavaScript only. An authored handler has no heap to migrate.

The world's mutation list is behind what Genet already applies. `mutation`
has four cases and a new node is a `{kind, text}` block. `HostMutationOp`
has eight: it adds `SetAttribute`, `RemoveAttribute`, `RemoveLastChild` and
`AppendNode`, and `HostNewNode` makes an element with a tag and class, a
text node or a comment. Catching the world up to that is the first
widening; a handler that cannot set an attribute cannot toggle a class or
set `hidden`.

A batch of mutations changes the running tree and is gone on reload. A
durable edit is a different return: a `Patch` against a source file at a
base revision, addressed by `AuthoredKey`, which then reaches the tree by
D3's reconcile. `document-core` has only the first. Whether an authored
handler may return the second is an open question below.

### Frames as documents (D12)

An authored application frame is a source file: HTML for structure, CSS for
layout, custom elements for the regions an application fills. It is edited
while the application runs, by the same path as any other document here.

| Part | Supplied by | State today |
| --- | --- | --- |
| Frame source and its edits | This plan: splices (D1), reconcile (D3) | Lanes A1 to B3 |
| Regions the application fills | Slots in declarative shadow roots (`shadowrootmode`), which the parser builds with no JavaScript | Exists; the component model plan's P2 is the JavaScript upgrade path and is not needed |
| Content inside a region | Cambium, which lowers Meristem view structure into Genet's DOM and custom-leaf seams (`graphshell/design_docs/cambium_docs/technical_architecture/2026-09-03_cambium_architecture.md`) | Cambium drives a `ScriptedDom` directly; the frame file is parsed into that tree (D16), which is new |
| Theme | Tabard seeds and modes as custom properties (`--tabard-font-*` today) | Tabard holds no layouts |
| Behaviour | Authored handlers on the Command contract (D7, D10, D11) | Needs application actions beside document mutations |

Invariants:

- Region content is the application's, not the frame's. It has no pieces in
  the frame's source, so reconcile treats it as it treats script-made nodes:
  never matched, never removed, and carried when its region moves.
- A frame holds no application state (D11). Replacing a frame's source or a
  handler loses nothing the application did not put in the document.
- A frame handler reaches the application through actions, the envelope
  `app-core` already emits, and never through Cambium's own types.

What Cambium must host, each a dependency in Graphshell and not a Genet
lane: parsing a frame file into the `ScriptedDom` it drives (D16), under an
owner that issues file keys and revisions; mounting Meristem view output
into named regions; calling reconcile's core on that tree when the file
changes; routing input to a frame handler and its actions back to the
application; and exposing the frame to authoring reads.

## Feature targets and done-conditions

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
  native authored-action tests separately assert lookup, delegation, and default
  ordering. Include canceled checkbox restoration, refused `beforeinput`, and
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

## What owning the stack allows

A browser's devtools reach the engine through a remote protocol and a
separate overlay. Here the tokenizer boundary, cascade, selector matching,
layout, event dispatch and paint are library calls in one process on one
device. Each line below names a use the plan should claim and the code it
stands on.

- **Dispatch traces without touching an engine.** `dispatch` takes any
  [`Invoker`](../../../components/genet-events/dispatch.rs#L58). A wrapping
  invoker records every listener run, in order, with its `(Owner, token)`,
  phase, target, and whether it canceled or stopped propagation, then
  forwards. Bole, Vano and Didgeridoo get the same trace. This is the "which
  bindings actually ran" record, and it costs nothing when not installed.
- **An exact answer to "why this value".** The cascade already sorts
  `MatchedDeclaration`s. Given a sheet key and declaration occurrence on each,
  a query returns the winner and every loser for a property with the reason
  it lost (origin, layer, specificity, order), each with its source pieces.
  Editing "the winning declaration" and offering "its real sources" for a
  `var()` or shorthand both read from that one list.
- **Effects of an edit before it is applied.** Layout is a function call, so
  a candidate revision can be laid out off screen and its fragment tree
  compared with the current one. "Report effects beyond that scope" becomes
  a list of nodes whose boxes moved or resized, computed rather than guessed.
- **Guides in the document's own frame.** Box model outlines, flex and grid
  lines, the caret and drop targets come from the same fragment tree the
  frame was painted from and are drawn in the same pass on the shared wgpu
  device. They cannot lag the document by a frame or disagree with it under
  a transform. The last good mount and a candidate can be painted side by
  side as two textures.
- **Recorded sessions from the capture journal.**
  [`CapturedNodeId`](../../../components/genet-scripted-dom/lib.rs#L107) journals
  already replay onto an arena or refuse, so a recorded authoring session is
  a test fixture. The journal is forward-only and is not an undo source.
  Under D3, undo is a reconcile to the previous source revision.
- **One authored destination for pointer, keyboard and assistive
  technology.** Taproot's `authored_key` and `opaque_address` let a host
  lookup return the owner's address for a role-and-name match, so selecting
  by accessible name and clicking resolve to the same authored object, and
  a probe can drive authoring without coordinates.
- **Runtime neutrality tested today.** Three engines sit behind
  `script_engine_api`. A binding installed from Lua and from JavaScript
  against the same authored object exercises the claim with code in the tree.
- **A corpus for byte preservation.** `Code/crates/wpt` holds 73,135 `.html`
  and 588 `.css` files. For each: pieces tile the file, every piece decodes
  to what the parser stored, and a no-op patch returns identical bytes. That
  is a mechanical gate over real, hostile source.

## Lanes

Each lane is sized for one subagent with a mechanical done-condition. The
model column is the cheapest tier expected to finish it; lanes marked opus
carry design judgment and are not for a cheaper agent. Lanes that share a
crate run one after another. At most three run at once, each in
`Code/worktrees/genet-<lane>` with target `C:\t\cargo-targets\genet-<lane>`,
and nothing reaches `main` before its gates pass in that checkout.

Every brief carries: D1 and D2 quoted; its done-condition from the table;
the current source and licence policy from `LICENSES.md`, with no downloads;
the 600-line ceiling and the rule that excepted files do not grow; `cargo
check` before tests, no `--locked`, at most three cargo builds; no new
design docs; a screenshot through Ortet when the change is visible; and stop
and return at any choice with more than one defensible answer.

| Lane | Model | Touches | Needs | Done when |
| --- | --- | --- | --- | --- |
| A1 Splice code (D6) | haiku | new crate in `components/shared` | none | The `Patch` invariants above hold under property tests, including BOM, mixed line endings, multi-byte boundaries, same-offset insertions and stale `expect`; a no-op patch reports zero writes. No Genet dependency. |
| A2 CSS source ranges | sonnet | `livery`: new module beside `stylesheet.rs`, `css_comments.rs` | none | Every rule and declaration records original-byte ranges for prelude, name, value and priority, mapped through the comment edits. Over the 588 WPT `.css` files and Livery's fixtures the ranges are sorted, disjoint and in bounds, and each value slice reparses to the stored declaration. Livery's suite keeps its count with zero new failures. The comment map covers `/**/` replacements and comments inside a value. A shorthand keeps one authored range for the declarations it expands to, and custom properties are covered. Inline `style` is outside this lane. |
| A3 Cascade explanation | sonnet | `livery/src/cascade.rs` callers, `genet-livery` query module | A2 | `MatchedDeclaration` carries sheet key and declaration occurrence. A query returns, for a node and property, the ordered candidates, the winner and each loser's reason. Tests cover origin, specificity, order, `!important`, inheritance, a shorthand and `var()`. Computed values unchanged. Layers wait on `@layer` parsing, which no rule parser has. A shorthand's candidates point at its one authored occurrence. |
| A4 Dispatch trace | sonnet | `genet-events`: new module | none | A wrapping `Invoker` records order, `(Owner, token)`, phase, target, cancel and stop for each listener, links a nested dispatch to the invocation that started it, and records the activation default. Tests cover capture and bubble order, `once`, removal during dispatch, cancel and a nested cancel. Existing dispatch tests unchanged. |
| A5 Encoding byte map | sonnet | `genet-scripted-dom`: new module beside `html_encoding.rs` | none | Decoding also yields a decoded-offset to original-byte map. UTF-8 without errors is the identity map. A malformed sequence maps to its original bytes and is marked not editable. Replacement text encodes back in the document's encoding or the edit is refused. Covered for UTF-8 with BOM, UTF-16 LE and BE, windows-1252 and Shift_JIS. |
| A6 Stylesheet replace | sonnet | `genet-scripted`, `genet-documents`: new modules; one capability method | A2 | A host replaces one author sheet's text by sheet key on a live session. Focus, form values, scroll and timers survive. An invalid sheet leaves the last good one applied and returns diagnostics. Shown on both scripted engines and the script-free Livery session. |
| A7 Authoring reads (D20) | sonnet | `document-session-api`: new module with the trait and one accessor; lane impls | none | A separate trait, returned by one `DocumentSession` method or nothing, gives the node under a point as a `HostTarget::Node` id, a node's margin, border, padding and content quads after transforms, and the DOM text position under a point. The functions underneath take a `ScriptedDom` and are callable with no session. `DocumentSession` gains no other method. |
| A8 File owner for Ortet | haiku | `ports/ortet`: new module | none | A local-file owner issues file keys and revisions, stages on the same volume, refuses a save whose expected revision is stale, acknowledges per file, and writes nothing for an unchanged file. Tests cover a stale revision, a failed write beside a successful one and an edit made during a save. |
| A9 Mutation cost at authoring sizes | haiku | none (measurement) | none | Ortet `--mutate --timing-json` at 500, 2,000 and 10,000 elements for one attribute, one text and one child mutation, on the Livery session, the only one that takes host mutations today. One Findings line with the work per mutating frame at each size. |
| A10 Engine writes on a scripted page (D13) | opus | `genet-scripted`: new module | none | A write the engine makes for reconcile on a page with JavaScript queues mutation-observer records, runs custom-element reactions, re-evaluates a changed `<style>`, and leaves dirty form-control state alone when a default attribute changes. One test for each on Bole and on Vano. |
| B1 HTML token ranges (D5, D17, D18) | sonnet | patch-only html5ever fork under `mark-ik`, cut at the 0.40.1 release commit and named by branch in Genet's manifests; `genet-scripted-dom`: new module | A5 | Every start tag, end tag, attribute name, attribute value, text run, character reference, comment and raw-text body the tokenizer consumes from the primary byte stream has a `Piece`. `document.write` input and parser-inserted elements have none. Over the 73,135 WPT `.html` files pieces tile each file and decode to the tokenizer's values; a piece whose tree value differs carries the reason. After the first token whose extents differ between the live and script-free parses, pieces carry no range and name the reason; a test writes an unclosed tag through `document.write`. The WPT parsing directories show zero `pass -> anything else`. |
| B2 HTML text map | sonnet | `genet-scripted-dom`: new module | A5, B1 | A DOM text byte offset maps to a source byte and back across character references and newline normalization. One rendered run built from several pieces resolves each caret position to one piece. |
| B3 Reconcile (D3, D13) | opus | `genet-scripted-dom`: new modules for the core over `LayoutDomMut`; one capability method in `document-session-api`; session wiring | A1, B1; A10 for a scripted page | The four steps under "Source changes against a tree scripts have changed", applied through `LayoutDomMut` with a per-node script-change mark. The core takes a `ScriptedDom` and needs no session, so Cambium can call it. Tests cover a script-removed node, a script-moved node, a reordered keyed list that keeps per-instance form values through a move, and a typed intention whose prediction disagrees with the reparse. |
| B4 Listener rebind and binding map (D19, D26) | opus | `script-runtime-api/events.rs` and the listener bootstrap in `lib.rs`, `genet-events` | A4 | An owner-issued binding key maps to `(Owner, token)` per mount and handler generation. Rebinding swaps the callable in place on Bole and Vano. The next dispatch calls the new function, and A4's trace records the generation of each call. A timer the old function scheduled runs its old closure. After a rebind, `removeEventListener` with the old or the new function removes the listener and `addEventListener` with either is a duplicate; a function that has been collected leaves no entry. An old trace cannot open the new definition. |
| B5 Event dispatch on the Livery session (D10, D14) | opus | `genet-documents`: new module beside `engines/livery.rs`; `genet-events` | A4; the binding map from B4 | The script-free session dispatches click, input, `beforeinput`, change and submit through `genet-events` with capture and bubble. A host registers a callback for a binding key and gets the action name, target node id and payload, and returns proceed or cancel. A canceled checkbox click restores, and a canceled `beforeinput` leaves the text. A callback that re-enters dispatch is refused. A4's trace records each call. Existing Livery interaction tests keep their results. No handler types are defined in Genet. |
| B6 Widened handler world (D10) | set by Graphshell | `graphshell/host/crates/script/wit/world.wit` and `document-host`, under Graphshell's own plan | widen or new world, and the `mere:script` version, return to Mark there first | Outside this repository. The world carries a target node, a binding key, a proceed-or-cancel verdict (D22), the expected revision, every `HostMutationOp` case with `HostNewNode`'s three node kinds, and D15's command that raises an action and gates the commands after it. It has no style command (D24). |
| B7 Didgeridoo handlers (D4, D10, D11) | set by Graphshell and Inker | `command-packs`, `script-didge` | B5, B6 | Outside this repository. The draft-editor case runs with `clear` and `protect` in Lua on a Livery session in a host above Genet. The trace has the same events, order, targets and verdicts as the JavaScript version's from A4 (D15). A handler that exceeds fuel, string or heap limits returns no batch. |
| B8 Wasm handlers (D9, D11, D15) | set by Graphshell | `document-host` | B5, B6 | Outside this repository. The same case as a `document-core` component on Wasmtime, with an instance per call or a reset between calls. Same trace. A trap, an unoffered command and a stale handle each return no batch. |
| B9 Guides in Ortet | sonnet | `ports/ortet` | A7 | Ortet paints the selected node's box model and the caret from A7's reads in the document's frame. Screenshot under a CSS transform. |
| B10 Djot adapter (D6) | set by Inker | `inker/crates/nematic` (`illume`, `nematic`), under Inker's own plan | A1, the Djot path below | Outside this repository. Named here as a dependency: Djot pieces from `illume`'s ranges satisfy the piece invariants, and the splice crate is taken from Genet. |
| B11 Frame hosting (D12, D16) | set by Graphshell | Cambium, under Graphshell's own plan | B3's core, B5; how Cambium routes input to a frame handler returns to Mark there first | Outside this repository. Cambium parses a frame file into the `ScriptedDom` it drives under an owner that issues file keys and revisions, mounts Meristem view output into named regions, and routes a frame handler's actions. A frame's CSS is replaced while the application runs and its regions keep their content. |
| B12 Authored handlers beside page JavaScript (D23) | opus | `genet-documents`: new module beside `engines/scripted.rs`; `ScriptInvoker`'s `foreign` invoker in `script-runtime-api/events.rs` | A10, B5 | The scripted session applies a host mutation batch through A10's write path, so observers, custom-element reactions, style and form state behave as A10's tests require. A host callback registered for a binding key is called through `foreign` in the same capture and bubble walk as the page's listeners. A handler's cancel is visible to page JavaScript as `defaultPrevented`, and a re-entrant call is refused. A4's trace records each call. Tests on Bole and on Vano. |

## Open design questions

Q1 to Q5 were answered as D3 to D7. Two rounds on 2026-12-06 answered
eight more: D9 to D12 (the Wasm runtime, the contract's home, handler
state, frames) and D13 to D16 (the apply surface, the session for
handlers, nested actions, frame hosting). A round on 2026-12-07 answered
eight more as D17 to D24, and a second round closed four as D25 to D28.
What each ruling left open returns to Mark at
the checkpoint named with it.

- **The Djot path into a live Genet document.** Nematic lowers Djot to an
  Inker document laid out on `document-canvas`. Authoring a Djot note against
  a live Genet document needs a named Djot-to-DOM lowering that carries
  `illume`'s ranges. Gates B10.
- **How the handler world widens.** Whether the additions under Script
  contracts widen `document-core` or become a new world beside it, and what
  version `mere:script` takes. B6 returns to Mark in Graphshell. The world
  file's two identical copies there are Graphshell's to reconcile.
- **How Cambium routes input to a frame handler.** Cambium drives a
  `ScriptedDom` directly and not a Livery session, so D14's wiring does not
  reach a frame by itself. The fifth pass found Cambium already dispatches
  through `genet-events`, so a frame handler is one more owner in its
  registry. What remains is Graphshell's: who registers that owner and how a
  handler's actions reach the application. Returns with B11.
- **What a frame handler is handed.** A frame handler needs document
  mutations and application actions. Whether that is `document-core` plus
  `app-core`'s `actions`, or a world of its own, returns with B6.
- **Where Tabard keeps frames.** Tabard holds themes and typography. A frame
  library and its interchange belong to Graphshell's appearance plan
  (`graphshell/design_docs/graphshell_docs/implementation_strategy/2026-10-28_appearance_plan.md`),
  which also still asks where its rhai calculator runs.
- **One Wasm runtime.** Wasmtime runs core modules, so Genet's `WebAssembly`
  object could sit on it and leave one engine in the graph. That belongs to
  Genet's [WebAssembly pages plan](../../2026-11-25_webassembly_pages_plan.md),
  which lists exceptions, GC types and threads as blocked on wasmi. Raised
  in a side session on 2026-12-06 with timings from
  `graphshell:guest-runtime` Findings 23; not sized or checked here.
- **Whether the Lua fork's package stays `piccolo`.** D27 settles the
  directories. The fork (`Code/crates/piccolo`, remote
  `merely-made/didgeridoo`) still publishes package `piccolo` 0.3.3, the
  name crates.io's own `piccolo` has, and Genet, Inker and Knot import it
  under that name. Renaming it touches all three.
- Whether to support persistent named behavior scopes in strict CommonMark/GFM
  through separate metadata, or to offer them only where the declared source
  dialect or an authored HTML region can express them. Finding or editing
  ordinary Markdown text does not need that decision.

## Progress

- 2026-12-05: drafted from the current Genet source, the architecture audit,
  and the HyperCard, Decker, Djot, Makepad and WIT comparisons. No implementation
  or new runtime qualification performed.
- 2026-12-05: recorded D1, specified source byte splices and save/reopen
  invariants, and compared what different markup dialects can express.
- 2026-12-05: recorded D2 and specified how the inspector resolves a running
  handler to its registration and editable definition.
- 2026-12-05: second pass. Checked the citations against the tree, recorded
  nine findings the first pass missed, added illustrative source types and
  their invariants, proposed a reconcile path for script-changed trees, listed
  what owning the stack allows, and cut sixteen lanes. Q1 to Q4 opened.
- 2026-12-05: recorded D3 (reconcile only) and D4 (Didgeridoo and Wasm).
  Corrected the Djot finding to name Inker's `nematic` and `illume`. Compared
  the three script contracts in the stack and proposed a handler call on the
  Command contract. Lanes now number eighteen; Q1, Q3 and Q5 are open.
- 2026-12-05: read html5ever pull request 745 and `html5gum` first-hand and
  recorded both. Recorded D5 (own html5ever patch fork), D6 (adapters with
  their parsers), D7 (Command contract, field reserved) and D8 (say
  Didgeridoo). Lanes updated; remaining checkpoints listed under open
  questions.
- 2026-12-06: third pass (Mark: "Yes, record it"). Recorded Graphshell's
  `mere:script` worlds, its Wasmtime `document-host` over Genet's DOM, the
  copy-to-page map in its `page.rs`, and guest-runtime D13 closing wasmi for
  guests. `document-core` is now the leading candidate for B5's batch type;
  B7's runtime and repository became a checkpoint. No ruling changed.
- 2026-12-06: reviewed D1 to D8 against the script worlds. D1, D2, D3, D5,
  D6 and D8 stand; D3's map is exact wherever every script write is a
  host-applied batch. Recorded D9 (Wasm handlers are components on
  Wasmtime), D10 (the contract lives host side in `mere:script`), D11 (no
  handler state between calls) and D12 (frames are documents). Added Frames
  as documents and Genet's three seams. Lanes renumbered: the old B5 is now
  B5 (Genet's dispatch seam) and B6 (the widened world, in Graphshell); the
  old B6, B7, B8 and B9 are B7, B8, B9 and B10; B11 (frame hosting) is new.
  Folded in a side session's points Mark pasted: the world's mutation list
  trails `HostMutationOp`, a live batch and a source patch are different
  returns, and a one-runtime path exists for Genet's `WebAssembly` object.
- 2026-12-06: fourth pass. Mark supplied a review made against the tree;
  every claim was re-checked in the code and held. Recorded thirteen
  findings, corrected A2, A3, A9, B1, B3, B4, B5 and B11, withdrew the
  capture journal as D3's script-change record and as an undo source,
  corrected the frames section on Cambium and on slots, and opened eight
  questions.
- 2026-12-06: recorded D13 (reconcile applies inside the engine), D14 (the
  Livery session gains event dispatch), D15 (a gate in the batch) and D16
  (a frame parses into Cambium's own tree). B3 and B5 recut, A10 added for
  engine writes on a scripted page, B6 to B8 and B11 updated. Four of the
  fourth pass's eight questions remain open, and two new ones were added.
- 2026-12-06: fifth pass. Researched the open questions in the code and
  recorded eight facts. Cambium's use of `genet-events` narrows the frame
  input question. No ruling changed; recommendations went to Mark.
- 2026-12-07: recorded D17 to D24 from two card rounds. B1, B4 and A7 lost
  their checkpoints, B12 was added for handlers beside page JavaScript, and
  the handler sketch lost its delegate case. Eight questions closed and one
  opened (`removeEventListener` after a rebind).
- 2026-12-07: recorded D25 to D28. B4 lost its last checkpoint. Four
  questions closed and the Didgeridoo one narrowed to the fork's package
  name. Eight remain open, six of them for Graphshell, Inker or another
  Genet plan to rule.
- 2026-12-07: superseded. The open work, contracts and lanes moved to the
  [successor](../../2026-12-07_live_authoring_plan.md); this file was archived
  whole, with outbound links repaired for its new folder.

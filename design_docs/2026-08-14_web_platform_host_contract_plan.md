# Web platform host contract plan

**Moved 2026-12-07** from `docs/` when the two doc homes were merged. Plans it cites as parents or siblings that finished are now in `archive_docs/2026-12-07/`; the Buckram master is succeeded by the [Buckram remaining plan](2026-12-07_buckram_remaining_plan.md).

**Date:** 2026-08-14  
**Status 2026-12-28.** [Gemini Pelt](#3-gemini-pelt) exercises the existing
session contract. S2 to S5 remain open.

**Status 2026-12-26.** Active. S0 and S1 landed. S2 reached the local policy
and Weld adapter boundary. Rendered prompts and headed proof remain open.
The [document session contract](#document-session-contract) now covers
retained clicks and revisioned field inspection. See the [proofs](#first-proofs)
for the limits of each check.

Genet owns `document-session-api`. Inker selects and adapts presentations.
Webcue carries controls and observations. The application host owns policy,
acquisition, history, graph changes and placement.

**Historical scope, 2026-09-05.** The S0-S5 status and test counts below
are their dated implementation records, last updated here in August. Before
resuming an open S gate, refresh the corresponding Mere/Turnstone consumer
and its current receipt. The September platform split moved Inker, its
surface adapters and application policy out of Genet; it did not move the
engine-facing session API out. Inker re-exports that API, so an `inker::`
import alone no longer identifies the implementation owner. Source anchors:
`components/shared/document-session-api/src/lib.rs` in this repository and
`inker/crates/inker/inker/src/{lib,surface_engine}.rs`. The split is recorded in
`mere/design_docs/mere_docs/implementation_strategy/2026-09-02_platform_boundary_and_repository_topology_plan.md`.

## Registry boundary, 2026-10-22

`document-session-api` 0.1.0 is now on crates.io, tagged
`document-session-api-v0.1.0` at `10a8c5b5d1b`. The normalized 11-file
package verified before upload and passed all 23 tests with every feature in
an independent package workspace. No Genet engine or renderer was released.

The new `wgpu-cue` repository owns the neutral `webcue` control protocol and
the two explicit presentation directions. It reuses this crate's canonical
input, IME and document-semantic vocabulary. Inker still owns orchestration
and its existing `WebSurface` consumers; none has been migrated by the initial
contract proof. Registry publication and the limited receiving-host evidence
are recorded in `wgpu-cue/docs/2026-10-22-proof.md`. Future changes to the
published document API receive their own version rather than silently changing
0.1.0.

## Thesis

The contract between a browsing engine and its host uses web-platform terms,
not CEF, WebView2, WebKit, or Servo terms. Weld, Scry, Graft, Genet's rungs,
and Smol are adapters or native implementations of that contract.

This is not a promise that every engine implements every feature. Each engine
reports support against the same operation or event and names any degradation.
A backend-specific protocol may implement a standard operation, but it does
not become the shared API. In particular, Chrome DevTools Protocol is a Weld
adapter detail; the shared automation vocabulary follows WebDriver and
WebDriver BiDi.

Related plans:

- [W3C mechanism adoption](./archive_docs/2026-12-07/2026-07-05_w3c_mechanism_adoption_plan.md)
- [shared web-platform API middle](./archive_docs/2026-12-07/2026-05-25_web_platform_api_shared_middle_plan.md)
- [Turnstone engine adoption](../../turnstone/design_docs/2026-08-03_turnstone_engine_adoption_plan.md)

## Standards vocabulary

The contract uses five scopes. They must not collapse into one `WebSurface`
bag.

| Scope | Standard source | Durable identity | Host treatment |
|---|---|---|---|
| Resource | WHATWG URL, Fetch, HTTP | serialized URL plus response provenance | addressed content; eligible for a graph node |
| Navigable | WHATWG HTML navigation and session history | host/engine browsing-context id | live presentation of a sequence of resources |
| Origin | URL/HTML origin model | tuple or opaque origin | permission and security-policy lookup key |
| Profile | cookie storage model and user-agent policy | persona/session profile id | registry-backed state; never a content node |
| Representation | HTML printing, CSS Paged Media, WebDriver capture/print | source resource + parameters + digest | attached artifact; promoted to a node only by explicit import |

Normative anchors:

- URL and origin: <https://url.spec.whatwg.org/>
- navigables and session history: <https://html.spec.whatwg.org/multipage/document-sequences.html>
- navigation and auxiliary contexts: <https://html.spec.whatwg.org/multipage/nav-history-apis.html>
- downloads: <https://html.spec.whatwg.org/multipage/links.html#downloading-resources>
- printing: <https://html.spec.whatwg.org/multipage/timers-and-user-prompts.html#printing>
- paged layout: <https://www.w3.org/TR/css-page-3/>
- permissions: <https://www.w3.org/TR/permissions/> and
  <https://www.w3.org/TR/permissions-policy/>
- HTTP authentication: <https://www.rfc-editor.org/rfc/rfc9110.html#section-11>
- cookies: <https://datatracker.ietf.org/doc/draft-ietf-httpbis-rfc6265bis/>
- pointer input: <https://www.w3.org/TR/pointerevents/>
- drag and drop: <https://html.spec.whatwg.org/multipage/dnd.html>
- automation, script results, screenshots, and print output:
  <https://www.w3.org/TR/webdriver/> and <https://www.w3.org/TR/webdriver-bidi/>

## Product projection

### Addressed content

- A committed top-level navigation changes the current graph member's address
  and appends to that member's navigation lineage. A redirect does the same.
- An auxiliary navigable request (`window.open`, `target=_blank`) is a request
  for another addressed presentation. Turnstone chooses a tile, pane, window,
  or denial according to user activation and policy. The engine does not choose
  the GUI container.
- A completed download retains its source URL and response metadata. Turnstone
  may admit that addressed resource as a node and attach the local bytes as a
  representation. The destination path is not the resource identity.
- A dropped URL enters the ordinary open-address path. A dropped file enters
  the ordinary import/sniff path. Drag and drop does not get a second graph
  ingestion model.

### Associated state

- Cookies are profile-scoped HTTP state. Inspection and deletion are profile
  registry operations, optionally projected as facets associated with an
  origin or node. Cookie values are not nodes.
- Permission decisions are keyed by origin, descriptor, and profile. A prompt
  is a pending user-agent decision; the retained grant/denial lives in the
  permission registry.
- HTTP authentication is a challenge/credential exchange scoped to an RFC 9110
  protection space. Credentials belong in a credential provider, not graph
  facets. A node may retain that a challenge occurred, never the secret.
- Cursor shape, load progress, context-menu target, focus, and IME geometry are
  ephemeral presentation state.

### Representations

- `window.print()` and a host Print action run the HTML printing steps. Native
  printer UI is a host opportunity; it creates no graph node.
- Save as PDF produces a paged representation of the current resource. It is
  attached to that resource with media type, digest, creation parameters, and
  provenance. **Import PDF** is the explicit action that promotes the PDF into
  an independently addressed graph member.
- A screenshot is a visual representation/receipt associated with a resource,
  navigable state, viewport, and capture parameters. It is not automatically
  content.

## Shared command and event families

The public contract will be grouped by standard behavior rather than one
backend-shaped trait:

1. `NavigableControl`: navigate, reload, stop, traverse; emits started,
   committed, completed, failed, title, and auxiliary-navigable events.
2. `InputControl`: Pointer Events-shaped pointer contacts, UI Events-shaped
   keyboard input, wheel input, IME, and HTML `DataTransfer` drag/drop.
3. `ProfileControl`: cookies and retained site state. Profile operations are
   asynchronous and keyed explicitly; no process-global jar is implied.
4. `UserAgentPolicy`: permission requests and HTTP authentication challenges,
   each with a request id, origin/protection-space data, and an explicit answer.
5. `RepresentationControl`: print opportunity, paged/PDF output, and screenshot
   requests, all asynchronous and correlated by request id.
6. `AutomationControl`: WebDriver/BiDi-shaped realm targeting, typed remote
   values, exception details, log events, and screenshot/print commands. CDP
   is one adapter underneath this family, never a capability exposed to all
   engines.

Each producer has one ordered event stream. Convenience pollers must not drain
and discard events of other kinds. Commands that complete asynchronously carry
correlation ids through that stream.

## Capability reporting

Capability status attaches to an operation, not a marketing feature name. For
example:

- `representation.print.opportunity`: native UI, host UI required, or unsupported
- `representation.pdf`: supported/partial/unsupported with paged-media limits
- `automation.evaluate`: realm targeting, typed result, exception details
- `input.pointer`: mouse/pen/touch device kinds and supported sensor fields
- `profile.cookies`: read/write/delete/change observation and attribute fidelity

`Partial` names the missing semantic field or lifecycle. A handler existing is
not sufficient evidence for `Supported`; a headed or protocol receipt must
exercise both request and answer paths.

## Document session contract

This section defines the shared meaning of a host request. The interfaces extend [DocumentSession](../components/shared/document-session-api/src/session_engine.rs).
Each engine answers from its own document model. A host control, an
accessibility client and a permitted script can ask the same question.

The host opens a session with the address, media type, available source and
viewport. It services resource requests, delivers results or failures, and
retires the session on replacement or close.

| Host request | Answer |
|---|---|
| Describe the presentation | Identify the engine and representation. Report support per operation, with reasons for partial or unavailable support. The active adapter can narrow the offer. |
| Show this view | Prepare a frame for the viewport or explain the failure. The presenter reports changed, reusable or pending frames. Only the receiver can confirm presentation. |
| Read the document | Return a field with coverage or a semantic projection with local target IDs, revision and advertised actions. A live target expires with its session. Durable anchors require separate source evidence. |
| Handle input or an action | Revalidate the target, dispatch once and report the effect. Navigation and submission are requests for host policy. |
| Report changes and pending work | Invalidate obsolete observations. Identify changed capabilities, pending microtasks, external work and the next timer so the host can schedule another turn or sleep. |

Find, selection, editing, capture and script evaluation are independently
advertised operations. Reading headings requires neither a DOM nor script
execution. The five identity scopes above still govern host effects.

### Diagnostic answers

The layer that can establish a fact reports it. The caller must be able to
choose its next action from the typed result alone. Keep an explanatory
message for people and backend traces for debugging.

| Owner | Fact it can establish | Where the host receives it |
|---|---|---|
| Inker routing | A candidate is absent, disabled or skipped for a known reason | Route decision, including any fallback |
| Adapter | An operation or argument cannot cross this binding | Effective capability and explicit refusal at admission |
| Document engine | A target changed, an action is unavailable, layout is pending or a field has limited coverage | Direct session result in Genet's vocabulary |
| Webcue | A publication expired, the mailbox is full, the installation retired or the executor was lost | Immediate protocol error or the accepted request's terminal result |
| Application host | Policy allowed, denied or deferred a requested effect | Host decision associated with the originating request or input |

Preserve the operation, responsible layer, typed reason and applicable
identity through each adapter. A Cue publication key scopes a delivered
snapshot. The engine checks its own projection revision and local node ID.
A session-local content revision identifies the inspected content, even
for a reader with no editable source. It advances on content replacement,
independently of layout and semantic publication. The host discards answers
whose installation or content revision has expired.

### First proofs

Genet owns the [operation types](../components/shared/document-session-api/src/operations.rs).
Webcue carries them to the adapters. The Inker receiving tests must resolve
one copy of each shared contract. Companion plans are
`wgpu-cue/design_docs/2026-12-04_public-engine-adapters_plan.md` under
“Document operations” and
`inker/design_docs/inker_docs/implementation_strategy/2026-10-28_presentation_engines_plan.md`
under Q4 and Q5.

#### 1. Activate one retained HTML link

`DocumentSession::resolve_click(revision, target)` lives in
`session_engine.rs`. The inputs are the projection revision and
`DocumentA11yNodeId`. Return a checked `DocumentA11yClickTarget` in logical
viewport coordinates or a typed `DocumentIssue`. Implement the checks in
[Livery](../components/genet-documents/src/engines/livery.rs) against the
current projection and hit geometry. Resolution is a read.

| Document answer | Host behavior |
|---|---|
| Current point at the requested revision | Use the shared pointer path. Report the actual press and release effects, including ignored or cancelled input. |
| `TargetChanged` | Refresh the projection. Discard the old action. |
| `ActionUnavailable(reason)` | Withdraw the action for this target. |
| `GeometryPending` | Wait for the identified layout work, then resolve against a fresh observation. |
| `Failed(reason)` | Report the failure, including an indeterminate legacy refusal. |

Check revision and identity before action availability. Only report pending
when the engine knows layout is outstanding. Preserve working
`accessibility_click_target` implementations by validating the returned
revision. A legacy `None` or `false` alone establishes neither staleness
nor pending work. Report an unsupported binding at admission.

Use a held page at `https://held.test/start` containing
`<a href="/next">Next</a>`. Exercise the public `GenetSurface` in
`components/genet-cue-host/tests/retained.rs` and the Inker receiver in Q4.
Enable semantics, prepare layout, locate the advertised link by role and
name, and activate it using its own publication, revision and target.

**Done when** both adapters deliver one navigation request for
`https://held.test/next` and the host applies policy once. Reuse of the
retired publication fails before input. With a live publication, exercise
changed target, unavailable action and known pending layout separately.
Each refusal produces zero pointer or navigation effects. Use controlled
session tests for states the live fixture cannot produce. Record native
adapter execution separately from those tests.

#### 2. Inspect Gemtext headings

Expose the current content revision for readers that offer inspection.
Add `DocumentSession::inspect_field(field, expected_revision)` for a read
of one field. Return `DocumentIssue::ContentChanged` on mismatch. Start
with `Headings`. Return ordered heading levels and text. Keep the
painted-element `ContentReport.outline` independent. A report can cover
links while leaving headings unexamined.

`Inspection` carries the requested field, content revision and
one of `Complete(value)`, `Partial(value, reason)` or `Unavailable(reason)`.
Give unexamined fields the last result by default. Use a reason code such
as `IncompleteSource` or `FieldNotExposed` and explanatory detail for limited
coverage. Only `Complete([])` establishes absence. Execution failure is a
separate `DocumentIssue`. Readers can retain partial evidence with its limits.
Callers deciding absence must use the covered field read. The original
`inspect()` report alone cannot establish coverage.

**Done when** the session API tests distinguish all three coverage states
and the real Inker Q5 fixtures give the same answers directly and through
Cue. Title and link reads retain their existing values. A host can tell an
empty heading list from an omitted field without reading diagnostic text.

#### 3. Gemini Pelt

**Receiver 2026-12-28.** `turnstone/ports/pelt/tests/gemini.rs` compares
the direct heading answer with the Webcue answer for the same revision.
The host keeps the source session on transport or reader refusal. A
successful replacement expires the earlier target. Pelt records the
resolved destination alongside the initiating event's scope and sequence.
The session API does not need a transport or reader registry.

Q6 in `turnstone/design_docs/2026-08-03_turnstone_engine_adoption_plan.md`
tests what the host can learn when the requested destination never becomes
a document. Reuse the [session API](../components/shared/document-session-api/src/session_engine.rs)
and [inspection answers](../components/shared/document-session-api/src/operations.rs)
with a real Nematic session and without requiring Livery.

For a live Gemtext link, check target identity, dispatch once and record
the navigation effect. That effect requests a host decision. It says
nothing yet about transport, representation or presentation. Preserve
the initiating observation and correlate the host's outcome with it.
The host can refuse a scheme before acquisition or find that it lacks
a reader after acquisition. Neither changes a successful activation
into a stale target, a document failure or an unavailable inspection
field. Only an installed session can answer a field read.

**Done when** the narrow Pelt build can use `document-session-api`,
inspect the source headings, activate each link and distinguish both
refusals with tracing disabled. The source remains usable on refusal.
On successful replacement, reject the old target even if the next
reader reuses its node number. Check the direct answers against Inker's
Q6 binding tests. Keep transport inventory and build policy in the host.

## GUI consequences for Turnstone

- The Apparatus pane shows node/resource facts and associated origin/profile
  state. It does not mint settings, cookies, or permissions as nodes.
- Pending permission and authentication requests appear as transient prompts
  anchored to the requesting tile and origin. Durable decisions remain visible
  through the Apparatus facet projection.
- Downloads appear as activity tied to their source node. Completion offers
  Reveal, Attach, or Import; only Import creates a new member when appropriate.
- Auxiliary navigables enter the ordinary placement policy. User activation,
  opener/noopener, sandbox, and requested disposition are data supplied to that
  policy.
- Print, Save PDF, and Capture Snapshot are node actions. Their outputs attach
  to the node's representation list; Import is separate.

## Execution gates

### S0. Event integrity and terms

- Replace lossy specialized pollers with one ordered `WebSurfaceEvent` stream.
- Document the five scopes above in `inker` and keep backend diagnostics
  explicitly outside standard events.
- Consume committed navigation, title, and cursor events in Turnstone.

Done when an in-page Weld navigation updates the same graph member's address
and lineage, the title follows, hovering a link changes the host cursor, and a
mixed event fixture proves no event is discarded.

**Landed 2026-08-14.** `WebSurface::poll_web_event` is the host's single event
drain; the former specialized pollers that could discard a different event
kind are gone. A mixed navigation/message fixture preserves producer order.
Turnstone consumes committed URL, title, auxiliary-navigable, failure, crash,
and cursor callbacks. Its Windows Weld scenario moves over Example Domain's
link, requires a `surface-cursor` receipt, clicks it, and requires the IANA URL
plus `content-navigated` on the same member. The fresh-profile run ended
`RESULT ok`; the full Weld-feature library suite passed 247 tests with 4
explicitly ignored endpoint receipts.

### S1. Pointer and drag input

- Replace the current pen-shaped `PointerEvent` with Pointer Events fields:
  pointer id/type/primary, phase, buttons, contact geometry, pressure,
  tangential pressure, tilt, twist, altitude/azimuth where supplied.
- Lower winit touch contacts through that type. Weld uses CEF touch input;
  Scry maps onto its producer; Genet rungs dispatch the same DOM event model.
- Add a MIME-labelled `DataTransfer` item list and one cross-engine drag
  lifecycle. Files and URLs rejoin ordinary import/open actions.

Done when mouse, pen, two simultaneous touch contacts, host-to-page file drop,
and page-to-host link drag have equivalent receipts on every engine that claims
support.

**Landed 2026-08-14 at the reported-support boundary.** `inker` now carries
Pointer Events ids, device kinds, primary state, phases, DOM button masks,
contact geometry, pressure and pen orientation fields. Its HTML drag contract
carries the inherited mouse-button state plus a MIME-labelled `DataTransfer`
list of string and file items. Turnstone lowers winit mouse and independently
captured touch contacts through that contract. File hover and drop use separate
UI turns so Chromium can answer cancellable `dragover` before `drop`.

The fresh-profile Windows Weld receipt ended `RESULT ok`: two simultaneous
touch ids reached the DOM, a host file became one DOM `File` named
`s1_drop.txt` with `text/plain`, and a page link drag returned
`text/uri-list` to Turnstone. Scry maps the Pointer Events subset its producer
accepts and reports generic drag data unsupported. Graft exposes the shared
drag seam but reports it unsupported until a concrete host implements it.
Turnstone reports Weld pen, contact geometry, twist, and page-to-host native OS
drag completion as `Partial`; winit does not supply the first three fields or
a source-drag loop. Those boundaries are not promoted by CEF accepting the
lower-level values. The final Weld-feature Turnstone suite passed 251 tests
with 4 explicit endpoint receipts ignored; Inker passed 95, Scry 13, Graft 2,
the Weld engine 2, and Welding 48.

### S2. Requests and policy

- Add typed permission descriptors/states and answerable request ids.
- Add RFC 9110 authentication challenges and credential-provider answers.
- Store decisions in profile/origin registries; project summaries as facets.

Done when grant, denial, dismissal, restart retention, private-profile
isolation, and an unanswered-request timeout are tested without storing a
credential in graph data.

**Implemented locally 2026-08-15; the gate remains open at headed/UI proof.**
`inker` now carries surface-scoped `UserAgentRequestId`s, typed Permissions API
descriptors and states, explicit grant/deny/dismiss answers, and RFC 9110
protection-space challenges. Credential answers deliberately implement neither
serialization nor ordinary secret-bearing debug output. `WebSurface` has
answer methods for both request families. The Weld adapter forwards those
answers; Turnstone enables CEF's held permission and authentication callbacks,
maps their backend ids and challenge fields, and calls CEF's grant/deny,
credential, or cancel methods. Scry's informational system-handled auth event
remains a diagnostic rather than pretending to be an answerable request.

Turnstone owns a default-profile registry at
`<data_root>/profiles/default/web-policy.json`, keyed by canonical origin plus
permission descriptor. Private registries are isolated and memory-only.
Credentials live in a process-memory provider keyed by protection space and
never enter that JSON. Pending request events include the surface member and
request id; public shell answer methods use the same correlation pair. The
timeout is configurable with `TURNSTONE_WEB_REQUEST_TIMEOUT_MS` and dismisses
permissions or cancels authentication without retaining a decision. Node
facets receive only the `web.user-agent-policy` summary: descriptor/state and
non-secret challenge metadata.

Focused receipts:

- `cargo test -p inker -p weld-engine --offline`: Inker 95 passed and
  Weld-engine 2 passed.
- `cargo test --lib web_policy --offline` in Turnstone: 6 passed, covering
  grant, denial, dismissal, restart retention, private-profile isolation,
  timeout, credential-provider reuse, and an assertion that the facet contains
  neither username nor password.
- `cargo check --lib --features weld --offline` in Turnstone passed against the
  local Weld/Welding adapters.

This is not yet a completed S2 claim. Turnstone publishes correlated pending
events and answer methods, but does not render the anchored prompt UI. A headed
CEF run has not yet proved page-observed grant, denial, dismissal, Basic-auth
success/cancel, and timeout. Weld therefore reports permissions and
authentication as `Partial`, not `Supported`.

### S3. Addressed downloads and representations

- Model download lifecycle with source URL, response metadata, suggested name,
  local representation, progress, cancellation, and failure.
- Model print/PDF/screenshot as representation requests and results.
- Add Turnstone Attach/Import choices and provenance facets.

Done when one downloaded resource imports under its network address, one PDF
attaches without minting a node, explicit PDF import mints one, native print
spools on supported hosts, and screenshots retain viewport/source provenance.

### S4. Standard automation

- Add WebDriver BiDi-shaped browsing-context and realm ids, async evaluate,
  typed remote values, exception details, logs, screenshots, and print.
- Adapt Weld through CDP where CEF requires it; implement Genet directly; mark
  unsupported pieces on Smol/Scry/Graft rather than leaking CDP.

Done when the same host script obtains title, structured object result,
exception detail, screenshot, and navigation events from two different engine
families without branching on the backend.

### S5. Capability matrix and conformance

- Generate the picker/Apparatus matrix from operation-level capability data.
- Back standard claims with WPT/WebDriver tests where applicable and headed
  host receipts where platform UI is involved.

Done when every selectable engine/rung has a truthful matrix and no capability
is inferred from another engine or from a registered-but-unobserved callback.

## Stop rules

- Do not add a shared `cdp_*`, `cef_*`, `webview2_*`, or `webkit_*` type.
- Do not create graph nodes for profile state or transient presentation state.
- Do not call a callback registration `Supported` without an exercised answer
  path.
- Do not make a representation independently addressed without explicit import
  or an existing canonical address.
- Do not build separate ingestion paths for downloads and drag/drop; return to
  the normal address/import pipeline.

## Decisions

- **web_platform_host_contract D1 (Mark, 2026-12-16).** “I'd like to
  formalize the contract, including the diagnostics, and use those two
  cases as the first proofs.” Outcome *new*. Begin with retained HTML link
  activation and Gemtext heading coverage.
  Links: area Document sessions · governs document-session-api · summary Use link activation and heading inspection to prove the document answers.

## Findings

- 2026-12-16. The [session contract](../components/shared/document-session-api/src/session_engine.rs)
  routes clicks through pointer input. Livery deliberately returns `false`
  for `Click` on the non-pointer path. [GenetSurface::semantic_action](../components/genet-cue-host/src/lib.rs)
  takes that path and maps every refusal to `Stale`. The existing native
  retained test exercises focus and stale reuse. The link case needs its own proof.

## Progress

- 2026-12-26. The native [held link test](../components/genet-cue-host/tests/retained.rs)
  first reproduced `Stale` on a live link. It now exercises changed revision,
  unavailable action, successful activation and retired publication replay.
  Livery resolves the address for Cue using the document base. Direct pointer
  callers retain the original href. The [operation tests](../components/shared/document-session-api/tests/operations.rs)
  cover revision checks and distinguish an omitted field from empty evidence.
  The Livery binding explicitly declines `Inspect`. Inker supplies the Gemtext reader.

- 2026-12-16. Defined the planned document answers and the first two
  cross-repository checks. Both await implementation and execution.

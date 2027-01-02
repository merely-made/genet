# Windows that pages open

**Status (2027-01-02).** Partial. Both engines passed the focused tests for
opening, naming, closing, sharing storage at creation, links, forms, policy
callbacks and exchanging messages across sites. The default answer is still
`Refuse`. The web tests include failures and timeouts. A host can take a
live child session. A sign-in form accepted text and sent the result
back across sites on both engines. Child sessions can survive the
opener and admit a further window through their own policy. Opener
policy reports reached an HTTPS collector. Some reports differ from the
web tests. See D1 and What remains. D2 sets the cutoff for reporting
assertions in a file that reaches the drive deadline.

About 460 files of the web platform tests open a window, and
sign-in and payment pages depend on it. This plan gives Genet several top windows, those of one
site in one agent, and hosts a say in which of them are opened.

What binds it:

- The [host contract](2026-08-14_web_platform_host_contract_plan.md): an opened window is a request for
  another addressed presentation. The host chooses a tile, a pane, a window or a denial. The engine
  doesn't choose the container.
- Mark's ruling D11 in Turnstone's taxonomy plan (2026-12-12): "Host a real child tile for verified user
  gestures when supported; otherwise offer the link actions without opening anything automatically." An
  address alone is not a live child. D28 (2026-12-31) specifies that
  Ask offers link actions, Open them admits a verified click and Block
  suppresses the request.
- [Page processes](2026-12-28_page_processes_plan.md) D2 (2026-12-28), Mark's yes to changing this plan: pages of
  different sites don't share a runtime. A site is the scheme and the registrable domain.

## Decisions

- **D1. Access reports use HTML's wire format (Mark, 2026-12-31).**
  Given HTML's single type for all six directions and WPT's different
  names, Mark answered "Follow the literal HTML field names and type, and
  record the WPT mismatch." Outcome is new. The host still knows who
  accessed whom.

  Links: area web platform · plans opened-windows P4 · summary Use HTML's field names and type for access reports.

- **D2. Results at the drive deadline (Mark, 2027-01-01).**
  Cancelling a fetch in a form test can make a promise handler report
  either a pass or a failure after time has run out. Mark answered
  "Publish only results recorded before cancellation, keep the file timeout, and retain the current deadlines and GC cadence."
  Outcome is new. The same cutoff applies to virtual and served runs.

  Links: area web platform · plans opened-windows P2 · summary Save the assertions before the runner cancels pending work.

## Design

**The site decides where a window runs.**

| The new window shows | Where it runs | What its opener can reach |
| --- | --- | --- |
| The initial `about:blank`, or a page of the opener's site | The opener's agent | Everything, if the origins match too; else the cross-origin members |
| A page of another site | The group's agent for that site, new if there is none | The cross-origin members of a remote window |

A window keeps its identity when it moves between agents. A script that holds it still holds the same `WindowProxy`, and
the object behind it changes from a realm to a remote window. `opener` works the same way in the other direction.
`closed`, `length`, indexed and named children and the window links must answer at once, so
each agent keeps a copy of its group's tree, updated by message; the host's `BrowsingContextTree` is the original.
`postMessage`, `close`, `focus`, `blur` and changes of `location` are sent as messages. Until
page processes exist, an agent of its own is a second runtime in the same process, driven only by messages.

**An agent holds several top windows.** `BrowsingContextTree` gets more roots. A root knows its opener,
its group and whether a page made it. Two windows can reach each other by name only inside one group,
and a window opened with `noopener` starts a group of its own. `FrameState` keeps one record for each
opened window beside the frames' records. "The top window" of a document is found by climbing from it.
What the runtime does for every document (timers, tasks, storage events, checkpoints) already goes over
all realms of the agent and needs no change.

**The host's own window stays special.** The runtime was made for one page, and hosts hold its realm,
its document and its state. That window keeps its place. Opened windows are realms beside it, as frames
are.

**The host decides through one question.** `Runtime::set_window_policy` takes a function from a
`WindowRequest` to a `WindowAnswer`:

| Field | Meaning |
| --- | --- |
| `address`, `name` | Where to, and the name the window gets |
| `asker` | Who asks, with referrer and policy, as for every page load |
| `has_activation` | Whether the person has just clicked or pressed a key in the asking page |
| `is_popup`, `place` | What the features ask for: a small window, its size and position |
| `has_opener` | Whether the two windows can reach each other |

| Answer | Effect |
| --- | --- |
| `Refuse` | `open` returns `null`, as with a popup blocker |
| `Open` | The runtime keeps the new window itself |
| `HandOver` | The host opens the address by its own means, without an opener |

Without a policy the answer is `Refuse`. The web test runner always answers `Open`.

**The group outlives its first presentation.** While the first document
session is live it drives the agents. When it leaves, the remaining
sessions share the driver and run it once per host time. The old
document and its tasks retire. The other windows retain their storage,
scripts and input routes. A request from a guest carries its source
window identity even when it uses noopener. Each presentation installs
its own decision function. Without one the guest cannot open a tile.

**Reporting follows the response.** A report-only group change separates
virtual groups while keeping the live connection. A cross-window
access can then generate a report on each side. The runtime checks the
origin of every ancestor before including a frame. It resolves endpoint
names against that response's Reporting-Endpoints dictionary. The host
fetches the reports under the reporting origin.

**Names live in the browsing context.** `window.name` reads and writes the context's name, so a frame or
window that renames itself is found under the new name. The name goes when the window moves to another
origin.

**Opening uses up the activation.** The five seconds after a click pay for one window. The same facts
fill `user_activation` of a request, and with it `Sec-Fetch-User`.

**Messages between agents** carry the serialized clone, the sender's origin and the target origin. The host refuses
a sender's origin that isn't of the sending agent's site, and the receiving agent checks the target origin when it
delivers. `event.source` is a remote window, made on demand.

**Closing is a task.** `close()` sets `closed` at once and unloads the window in a task of its own. A
script may close only a window that a page opened, or one with a single history entry, and only if it is
familiar with it. For the host's own window the runtime tells the host, which decides.

**An opened window starts with a copy of the opener's session storage** (`Areas::copy_window`), but not
with `noopener`.

## Phases

### 1. Opening, naming and closing

`open` with every target and feature, new roots in the tree, `opener`, `closed`, `close`, `name`, bars,
`WindowProxy` access across origins, the remote window, navigation of opened windows within a site and to
another, and the web test runner's policy. Done when a page can open a window, talk to it with
`postMessage`, move it and close it on both engines; the same page can do so with a window of another site
that runs in a second runtime, and keeps its `WindowProxy` when the window crosses over and back; and
the named leftovers are all that fails in `html/browsers/the-window-object/open-close`,
`html/browsers/windows/browsing-context-names` and `html/browsers/windows/auxiliary-browsing-contexts`.

### 2. Links, forms, sandbox and activation

`target` on links, forms and `base`, `rel=noopener`, `noreferrer` and `opener`, sandbox flags for popups,
the use of the activation, and session storage. Done when a click on `<a target=_blank>` asks the host the
same question as `open`, and the tests in `fetch/metadata` that open a window run.

For a test that reaches the drive deadline, save the assertions already
reported, then cancel pending work. Done when a fetch rejection can
neither add to nor replace those assertions on either engine, and the
file still reports the deadline even if cleanup completes the harness.

### 3. Hosts

A document session reports what it was asked for. Turnstone opens a tile for a request with an activation
and offers the link's actions otherwise. A live child, with an opener, is a document session of its own,
over the opener's runtime for the same site and over another one otherwise. Done when a sign-in page of
another site, opened from a tile, can send its result back, and the two share no runtime.
[Page processes](2026-12-28_page_processes_plan.md) P5 then gives it a process.

### 4. Opener policies

`Cross-Origin-Opener-Policy` and its reports. Done when `html/cross-origin-opener-policy` has only named
leftovers.

## What remains

1. The two ends of an opener relation now mirror the frame trees they
   can address. They still need routes for unrelated senders, focus and
   blur and for changing a nested remote frame's location. Keys for
   remote frames live within the connection to their top window.
   When another top window still runs locally, the host window refuses
   a change of site. Moving either window to a new runtime while preserving
   its live state needs explicit ownership transfer. The host can change
   site after the local window closes. A child can already visit a second
   site and return, and a remote child can navigate the opener to another
   address on the opener's site.
2. In the served web tests, the forced cross-site reload still fails.
   [Cross-origin Location](https://html.spec.whatwg.org/multipage/nav-history-apis.html#crossoriginproperties)
   permits the href setter and replace. Exposing reload would change
   the access rule. In the separate trace the sixth window replied
   first, with the expected cross-site metadata. Reading reload then
   raised SecurityError. The test counts messages before it checks the
   sender, so a different order can skip this branch.
3. A guest can open its own live child. The agent hierarchy still
   follows the opener chain. Reuniting a nested guest with an existing
   agent further up the chain and moving a running page to a different
   process need the [page processes plan](2026-12-28_page_processes_plan.md).
   A URL-only surface event still takes the link path.
4. [HTML's access reports](https://html.spec.whatwg.org/multipage/browsers.html#coop-reporting)
   all have type `access-to-opener`. The tests expect directional names
   such as `access-from-coop-page-to-openee`, `openeeURL` in place of
   `openedWindowURL` and `initialPopupURL` in place of
   `openedWindowInitialURL`. D1 keeps these differences. The engine
   callback provides the caller realm but lacks the script position.
   The three source location fields therefore carry null. Endpoint
   delivery covers HTTPS string entries. Retries, persisted queues
   and the older Report-To header are outside this implementation.
5. The navigation tests expect the opener URL for an initial previous
   response, an empty string across origins and a lowercase coep suffix.
   [HTML starts with the active document](https://html.spec.whatwg.org/multipage/browsing-the-web.html#create-navigation-params-by-fetching).
   The new window still shows about:blank. The report uses null across
   origins and the policy name same-origin-plus-COEP. Unmatched reports
   now fail four checks that the collector is empty.

6. The popup, link, area and form files can still hit the drive
   deadline. The generated link test keeps the window and link in its
   cleanup closure. Releasing the engine's handles allows collection
   once the page releases its own references.

## Findings

- 2026-12-26: `window.name` of a frame lives in the script only. It ignores the `name` attribute, and
  setting it doesn't change where links lead.

- 2026-12-30. `BrowsingContextTree::parent_of` answers the root itself at the
  top of the tree. Sandbox ancestor checks must use `BrowsingContext::parent`
  to know when they have reached the end.
- 2026-12-30. Turnstone's `shell_import_content_layer.rs` gets a URL from
  `WebSurfaceEvent::NewWindowRequested`. It has neither the original activation
  nor a child session. The site preference alone cannot attest to the gesture.
- 2026-12-30. A popup can post its result and call `close()` in the same turn.
  Detaching it before reading its replies loses the source window. Process
  the queued replies before retiring the context.

- 2026-12-30. For [target name lookup](https://html.spec.whatwg.org/multipage/document-sequences.html#find-a-navigable-by-target-name),
  Mark prefers searching each enclosing subtree in turn. The search skips
  the branch it just visited. Other windows in the group follow in creation
  order, subject to familiarity. Reusing a storage slot cannot change that order.

- 2026-12-31. One agent can have several live guests. Attach the opener
  before any of them can run the next task. Otherwise a sibling can run
  the new guest's load before its opener exists. A site match alone is
  insufficient. A new browsing group requires a separate agent.
- 2026-12-31. The owning context must decide a guest's next navigation.
  A nested runtime would leave the owner with the old address and origin.
  A timer deadline also belongs to the agent running the page. A host
  asking when to wake needs the earliest deadline across the group.

- 2026-12-31. A fetch completion arrives with a request number. Two agents
  using the same host must allocate those numbers together. Otherwise
  their first requests collide and a popup waiting for an external script
  may never run. The same applies to module loads and streamed responses.

- 2026-12-31. The opened-window queue did not identify the asking
  presentation. A policy installed for the main tile could not answer
  for a tile of another site. A weak decision reference per window now
  keeps the policy with the presentation through navigation.
- 2026-12-31. `HttpDocumentResponse` stripped the two opener and
  embedder policy pairs and Reporting-Endpoints. Keeping them allows
  the terminal response to govern a page supplied by the host.
- 2026-12-31. In the four files with lost passes, collecting the entire
  engine heap at every harness turn consumed more samples on the main
  thread than installing the script environment. A diagnostic run
  without the extra collections finished within the usual deadline.
  The scored runner retains the collections.

- 2026-12-31. A popup can lose its opener and still run the response.
  [HTML's navigation steps](https://html.spec.whatwg.org/multipage/browsing-the-web.html#create-navigation-params-by-fetching)
  require a network error when any sandbox flag remains and the response
  enforces an opener policy other than unsafe-none. Check inherited
  restrictions and the response's own sandbox before running its script.
  Genet aborts the navigation and retires a popup that must separate.
  It does not present an error document for that popup.

- 2027-01-01. In `ports/genet-wpt/src/harness.rs`, both drive loops
  used to read results after `fail_all_pending`. That method runs a microtask
  checkpoint in `components/script-runtime-api/lib.rs`. A pending
  header lookup in a form test could therefore report a rejection
  caused by the runner. A page can also treat that rejection as success.
  Matching the error text cannot distinguish these from real assertions.

- 2027-01-01. On served pages, `drive_wall` in
  `ports/genet-wpt/src/harness.rs` calls `Runtime::collect_garbage`
  before draining fetch completions on every turn. Vano's
  `nova_vm/src/heap/heap_gc.rs` spends most of that time marking
  reachable objects. Looking up and tracing property descriptors on
  small element vectors stood out. Starting the sweep threads took
  much less time. The popup dispatcher needs many turns. On the link
  and form pages, marking itself gets more expensive as successive
  tests open and close windows. D2 keeps the forced collections in
  the scored run.
- 2027-01-01. In a local copy of the generated link test, the cleanup
  registered by `induceRequest` kept the child window and link reachable
  after `close()`. Clearing both variables let the same-origin children
  go. For a different origin, even on the same site, weak references
  to the proxy, the original realm's `Object` and the link survived
  further forced collections while `closed` was true. Reversing the
  destinations moved the survivors with the origin. Using only the
  opener's origin kept marking cost flat.
- 2027-01-02. Vano's `Global::take` releases a heap root. Removing the
  realm from the registry left its DOM wrapper handles registered with
  the collector. In `components/script-engine-nova/lib.rs`,
  `RealmRegistry::discard` now releases both the strong roots and the
  handles to weak references. Wrappers transferred to a surviving
  document have already moved to its tables.
- 2027-01-02. On both engines even a denied property read can look for
  a named child and save the remote window in the viewer's frame tree.
  Removing the route in Rust left that JavaScript tree reachable.
  `components/script-runtime-api/frames/windows/remote.rs` now tells
  each viewer to retire the tree in `remote.js`. Held views of its
  descendants see an empty tree and report that they are closed.

## Progress

- 2026-12-26: plan.
- 2026-12-28: windows of another site get their own runtime (page processes D2).

- 2026-12-30. Isolated the opened-window work from the paired DOM measurements. Added tree, runtime and session tests. The runtime defaults to refusing a new window.
- 2026-12-30. The same-site and separate-runtime message tests passed on
  both engines. A document session reported a request from a real press.
  This exercises the session boundary. Turnstone still receives a URL only.
- 2026-12-30. A remote child can send a reply and close in the same turn.
  Its opener can accept or refuse a navigation through the existing policy.
  The direct tests cover both decisions and deny cross-origin reads. The
  name-order test passed on both engines. The separate web test using
  the remote context helper still timed out.
- 2026-12-31. On both engines, the host could change site with an open
  local window. The new test checks that the original page and child
  survive the refused navigation and that the host can move after close.
  The check runs against the response URL before unloading the old page.

- 2026-12-31. Two windows of a second site shared direct access in one
  agent. Both engines kept distinct browsing groups apart, followed a
  child through a third site and back, and exchanged messages with
  a named frame across sites. The tests cover renaming, cross-origin
  denials, source identity, the destination origin and a sibling closing.
- 2026-12-31. A session can take an opened window by its storage identity.
  Its view follows the active document. The tests press Continue, find
  Approve through the accessibility tree, enter text and press Approve.
  The opener must recognize the sender and the text before showing Welcome.

- 2026-12-31. Under Turnstone's Open them setting, both scripted viewers
  displayed a sign-in tile of a second site. One press approved access,
  returned to the original tile and showed Welcome. Ask displayed the
  link actions and Block left the page alone. See Turnstone's user-agent
  taxonomy plan for the desktop checks and the startup deadline misses.
- 2026-12-31. The asynchronous request repair recovered the window-name
  results and improved opener-policy coverage. Two same-origin policy
  files and the generated anchor and area metadata files hit the drive
  deadline. All four passed with a longer deadline. This leaves a timing
  regression under the ordinary limits.

- 2026-12-31. Both engines kept local and cross-site document sessions
  interactive after their opener left. A third site replied to the
  second and also survived both earlier sessions in a separate test.
- 2026-12-31. The policy tests delivered navigation and property reports
  for local and separate agents. An actual group change still severs
  the connection. Report-only separation preserves it.

- 2026-12-31. A three-site sign-in passed in Turnstone on both engines.
  The verification site replied to the sign-in page. After it closed,
  the sign-in page could reply to the original page and close in turn.
  Tests of a forbidden sandboxed response failed on both engines before
  the check above and passed afterwards. Report-only and explicit
  permission to escape the sandbox still allowed the response.

- 2027-01-01. The WPT runner saves results before cancelling pending
  requests in both drive loops. Both engines retained the original pass
  and failure when a fetch rejection triggered further assertions.
  The file still timed out. The form submission file can reach the
  deadline before a header lookup finishes.

- 2027-01-02. Both engines released closed cross-origin windows after
  the opener dropped its references. The served link diagnostic also
  released the initial realm's `Object` and the link in either order
  of destinations. The scored runs kept D2's deadlines and collections.

# Browser standards: continuation plan for Codex

**Status (2026-12-31). In progress.** The recovered DOM and runtime work passed
the focused tests on both engines. The paired web tests retained every
previous pass, and moving elements was faster. Creation and removal were
slower. The nine-package run and the ten-package run with opened windows
reproduced only the RTL list and range width failures from the base. Knot passed again after resolving the new
clip interfaces.
Turnstone passed all three Windows checks. The one failed workspace
case passed on its own. Both engines passed the headed dialog checks at 2x.
Companion now completes the page write in the default run and under
profiling on O-PC. Review the remaining window work
in the [opened windows plan](2026-12-26_opened_windows_plan.md#what-remains).

The plan started at `e249984df47` with four pieces of saved work, the
opened-window design and three outstanding checks. The phase instructions
below describe that starting point. See Findings and Progress for what
has been verified since then. Earlier unverified claims are marked
*(reported)*.

Layout, text, tables and CSS values are not part of it. They have
[their own handoff](2026-12-26_standards_conformance_handoff.md).

## Rules that bind the work

- Read `C:\Users\mark_\.agents\AGENTS.md`, `C:\Users\mark_\Code\AGENTS.md`, [the index](DOC_README.md) and
  [the policy](DOC_POLICY.md) first.
- Commit to `main` and push. No pull requests, no attribution lines, no hooks skipped, no force-push.
- No agent-written comments in code. Owned Rust files stay under 600 lines unless `line-ceiling.toml` lists them.
- `Cargo.lock` is untracked: no `--locked`, no exact version pins.
- At most three tasks at once, builds included. One target per worktree, `C:\t\cargo-targets\<repo>-<task>`.
  O-PC had 346 GB free on 2026-12-27. Mark wants free space above 500 GB, so remove your own worktrees and
  targets as they land.
- Other sessions have uncommitted files in the main checkouts (128 in Turnstone, 43 in Graphshell). Work in
  worktrees and leave theirs alone.
- The standard decides, WPT measures. A choice with more than one good answer goes to Mark.

## Where the saved work is

| What | Where |
|---|---|
| The work, uncommitted | `Code\worktrees\genet-page-look`, on `cf039572038` |
| The same files, as a commit | `refs/snapshots/paused-page-basics` = `3995aa2c411`, in the local git of `Code\repos\genet` |
| The part that landed as `17e16f44d50` and `7d55f5641c4` | `refs/snapshots/p5-land` = `595971d1129` |

All 68 files of the worktree were compared with the snapshot and are the same. The refs exist only on O-PC.
**The worktree's own diff also shows work that has landed.** The unlanded part is the difference between the two
snapshots: 38 files, two of them documents.

Merged with `p5-land` as the base, it applies to `e249984df47` without a text conflict. That says nothing about
whether it compiles: `4f3fe4b00df` rewrote layout underneath it.

## Phase 1. Turnstone against Genet's latest `main`

Turnstone's `main` (`d62fd2fc`) was pushed after Genet's `e249984df47`, and the dependency set recorded with
that commit names `e249984df47`. Its commit hook runs clippy over the workspace. So the default features have
probably been compiled against today's Genet. No test run against it was found, and `scripted-webgl`, the
feature that runs pages' scripts, is not in the default set.

1. Make a worktree of Turnstone's `origin/main`, resolve fresh, and note Genet's commit.
2. Run `cargo check --workspace --all-targets`, then the same for the `turnstone` package with
   `--features scripted-webgl` and with `--features weld`.
3. Run the workspace's tests.
4. Open a page with scripts, custom elements and a modal dialog in the app, and look at the whole frame.
5. Compare the picture at a window scale other than 1. No host sets `Device.resolution` yet, so boxes snap to
   whole CSS pixels there (see "What changed for hosts" in the
   [handoff](2026-12-26_standards_conformance_handoff.md)). Record what it looks like.

**Done when** all three configurations compile, the tests pass or each failure is shown to exist without the new
Genet, and the page draws and answers clicks. Breaks that Genet's changes cause in Turnstone are fixed in
Turnstone. A fault in Genet is fixed in Genet with a test.

## Phase 2. Bring the saved work onto `main`

Leave `genet-page-look` as it is until phase 5 is on `main`; with the snapshot it is all there is, and both are on O-PC only.

1. Fetch, then compute the merged tree in `Code\repos\genet` (Git Bash). This writes objects only:

   ```bash
   git merge-tree --write-tree --merge-base=refs/snapshots/p5-land origin/main refs/snapshots/paused-page-basics
   ```

2. Make a worktree `Code\worktrees\genet-page-basics` on `origin/main`. This can take five minutes. In it,
   `git checkout <tree> -- .` brings in the files. The saved part deletes none.
3. **Put the two documents back:**
   `git checkout origin/main -- design_docs/DOC_README.md design_docs/2026-10-20_component_model_plan.md`.
   The snapshot holds older texts. Taking them would delete finding F11 and the progress entry of P2 and P5.
4. Remove the one comment that the saved part adds, above `FocusScope::having` in `genet-events/focus.rs`.
5. Compile the packages `genet-events`, `genet-scripted-dom`, `genet-runtime` (the folder `script-runtime-api`),
   `genet-scripted` and `genet-documents`, tests included.

**Another branch touches the same files.** `load-events` (`Code\worktrees\genet-host-events`, last commit
2026-12-26 23:58) changes seven of these source files and conflicts in `genet-scripted-dom/lib.rs`. It is not pushed. If it has
landed when you start, keep both sides: its style owners and the `slots` field. If not, land first and leave its
worktree alone.

**Done when** the five crates and their tests compile on both engines, and the diff against `origin/main` holds
only the saved work.

## Phase 3. Finish the four pieces

They share `bootstrap.js`, `lib.rs` and `dom/mod.rs`. One commit per piece is wanted where the files allow it.

### Slots

`genet-scripted-dom/slots.rs` replaces the assignment code in `shadow.rs`. Changes are signalled, and the
`slotchange` event is sent once at the microtask checkpoint with the mutation observers (`moTakeSlots` in
`bootstrap.js`, `has_slot_changes` in `checkpoint.rs`). Tests: `genet-scripted-dom/slots/tests.rs`,
`genet-scripted-dom/tests/slots.rs`, `script-runtime-api/tests/slots.rs`. They passed before the merge
*(reported)*. A run with 20,000 children was slow at one point; the notes don't say whether that was solved.

**Done when** these tests pass on both engines, one event follows many changes, `assign()` and flattened
`assignedNodes` follow the DOM standard, and assigning 20,000 children grows in proportion to their number.

### Console

`script-runtime-api/console.js` and `console.rs`: all 19 methods, for windows and workers. The host still reads
lines from `HostState::console`, which now drops its oldest tenth at 10,000 lines. Its own tests passed
*(reported)*; the whole suites have not run with it.

**Done when** `tests/console.rs` passes on both engines, a worker can call `console.warn`, and no reader of
`HostState::console` in Genet or Turnstone depends on an index into that list staying valid.

### Basic page functions

`dom/members/documents.js`, `token_lists.js`, `traversal.js`, `dom/walk.rs`, `dom/member_scripts.rs`, writable
`nodeValue`, and argument checks. Known faults:

| Fault | Where | What to do |
|---|---|---|
| `splitText()` without an argument is accepted | `Text.prototype.splitText` in `bootstrap.js` | Add the check its neighbours have: `needs(arguments.length, 1, 'splitText')` |
| A `NodeIterator` gets a `SecurityError` when its node is removed *(reported)* | `tests/tree_walks.rs`, `iterators_step_aside_when_their_node_goes` | Find the cause first. See below |
| A test wants `typeof NodeFilter` to be `object` | `dom/tests.rs`, near line 869 | It is a callback interface object: expect `function` |
| A test adds `null` to `null` and expects text | `tests/made_documents.rs`, `d.textContent + d.nodeValue` | Turn the first into text |

Leads for the `SecurityError`, not verified: the only DOM code in Rust that raises it is `resolve_owner` in
`dom/adoption.rs`, when the current realm and the node's owner differ in origin. `leaveNode` and `leaveChildren`
in `traversal.js` are installed once per agent by the first realm, and `iterators` is shared by all realms. Don't
loosen the origin check to make the test pass.

**Done when** `tree_walks`, `token_lists` and `made_documents` pass on both engines, and an iterator in one frame
is right after a node goes in another frame of the same origin.

### Focus in shadow trees

`genet-events/focus.rs`: `FocusScope::having` gives it the focused node, `held` says whether a host that
delegates focus already contains it, and `focus_area` then leaves the focus where it is. The callers are
`focus_host_node` in `genet-scripted/document.rs`, the `focus:` keys in `dom/form_controls.rs`, and
`changeFocus` in `bootstrap.js`. Never compiled *(reported)*, and the snapshot adds no test for it.

Write tests on both engines, beside those in `script-runtime-api/tests/focus_keyboard.rs`, for:

- `focus()` on a delegating host whose tree already has the focus: nothing moves.
- A press on such a host, and on plain text inside it: the inner focus stays.
- `focus()` on a delegating host without focus: the first focusable area gets it, `autofocus` first.
- Hosts inside hosts, a label for a delegating host, and a host inside a modal dialog.

**Done when** those pass and the existing focus tests still do.

## Phase 4. Measure and land

1. Whole suites of the five crates, and of `genet-idb`, `genet-page-storage`, `genet-livery` and `genet-render`.
   The Vano half of `genet-scripted` and `genet-documents` needs `RUSTFLAGS="--cfg genet_vano"`;
   `genet-documents` also needs `--features scripted`. Build `genet-worker` together with Ortet, or worker tests
   run an old binary. `multisample_draw_and_resolve` in `webgl_binding` fails on `main` too *(reported)*.
2. Web tests on Nova, the merge base against this work, with the same tests and settings: `dom/nodes`,
   `dom/traversal`, `dom/lists`, `shadow-dom`, `custom-elements`, `console`, `html/interaction/focus`. The last
   counts, at `7d55f5641c4`, were 12,826 of 14,930 for `shadow-dom` and 3,930 of 4,102 for `custom-elements`.
   Measure the base again, because layout has changed since.
3. The speed of creating, appending, moving and removing elements, before and after, in a release build.
4. Records: P4 of the [component model](2026-10-20_component_model_plan.md) for slots and focus, the
   [members plan](2026-12-26_everyday_members_plan.md) for the console and page functions, their lines in the
   index, and counts in each plan's receipt file under `Code\testing\genet\design_docs\archive_docs\receipts\`.

**Done when** no test that passed on the base is lost, or each loss is named with its cause; moving elements is
not slower; and the work and its records are on `main`.

## Phase 5. `window.open`

The design is in [Windows that pages open](2026-12-26_opened_windows_plan.md), already on `main`. Follow its four
phases and their done-conditions. See that plan for current progress.

- Its phase 3 changes Turnstone and is bound by Mark's D11 there: a real child tile for a verified gesture,
  otherwise the link's actions, nothing opened by itself.
- Without a host policy the answer stays `Refuse`.
- Phases 1 and 2 can land in Genet before Turnstone answers.

**Done when** that plan's phases are done, or it says what is left and why. Then `genet-page-look` can go, after
a check that `main` holds everything in it.

## Phase 6. The remaining checks

### Dialogs

The handoff said that dialogs were drawn too small and too high until positioned boxes were repaired. **That
repair landed in `4f3fe4b00df`**, after the note was written: automatic margins and `fit-content` of positioned
boxes. Its test pages `genet-livery/tests/pages/centered_dialogs.txt` hold a browser's numbers, and none is
marked as different. What is missing is a look at a real page.

**Done when** a `showModal()` dialog with only the default style, long and short, stands in the middle in a
page with scripts and in Turnstone, and a test in `genet-scripted/tests/open_layers.rs` checks that place. The
tests there set `left`, `top` and a size, so they don't cover it.

### Companion's map on O-PC

The fixes are on Turnstone's `main`, the checkpoint one as `a1dca6aa`. They were measured on the M4 iMac only.
Build the extension's package from Turnstone's `main` and run
`ports/graphshell/web/extension/qualify-pacing.mjs chromium <package> <new folder>` while nothing else builds.
It loads 500 pages, 1,000 pairs and 10,000 visits by default.

**Done when** O-PC's numbers stand beside the iMac's in the receipts of Turnstone's
`2026-12-23_large_graphs_plan.md`, measured against the targets in the script. If it misses them, record a
profile of the longest frames and say what fills them.

### Knot's tests

Knot compiled against that day's Graphshell at `49353a4` *(reported)*, and its tests weren't run. `main` has
moved to `3f52cf7`, and its main checkout holds four uncommitted files of somebody else's.

**Done when** the tests of the whole Knot workspace have run in a worktree of `origin/main`, and each failure is
fixed or shown to come from elsewhere.

## Waiting on Mark: do not run these

Codex doesn't merge, rename, release or delete any of this without Mark's own word in its session. Conflicts were
counted again on 2026-12-27 without saving a merge.

| What | State | What it needs |
|---|---|---|
| Land `graphshell-l6d` | 8 commits, 3 uncommitted files, 30 conflicts | His yes. It makes Graphshell refuse old stores, so each machine's saved data is checked first |
| Land the Scry renames, `wgpu-scry-names` | 4 commits, 8 conflicts | His yes, and a new release |
| Land the Weld renames, `wgpu-weld-scry-names` | 1 commit, 10 conflicts | The same, together with Scry's. Inker, `wgpu-cue` and Turnstone move with them |
| Drop `turnstone-winit-beta4` | 48 uncommitted files. `main` asks for beta.5 or later | His yes. The files are uncommitted, so dropping them is final |

Keep `mere-synthesis`, `wgpu-weld-wgpu31` (its wgpu 31 support is only in uncommitted files) and
`turnstone-synthesis` as they are.

## What Claude's review needs

The commits of each phase, the web test counts before and after with the lost tests by name, the tests that were
not run and why, and every place where the work departed from this plan.

## Findings

- 2026-12-27: the dialog repair is on `main`. The handoff was out of date there.
- 2026-12-27: Turnstone's newest commit was resolved against Genet's newest. The handoff was out of date there
  too; tests and the scripted build are still open.
- 2026-12-27: the saved documents would undo two entries on `main` if they were merged with the code.

- 2026-12-28: the saved delta applied to current Genet main after excluding its two documents.
  The active host-events stack shares source paths and remains separate.
- 2026-12-28: iterator removal reused the first realm's traversal function after navigation
  and in same-origin frames. Realm-local removal hooks now use the shared iterator list with
  the active realm's native traversal function and existing origin checks.
- 2026-12-28: bulk manual slot reassignment scanned the old slot on each moved node. Filtering
  once per affected slot preserves order and makes the measured reassignment cost proportional
  to the child count over the tested range.
- 2026-12-28: the focus check now follows DOM parents and shadow hosts. The previous root
  lookup crossed the shadow boundary before the code could identify the host.
- 2026-12-28: both engines center short and wrapped default modals in the new
  `genet-scripted/tests/open_layers.rs` regression. Firefox on T-PC confirms the reference
  geometry. Headed Ortet on T-PC opened both forms and confirmed the custom element through
  the modal button on both engines at 1.25 scale. See Progress for the later Turnstone check.

- 2026-12-30. The static RTL list marker assertion and the range width after
  a margin change also fail in an unchanged checkout. The WebGL multisample
  check passed on both engines in the first run.

- 2026-12-30. The first paired web run found that a delegating host cleared
  focus from a slotted child. The host contains that child, but its shadow
  root does not. The unfocusing steps test the latter relationship.

- 2026-12-30. Checking the argument count only when the first argument is
  undefined keeps the missing-argument exception in `createElement`. Appending
  an ordinary node takes the direct path. Custom element reactions still
  run when required. Repeated release measurements favored the changed
  build for append and move in the aggregate.

## Progress

- 2026-12-27: plan.
- 2026-12-28: recovered and compiled the source delta on T-PC. The focused console, traversal,
  documents, token lists, slots, focus, frame realms and dialog suites passed. Run evidence is
  under `Code/testing/genet/browser-standards-1228/`.

- 2026-12-30. Pulled current main into both qualification worktrees and confirmed that the recovered patch kept its identity. Repeated the failing layout checks on the clean base.

- 2026-12-30. Finished the nine-package rerun and compared both failure
  signatures with the clean base. The repeated paired web tests retained
  every pass. Pulling the Ortet source-owner change left the source patch,
  dependency trees and features of the tested packages and web runner
  unchanged. Rebuilt Ortet and the worker together.
- 2026-12-30. The Windows workspace's two blocked targets passed separately.
  The fixture needed its Git line endings and the library executable needed
  the CEF runtime on its search path. A fresh Windows resolution includes
  the newer Genet and Turnstone revisions.
- 2026-12-30. The recovered work and its records landed through `fcca357499c`.
  The [opened windows plan](2026-12-26_opened_windows_plan.md#what-remains)
  distinguishes the tested engine paths from the host and agent work left.
  Knot's newer workspace passed after refreshing the local Chirograph
  resolution. The Turnstone workspace timed out waiting for one temporary
  device to receive a session. Its unchanged test executable passed that
  case alone.
- 2026-12-30. Turnstone on O-PC presented the whole frame at 2x on both
  engines. Short and wrapped default dialogs centered in the page.
  Confirm changed the custom element's heading in each case. The
  scenario needed a signed-in desktop to present a frame.
- 2026-12-31. The Chromium pacing runner on O-PC completed its page write
  with a longer frame budget. The default run and active CPU profile
  both finished without one. Turnstone's large graphs receipt records all
  three results beside the iMac measurements.
- 2026-12-31. The opened-window run kept all the previous package passes.
  A later regression check found that moving the host could leave a local
  child in a runtime of the wrong site. The host now refuses the move until
  the local window closes. Both engines passed the check.

- 2026-12-31. Companion reached the frame limit before scheduling the
  first write. Moving the first attempt earlier let both default-length
  runs exercise it. See Turnstone's large graphs plan and its receipt.
- 2026-12-31. The opened-window tests now cover shared site agents and
  live child sessions on both engines. Turnstone's D28 settles what a
  verified click means for each site setting.

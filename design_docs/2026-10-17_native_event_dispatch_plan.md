# Native event dispatch, focus and activation (plan, 2026-10-17)

**Moved 2026-12-07** from `docs/` when the two doc homes were merged. Plans it cites as parents or siblings that finished are now in `archive_docs/2026-12-07/`; the Buckram master is succeeded by the [Buckram remaining plan](2026-12-07_buckram_remaining_plan.md).

Status: **approved 2026-10-17 as proposed (rulings in §6); Phases 0, 1 and 2 landed (Phase 2 on
2026-10-28); Phase 3 in progress (2026-12-14), Phase 4 open. Of phase 5, pointer, key, focus
and scroll dispatch from the host are built (2026-12-27).** The event classes for
scripts come from one table since 2026-12-26 (§10). Supersedes the
two-dispatcher "shared scenario table" approach of the
[2026-06-01 convergence plan](./archive_docs/2026-12-07/2026-06-01_event_model_convergence_plan.md): that
plan kept two algorithms and tested them for agreement. This one removes the
second algorithm.

## Problem

WPT tests Genet, not Cambium. Cambium inherits conformance only where it goes
through Genet. Today events, focus and activation exist twice, so WPT progress on
`dom/events` or `html/interaction/focus` never reaches the GUI, and the GUI's
focus/activation behaviour is not under WPT at all.

Cambium's ownership rule says otherwise
([architecture, "Ownership"](../../cambium/design_docs/cambium_docs/technical_architecture/2026-09-03_cambium_architecture.md)):
"Genet owns DOM, style, layout, paint, input, accessibility, and browser
behavior." Two precedents already follow it: accessible names (Genet computes,
Cambium's AccessKit tree and Mesquite selectors consume) and forms field
ownership (moved to Genet 2026-10-07).

## Verified current state (2026-10-16)

Cambium (`cambium/crates/cambium/cambium/src/`):

- `context.rs` keeps eight listener registries on `GenetCtx`:
  `register_click` (:339), `register_key` (:378), `register_focusable` (:422),
  `register_focus` (:447), `register_pointer` (:464), `register_value` (:481),
  `register_file` (:491), `register_hover` (:511), `register_wheel` (:528).
  Click and key handlers carry a per-listener `capture` bit.
- `runner.rs` owns: the focus pointer (`RunnerTree.focus`), click-to-focus and
  focus/blur routing (`dispatch_click` :426, `route_focus_transition` :372), the
  capture-then-bubble walk (`phase_ordered_paths` :345, `Propagation` flags
  checked between paths), Tab traversal (`focus_traverse` :591,
  `collect_focusables` :1506 pre-order, optional wrap or exit), Enter/Space
  activation (`semantic_activation_matches` :1519, synthesised click in
  `dispatch_key` :641), default-prevented tracking (`last_default_prevented`),
  pointer capture (:814-:917), hover (:944), wheel (:1104), dead-node scrubbing
  (:292).
- Not a bubbling walk: pointer, hover, wheel and value route to the *nearest
  ancestor with a handler*, not through a path.

Genet (`genet/components/`):

- `script-runtime-api/lib.rs:1236` `dispatch_event` evals `__dispatchSynthetic`;
  `"click"` diverts to `dispatch_form_activation`
  (`form_submission.rs:325`, `formActivateRaw`); keydown to `dispatch_form_keydown`
  (:335, implicit submission only). Nothing runs without a script engine.
- The real algorithm is JS: `dom/bootstrap.js` `addEventListener` :994, `fire`
  :1013 (once, passive, stopImmediate, exception reporting), `dispatchNodeEvent`
  :1042 (path through shadow host when `composed`, retargeting, window appended,
  click activation target via `formOperations`). The path walk uses
  `parentNode` plus shadow host; I found no assigned-slot step in it (verify in
  Phase 1; `assignedSlot` itself exists, :6565).
- Focus: only a host-projected `hostFocusedRef` set by `formFocusRaw`
  (`form_submission.rs:316`) feeding `document.activeElement` (:2767). A grep of
  the DOM bootstrap found no `focus()`/`blur()`, sequential navigation, focus
  events or tabindex processing (only the reflected `tabIndex` IDL). So the
  Genet side of `html/interaction/focus` is largely greenfield; Cambium's runner
  is currently the only working focus model.
- Shadow state needed by the path already lives in Rust: `shadow_root_of`,
  `shadow_host_of`, `assigned_slot_of` (`genet-scripted-dom/shadow.rs`).

## 1. Inventory: spec behaviour Cambium implements itself

| Behaviour (Cambium today) | Spec area | WPT dir | Disposition |
|---|---|---|---|
| Listener lists per node, registration order, stacked listeners | DOM EventTarget | `dom/events` | Move |
| `capture()` per-listener phase; capture/bubble walk | DOM dispatch algorithm | `dom/events` | Move |
| `stop_propagation` / stop-immediate / `prevent_default` via shared cell | DOM Event flags | `dom/events` | Move |
| Passive listeners (none natively) | DOM, UI Events wheel/touch | `dom/events` | Add via layer |
| Shadow retargeting, `composedPath` (none natively) | DOM, Shadow DOM | `dom/events`, `shadow-dom` | Add via layer |
| Click target resolution, click event | UI Events, Pointer Events | `uievents/mouse`, `pointerevents` | Move |
| Click-to-focus (nearest focusable ancestor, clear on miss) | HTML focus update steps, mousedown default | `html/interaction/focus`, `uievents/focus` | Move |
| focus/blur routing, lost-then-gained order | HTML focus events, UI Events | `uievents/focus`, `html/interaction/focus` | Move (adds focusin/out, relatedTarget) |
| Focus pointer, liveness scrub on removal | HTML focus fixup rule | `html/interaction/focus/focus-management` | Move |
| Focusable set = key handler or `focusable()` marker | HTML focusable areas, tabindex | `.../sequential-focus-navigation-and-the-tabindex-attribute` | Move; Cambium supplies a native flag |
| Tab / Shift+Tab, DOM pre-order, wrap | HTML sequential focus navigation | `html/interaction/focus` | Move (spec order: tabindex>0 first, shadow-flat) |
| Focus exits at set ends (`FocusExit`) | HTML "move focus to browser UI" | same | Move as outcome; wrap-vs-exit stays host policy |
| Enter/Space synthesises click on native button/other | UI Events keyboard, HTML activation behaviour | `uievents/keyboard`, `html/semantics/forms`, `html/semantics/interactive-elements` | Move (native elements) |
| Enter/Space on `role=button/checkbox/switch` | ARIA APG, not core spec | none | Stays Cambium policy, registered as a native activation hook |
| Default-prevented gates host default (Tab, activation, Space scroll) | DOM canceled flag, "default action" | `dom/events` | Move: `DispatchOutcome` |
| Pointer-down capture, move/up routing, owner pointer id | Pointer Events capture | `pointerevents` | Move |
| Hover enter/leave routed to nearest handler | Pointer/Mouse enter-leave-over-out | `pointerevents`, `uievents/mouse` | Move (semantic change, see risks) |
| Wheel to nearest scroll handler | UI Events WheelEvent, passive defaults | `uievents/mouse`, `dom/events` | Move |
| `OpenFile` request/response | HTML file input activation | `html/semantics/forms/the-input-element` | Request seam stays; activation moves |
| Value events (AccessKit set-value) | none (assistive tech action) | none | Stays Cambium; delivered as a native synthetic event |
| Roving tabs (`take_tab_focus`, tablist arrows), radio groups, command-menu F10/Alt | APG widget patterns | none | Stays Cambium policy |

## 2. Target design: a Rust EventTarget layer

One registry and one dispatch algorithm in Rust, with no script-engine types.

```text
Registry (per document)         EventState (Rc, shared)         Invoker (per owner)
  node -> [Listener]              type, bubbles, cancelable,      fn invoke(&mut self,
  Listener {                      composed, trusted, data,          listener_token,
    owner: OwnerId,               target, current_target,           &mut EventState)
    token: u64,                   phase, path, flags:
    type, capture,                stop, stop_immediate,
    once, passive }               canceled, in_passive
```

- **Listener = (owner, token).** Owners are `Script` (JS function, token is the
  engine's rooted callback handle) or a native owner such as a Cambium runner
  (token indexes the runner's view-path table). The layer never calls a closure
  it cannot name; it asks the owner's `Invoker`. This keeps engine types out and
  gives Cambium its `View::message` call with `&mut State`.
- **Dispatch** implements the DOM algorithm: get-the-parent with shadow-including
  path and assigned slots, `composed`, target retargeting per path item, window
  at the root, `composedPath` visibility for closed roots, capture / at-target /
  bubble, per-node listener snapshot, `once`, `passive` (preventDefault ignored
  while in a passive listener), `stopPropagation`, `stopImmediatePropagation`,
  canceled flag, exception reporting delegated to the owner, legacy pre-activation
  and activation behaviour (below). Returns
  `DispatchOutcome { canceled, default_actions_run }`.
- **Mixed documents interleave in spec order** because both owners' listeners sit
  in the same per-node list, ordered by registration. One `dispatch` call drives
  all owners.
- **Activation behaviour** (`activation_behavior(node, event)`): the element
  table currently in `genet-scripted-dom` forms code plus `<a>`, `<label>`,
  `<details>/<summary>`, checkbox/radio legacy-pre-activation. Runs after the
  path completes if not canceled. Keyboard Enter/Space synthesise a click through
  the same `dispatch`, so native and script clicks share one path.
- **Focus module** (`focus.rs` in the same crate): focus update steps with
  focus/blur/focusin/focusout and `relatedTarget`, `activeElement` including
  shadow retargeting, `focus()`/`blur()`, `autofocus`, fixup on removal or
  `inert`/`hidden`, tabindex parse, focusable-area test, sequential navigation
  (tabindex>0 ascending, then 0 in shadow-flat tree order, `delegatesFocus`,
  sequential starting point), `Navigation::{Moved, Exited(dir)}`. Wrapping is a
  parameter.
- **`FocusEnv` trait** supplied by the host for what the DOM cannot know: "being
  rendered" (display:none, visibility), inert, and a native-focusable flag for
  toolkit nodes. A script-only document gets a conservative default.
- **Event data.** `EventData::{Plain, Pointer, Key, Wheel, Focus, Custom}` carries
  typed payloads. The JS `Event` object becomes a projection of `EventState`
  (flags `__stop`, `__canceled` etc. disappear from JS); Cambium's `PointerClick`
  and `KeyEvent` wrap the same state.
- **Fast path.** A per-document count of listeners by type lets `pointermove` and
  `wheel` skip path construction when nobody listens, so Cambium's hot path does
  not regress.

## 3. Crate ownership and seam effects

- **New crate `genet-events`** (`components/genet-events`), depends on
  `genet-scripted-dom` (NodeId, tree, shadow accessors) and `layout-dom-api`;
  **no** dependency on `script-engine-api`, Boa or Nova. Published at 0.0.1 on
  2026-11-02 at Mark's instruction, while the API is still unsettled (Phases 3 to 5
  not started), because Mere's Cambium 0.6.1 depends on it; 0.0.x signals that.
- `script-runtime-api` depends on it and keeps only a thin binding:
  `addEventListener` registers `Listener{owner: Script, token}`; its `Invoker`
  calls the engine through `script-engine-api`; `dispatchEvent` calls the layer;
  `dispatch_event` and `dispatch_form_*` become wrappers over host-facing
  `genet-events` calls. `bootstrap.js` loses `fire`, `dispatchNodeEvent`, the
  listener maps and `formOperations` wiring (~150 lines), keeping the wrapper
  classes. The crate stays engine-neutral.
- `genet-scripted-dom` (published, 0.1.2): **additive only**: an
  `event_parent(node, event)` helper (slot/shadow aware) if the accessors are not
  enough, a live-node hook so the registry can drop listeners on node removal, and
  possibly tabindex/disabled helpers. Additive pub methods mean a minor bump; no
  existing signature changes. The form activation code currently here stays here
  and is called by `activation_behavior`.
- `layout-dom-api` (published): **no change** in the plan. The layer does not
  need to be generic over `LayoutDom`; Cambium already depends on `ScriptedDom`.
- Non-Node EventTargets (`AbortSignal`, `MessagePort`, `WebSocket`, `Worker`,
  `XMLHttpRequest`) stay on the JS side through Phase 5. The registry's key is an
  `EventTargetId` so they can move later.

## 4. Cambium migration

The runner shrinks to translating "listener fired → meristem message path".

- `GenetCtx::register_click/key/...` stay as `pub` methods with unchanged
  signatures. They now call `Registry::add_listener(node, Listener{owner:
  cambium, token})` and record `token → view path` locally. Unregister removes
  by token. The eight maps and `Handler` bookkeeping disappear.
- Cambium implements `Invoker`: `invoke(token, state)` builds the typed
  `DynMessage` from `EventState` and calls `view.message(...)`. The rebuild
  happens after `dispatch` returns, exactly as today (no rebuild between
  listeners now).
- Public API stays stable: `OnClick`, `OnKey`, `.capture()`, `Propagation`.
  `Propagation` becomes a handle onto the shared `EventState`; its methods keep
  their names. The Cambium-only `key_target`/`tab_focus` fields move to a
  Cambium-side post-dispatch hook.
- `focus`, `focus_traverse`, `focusables`, `set_focus`, `set_focus_exits` become
  calls on the layer's focus module; `FocusExit` maps to `Navigation::Exited`.
  `focusable()` and key-handling nodes set the native-focusable flag.
- Pointer, hover, wheel: native listeners on pointerdown/move/up, pointerover/out
  and wheel. "Nearest handler" is reproduced by the handler calling
  `stop_propagation()` after it handles the event.
- Stays in Cambium: roving tabs, radio groups, command-menu keys, ARIA-role
  activation (registered as a native activation hook), value events, focus-exit
  vs wrap choice.
- Hosts (`cambium-genet-winit-host`, `genet-winit-host`) call one entry point
  (`dispatch_input`) for hit-tested pointer and focused keyboard input, instead
  of choosing between runner methods and `ScriptRuntime::dispatch_event`.

## 5. Phasing and gates

Each phase lands on main on its own and keeps both products green. "Cambium
green" means `cargo test -p cambium` (`tests.rs`, 146 test functions plus the
runner and per-control tests) and the Mesquite scenario suites in
`crates/cambium/mesquite`. "WPT gate" means the pass count per file does not drop
against the recorded baseline in `ports/genet-wpt/expectations/testharness` and the
named subset runs **through the Rust layer** (the script binding delegates; no JS
fallback path).

| Phase | Work | Gate |
|---|---|---|
| 0 | Record baselines: `dom/events`, `uievents`, `pointerevents`, `html/interaction/focus`, selected `html/semantics` subsets, per-file pass counts on Boa and Nova. Keep the 2026-06-01 scenario table as the cross-check. | Baselines committed to the expectations tree. |
| 1 | `genet-events` core: registry, path (shadow, slots, window), phases, flags, once/passive, `composedPath`. JS binding delegates; JS dispatcher deleted. Cambium untouched. | WPT `dom/events` subset, `shadow-dom` event tests: no per-file regression, assigned-slot path cases improve. `script-runtime-api` event tests pass on Boa and Nova. Cambium green. |
| 2 | Cambium click/key/focus listeners register on the layer; runner routes through `Invoker`; eight registries removed. Mixed-document test (JS and Cambium listeners on one node interleave by registration). | Cambium green, including capture/stop/prevent tests. Shared scenario table passes against the single implementation. `dom/events` unchanged. |
| 3 | Activation behaviour and keyboard activation into Rust; `formOperations` JS wiring removed. | WPT `html/semantics/forms` (checkbox, radio, button, label), `interactive-elements`, `uievents/keyboard` subsets: no regression. Cambium activation tests and Mesquite click/keyboard scenarios green. |
| 4 | Focus model: focus update steps and events, `focus()`/`blur()`, `activeElement`, fixup, sequential navigation, `delegatesFocus`, autofocus. Runner focus code deleted. | WPT `html/interaction/focus` (`focus-management`, `sequential-focus-navigation-and-the-tabindex-attribute`, `document-level-focus-apis`) and `uievents/focus` improve over baseline. Cambium Tab/Shift+Tab, focus-exit and click-to-focus tests green. |
| 5 | Pointer capture, hover/enter/leave, wheel through the layer; runner reduced to the translator; update the architecture "Ownership" section to name this. | WPT `pointerevents` and `uievents/mouse` subsets: no regression. Cambium pointer, hover, wheel and slider tests and Mesquite hover/drag/wheel scenarios green. Hot-path benchmark (pointermove, wheel) within noise of Phase 0. |

If a gate fails, the phase reverts rather than carrying a fallback dispatcher.

## 6. Risks and open questions for the owner

1. **Crate placement.** Recommended: new `genet-events`. Alternative: inside
   `genet-scripted-dom`, which avoids a registry-cleanup hook but grows a
   published crate and ties events to its release cadence. Which?
   **Ruling (ruled 2026-10-17: as proposed):** a new `genet-events` crate.
2. **Re-entrancy.** A script listener can call `dispatchEvent` that reaches a
   Cambium listener while the runner is borrowed (native dispatch → JS listener →
   nested dispatch). Proposed rule: the runner's state sits behind a try-borrow
   and a nested native invoke is queued and run when the outer dispatch unwinds,
   with a flagged ordering deviation. Acceptable, or must nested dispatch be
   synchronous?
   **Ruling (ruled 2026-10-17: as proposed):** a nested native invoke is queued and
   runs when the outer dispatch unwinds; the ordering deviation stays flagged.
3. **Focusable marking.** Cambium nodes become focusable through a native flag in
   the layer (no DOM change, proposed) or by emitting `tabindex="0"` attributes
   (visible to selectors and accessibility, but mutates the DOM and the AccessKit
   projection).
   **Ruling (ruled 2026-10-17: as proposed):** a native focusable flag, no
   `tabindex` mutation.
4. **Focus scope with several windows in one document.** Cambium's forest-DOM
   projection mounts N windows as sibling subtrees of one document, but a spec
   document has one focused area. Proposal: a focus scope per mount root. Needs a
   ruling because it departs from the spec's single focused area.
   **Ruling (ruled 2026-10-17: as proposed):** one focus scope per mount root.
5. **Behaviour changes users will see.** Tab order moves from pre-order to spec
   order (positive tabindex first, shadow-flat). Hover moves from "nearest
   handler" to enter/leave semantics; mitigated by stop_propagation in the
   handler, covered by Mesquite hover scenarios. Accept both?
   **Ruling (ruled 2026-10-17: as proposed):** accept the Tab-order and hover
   behaviour changes.
6. **JS callback lifetime.** Registry-held script tokens must keep callbacks
   rooted and release them when the node dies or the realm tears down. The shape
   of that handle differs between Boa and Nova; Phase 1 needs a short spike on
   both before the design is final.
   **Ruling (ruled 2026-10-17: as proposed):** use the callback-lifetime shape the
   plan proposes.
7. **Performance.** Per-dispatch `EventState` and cross-owner invocation on
   pointermove and wheel. Fast path in §2 plus the Phase 5 benchmark gate; if it
   fails the gate, the fallback is a per-type native listener index, not a second
   dispatcher.
   **Ruling (ruled 2026-10-17: as proposed):** the plan's fast path and its Phase 5
   gate.
8. **ARIA-role activation.** Spec is silent on Enter/Space for `role=button`. Keep
   as Cambium policy (proposed) or drop it and require authors to use native
   elements.
   **Ruling (ruled 2026-10-17: as proposed):** `role=button` Enter/Space stays
   Cambium policy.
9. **Superseded plan.** Mark the 2026-06-01 convergence plan as superseded once
   Phase 2 lands, keeping its scenario table as a permanent test.
   **Ruling (ruled 2026-10-17: as proposed):** mark the 2026-06-01 convergence plan
   superseded after Phase 2.

## 7. Phase 0, 1 and 2 results

### Phases 0 and 1 (2026-10-17)

Baselines are `ports/genet-wpt/expectations/testharness/<subset>_<engine>.json`,
recorded with the release runner (`--jobs 6`) on the rebased main before any
Phase 1 code. Subtests passed / total, Boa and Nova identical except where shown.

| Subset | Phase 0 | Phase 1 |
|---|---|---|
| `dom/events` | 308/721 Boa, 309/723 Nova | 314/721 Boa, 315/723 Nova |
| `shadow-dom` | 1462/2237 | 1501/2237 |
| `uievents` | 20/116 | 20/116 |
| `pointerevents` | 145/638 | 145/638 |
| `html/interaction/focus` | 117/639 | 117/639 |
| `html/semantics/forms/the-input-element` | 904/1457 | 904/1457 |
| `.../the-button-element` | 42/63 | 42/63 |
| `.../the-label-element` | 83/159 | 83/159 |
| `html/semantics/interactive-elements` | 24/512 | 24/512 |

No file regressed in any subset on either engine. `dom/events` and `shadow-dom`
files that gained passes are the expectation files now committed at the Phase 1
values; the other subsets keep their Phase 0 files.

What Phase 1 built, and where it differs from the sketch in §2:

- `genet-events` holds the registry, the shadow-including path (slots, closed
  trees, window), phases, stop/once/passive flags and `composedPath`. The
  window is keyed per realm, not per object: the WindowProxy outlives a
  navigation but its listeners must not.
- A JS callback stays on its target's wrapper (agent-wide `WeakMap`), so it is
  collected with the wrapper; the registry holds only `(owner, token)`. Rust
  runs a listener through the dispatching realm's own `evHook`, handed to every
  native dispatch, so a wrapper whose realm was discarded still works. This is
  the callback-lifetime shape ruled in §6 item 6; no per-engine rooted handle was
  needed. Dead nodes' listeners are dropped at the GC tick.
- Deleted: the JS `fire`, the path walk in `dispatchNodeEvent`, `EventTarget.__fire`,
  `__composedPathVisible`, the `__listeners` maps and `__dispatchSynthetic`. Host
  input dispatch now builds its event in a three-line `__dispatchHostEvent` and
  hands it to the native walk; `dispatchNodeEvent` survives only as the call into it.
- Activation behaviour is still the JS `formOperations` code, reached from the
  Rust walk through the same hook (Phase 3 moves it).
- Not done yet: `relatedTarget` retargeting (the field is not projected), `signal`
  in `addEventListener` options, and `window.event`.
- Environment notes: dedicated-worker WPT variants errored on every engine from
  2026-10-17 ("Worker cancellation is unsupported by this script engine"), so the
  Phase 0 baselines counted them as errors. Since 2026-10-28 the runner installs
  the worker helper (`GENET_WORKER_HELPER`, else `genet-worker-process` beside
  `genet-wpt`) and hosts them again; the `dom/events` baselines were re-recorded
  then. `genet-compositor` does not compile on macOS at
  current main (`compositor_calayer/errors.rs` and `iosurface.rs` are missing),
  which blocks `cargo test -p script-runtime-api` through its `webgl_wgpu`
  dev-dependency; the suite was run with that dev-dependency removed.
  `frame_arena_boundary` and `cross_arena_replacement` need a WebGL context and
  fail the same way without Phase 1.

### Phase 2 (2026-10-28, mere `43d13ce56`)

Cambium's click, key and focus listeners register in a `genet_events::Registry`
under `Owner(1)` (script is 0), with one token-to-view-path table on `GenetCtx`;
the click, key and focus registries and `click_handlers_at`, `key_handlers_at`,
`focus_handler` and `Handler` are gone. The runner's click and key walks and its
focus transitions go through `genet_events::dispatch` with the runner as the
`Invoker`; the rebuild still follows the walk, and no dispatcher of Cambium's own
is left for those three. Genet is unchanged: mere stays on `a732a7d466b`.

Gate: Cambium lib tests 332 to 345 (13 new, in `event_layer_tests.rs`), the
other Cambium suites unchanged (mesquite 42, cambium-rootstock 193, mere-view
39, cambium-desktop 182), `check` clean for cambium-winit, cambium-a11y and
graphshell-mere. `cambium-desktop`'s `wheel_scenario` has one failing test
(`a_wheel_with_no_target_or_a_typo_fails_the_scenario`, a message mismatch,
"no current DOM target" against "no current pointer target"), failing the same
way before this phase. The 2026-06-01 scenario table now runs as `table_*` in
`event_layer_tests.rs` (click and key walks, focus as the non-bubbling row)
against the single dispatcher; its script column stays `dom_node_events_work`
and `genet-events`' own tests. The convergence plan is marked superseded (ruling
9), in mere's archive and in this directory's copy.

Host reach (2026-10-28, genet `events-host`): `Runtime::events()`, and the same
accessor on `ScriptedDocument` and `LiveryScriptedDocument`, return the shared
`Rc<RefCell<Registry>>`; `set_foreign_invoker(Option<Box<dyn Invoker>>)` on the
runtime and both documents runs other owners' listeners inside a script-driven
walk (without one they are skipped). Proof: `genet-scripted/tests/shared_events.rs`
registers a Rust-owned listener between two JS `addEventListener`s on one
node in a parsed document, dispatches from JS, and reads `js1, rust1, js2` on
Boa and Nova. No mere host carries both: pelt's Cambium runners
(`frisket_surface.rs`) and its `ScriptedDocument` viewer own separate DOMs, so
Cambium's `set_foreign_invoker` stays unwired until a host runs Cambium over a
scripted document; mere's genet pin is unchanged.

Where it differs from the sketch in §4:

- `stop_propagation` ends the walk after the current node, so that node's other
  listeners still run. The old runner stopped at the listener, which is what
  `stop_immediate_propagation` means; the shared table says otherwise.
- Ruling 2 is a queue, not a `RefCell` try-borrow: the walk holds the runner's
  state by `&mut`, so a nested call cannot reach it. `NativeOwner` is the
  endpoint another owner's dispatcher hands Cambium's calls to; it queues them
  and the runner runs them when the walk unwinds. Only `click`, `focus` and
  `blur` calls are kept, since `genet-events` carries no event payload yet (a
  click is synthesised at the origin, as keyboard activation does); a queued
  `keydown` has nothing to build from until typed `EventData` lands.
- Sharing a registry is a seam with no host behind it: `GenetCtx::with_events`,
  `GenetAppRunner::with_events` and `set_foreign_invoker` (the invoker for other
  owners' listeners in the runner's own walks). The mixed-document property is
  tested through that seam with a stand-in for the script runtime
  (`script_and_cambium_listeners_on_one_node_interleave_by_registration_order`,
  `a_runner_walk_runs_a_shared_registrys_script_listeners_in_place`), not with
  a script runtime. Wiring a scripted host needs `events()` on the runtime and
  on genet-scripted's document (no accessor exists, `Runtime`'s registry is
  `pub(crate)`) and one invoker that serves both owners.
- Focus transitions go through the layer as non-bubbling `blur` and `focus`
  events because the observers are registered in it. Traversal, focusable
  marking and the click-to-focus rule stay in Cambium for Phase 4.
- Cambium now depends on `genet-events` (git, 0.0.0, `publish = false`), so
  Cambium cannot be published until this crate is.

### Phase 3 (2026-12-14, Genet)

The existing Rust dispatch walk selects the first activation target before
capture. The script invoker keeps one pre-activation token on that walk,
including checkbox indeterminacy or the previously checked radio. Cancellation
restores that state, checking group membership again. After listeners and
deferred foreign work, the DOM resolves the current control type, disabled
state, owner and target. A link wrapping a label must not navigate as a
second default. Livery receives only the selected link's current href.

The realm binding fires the resulting input/change, reset, submit, forwarded
click or queued disclosure toggle after clearing the original event path.
Keyboard activation uses the host focus and key phases: Space arms on
keydown and clicks on release, Enter uses the control's activation or the
existing implicit form submission decision. A script KeyboardEvent cannot
request those defaults. The label's control and each control's live labels
share the same native association rules, including hidden inputs and duplicate
IDs. Inline cancellation and IDL return-false use the same listener slot.

O-PC release check, 2026-12-14. Both Bole and Vano passed 250 of 303
reported subtests across 55 files (35 all-pass, 9 with failures, 8 errors,
3 skipped per engine). The 54 files with recorded expectations went from
144/299 to 250/301 per engine with no drop in any file's pass count.
These are disk testharness results for the button, label, summary and
keyboard directories, six checkbox/radio files and request-submit-activation.
They are not a full interactive-elements run. In particular:

- A first replay interrupted 36 checks by navigating a cloned link despite
  its inline cancellation. After fixing the handler slot those checks pass,
  as do the 51 noninteractive forwarding checks and 26 labelable-element
  checks. Forwarding now preserves the initiating click's trust.
- The keyboard directory reported only one subtest, which failed. Missing
  testdriver operations, focus, cross-frame access, legacy key fields and
  the two request-submit-activation checks remain gaps. Runtime tests drive
  host keys directly; they do not establish physical keyboard behavior.
- Release tests passed for native activation (16), form submission (124),
  native dispatch (10), listener checkpoints (24), retained tasks (2),
  body load handlers (8), DOM node model (38) and runtime library (320).
  The namespace fixture now uses a lexical function instead of assigning a
  function to the string-valued Window.name. Cambium's 502 library tests
  passed on its existing Genet pin, not against a consumer pin update.

Phase 4 progress is recorded below.

### Phase 5: host mouse and pointer dispatch (2026-12-27)

`genet-scripted/document/pointer.rs` keeps moves until
the pump or next button input. `script-runtime-api/pointer_input` hit tests
through frames, crosses element boundaries, handles capture and sends the
compatibility mouse events through the existing listener registry. The host
receives uncancelled navigation, selection and menu actions. The platform
chooses whether the menu opens on press or release.

**2026-12-28.** The move owns the samples. Both raw and ordinary pointer
events borrow them for that dispatch, including an excursion that ends
where it started. Only a selection in a child needs an extra lookup
after the drag ends. The top document is already checked.

The paths behind hover, active state and clicks are weak. A bulk replacement
can disconnect an entire branch without a detach call. `held_paths.rs` now
cuts the paths in both cases, including shadow replacements, and drops
retired or exported IDs during collection and adoption. A slotted element
can stay connected after its slot leaves.

### Phase 5: host keys, focus and scroll (2026-12-27)

`script-runtime-api/focus.rs` follows the active frame
elements to the innermost document. Tab uses each document's own focus
scope and climbs back through the embedding elements. The document session
keeps wrapping at the edge. A browser host can leave the page instead.
The two paths share the same walk. A host window losing focus keeps the
field active, commits pending edits and suppresses input until it returns.
The focus generation in `dom/bootstrap.js` belongs to the agent: even a
listener in another document can overtake the current change. Windows that
a page opened share the agent and have a focus each (2027-01-01).
The steps also walk through frames of other origins (2027-01-01). Only the
runtime asks across that boundary, so a page still gets no foreign node.

Tab checks whether CSS renders a candidate, not whether the box has
positive area. Even an empty container can be a tab stop.

The wheel follows the hit path, independently of focus and capture. It
fires once. As in [Blink](https://github.com/chromium/chromium/blob/main/third_party/blink/renderer/core/dom/events/event_target.cc#L987-L1018),
a target without a `wheel` listener can receive that same trusted event
under the older name `mousewheel`. Cancellation and object identity carry
through to the next target. Unless cancelled, the first box or viewport with room consumes
the movement. Livery records actual changes, including script and focus
scrolls. `script-runtime-api/scroll.rs` takes one snapshot across documents
before dispatching resize, scroll and scrollend ahead of animation callbacks.
Only document scroll events bubble. Scrolls caused by listeners wait for the next turn.

**2026-12-28.** Livery's `scroll_step` finds the first box that can move
for both document types. The caller still handles the page and frame edges.
Wheel cancellation and dispatch use the same listener rule. Dispatch checks
again at each target because an earlier listener may have changed the list.
Focus resolves the document and field together. Only keyboard scrolling
needs to save the frame path to walk it backwards.

Still open: native pen and touch translation, test-driver migration, smooth
scrolling and gesture-end timing beyond the instant scrolls here, value and
file registries and dispatch, and a host entry point driving both owners
in one walk. Chrome 159 also keeps a sandboxed frame from taking focus by
script before the user has clicked in it (`focus-without-user-activation`);
Genet lets it.

## 8. Listener-boundary microtask checkpoint (2026-12-09)

HTML's "clean up after running script" runs a microtask checkpoint when a
callback returns to an empty JavaScript stack. For an event dispatched from a
task that happens after each listener; for `dispatchEvent` from script it does
not. The runtime used to checkpoint once after the whole dispatch.

- `script-runtime-api/checkpoint.rs` holds the checkpoint's steps once
  (custom element pump, MutationObserver pump, job queue, error report) for two
  callers: the runtime between tasks, and the dispatch walk inside
  `__evDispatch`. The engine drains its queue from a native call through
  `ScriptEngine::pump_microtasks_from_call`, advertised by
  `ExecutionCapabilities::pump_from_call` (Vano, Bole; Piccolo keeps the single
  checkpoint).
- A dispatch is "from a task" while an `EventTask` is open and no script
  listener is running (`AgentState::listener_depth`). The runtime opens one
  around the hooks that fire events (host input and form host ops, transitions,
  animations, touch, wheel, fetch delivery, WebSocket, WebRTC, WebGL loss,
  worker message pumps). A task the bootstrap queues itself opens one with
  `__agentTimers.eventTask(fn)` (postMessage, MessagePort, BroadcastChannel,
  history traversal events); IndexedDB delivery should use the same.
- When Rust will checkpoint after a listener it passes a `k` flag. `evHook`
  then keeps what the listener threw (bit 8) and leaves the passive flag set;
  a `finish` op after the checkpoint reports the exception, clears the passive
  flag and returns the event's flags again, since the listener's microtasks
  may have cancelled or stopped it. This is DOM "inner invoke" order: the
  callback's cleanup, then the report, then the passive flag.
- Limit: author code that UA code calls at depth 0 inside an open task (a
  custom element reaction during host input, an author override of a target's
  `dispatchEvent` a bootstrap site calls) is not counted as a listener, so its
  own dispatches would checkpoint per listener.
- 2026-12-14: thrown timer and animation-frame callbacks now checkpoint
  before reporting. The resulting trusted error event and parser-reported
  errors run inside an event task, so each outer error listener gets its
  cleanup before the next. Explicit script node dispatch and `.click()`
  are marked as such even inside an open host task.

## 9. Keyboard input and focus on O-PC (2026-12-14)

`genet-events::focus::FocusScope` resolves focus against the live tree.
IDL defaults differ from eligibility: a hidden input reports tabIndex zero
but cannot receive focus. Positive priorities sort within each scope;
shadow hosts and slots insert their own ordered scopes. The embedding
document filters out missing boxes. The scope accepts a wrap decision;
the scripted document keeps its previous wrapping behavior.

Host and script transitions publish the focused node before listeners
run. Blur/focusout and focus/focusin use the event registry. The path
retargets relatedTarget and stops before an outer listener would see two
identical targets. A nested focus change supersedes the outer transition.
Author-dispatched keyboard events cannot request activation or traversal.

WPT key actions and send_keys now deliver trusted input. Each key step
resolves its target anew. An uncanceled Tab can therefore send keyup to
a different element. A completed driver transaction gets another poll
before the virtual clock skips to a future timeout. The served clock and
the test deadlines are unchanged.

O-PC release, disk testharness, unchanged WPT files. Per engine (Bole and
Vano agreed), 234 files moved from 34 to 99 all-pass, 28 to 11 errors,
seven skipped on both runs. No previously passing named check was lost.
These compare the earlier runner (Netrender `47aacf5`) with the build on
`b453e591c6b`'s resolution (`3dc3961`); not a one-variable comparison.

| Files | Earlier passes/reported | Current passes/reported |
|---|---:|---:|
| html/interaction/focus | 116/651 | 324/652 |
| uievents/keyboard | 0/1 | 14/15 |
| uievents/order-of-events/focus-events | 0/5 | 3/5 |
| Label, button, summary and radio double activation | 225/275 | 255/275 |

All seven sequential-navigation files pass (134 checks). The remaining
keypress failure crosses tests: a listener installed during keyup of
Control+v observes the subsequent Control release. The next plain-key
check then resolves on the preceding Meta+v. Keep modifier releases and
listener checkpoints intact. Two keyboard files require manual input.
Evidence: `Code/testing/genet/shaders-focus-1214/{baseline,verified}`.

Remaining boundaries as of 2026-12-14: rendering-time fixup (including ResizeObserver),
computed visibility, cross-document focus chains, focus scrolling and
directional focusgroup behavior. The shared native/Cambium traversal and
focus-exit gates are still open. These are automated scripted-host checks,
not physical keyboard evidence.

### Connection order and pointer focus (2026-12-14)

ScriptedDom queues autofocus candidates when a subtree connects. Normal
removal prunes them; a state-preserving move retains the original place.
The runtime checks the live document, origin, sandbox, scope and current
focus before animation callbacks, rather than scanning tree order at
DOMContentLoaded. Dialog and popover descendants do not compete for
document autofocus.

Two separate bugs blocked the automated input clicks in the focus-order
fixture. Livery used the whole inline group as the hit box of each
unplaced BR. It now places a zero-width non-text fragment at the line
end. Once the inputs actually got the clicks, the listener's legacy
`event` lookup failed. Window now exposes the current event during
listener invocation and its checkpoint, restoring the prior value after
nested dispatch. The path records shadow membership before listeners can
move nodes. Workers do not acquire this Window property.

Both engines pass the unmodified `focus.html`, all eight checks in
`event-global.html`, the handleEvent lookup check and the worker control.
Only 1/6 checks in `event-global-extra.window.html` pass. Foreign globals
and adoption still need work; the different-document focus-order check
also fails. These are automated WPT results on O-PC.

Compared with the previous O-PC release, the 14 final result maps
(seven suites per engine) show the same changes on Bole and Vano:
HTML focus 324 to 328 of 652 named assertions (59 to 63 of 180 files);
focus order 3 to 4 of 5 assertions. Keyboard and all four activation
sets were unchanged. Each engine gained five pages and lost zero named
passes. The M4 reproduced the previous release's 14 maps, not the new
build. Local comparisons: `Code/testing/genet/opc-review-1214/{final,window}`.

### Cross-document listener globals and focus (2026-12-15)

The target, its current document, the realm of the registration method
and the callback's global can differ. Bole and Vano identify ordinary
functions from engine data. Capture the callback's Window event slot at
registration and handler replacement. Do not read a callback's prototype
or look up `handleEvent` early. The agent's index holds weak references;
registered listeners retain their slot through adoption. Unidentified
callables and listener objects keep the registration slot.

A wrapper created in one document can be focused after adoption into a
second. Route focus and blur through the current owner. The parent
projects the embedding iframe as active, and the child projects its
focused element. Crossing documents clears the old focus before blur,
does not expose the other document's element as a related target and
keeps the generation check for reentrant handlers. This covers the
same-origin frame path, not physical keyboard or Cambium traversal.

The 17 named O-PC checks went from 11 to 17 passes per engine. Both
engines kept all 11 controls and gained the five failures Chrome and
Firefox agree on (four foreign-target/adoption cases and the c-to-d
focus transition). Count `Listener from a different global` separately:
both engines now match WPT and Chrome by exposing the nested event in
the callback window and preserving the parent load event. Firefox
exposed it in the parent instead. Browser comparisons use the M4 runs
in `Code/testing/genet/fleet-review-1215/m4`.

Across the 14 broader O-PC maps there were zero named pass losses.
Focus order rose from 4 to 5 of 5 assertions per engine. HTML focus rose
from 328 to 330 of 652: the iframe autofocus checks for empty and
nonexistent fragments passed, though both pages still have other
failures (63/180 files pass). Keyboard and all four activation sets
were unchanged. Local comparisons:
`Code/testing/genet/opc-conformance-1215/{event,window,wide}`.

## 10. Event classes (2026-12-26)

Every event class comes from one table now. `event_types.js` makes a class
from its rows (attribute, Web IDL conversion, default), `event_classes.js`
lists the rows, `web_idl.js` holds the conversions. Forms, IndexedDB,
WebRTC and media query lists add their own classes the same way.

- All values of an event live in one record. The attributes are accessors
  on the prototypes and refuse foreign objects, only `isTrusted` is an own
  property.
- The browser's own events are made from the stored prototypes, so a page
  that replaces `Event` or `MouseEvent` on its window doesn't change what
  its listeners get.
- `createEvent` and the `init...Event` functions follow the tables of the
  standards.
- `offsetX`, `offsetY`, `layerX` and `layerY` ask the layout
  (`GeometryHandler::point_places`) and are measured in the target's own
  pixels, through scrolling and transforms.
- The related target is worked out for each place on the path
  (`RelatedNode` in `genet-events/path.rs`). A listener outside a shadow
  tree gets the host instead of the node inside, and the path ends where
  that host would be the target itself. After the dispatch `target` and
  `relatedTarget` keep what the outermost place could see, or are null if
  that place is still in a shadow tree.
- Workers have only the classes that need no page.
- Members for secure pages only go through `idl.secureOnly` and follow the
  page's address.

Checked against Chrome 159 with 172 questions about constructors,
conversions and init functions: 155 answers are the same, 17 follow the
standard where Chrome differs. 27 pairs of targets and related targets are
compared as well. Chrome shows a hidden related node to listeners of the
window and of a plain `EventTarget`; Genet gives them the host, as the
standard says.

WPT from disk on Vano, 22 folders that use events: 99,651 checks passed
before, 101,019 pass now. Most of them are in `pointerevents` (1,053),
`dom`, `html/semantics/forms`, `shadow-dom` and `touch-events`. Twelve
checks are lost: `createEvent` with the names of the storage and device
events gives a `NotSupportedError` as long as Genet doesn't have these
classes. Bole gains the same checks in the folders that were compared
there.

Open: `StorageEvent` (with web storage), `DeviceMotionEvent`,
`DeviceOrientationEvent`, `SecurityPolicyViolationEvent`,
`PromiseRejectionEvent`.

## Decisions

### native_event_dispatch D1 (2026-12-27, new)

Mark: "Keep session wrapping and support leaving the page for browser hosts, using one traversal with a host option (Recommended)"

`Runtime::move_focus(back, wrap)` applies the option only after the top
document runs out of candidates. The document session passes `true`;
a browser host passes `false` and can take focus when the walk exits.

Links: area input · summary Let the host choose whether Tab wraps at the page edge

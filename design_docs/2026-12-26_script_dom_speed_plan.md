# Fast changes to a page from a script

**Status (2026-12-26).** Phases 1 to 3 are built. Phase 4 is open.

A page that builds itself with a script makes thousands of small changes to its tree. In Genet each
of them ran through several hundred lines of JavaScript and a dozen calls into the host, and some
walked the whole document. Appending one element took a tenth of a millisecond, and setting
`innerHTML` on a page of 2,000 elements took nine to sixteen. This plan makes the common calls cost
what they change, on both script engines, without a second set of rules.

## Design

**A change without witnesses takes one call.** Most insertions and removals need none of the work
that the DOM standard describes around them: nobody observes the tree, no range is alive, no custom
element or script is involved, and both nodes belong to the same document. `dom/plain_moves.rs` asks
all of that in one native call and does the change if every answer is no. Otherwise it returns
without a change, and the old path runs. The rules live in the old path only.

The questions are answered by things that are kept anyway:

- `AgentTimers.domRanges.live` counts ranges, so a document without one skips their upkeep;
- `ScriptedDom` knows whether a node is observed (`is_observed`), whether a tree has slots that wait
  for a change (`has_slot_changes`), and whether frames live in the document (`has_live_frames`);
- `moAfterMutation` asks `__mutationDue` before it collects records.

**A node has one wrapper, found with one lookup.** `wrapNode` looked into several maps and defined
the readers of the base address again for each wrapper. It now looks once, and interface names are
kept in lower case in a cache.

**Content is replaced in one call too.** `dom/plain_content.rs` does the same for the setters of
`textContent` and `innerHTML`. `null` clears the element, as `[LegacyNullToEmptyString]` asks, and a
symbol throws.

**Names of elements come from an index.** A script can write `box` for the element with
`id="box"`. The window used to define one property per name and looked through the whole document
for them after each change. Now `ScriptedDom` keeps an index of ids, names and frames
(`element_index.rs`) that insertions and removals keep up, and the window's names are a `Proxy`
between `Window.prototype` and `EventTarget.prototype`, as the
[named properties object](https://webidl.spec.whatwg.org/#named-properties-object) is in the
standard. A name is looked up when a script uses it. `getElementById` uses the same index.

`Window` is a real interface object now. Its `prototype` takes new properties, but also another
prototype, which the standard forbids. Only an engine can refuse that.

## Phases

### 1. Moves

Done when `appendChild`, `insertBefore` and `removeChild` without witnesses make one call into the
host, and the tests of nodes, ranges, observers, custom elements, slots and frames pass on both
engines.

### 2. Names

Done when no change to a page looks through the whole document for names, an element that a script
adds later is found by its id, and `window` gives no own property for one.

### 3. Content

Done when the time of `textContent` and `innerHTML` depends on what they put in and take out, and a
custom element that arrives through `innerHTML` gets its `connectedCallback`.

### 4. What is left

Done when `insertAdjacentHTML`, `cloneNode` and `querySelectorAll` are measured against the number
of nodes they touch, and the time that the scripts of the runtime itself take for a page and for a
frame is known.

## Findings

- 2026-12-26: an element that was put before itself (`insertBefore(node, node)`) moved to the end of
  its parent. It stays where it is.
- 2026-12-26: a custom element that came through `innerHTML` never heard that it was connected,
  because `replace_children_with` didn't record it.
- 2026-12-26: Vano, our copy of Nova, panicked when sloppy code assigned to a variable it never
  declared while a proxy sat behind the global object. It is repaired there, with tests.
- 2026-12-26: a wrapper sits in six weak maps, so garbage collection is now a large part of what a
  page with many elements costs.

## Progress

- 2026-12-26: plan, phases 1 to 3. Measurements and test runs are in the
  [receipts](../../../testing/genet/design_docs/archive_docs/receipts/2026-12-26_script_dom_speed_plan_receipts.md).

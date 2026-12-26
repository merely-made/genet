# Windows that pages open

**Status (2026-12-26).** Planned. Nothing is built.

`window.open` doesn't exist in Genet, and a link or a form with `target=_blank` or an unknown name
does nothing when a script activates it. About 460 files of the web platform tests open a window, and
sign-in and payment pages depend on it. This plan gives Genet several top windows in one agent, and
hosts a say in which of them are opened.

What binds it:

- The [host contract](2026-08-14_web_platform_host_contract_plan.md): an opened window is a request for
  another addressed presentation. The host chooses a tile, a pane, a window or a denial. The engine
  doesn't choose the container.
- Mark's ruling D11 in Turnstone's taxonomy plan (2026-12-12): "Host a real child tile for verified user
  gestures when supported; otherwise offer the link actions without opening anything automatically." An
  address alone is not a live child.

## Design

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
| `HandOver` | The host opens the address by its own means. Only without an opener, because a page on another runtime can't be reached by script |

Without a policy the answer is `Refuse`. The web test runner always answers `Open`.

**Names live in the browsing context.** `window.name` reads and writes the context's name, so a frame or
window that renames itself is found under the new name. The name goes when the window moves to another
origin.

**Opening uses up the activation.** The five seconds after a click pay for one window. The same facts
fill `user_activation` of a request, and with it `Sec-Fetch-User`.

**Closing is a task.** `close()` sets `closed` at once and unloads the window in a task of its own. A
script may close only a window that a page opened, or one with a single history entry, and only if it is
familiar with it. For the host's own window the runtime tells the host, which decides.

**An opened window starts with a copy of the opener's session storage** (`Areas::copy_window`), but not
with `noopener`.

## Phases

### 1. Opening, naming and closing

`open` with every target and feature, new roots in the tree, `opener`, `closed`, `close`, `name`, bars,
`WindowProxy` access across origins, navigation of opened windows, and the web test runner's policy. Done
when a page can open a window, talk to it with `postMessage`, move it and close it on both engines, and
the named leftovers are all that fails in `html/browsers/the-window-object/open-close`,
`html/browsers/windows/browsing-context-names` and `html/browsers/windows/auxiliary-browsing-contexts`.

### 2. Links, forms, sandbox and activation

`target` on links, forms and `base`, `rel=noopener`, `noreferrer` and `opener`, sandbox flags for popups,
the use of the activation, and session storage. Done when a click on `<a target=_blank>` asks the host the
same question as `open`, and the tests in `fetch/metadata` that open a window run.

### 3. Hosts

A document session reports what it was asked for. Turnstone opens a tile for a request with an activation
and offers the link's actions otherwise. A live child, with an opener, is a document session of its own
over the same runtime. Done when a sign-in page opened from a tile can send its result back.

### 4. Opener policies

`Cross-Origin-Opener-Policy` and its reports. Done when `html/cross-origin-opener-policy` has only named
leftovers.

## Findings

- 2026-12-26: `window.name` of a frame lives in the script only. It ignores the `name` attribute, and
  setting it doesn't change where links lead.

## Progress

- 2026-12-26: plan.

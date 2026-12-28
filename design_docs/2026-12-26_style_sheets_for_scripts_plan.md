# Style sheets for scripts

**Status (2026-12-28): in progress.** Phase 1 built. Phase 2 imports and events are on
`load-events` for review. Reading sheets from other sites, replacement timing, alternate
sheets and phases 3 and 4 remain open.

A script could read the rules of a sheet and change some of them. Every rule object asked for its
rule by the place it stood at, so an object went dead when its rule or its sheet left the page. A
`<style>` without text had no sheet, and that is where libraries that write their styles from
scripts begin: they add an empty element and call `insertRule`. This plan covers the sheets, rules
and lists of [CSSOM](https://drafts.csswg.org/cssom/#css-style-sheets) with what later drafts add
to them.

The declarations inside a rule are in the
[shorthands plan](2026-12-25_shorthands_and_logical_properties_plan.md), media queries in
[theirs](2026-12-25_media_queries_plan.md), layers and imports in
[the cascade](2026-12-24_single_cascade_plan.md).

## Design

**A sheet has a number, a rule has a way to it.** The number (`StyleSheetKey`) stays the same while
the sheet lives, and no other sheet of the document gets it later. A rule is named by its sheet and
the places in the lists around it. When a rule is put in or taken out, the objects behind it move
along (`known` in `script-runtime-api/dom/style_sheets/rules.js`), so a rule keeps its object.

**One way to read, one way to change.** Livery shows every kind of rule as a `CssomRule`
(`livery/src/stylesheet/cssom.rs`) and takes every change as a `RuleEdit`
(`livery/src/stylesheet/edit.rs`). `StyleSet` applies it to the sheet and styles the page anew only
when the sheet counts there (`genet-livery/src/style/sheets.rs`). `StyleSheetHandler` passes this
on to the runtime, and hosts implement nothing else.

**What a script holds stays.** A deleted rule moves into a sheet of its own that no page uses, inside
copies of the rules it stood in. It can still be read and edited. A sheet that a script holds stays
in the `StyleSet` when its element is gone. The page script releases both when their objects are
collected.

**Rule texts come from the declaration block**, not from what the author typed. `rule.cssText` and
`rule.style.cssText` print the same declarations.

**The objects hold nothing a page can see.** Their state is in weak maps that all windows of an agent
share, so `CSSRule.prototype` works on the rule of a frame, and a list has its places as its only
keys.

**An element tells how it went with its sheet.** The DOM notes which `<style>` and `<link>` elements
got another sheet, and how often (`genet-scripted-dom/style_owners.rs`). The runtime makes `load`
and `error` events of that in a task (`script-runtime-api/style_events.rs`). Sheets are loaded when a
page needs its styles, so the host is asked how it went (`StyleSheetHandler::outcome`) only when
somebody listens. An element without listeners costs nothing, and its sheet loads as late as before.
A script that the parser finds waits for the sheets of the elements before it, and the `load` event
of the window for all of them.

**A sheet keeps the address that it was read with.** `history.pushState()` and a new `<base>` decide
where the next sheets look for their files and leave the others alone
(`genet-document-resources/sheet_owner.rs`). An import that a script inserts is loaded for the
element that owns the sheet, and is still there when the page's sheets are read again.

## Phases

### Phase 1: sheets, lists and rules

**Done when:** every interface of CSSOM for sheets and rules that Genet has a rule for shows its
members as Web IDL asks; rules and sheets work after the page has dropped them; scripts can edit
keyframes and counter styles; an empty `<style>` has a sheet; `disabled` works on sheets and style
elements, and `shadowRoot.styleSheets` lists the sheets of a shadow tree.

### Phase 2: sheets that come later

An inserted `@import` now goes through the document's sheet loader. A change to the children
of a `<style>` replaces the sheet even if its text stays the same. Each such change gets an
event. A `<link>` instead drops superseded requests. An address change alone keeps the sheet.

Still open: `cssRules` of a sheet from another site isn't refused. That needs the mode of the request
and the headers of the answer, which `ResourceResponse` doesn't have.

**Done when:** an inserted import loads and counts; both elements fire their events once their
imports are there; WPT's `css-cascade/import-*` and `layer-import` pass.

### Phase 3: sheets that scripts make

**Done when:** `new CSSStyleSheet()` with its options, `replace()`, `replaceSync()`,
`adoptedStyleSheets` of documents and shadow trees, and `import … with { type: 'css' }` work; the
documents that `DOMParser` makes have sheets.

A sheet can be adopted by many shadow trees. Its rules should then stand in the index once, with the
set of trees that adopted it and its place in the order of each.

### Phase 4: the other kinds of rules

`CSSPageRule`, `CSSMarginRule`, `CSSPropertyRule`, `CSSScopeRule`, `CSSStartingStyleRule`,
`CSSFontPaletteValuesRule` and `CSSFontFeatureValuesRule` come with the rules that they show.

## Findings

**2026-12-28.** The WPT server route asked for sheets without the page origin. That
made an HTTP sheet look the same to the fetcher whether an HTTP or an HTTPS page
asked for it. The page is still the requester when a data URL imports the sheet.
The loader needs the internal response status and MIME type for cross-origin CSS.

**2026-12-26.** Keeping a detached style node in the DOM arena does not keep its script
object alive. A collection before the checkpoint or between the checkpoint and the task
can discard its listener. `HostState::keeps_tree` must cover the same pending owners as
the DOM collector, including after the node moves into another frame.

Every answer of phase 1 was compared with Chrome 159. Genet follows the standard where Chrome
doesn't:

- `CSSMediaRule` and `CSSSupportsRule` have `matches`. `CSSStyleRule` is a `CSSGroupingRule`.
- The style of an `@font-face` rule is a `CSSFontFaceDescriptors` and takes descriptors only. Chrome
  takes any property there.
- The name in `conditions` of a container rule is written like `containerName`, with escapes. Chrome
  writes it without them.
- Chrome changes `@namespace` rules in a sheet that also has a layer statement. CSSOM allows it only
  while the sheet has nothing but imports and namespaces.
- `@layer` blocks can be inserted into style rules, and an `@import` behind a layer statement.
- After a failed load Chrome leaves a sheet on the `<link>`. Genet has none, as HTML asks.

Three older tests expected something else than Chrome and the standards and were changed: a frame
written `from` has the `keyText` `0%`, a `<link>` with a new address gets a new sheet object, and
the `type` of a container rule is 0 (CSSOM numbers no rule that came after `@supports` and
`@font-feature-values`).

Of phase 2, with the answers of Chrome 159 in `genet-scripted/tests/fixtures/style_events.txt`:

- Every change of the text nodes in a `<style>` makes a new sheet with an event of its own, so
  `textContent` set twice gives four. Only the last sheet can have loaded anything. Chrome leaves out
  the same text set again, HTML doesn't.
- An import that is missing further down makes the element fire `error`, as HTML's critical
  subresources ask. Chrome looks at the imports of the element's own sheet only.
- A sheet without a `Content-Type` counts as CSS. One with another type doesn't, unless the page is
  in quirks mode and the sheet comes from the page's own site. `X-Content-Type-Options: nosniff`
  refuses it there too.
- When the page's address changed, all sheets were read again. An app with a router lost every rule
  that its scripts had inserted at the first `history.pushState()`.
- A `<link>` with a new address loses its old sheet at once. HTML keeps it until the new one is
  there.
- Alternative style sheets aren't read, so they have no events, and a script can't switch them on.

## Progress

- **2026-12-28.** Phase 2. Server sheets now use the page request path. The DOM and
  the runtime share the rule for replacing a pending sheet. Delivery walks the saved
  outcomes directly, checking listeners again after each callback.

- **2026-12-26.** Phase 2, local branch `load-events`. The document loader tracks import
  failures and sheet generations. `genet-scripted-dom/style_owners.rs` keeps changed elements
  alive until the checkpoint. Then `script-runtime-api/style_events.rs` holds them until
  dispatch. Adoption transfers both kinds of pending work with the subtree. The tests cover
  collection on either side of the checkpoint and moves into a frame before delivery.
  Once the document is ready, only parser sheets with a listener still hold up window load.
  The listener check includes handlers installed during `DOMContentLoaded`.

- **2026-12-26.** Phase 1. Six libraries that write their styles from scripts were tried on pages of
  their own. With Emotion, styled-components, Stitches, Aphrodite and JSS no rule reached the page
  before; now every rule is there that Chrome 159 has, as with goober, on both engines. 1,500 random
  pages whose sheets a script edits, switches off or gives other media have the values of Chrome.
  Passing WPT checks on Vano, before `@import` with layers and after this step: `css-fonts` 3,629 to
  4,870, `selectors` 4,844 to 5,377, `mediaqueries` 1,360 to 1,483, `css-shadow` 128 to 244,
  `css-pseudo` 116 to 228, `cssom` 3,128 to 3,191, `css-cascade` 853 to 901, `css-nesting` 49 to 97,
  `css-conditional` 2,115 to 2,155, `css-animations` 526 to 554, `css-page` 30 to 49, `css-syntax`
  277 to 278. None was lost.
  What still fails of `cssom` waits for phases 2 to 4, for `CSS.escape`, and for selectors: a
  `selectorText` is the text of the author, where CSSOM asks for the selector written anew.

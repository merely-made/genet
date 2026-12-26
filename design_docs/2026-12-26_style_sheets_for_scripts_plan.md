# Style sheets for scripts

**Status (2026-12-26).** Phase 1 built. Phases 2 to 4 are open.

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

## Phases

### Phase 1: sheets, lists and rules

**Done when:** every interface of CSSOM for sheets and rules that Genet has a rule for shows its
members as Web IDL asks; rules and sheets work after the page has dropped them; scripts can edit
keyframes and counter styles; an empty `<style>` has a sheet; `disabled` works on sheets and style
elements, and `shadowRoot.styleSheets` lists the sheets of a shadow tree.

### Phase 2: sheets that come later

An `@import` that a script inserts has no sheet, because only the loader of the page asks for
sheets. `<style>` and `<link>` never fire `load` or `error`. A `<style>` whose children change keeps
its sheet when the text stays the same, with all that scripts have put into it. `cssRules` of a
sheet from another site isn't refused.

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

## Progress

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

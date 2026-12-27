# The ordinary look of web pages

**Status (2026-12-26).** Phases 1 to 6 built. Phase 7 is open.

Genet showed a web page with the few rules that Cambium's own interface needs. Bold and italic
elements looked like any other text, links had no colour, lists, tables and forms had no look,
no underline was ever drawn, and check boxes, sliders and drop-downs were blank. The standard says
what a browser shows before a page brings any style: the
[rendering section of HTML](https://html.spec.whatwg.org/multipage/rendering.html). This plan
brings Genet there, with the selectors that its sheet and pages rely on.

## Design

**A sheet for pages, another for apps.** `genet-livery/src/page_sheet.css` holds the standard's
default sheet as far as Livery knows its properties. `StyleSet::page` takes it for web pages,
`StyleSet::cambium` keeps the small one for Genet-drawn interfaces, whose look must not move.
The file follows the order of the standard's sections.

**States belong to the document.** `layout_dom_api::ElementState` answers `:link`, `:disabled`,
`:checked`, `:required`, `:lang()` and the others from the document alone, by the standard's own
definitions, so every document type and the script runtime share them. A document that knows
more, such as the checkedness that a person changed, answers first (`LayoutDom::element_state`).
`:visited` never matches: a page must not learn where someone has been.

**A change of state restyles what a rule asks about.** Cadency reports how far each state reaches
in a selector: the element, its descendants or its siblings. `InteractionStates` keeps what
changed, and restyling looks only at elements that a rule names. A page without a `:hover` rule
does no work when the pointer moves.

**The pointer reaches pages without scripts.** `PagePointer` holds what the pointer is over, with
all its ancestors, and what is pressed. The session of a page without scripts moves it; a page
with scripts gets its events and states from the runtime.

**Decorations are drawn with their own box.** Each box that has a `text-decoration` hands it to
the text inside, with its own font size, colour and baseline (`text/decorations.rs`). So one line
stays straight under text of several sizes, and a colour that changes later changes only what its
box drew.

**Controls draw themselves where a sheet can't.** `layout_dom_api::FormControl` says what a
control has to show. Its text becomes generated text (`style/control_labels.rs`), which layout
and selection already know, and the rest is painted (`paint/controls.rs`) in system colours, so
both colour schemes work. `appearance: none` leaves only the box. A drop-down is as wide as its
widest option.

**The size of a control isn't in the sheet.** A size that a sheet gives counts as one that the
author gave, and a flex or grid container never stretches such an element. `layout/controls.rs`
gives each control its natural size while the boxes are built, and leaves it automatic for an
item of a flex or grid container. A list box keeps its rows there, because its options would
otherwise all show.

**A control is never cut up.** With `display: inline` or that of a table's part, a control
behaves as an inline block (a `button` as a block of its own), as HTML's button layout and CSS
Tables ask. `style/own_display.rs` keeps the author's value for scripts. Elements that show
something other than their children, such as `img` and `input`, vanish with `display: contents`.

**A closed `details`** hides its children with `display: none !important` from the sheet, and its
bare text through `shown_children.rs`, because no selector reaches text.

**Quotation marks** follow the language of the parent element, from CLDR 48
(`livery/src/values/quotes/marks.rs`, 127 language tags).

## Phases

### Phase 1: selectors

**Done when:** every pseudo-class of Selectors 4 that a document alone can answer matches as the
standard defines it, `@namespace` works, and unknown `::-webkit-` names make no rule invalid.

### Phase 2: the pointer on pages without scripts

**Done when:** `:hover` and `:active` follow the pointer there, labels and their controls
included, and only the elements that a rule asks about are styled again.

### Phase 3: the default sheet

**Done when:** headings, lists, tables, links, quotations, forms and the text elements look as the
standard's sheet says, and Cambium's interfaces look as before.

### Phase 4: text decorations

**Done when:** underlines, overlines and lines through text are drawn in every style, with
thickness and offset, across elements of different sizes.

### Phase 5: form controls

**Done when:** every control of HTML shows its value, checked, disabled and mixed states and its
label, and has the size its content needs.

### Phase 6: generated quotation marks

**Done when:** `quotes`, `open-quote` and the others work in nested elements, languages and
`contain: style`.

### Phase 7: what is left of the sheet

- The rules for quirks mode.
- `legend` on the border of its `fieldset`, `dialog::backdrop`, ruby, and a summary for a
  `details` that has none.
- `text-decoration-skip-ink`, `text-decoration-inset` and `text-underline-position` (built).
- Styles of `::before`, `::after` and `::marker` for scripts.

**Done when:** the web tests of `html/rendering` that need these pass.

## Open

- `:state()` needs `ElementInternals`. `:has-slotted` and the states of media aren't there.
- `selectorText` returns the rule's own text. Cadency has no serializer.
- A session has no way to say that the pointer left the page. A move outside the view does it.
- A text field takes half an em for each character of its `size`. HTML wants the font's average
  character width, which Genet doesn't read yet.
- A check box with `appearance: none` keeps its size. Browsers give it none.

## Findings

### 2026-12-25 tests that passed because nothing was drawn

`css-text-decor` went from 99 to 78 passing rendering tests. The lost ones test
`text-decoration-inset`, `skip-ink`, underlines in vertical text and ruby, and passed before only
because neither the test nor its reference drew a line. The properties are built now, see the
findings of 2026-12-26.

`CSS2/selectors/first-line-pseudo-014` and `-015` passed because `:first-line` made their whole rule
invalid. The rule counts now. It showed that an inline element's background was painted too tall,
which is fixed since 2026-12-26: the box of an inline element is as high as its own font.

### 2026-12-25 an inline block with only generated text had no room

`<span style="display: inline-block">` with nothing but `::before` text took no space and drew
nothing. Buttons made this way are common. Fixed in `layout/build_block.rs`.

### 2026-12-26 underlines and the letters that cross them

- **Room for letters.** `text-decoration-skip-ink: auto` asks each letter where its outline crosses
  the height of the line and leaves out that stretch, with as much room on both sides as the line is
  thick, up to 13 px. The outline and its extent are kept per font and letter, and a letter whose
  extent stays above the line costs one comparison. Chinese, Japanese and Korean letters keep their
  line with `auto` and get room with `all`.
- **Position.** `text-underline-position` has the font's own place, the lower edge of the text
  (`under`), and in vertical text a side. With `auto`, vertical Japanese, Korean and Mongolian text
  has its underline on the right, as Appendix B of the standard asks. When the underline goes to the
  side of overlines, those change to the other.
- **Trimmed lines.** `text-decoration-inset` counts from the ends of the element that asked for the
  line, so every run of text learns how far each element around it reaches on its line. An element
  over several lines is trimmed at its first start and its last end, and on every line with
  `box-decoration-break: clone`. `auto` leaves 0.08 em at both ends. The standard gives no number.

### 2026-12-26 an empty element took the clicks of its whole line

An inline element with nothing on any line (`<span></span>`, a span around a `<br>` or around
another empty element) was given the area of the whole paragraph. A link before it on the same
line couldn't be clicked, and `getBoundingClientRect` returned the paragraph's rectangle. Such an
element has its place in the text and no width, and is as high as its own font
(`text/placement.rs`).

### 2026-12-26 how controls are sized

Compared with Chromium on 251 small pages, 130 of them kept in `tests/pages/controls.txt`:

- A block-level button (also flex, grid, table or list item) without a width is as wide as its
  label, and `justify-self` and auto margins place it. Its label stands in the middle of its
  height whatever `align-content` says.
- Controls between two set edges fill the space between them, as WPT's
  `css-position/position-absolute-semi-replaced-stretch-*` ask. Meters, progress bars and colour
  wells keep the size that the sheet gives them, and fill it when a page sets `auto`.
- An `input` with `display: flex` or `grid` keeps the box of its label.
- A drop-down or list with `max-content`, `min-content` or `fit-content` as a size or a limit has
  its natural size: the longest option and the room of the arrow, and its rows in height. The room
  of the arrow is 14px here and 20px in Chromium.
- An empty button keeps the least size of one line that Mark ruled for controls without content
  (commit bca9866c66c, 2026-09-25). Chromium gives it none. The 12 pages that differ for that
  reason say so.

## Progress

- 2026-12-25: Phases 1 to 6
  ([receipts](../../../testing/genet/design_docs/archive_docs/receipts/2026-12-25_page_look_plan_receipts.md)).
- 2026-12-26: `text-decoration-skip-ink`, `text-underline-position` and `text-decoration-inset`.
- 2026-12-26: sizes of buttons and other controls, with the new block layout
  ([Buckram remaining work](2026-12-07_buckram_remaining_plan.md) B2).

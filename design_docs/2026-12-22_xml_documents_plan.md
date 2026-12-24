# XML documents

**Status (2026-12-24): all five phases done, on `main`.** First milestone of the standards conformance push
Mark authorised on 2026-12-22. D1 confirms what an undeclared entity shows. What the work leaves open is
listed under Findings.

## Outcome

A page served as XHTML, SVG or any other XML type is parsed as XML, builds an XML document, and runs its
scripts at the point the standard gives. One XML reader serves loaded pages, frames, `DOMParser`,
`XMLHttpRequest`, `innerHTML` on XML nodes and the script-free route.

## Why this comes first

Every loaded page went through the HTML parser whatever its content type. In the 2026-12-07 full run on
Vano, 7,687 failing reftests and 534 of 554 script tests in XML formats involve such a file. The HTML
parser reads a `CDATA` section as a comment or as text, so a stylesheet wrapped in one is lost:

| Reftests, 2026-12-07 | Neither file has CDATA | Reference only | Test only | Both |
|---|---|---|---|---|
| CSS2 | 75% of 2,994 | 3% of 2,455 | 13% of 176 | 15% of 634 |
| Other, without `.svg` files | 40% of 18,642 | 4% of 2,627 | 27% of 287 | 29% of 1,323 |

If the CDATA groups passed at the rate of the group without it, about 3,400 more reftests would pass. That
is an estimate and an upper bound for this cause alone.

## Decisions

- **D1. An undeclared entity shows an error box and keeps the page (Mark, 2026-12-24).** Asked what an XML
  page should show for an undeclared entity when its DOCTYPE names an outside file, Mark answered "ok" to the
  error box with the whole page kept, over showing nothing. Outcome: *new*; it is what the code does.
  Links: area xml · summary an undeclared entity under an external DTD reports an error and keeps the page

## Design

### The format travels with the document

`DocumentFormat { syntax, content_type }` is made once from the response's `Content-Type` and carried by
`DecodedHtmlDocument`, `ScriptedDom`, the runtime's document plan, frames, and the script-visible document
metadata. The syntax picks the parser. Nothing looks at the markup or the URL to guess it. The disk WPT
runner derives a content type from the file extension with the same table wptserve uses.

`ScriptedDom` holds the only record of a document's format. Script reads it through natives when a document
is made or rebound. An earlier draft kept a second copy in the bootstrap, and the two could disagree.

### One XML reader

`genet-static-dom::xml` is a pull reader for XML 1.0 (fifth edition) with Namespaces in XML. It replaces
quick-xml, roxmltree, oxml and xml5ever in this crate. It covers:

- the internal DTD subset: general and parameter entities, default attributes, comments and processing
  instructions; external subsets are never fetched
- the HTML named character references for the eleven public identifiers that the HTML standard lists
- well-formedness errors with a line and column
- limits on entity depth, element depth and expanded size, where the size includes attribute defaults that
  the DTD adds

It is pull-based because the scripted parser has to stop at each script.

`XmlLimits` allows 5,000 nested elements for `DOMParser` and the script-free reader. A loaded page allows
512, because layout overflows its stack at about 1,024 nested elements. HTML pages have the same overflow on
main, so the limit here hides that weakness and doesn't fix it.

### Encoding

Bytes that are malformed in the document's encoding are a fatal error at that point, as XML requires. An
unknown encoding label still falls back to UTF-8. XML 1.0 section 4.3.3 makes that fatal too; Genet is
lenient because browsers are believed to be, which has not been tested against them.

### Builders over it

- `XmlDocumentParser` in `genet-scripted-dom` writes the live arena and pauses at the end tag of an HTML or
  SVG `script`, in the same `ParsePause` protocol as the HTML parser. `DocumentParser` is the enum the
  runtime drives.
- `genet-static-dom::parse_xml` builds the script-free tree.
- The fragment parser behind `innerHTML`, `outerHTML`, `insertAdjacentHTML` and
  `createContextualFragment` builds nodes under a context element's namespaces.

`CDATA` sections stay their own node kind in both trees and count as text everywhere text is read. A
`template` element's children go to its contents. XML documents have no declarative shadow roots.

### Errors

A fatal error keeps what was parsed. A loaded page gets an XHTML `parsererror` box describing the first
error. `DOMParser` returns a document whose root is `parsererror` in the namespace the WPT suite and
browsers use. Every document it makes has the address and origin of the window that made the parser.

An undeclared entity is not fatal when the DTD points to an external subset, because that subset could
declare it. The page shows the same box and keeps all of its content (D1). `DOMParser` says nothing, as its
standard asks. The script-free reader drops the error, so a static render of a broken page has no box.

### What an XML document changes elsewhere

- `document.open`, `write` and `close` throw `InvalidStateError`.
- Selectors and element lookups compare names exactly; only HTML documents lowercase.
- `createElement` gives the HTML namespace only for `text/html` and `application/xhtml+xml`.
- `innerHTML` and `outerHTML` serialize as XML, and throw `InvalidStateError` for a tree that XML can't
  express.
- SVG `script` loads from `href`, then `xlink:href`.

### Which text and which sheets count

The HTML parser never puts a comment inside `style` or `script`; the XML parser does. The standard reads
the element's child text content, which is its direct text and CDATA children, so
`LayoutDom::child_text_content` reads a style, script, title or textarea body in the document route. Fleece
still reads titles its own way.
Concatenating every descendant's `text()` was wrong here because that call also returns the data of
comments and processing instructions.

`genet-document-resources::stylesheet_owner` decides what owns an author sheet: `style` in the XHTML or SVG
namespace, XHTML `link`, and an `xml-stylesheet` instruction that is a child of the document before its
root. An instruction inside the DTD or after the root does nothing. A type other than `text/css` turns off
any of the three. Alternate sheets are skipped, from an instruction or a `link`, because Genet has no
`disabled` state for a sheet yet. Frames use the same rules as the top document.

## Phases

1. Reader and both builders. Done when their unit tests pass and the four older XML crates are out of the
   workspace.
2. Runtime, frames, sessions and layout take the format. Done when the package tests of genet-static-dom,
   genet-scripted-dom, genet-runtime, genet-livery, genet-scripted, genet-documents, genet-render, fleece
   and genet-wpt pass.
3. Matched comparison. Done when the 2,038-test sample has run before and after through upstream wptrunner
   with the same settings, every test that got worse is explained, and no `.svg` reftest that passed for a
   sound reason is lost.
4. `<?xml-stylesheet?>`. Done when a page's instruction applies its sheet before the first script runs and
   `ProcessingInstruction.sheet` reports it. Layout of a document whose root is `svg` moved to the SVG plan,
   which owns how an `svg` element is sized.
5. Land. Done when an independent review has been answered, the workspace gates pass, and the parser and
   Realms plans record what this closed.

## Findings

- **Image arrival could freeze Ortet on macOS.** The first comparison run lost 145 of 2,038 tests to a
  browser that stopped answering. A stack sample showed the window thread in a blocking fetch while the
  only fetch thread sat in `Window::request_redraw`, which on macOS waits for the window thread. Ortet now
  wakes its event loop through winit's proxy, which doesn't wait, and asks for the redraw on the window
  thread. `ports/ortet/tests/webdriver.py` holds a page that froze the old binary three times out of three
  and passes three out of three now. The check has to run in the first window: later windows already used
  the proxy, so a first version of it, run in a second tab, passed on the broken binary.
- **WebDriver screenshots needed a visible window.** A locked or sleeping display gives no surface frame, so
  every capture failed. The driver now composes and reads back the page before asking for a surface.
- **SVG is not painted.** No crate in the document route draws SVG, inline or as an image; `resvg` serves
  only canvas image sources. Many `.svg` reftests that pass today may pass because both sides are blank.
  This is inferred from the code and has not been checked against screenshots.
- **A `media` attribute on `style` was ignored.** Only `link` honoured it. Both now go through the same
  owner code. 38 WPT files put `media` on a `style` element.
- **The reftests that got worse had passed for the wrong reason.** 53 of 2,038 sampled tests dropped.
  Screenshots of all 38 page comparisons among them show that both sides used to lose their styles or fonts,
  or that a feature check in the test silently failed, so two broken pages matched. 14 are `.svg` tests whose
  scripts now run and wait for features Genet lacks. The last is a URL test that decoded a 234 KB file through
  a script loop that took time quadratic in its length. That conversion is native now, in its own commit.
- **Frames and in-page navigations stayed empty at first.** The loader filled an XML document through the
  page-visible `document.write`, which throws there. It now feeds the parser directly.
- **Web fonts did not work on live pages.** A page matched a font only by the name inside the file, so
  `@font-face` had an effect only when both names agreed. WOFF 1 was never decoded, and any `font-weight`,
  `font-style` or other extra descriptor made the script-free route drop the face. 2,538 WPT files contain
  `@font-face`, and 1,231 of them name a `.woff` file. Fixed in its own commit.
- **`<!--` and `-->` swallowed a rule.** Livery now ignores them between top-level rules, as CSS Syntax says.
- **Deep nesting overflows the stack in layout and painting.** 512 nested `span` elements are fine and 1,024
  abort the process, in HTML too. Block, float, positioned, grid, table and translucent boxes overflow as
  well, some at lower depths. Not changed here.
- **Readers in fleece still mix comments into text.** `fleece` reads `dom.text(id)` in several places
  without checking the node kind, and that returns comment data in HTML pages too. Not tested or changed
  here.

## Progress

- 2026-12-22: reader, builders, runtime, session, layout and runner changes written in the lane worktree.
- 2026-12-23: first package run on the M4, 170 of 173 test programs clean. The three failures were a runner
  fixture served with the wrong content type (fixed), an image identity expectation main had since
  corrected, and two WebGL multisample tests (being checked against main).
- 2026-12-23: matched comparison on 2,038 sampled tests that are XML or passed before, 856.5 points before
  and 1,265.0 after: 482 better, 53 worse. A second sample, 557 HTML tests that load XML, went from 6,075 of
  37,353 subtests to 24,810 of 35,064. Both "before" runs use a build with the Ortet freeze fix, so the freeze
  doesn't count as a gain.
- 2026-12-23: independent review. 400,000 mutated inputs gave no panic or hang in the
  reader. It found eight defects, all since fixed: DTD attribute defaults outside the size limit and applied
  in quadratic time, no element depth limit, frames with their own stylesheet rules, alternate `link` sheets
  applied, malformed bytes accepted, missing entities dropped in silence, `CSSStyleSheet.href` giving the
  redirected address, and parser input lost after the first pause.
- 2026-12-23: child text content, stylesheet owners, `xml-stylesheet` and `media` on `style`. Page-level
  tests in `components/genet-scripted/tests/xml_documents.rs` pass on both engines.
- 2026-12-23: the two XHTML Mobile identifiers that the first list lacked, and the address of `DOMParser`
  documents. Both came out of the failures left in the second sample.

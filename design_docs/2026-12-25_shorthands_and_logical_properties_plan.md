# Shorthands and logical properties, in style sheets and for scripts

**Status (2026-12-25).** Phases 1 and 2 built. Phase 3 is open.

A page could write `margin-inline: 1em` only in part, and a script that asked for `style.margin`
got nothing after it had set the four sides. This plan covers the properties that follow the
writing direction ([CSS Logical Properties](https://drafts.csswg.org/css-logical-1/)) and how a
script reads and writes shorthands ([CSSOM](https://drafts.csswg.org/cssom/#css-declaration-blocks)).

## Design

**One table.** `components/livery/properties.toml` names every shorthand with its longhands.
`form` says how to write one again from its longhands: `"sides"` for up to four values that
repeat, `"line"` for width, style and colour. `build.rs` turns the table into code, so a new
shorthand is a new entry.

**Old names** are entries of `[legacy_names]`: `-webkit-box-sizing` is `box-sizing` everywhere,
also in what a script reads back.

**Scripts see longhands.** `InlineStyleHandler::shorthands` hands the table to the script
runtime. Its style block (`script-runtime-api/dom/style_block.rs`) keeps one row for each
longhand. Setting a shorthand writes the rows, reading one asks Livery to put them together, and
`cssText` uses the fewest shorthands, in the order that CSSOM gives.

**The script side holds only a record.** The object behind `element.style` keeps the rows as one
text (`bootstrap.js`, `styleBlock`) and hands it to Rust with every question. A write is one call
that returns the new text of the attribute and the new record.

**A shorthand reads as empty** when its longhands can't be written as one: when some are missing,
when one is important and another isn't, or when they came from one `var()`.

**`cssText` keeps longhands apart** when a declaration of the same group and the other kind,
physical or logical, stands between them, as CSSOM asks. The web test
`css/cssom/cssstyledeclaration-csstext.html` asks more: `margin-inline-start`, `margin-block`,
`margin-inline-end` stay three as well. So two logical names of one group keep each other apart too,
except in a shorthand with `var()`, whose text would be lost.

**A shorthand with `var()` outlives a change to one of its parts.** After `background: var(--ink)`
a script may set `backgroundRepeat`. CSSOM writes the other longhands with nothing behind the
colon, and an engine that keeps the declarations beside the text loses nothing by it. Genet's
cascade reads the attribute's text, so `cssText` writes the shorthand first and the changed part
after it: `background: var(--ink); background-repeat: no-repeat;`. A part that was removed, or
that is less important than the rest, can't be written that way, and then CSSOM's text stands.

## Phases

### Phase 1: the properties

**Done when:** `inset`, `margin`, `padding`, `border` (width, style, colour), the sizes and
`overflow` exist in their logical forms with shorthands, and follow the element's own writing
mode and direction.

### Phase 2: scripts

**Done when:** a script reads, sets and removes every shorthand of the table, on inline styles,
in rules and in computed styles.

### Phase 3: the shorthands without a form

`list-style` and `white-space` still sit in one row as they were written, because nothing can put
them together again. `background` and `animation` can be, since the
[backgrounds](2026-12-25_backgrounds_plan.md) and [animations](2026-12-25_animations_plan.md) plans.

**Done when:** each can be written from its longhands, and a script reads `listStyleType` after it
set `listStyle`.

## Open

- `float` and `clear` with `inline-start` and `inline-end`, `caption-side` and `resize` in logical
  terms.
- No `Window` interface object, so interface tests that look for one fail.
- `border-image` doesn't exist. `border` therefore can't reset it.

## Findings

### 2026-12-25 what was only text before

A style object used to keep any property it didn't know as plain text, so tests of
`margin-trim`, `line-clamp`, `revert` or two-radius `border-radius` passed that never had an
effect. Unknown declarations are dropped now, as CSSOM asks. These account for nearly all the
subtests that the web tests lost.

The properties of SVG (`fill`, `stroke` and the rest) have no effect in Livery yet either, but
charts set them from scripts all the time. They are listed as `[[unimplemented]]` in the registry,
so a script can still write and read them.

### 2026-12-26 rows for longhands were slow in JavaScript

With one row for each longhand, a write of `style.border` took ten times as long as before, because
every write compared and joined all rows in the script engine. The same work in Rust
(`script-runtime-api/dom/style_block.rs`) is about twice as fast as the plain text was.

## Progress

- 2026-12-25: Phases 1 and 2
  ([receipts](../../../testing/genet/design_docs/archive_docs/receipts/2026-12-25_shorthands_and_logical_properties_plan_receipts.md)).
  `css-logical` passes 54 of 92 files in full, up from 8.

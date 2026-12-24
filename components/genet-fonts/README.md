# genet-fonts

The font collection one Genet scope (a document or a worker) shapes with:
system fonts, the faces its `@font-face` rules declare, and CSS generic
bindings. Livery lays out text from it; canvas text shapes single runs, reads
`measureText` metrics and draws glyph outlines from it. It depends on neither
layout, a script engine nor the GPU.

`FontLedger` holds font files by URL and builds a `FontSet` from the declared
faces. A ledger made with `on_demand()` keeps a face whose file is missing as
awaited: text that needs it falls to the next font, and
`FontSet::wanted_sources` names the file. The host fetches it, hands it over
with `set_source` (or `set_missing`), and builds again. Files already unpacked
are kept. A file handed over with `install` needs no rule: it is known by the
names inside it, like a system font, and `local()` finds it.

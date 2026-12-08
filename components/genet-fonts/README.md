# genet-fonts

The font collection one Genet scope (a document or a worker) shapes with:
system fonts, host-supplied web fonts with their `@font-face` feature
defaults, and CSS generic bindings. Livery lays out text from it; canvas text
shapes single runs, reads `measureText` metrics and draws glyph outlines from
it. It depends on neither layout, a script engine nor the GPU.

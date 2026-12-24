# Web test files that Genet embeds

Single files from `wpt/` in [paredros](https://github.com/merely-made/paredros),
byte for byte and at the same path. Genet's code embeds them, or a unit test reads
one at a time, so ordinary builds and tests need only this repository. To use
another file here, copy it from paredros unchanged.

Anything that runs the web tests, or reads a whole folder of them, reads paredros
itself. The `paredros` crate finds it, and `house suites` does for scripts.

`tests/LICENSE.md` covers the files under `tests/`, except these fonts, which name
their own terms inside the file: Ahem is in the public domain, both CanvasTest
fonts are MIT, and Lato, Noto and Gentium Plus are under the SIL Open Font License.
Linux Libertine is under the GPL with its font exception and the SIL Open Font
License. The two subsets of Inter ("Copyright 2020 The Inter Project Authors") and
Roboto Extremo ("Copyright 2011, 2017 Google Inc.") name an owner but no licence,
`ahem.ttc` names only its maker, Todd Fahrner, and `FontWithFancyFeatures.otf` names
neither owner nor licence.
The files under `webgl/` come from Khronos's WebGL conformance tests, which are MIT.

# Web test files that Genet embeds

Single files from `wpt/` in [paredros](https://github.com/merely-made/paredros),
byte for byte and at the same path. Genet's code embeds them, or a unit test reads
one at a time, so ordinary builds and tests need only this repository. To use
another file here, copy it from paredros unchanged.

Anything that runs the web tests, or reads a whole folder of them, reads paredros
itself. [`support/web-tests`](../../../support/web-tests) finds it.

`tests/LICENSE.md` covers the files under `tests/`, except these fonts, which name
their own terms inside the file: Ahem is in the public domain, both CanvasTest
fonts are MIT, and Lato, Noto and Gentium Plus are under the SIL Open Font License.
The files under `webgl/` come from Khronos's WebGL conformance tests, which are MIT.

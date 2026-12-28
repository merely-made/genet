# Pages with a browser's numbers

`tests/pages.rs` lays out every page of these files and compares the boxes and
the text with the numbers written beside it. The numbers come from Chromium, not
from Genet.

A file starts with `css:` and the style sheet its pages share. The font family
`a` is Ahem, and the window is 800 by 600 pixels. A page starts with `== ` and
its name. Marks follow, one to a line, and then the content of `body`:

| Mark | Meaning |
| --- | --- |
| `.quirks` | The page has no doctype. |
| `.css <rules>` | Rules for this page only. |
| `.differs <reason>` | Genet differs here, and why. The test fails once it does not. |
| `.box <class> <x> <y> <width> <height>` | The box of the first element with that class. `html` and `body` name those elements, and `none` means that there is no box. |
| `.text <x> <y> <width> <height>` | The runs of one text node, separated by a bar. The text nodes of the page follow in tree order. |

A box and a run may be off by half a pixel. A run is as high as its font's
content area, so it shows on which baseline the text stands. An element with
several boxes counts as the rectangle around those that are not empty.

To add a page, write its name, a `.box <class>` mark for each box to compare, and
its content. Then let an installed Chromium or Edge fill in the numbers:

```
python components/genet-livery/tests/pages/measure.py components/genet-livery/tests/pages/<file>.txt
```

`--browser <path>` names the browser if the script does not find one. The script
rewrites all numbers of the file, so look at the diff: only the new page should
change.

Use letters that Ahem has. Others come from a font of the system, and their
widths differ from one machine to the next. For `字` and `가`, use the
`squares.ttf` fallback as in `justified_lines.txt`. Both letters have a
one-em advance. Run `squares.py` to regenerate this test font.

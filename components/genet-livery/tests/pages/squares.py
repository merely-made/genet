"""Regenerate squares.ttf with fonttools 4.69.1. Tests use the checked-in file."""

from pathlib import Path

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen


# These two characters are absent from Ahem. Give each a one-em square.
pen = TTGlyphPen(None)
pen.moveTo((0, -200))
pen.lineTo((0, 800))
pen.lineTo((1000, 800))
pen.lineTo((1000, -200))
pen.closePath()

font = FontBuilder(1000, isTTF=True)
font.setupGlyphOrder([".notdef", "square"])
font.setupCharacterMap({ord("字"): "square", ord("가"): "square"})
font.setupGlyf({".notdef": TTGlyphPen(None).glyph(), "square": pen.glyph()})
font.setupHorizontalMetrics({".notdef": (1000, 0), "square": (1000, 0)})
font.setupHorizontalHeader(ascent=800, descent=-200)
font.setupNameTable({"familyName": "Page Squares", "styleName": "Regular"})
font.setupOS2(sTypoAscender=800, sTypoDescender=-200, usWinAscent=800, usWinDescent=200)
font.setupPost()
font.font["head"].created = font.font["head"].modified = 3800000000
font.save(Path(__file__).with_suffix(".ttf"))

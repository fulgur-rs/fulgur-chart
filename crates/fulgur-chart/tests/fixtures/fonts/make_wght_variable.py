"""Builds wght-variable.ttf: a tiny variable font for fulgur-chart tests.

One glyph ("A", a filled box) on a `wght` axis 100..900 whose default is
100 (not the CSS default 400). At wght=100 the box is 200 units wide with a
300 advance; at wght=900 it is 800 wide with a 900 advance (UPM 1000).

Regenerate with: python3 make_wght_variable.py  (needs fontTools)
"""

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib.tables._g_v_a_r import TupleVariation


def box(width):
    pen = TTGlyphPen(None)
    pen.moveTo((50, 0))
    pen.lineTo((50, 700))
    pen.lineTo((50 + width, 700))
    pen.lineTo((50 + width, 0))
    pen.closePath()
    return pen.glyph()


fb = FontBuilder(1000, isTTF=True)
fb.setupGlyphOrder([".notdef", "A"])
fb.setupCharacterMap({ord("A"): "A"})
fb.setupGlyf({".notdef": TTGlyphPen(None).glyph(), "A": box(200)})
fb.setupHorizontalMetrics({".notdef": (500, 0), "A": (300, 50)})
fb.setupHorizontalHeader(ascent=800, descent=-200)
fb.setupNameTable({"familyName": "WghtVar", "styleName": "Thin"})
fb.setupOS2(sTypoAscender=800, sTypoDescender=-200, usWinAscent=800, usWinDescent=200, usWeightClass=100)
fb.setupPost()
fb.setupFvar(axes=[("wght", 100, 100, 900, "Weight")], instances=[])
# Points: 4 contour points + 4 phantom points (left, right, top, bottom).
fb.setupGvar(
    {
        "A": [
            TupleVariation(
                {"wght": (0.0, 1.0, 1.0)},
                [(0, 0), (0, 0), (600, 0), (600, 0), (0, 0), (600, 0), (0, 0), (0, 0)],
            )
        ]
    }
)
fb.save("wght-variable.ttf")

"""Builds wght-collection.ttc: two faces of family "WghtVar" for fulgur-chart tests.

Face 0 maps "A" on a `wght` axis 100..900 with default 100; face 1 maps
only "B" on the same axis with default 400. Shaping "AB" with face 0's
default weight (100) puts "B" at a non-default location in face 1, so the
test can check that each run's advances and outlines share coordinates.

At the default location each box glyph is 200 units wide with a 300
advance; at the far end of the axis from the default it is 800 wide with a
900 advance (UPM 1000).

Regenerate with: python3 make_wght_collection.py  (needs fontTools)
"""

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import TTCollection, TTFont
from fontTools.ttLib.tables._g_v_a_r import TupleVariation
import io


def box(width):
    pen = TTGlyphPen(None)
    pen.moveTo((50, 0))
    pen.lineTo((50, 700))
    pen.lineTo((50 + width, 700))
    pen.lineTo((50 + width, 0))
    pen.closePath()
    return pen.glyph()


def face(char, default, style):
    name = "g" + char
    fb = FontBuilder(1000, isTTF=True)
    fb.setupGlyphOrder([".notdef", name])
    fb.setupCharacterMap({ord(char): name})
    fb.setupGlyf({".notdef": TTGlyphPen(None).glyph(), name: box(200)})
    fb.setupHorizontalMetrics({".notdef": (500, 0), name: (300, 50)})
    fb.setupHorizontalHeader(ascent=800, descent=-200)
    fb.setupNameTable({"familyName": "WghtVar", "styleName": style})
    fb.setupOS2(sTypoAscender=800, sTypoDescender=-200, usWinAscent=800, usWinDescent=200,
                usWeightClass=default)
    fb.setupPost()
    fb.setupFvar(axes=[("wght", 100, default, 900, "Weight")], instances=[])
    # Grow toward the far end of the axis: +600 on the box's right edge and advance.
    peak = 1.0 if default == 100 else -1.0
    deltas = [(0, 0), (0, 0), (600, 0), (600, 0), (0, 0), (600, 0), (0, 0), (0, 0)]
    fb.setupGvar({name: [TupleVariation({"wght": (min(0.0, peak), peak, max(0.0, peak))}, deltas)]})
    buf = io.BytesIO()
    fb.save(buf)
    buf.seek(0)
    return TTFont(buf)


collection = TTCollection()
collection.fonts = [face("A", 100, "Thin"), face("B", 400, "Regular")]
collection.save("wght-collection.ttc")

"""Pulls the outlines of the Xiangqi-style pieces' characters out of a
font into `xiangqi-glyphs.json`, for `animal-pieces.mjs` to draw, so the
pieces need no CJK font on the viewer's machine.

    python glyph-outlines.py <font.ttf> [weight] > xiangqi-glyphs.json

The committed outlines are from Yuji Syuku 3.002
(`ofl/yujisyuku/YujiSyuku-Regular.ttf` in github.com/google/fonts, SIL
Open Font License 1.1; see `src/themes/animals/ATTRIBUTION.md`).

Needs fontTools. Each glyph is an SVG path in a 1000-unit em, y down,
with its ink's bounding box.
"""

import json
import sys

from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont

CHARS = "兎猫犬馬駱駝象"


def main():
    font = TTFont(sys.argv[1])
    if len(sys.argv) > 2 and "fvar" in font:
        from fontTools.varLib.instancer import instantiateVariableFont

        font = instantiateVariableFont(font, {"wght": float(sys.argv[2])})
    upem = font["head"].unitsPerEm
    ascent = font["hhea"].ascent
    cmap = font.getBestCmap()
    glyphs = font.getGlyphSet()
    name = font["name"].getDebugName(4)
    out = {"font": name, "glyphs": {}}
    s = 1000 / upem
    for ch in CHARS:
        g = glyphs[cmap[ord(ch)]]
        # y down, the em's top at 0
        t = (s, 0, 0, -s, 0, ascent * s)
        pen = SVGPathPen(glyphs, ntos=lambda v: f"{v:.1f}".rstrip("0").rstrip("."))
        g.draw(TransformPen(pen, t))
        bp = BoundsPen(glyphs)
        g.draw(TransformPen(bp, t))
        x0, y0, x1, y1 = bp.bounds
        out["glyphs"][ch] = {
            "d": pen.getCommands(),
            "box": [round(v, 1) for v in (x0, y0, x1, y1)],
        }
    json.dump(out, sys.stdout, ensure_ascii=False, indent=1)
    sys.stdout.write("\n")


if __name__ == "__main__":
    main()

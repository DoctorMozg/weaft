#!/usr/bin/env python3
"""Writes the weaft product lockups (the weaft mark + Archivo name + "BY SGON.AI") as outlined SVGs.

Usage: lockup.py <Archivo[wdth,wght].ttf>  (the variable TTF from github.com/google/fonts, ofl/archivo)
"""

import sys
from pathlib import Path

from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

OUT = Path(__file__).resolve().parent.parent
NAME, LABEL = "weaft", "BY SGON.AI"
# The mark: five rounded bars whose tops trace a "w", one of them gold, on a 98-unit box
# (weaft-mark-*.svg). Each bar is x, y, width, height, is_gold.
MARK_BARS = (
    (4, 12, 13, 76, False),
    (23, 52, 13, 36, False),
    (41, 30, 13, 58, False),
    (60, 52, 13, 36, True),
    (78, 12, 13, 76, False),
)
MARK_BOX, MARK_SIZE = 98.0, 30.0
NAME_SIZE, LABEL_SIZE = 32.0, 13.0
BASELINE = 27.0
VARIANTS = {  # file suffix -> (ink, dim, core)
    "paper": ("#0e0f12", "#5a626c", "#cba344"),
    "enamel": ("#f3f4f2", "#9aa0a9", "#cba344"),
    "mono": ("currentColor", "currentColor", "currentColor"),
}


def instance(font: Path, wght: float, wdth: float) -> TTFont:
    return instantiateVariableFont(TTFont(font), {"wght": wght, "wdth": wdth})


def outline(font: TTFont, text: str, size: float, tracking_em: float) -> tuple[str, float]:
    """Returns the SVG path of `text` set on a baseline at y=0, and its advance width."""
    scale = size / font["head"].unitsPerEm
    cmap, glyphs, hmtx = font.getBestCmap(), font.getGlyphSet(), font["hmtx"]
    pen = SVGPathPen(glyphs, ntos=lambda v: f"{v:.2f}".rstrip("0").rstrip("."))
    x = 0.0
    for ch in text:
        name = cmap.get(ord(ch))
        if name is None:
            raise ValueError(f"lockup: font has no glyph for {ch!r} in {text!r}")
        glyphs[name].draw(TransformPen(pen, (scale, 0, 0, -scale, x, 0)))
        x += hmtx[name][0] * scale + tracking_em * size
    return pen.getCommands(), x - tracking_em * size


def main() -> None:
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    font = Path(sys.argv[1])
    name_d, name_w = outline(instance(font, 800, 100), NAME, NAME_SIZE, -0.035)
    label_d, label_w = outline(instance(font, 600, 88), LABEL, LABEL_SIZE, 0.08)
    name_x = MARK_SIZE + 8.0
    label_x = name_x + name_w + 7.0
    width, height = label_x + label_w, MARK_SIZE + 2.0
    scale = MARK_SIZE / MARK_BOX
    for variant, (ink, dim, core) in VARIANTS.items():
        mark = (
            f'<g transform="translate({2 * scale:.3f} {1 + 2 * scale:.3f}) scale({scale:.4f})">'
            + "".join(
                f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{w / 2:g}" fill="{core if gold else ink}"/>'
                for x, y, w, h, gold in MARK_BARS
            )
            + "</g>"
        )
        svg = (
            f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width:.2f} {height:g}" '
            f'width="{width * 4:.0f}" height="{height * 4:.0f}" role="img" aria-labelledby="t">'
            f'<title id="t">{NAME}, by SGON.AI</title>{mark}'
            f'<path fill="{ink}" transform="translate({name_x:.2f} {BASELINE})" d="{name_d}"/>'
            f'<path fill="{dim}" transform="translate({label_x:.2f} {BASELINE})" d="{label_d}"/></svg>\n'
        )
        path = OUT / f"{NAME}-lockup-{variant}.svg"
        path.write_text(svg)
        print(f"wrote {path}", file=sys.stderr)


if __name__ == "__main__":
    main()

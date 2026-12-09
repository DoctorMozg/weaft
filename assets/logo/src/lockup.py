#!/usr/bin/env python3
"""Writes the weaft product lockups (Morse initial + Archivo name + "BY SGON.AI") as outlined SVGs.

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
MORSE = {"w": ".--"}
UNIT, HEIGHT = 4.0, 21.34  # Morse unit and dash height, as in the mozg-pipelines lockup
NAME_SIZE, LABEL_SIZE = 28.0, 16.0
VARIANTS = {  # file suffix -> (ink, dim, dot)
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
    name_d, name_w = outline(instance(font, 700, 100), NAME, NAME_SIZE, -0.02)
    label_d, label_w = outline(instance(font, 600, 88), LABEL, LABEL_SIZE, 0.08)
    code = MORSE[NAME[0]]
    name_x = UNIT * (2 * len(code) - 1) + 14.42
    label_x = name_x + name_w + 10.0
    width, height = label_x + label_w, 28.26
    for variant, (ink, dim, dot) in VARIANTS.items():
        bars = []
        for i, sym in enumerate(code):
            h = HEIGHT if sym == "-" else HEIGHT / 3
            fill = ink if sym == "-" else dot
            bars.append(f'<rect x="{i * 2 * UNIT:g}" y="{HEIGHT - h:.2f}" width="{UNIT:g}" height="{h:.2f}" rx="2" fill="{fill}"/>')
        svg = (
            f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width:.2f} {height}" '
            f'width="{width * 4:.0f}" height="{height * 4:.0f}" role="img" aria-labelledby="t">'
            f'<title id="t">{NAME}, by SGON.AI</title>{"".join(bars)}'
            f'<path fill="{ink}" transform="translate({name_x:.2f} {HEIGHT})" d="{name_d}"/>'
            f'<path fill="{dim}" transform="translate({label_x:.2f} {HEIGHT})" d="{label_d}"/></svg>\n'
        )
        path = OUT / f"{NAME}-lockup-{variant}.svg"
        path.write_text(svg)
        print(f"wrote {path}", file=sys.stderr)


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Generate the Celenn OS logo SVGs.

The mark, "sky layers", is drawn by mark.py. The wordmark uses Manrope
SemiBold outlines (glyphs.json, written by glyphs.py), so the SVGs need no
font at runtime.
Usage: python3 build.py  (writes the SVGs next to this script and the
installed copies of the mark, and the PNGs when rsvg-convert is there)
"""
import json
import shutil
import subprocess
from pathlib import Path

import mark

HERE = Path(__file__).resolve().parent
SHARE = HERE.parents[1] / "system_files/usr/share"
WORDS = json.loads((HERE / "glyphs.json").read_text())
# Letters sized so that the "l" is 54 units high, like the mark's 92 unit
# disc beside them; the baseline sits at y 73, so the letters span y 19 to 73
# (wallpaper/logo_mark.py and plymouth/render.js rely on this layout, and on
# the text starting at x 118)
ASCENDER, BASELINE, TEXT_X = 54.0, 73.0, 118


def svg(viewbox, body, title="Celenn OS"):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{viewbox}">'
            f"<title>{title}</title>{body}</svg>\n")


def horizontal(fill, colors, word="celenn"):
    """The mark, then the word, in a box 100 units high."""
    letters = WORDS[word]
    scale = ASCENDER / letters["ascender"]
    body = (f'<g transform="translate(50 50)">{mark.svg(colors)}</g>'
            f'<g transform="translate({TEXT_X} {BASELINE:g}) scale({scale:.6f})">'
            f'<path fill="{fill}" d="{letters["d"]}"/></g>')
    return svg(f"0 0 {TEXT_X + letters['width'] * scale + 6:.1f} 100", body)


# The mark, also installed as the celenn-logo icon (os-release's LOGO, the
# first steps tour)
for path in (HERE, SHARE / "icons/hicolor/scalable/apps", SHARE / "pixmaps"):
    (path / "celenn-logo.svg").write_text(svg("-50 -50 100 100", mark.svg()))
# One-color mark for symbolic uses (the Celenn OS group of the App Library),
# with wider gaps; the desktop recolors symbolic icons, #bebebe is only the
# convention
for path in (HERE, SHARE / "icons/hicolor/symbolic/apps"):
    (path / "celenn-logo-symbolic.svg").write_text(
        svg("-50 -50 100 100", mark.svg("#bebebe", mark.GAP_SMALL)))
(HERE / "celenn-logo-horizontal-dark.svg").write_text(horizontal("#e6f3ff", mark.COLORS))
(HERE / "celenn-logo-horizontal-light.svg").write_text(horizontal("#0b2a8a", mark.COLORS_LIGHT))
# Mark + "Celenn OS", for the default wallpaper and the boot screen
(HERE / "celenn-os-logo-horizontal-dark.svg").write_text(
    horizontal("#e6f3ff", mark.COLORS, "Celenn OS"))
# The mark as a 512 px PNG (Artifact Hub, image-template.env), and the
# horizontal logo 200 px high for the website's link previews (og:image)
if shutil.which("rsvg-convert"):
    subprocess.run(["rsvg-convert", "-w", "512", "-h", "512", str(HERE / "celenn-logo.svg"),
                    "-o", str(HERE / "celenn-logo.png")], check=True)
    subprocess.run(["rsvg-convert", "-h", "200", str(HERE / "celenn-logo-horizontal-dark.svg"),
                    "-o", str(HERE.parents[1] / "website/og-logo.png")], check=True)

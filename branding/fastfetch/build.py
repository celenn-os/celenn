#!/usr/bin/python3
"""Render the Celenn OS logo as terminal art for fastfetch.

Writes system_files/usr/share/ublue-os/fastfetch/celenn-{dark,light}.txt
(24-bit color art, shown by `fastfetch` through ublue-fastfetch). The light
version uses the mark's colors for light backgrounds (branding/logo/mark.py),
where its palest blue would fade away.

The logo is drawn on a grid of pixels, two per terminal cell (top and bottom
half), with as many columns as needed for a round logo in COSMIC Terminal.
COSMIC Terminal draws block elements (such as the half blocks) shorter than
the cell, and its frosted (translucent) background turns any opaque stand-in
for it, like reverse video, into dark squares. So each cell is drawn with:

- both halves set: an upper half in the top color on the bottom color as the
  cell background (a space on that background when both are the same)
- one half set: that half on the terminal's own background

The halves are U+10CB05 and U+10CB06 of the Celenn Prompt font
(branding/prompt-font), which span exactly half of COSMIC Terminal's line.

Needs rsvg-convert (librsvg), python3-numpy and python3-pillow:
    python3 branding/fastfetch/build.py
"""

import pathlib
import re
import subprocess
import sys
import tempfile

import numpy as np
from PIL import Image

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "branding/logo"))
import mark  # noqa: E402

LOGO = ROOT / "branding/logo/celenn-logo.svg"
OUT = ROOT / "system_files/usr/share/ublue-os/fastfetch"
# Height / width of a COSMIC Terminal cell with its default font and line
# height (measured on a screenshot: 19.3 x 7.9 px). Each pixel is half a
# cell, so pixels are CELL_ASPECT / 2 times higher than wide.
CELL_ASPECT = 2.43
ROWS = 20
PX_ROWS = ROWS * 2
# As many columns as needed for a round logo
COLS = round(ROWS * CELL_ASPECT)
# Sub-pixels per pixel, to measure the logo coverage of each pixel
SUB = 8
# Width of the logo's viewBox (-50 -50 100 100)
VIEW = 100
# The mark's colors, and those for a light background
LIGHT_SWAPS = dict(zip(mark.COLORS, mark.COLORS_LIGHT))
# Pixels at least half covered by the logo get its color, the others stay
# empty. They are not blended with a background color: the Celenn OS
# terminal is translucent, so any blend shows as darker squares on the edges.
MIN_COVERAGE = 0.5
# Two halves closer than this (per channel) are drawn as one color
SAME_COLOR = 10

# Half cells of the Celenn Prompt font
UPPER_HALF = "\U0010CB05"
LOWER_HALF = "\U0010CB06"


def rasterize(svg: str, size: float, x0: float, y0: float) -> np.ndarray:
    """RGBA sub-pixels (float, alpha = coverage) of the logo drawn size
    sub-pixels wide with its top left corner at (x0, y0)."""
    # Drawn with square sub-pixels, then squeezed vertically to the pixel
    # grid, whose pixels are higher than wide
    w, h = COLS * SUB, round(PX_ROWS * SUB * CELL_ASPECT / 2)
    unit = VIEW / size  # SVG units per sub-pixel
    view = f"{-VIEW / 2 - x0 * unit:.4f} {-VIEW / 2 - y0 * unit:.4f} {w * unit:.4f} {h * unit:.4f}"
    svg = re.sub(r'viewBox="[^"]*"', f'viewBox="{view}"', svg, count=1)
    with tempfile.TemporaryDirectory() as tmp:
        svg_file = pathlib.Path(tmp, "logo.svg")
        png_file = pathlib.Path(tmp, "logo.png")
        svg_file.write_text(svg)
        subprocess.run(["rsvg-convert", "-w", str(w), "-h", str(h),
                        str(svg_file), "-o", str(png_file)], check=True)
        image = Image.open(png_file).convert("RGBA").resize((w, PX_ROWS * SUB), Image.BOX)
        return np.asarray(image, dtype=float) / 255


def pixels(image: np.ndarray):
    """Coverage [y, x] and mean color [y, x, rgb] of every pixel."""
    blocks = image.reshape(PX_ROWS, SUB, COLS, SUB, 4)
    alpha = blocks[..., 3]
    coverage = alpha.mean(axis=(1, 3))
    weight = alpha.sum(axis=(1, 3))[..., None]
    color = (blocks[..., :3] * alpha[..., None]).sum(axis=(1, 3)) / np.maximum(weight, 1e-9)
    return coverage, color


def placement(svg: str):
    """Size and position of the logo whose pixels are the least ambiguous
    (coverage closest to 0 or 1), i.e. the cleanest curves once drawn."""
    best = None
    full = min(COLS * SUB, round(PX_ROWS * SUB * CELL_ASPECT / 2))
    for size in np.arange(full * 0.90, full + 0.1, full * 0.025):
        free = full - size
        for x0 in np.linspace(0, free, 5) if free else [0]:
            for y0 in np.linspace(0, free, 5) if free else [0]:
                coverage, _ = pixels(rasterize(svg, size, x0, y0))
                error = np.minimum(coverage, 1 - coverage).sum() / size
                if best is None or error < best[0]:
                    best = (error, size, x0, y0)
    return best[1:]


def neighbors(on: np.ndarray):
    """For every pixel, whether its upper, lower, left and right neighbors
    are set."""
    p = np.pad(on, 1)
    return p[:-2, 1:-1], p[2:, 1:-1], p[1:-1, :-2], p[1:-1, 2:]


def pixel_mask(coverage: np.ndarray, color: np.ndarray) -> np.ndarray:
    """The pixels drawn: the half covered ones. A lone pixel hanging from a
    shape (one set neighbor at most), as at the pointed ends of the bands,
    gets a pixel on either side, in its color, so the end doesn't end in a
    spike."""
    on = coverage >= MIN_COVERAGE
    up, down, left, right = neighbors(on)
    count = up.astype(int) + down + left + right
    for y, x in np.argwhere(on & (count <= 1)):
        for side in (x - 1, x + 1):
            if 0 <= side < on.shape[1] and not on[y, side]:
                on[y, side] = True
                color[y, side] = color[y, x]
    return on


def sgr(kind: int, rgb) -> str:
    r, g, b = (round(255 * c) for c in rgb)
    return f"\x1b[{kind};2;{r};{g};{b}m"


def cell(top, bottom) -> str:
    """One terminal cell; top and bottom are an RGB color or None (empty)."""
    if top is None and bottom is None:
        return "\x1b[0m "
    if top is None:
        return f"\x1b[0m{sgr(38, bottom)}{LOWER_HALF}"
    if bottom is None:
        return f"\x1b[0m{sgr(38, top)}{UPPER_HALF}"
    if np.abs(np.asarray(top) - np.asarray(bottom)).max() * 255 < SAME_COLOR:
        return f"\x1b[0m{sgr(48, (np.asarray(top) + np.asarray(bottom)) / 2)} "
    return f"\x1b[0m{sgr(38, top)}{sgr(48, bottom)}{UPPER_HALF}"


def render(svg: str, out: pathlib.Path, place) -> None:
    coverage, color = pixels(rasterize(svg, *place))
    on = pixel_mask(coverage, color)
    lines = []
    for row in range(ROWS):
        cells = []
        for col in range(COLS):
            top, bottom = (color[y, col] if on[y, col] else None
                           for y in (2 * row, 2 * row + 1))
            cells.append(cell(top, bottom))
        # Trailing empty cells are left out; reset the colors at line end
        while cells and cells[-1] == "\x1b[0m ":
            cells.pop()
        lines.append("".join(cells) + "\x1b[0m")
    out.write_text("".join(f"{line}\n" for line in lines))
    print(f"{out.relative_to(ROOT)}: {len(lines)} lines")


def main() -> None:
    svg = LOGO.read_text()
    OUT.mkdir(parents=True, exist_ok=True)
    place = placement(svg)
    print("logo size {:.1f}, position {:.1f} {:.1f} (sub-pixels)".format(*place))
    render(svg, OUT / "celenn-dark.txt", place)
    for old, new in LIGHT_SWAPS.items():
        assert old in svg, old
        svg = svg.replace(old, new)
    render(svg, OUT / "celenn-light.txt", place)


if __name__ == "__main__":
    main()

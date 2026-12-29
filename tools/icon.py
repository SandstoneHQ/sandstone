#!/usr/bin/env python3
"""Draws the icon of the app: a white arch and its layers on glowing orange. Run it from the app folder.

Writes packaging/icon.svg and the pictures of it for the Mac, Linux and Android. Needs rsvg-convert."""
import math
import pathlib
import subprocess
import tempfile

ARCH = ["M11 26v-2a13 13 0 0 1 26 0v2h-8.5v-2a4.5 4.5 0 0 0-9 0v2z", "M11 28.5h8.5V33H11zM28.5 28.5H37V33h-8.5z", "M11 35.5h8.5V38H11zM28.5 35.5H37V38h-8.5z"]
WHOLE = "".join(ARCH)
STONE = [("#ff7a26", 1), ("#f7561a", 1), ("#dd3a10", 1)]
GLOWS = [(172, 8, 125, "#ffa336", 0.9), (20, 195, 120, "#cf2a14", 0.5)]
SHADE = "#8f2200"


def glow(name, x, y, r, colour, most):
    stops = "".join(f'<stop offset="{k / 10}" stop-color="{colour}" stop-opacity="{most * (0.5 + 0.5 * math.cos(math.pi * k / 10)):.3f}"/>' for k in range(11))
    return f'<radialGradient id="{name}" gradientUnits="userSpaceOnUse" cx="{x}" cy="{y}" r="{r}">{stops}</radialGradient>'


def line(name, at, *stops):
    (x1, y1, x2, y2), n = at, len(stops) - 1
    return f'<linearGradient id="{name}" gradientUnits="userSpaceOnUse" x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}">' + "".join(f'<stop offset="{i / n}" stop-color="{c}" stop-opacity="{o}"/>' for i, (c, o) in enumerate(stops)) + "</linearGradient>"


def parts(size):
    """The stone, the arch, and what both need. The tile is 200 wide, and `size` is how large the arch is."""
    put = f'transform="translate({100 - 24 * size:.2f} {100 - 24.5 * size:.2f}) scale({size})"'
    defs = "".join([
        line("stone", (60, 0, 140, 200), *STONE), *[glow(f"s{i}", *g) for i, g in enumerate(GLOWS)],
        line("edge", (0, 0, 0, 200), ("#fff", 0.55), ("#fff", 0.1), ("#fff", 0.18)),
        '<filter id="soft" x="-60%" y="-60%" width="220%" height="220%"><feGaussianBlur stdDeviation="1.7"/></filter>',
    ])
    full = lambda *names: "".join(f'<rect x="-60" y="-60" width="320" height="320" fill="url(#{n})"/>' for n in names)
    stone = full("stone", *[f"s{i}" for i in range(len(GLOWS))]) + f'<path {put} d="{WHOLE}" fill="{SHADE}" opacity=".5" filter="url(#soft)"/>'
    arch = f'<g {put} fill="#fff">' + "".join(f'<path d="{d}" opacity="{o}"/>' for d, o in zip(ARCH, (1, 0.8, 0.56))) + "</g>"
    return defs, stone, arch


def svg(box, defs, body):
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{box}"><defs>{defs}</defs>{body}</svg>\n'


def draw(text, width, to):
    with tempfile.NamedTemporaryFile("w", suffix=".svg") as f:
        f.write(text)
        f.flush()
        subprocess.run(["rsvg-convert", "-w", str(width), f.name, "-o", to], check=True)


# A tile of 824 on a square of 1024, as Apple asks.
defs, stone, arch = parts(4.1667)
tile = '<clipPath id="tile"><rect width="200" height="200" rx="45"/></clipPath>'
edge = '<rect x=".9" y=".9" width="198.2" height="198.2" rx="44.1" fill="none" stroke="url(#edge)" stroke-width="1.8"/>'
icon = svg("-24.27 -24.27 248.54 248.54", defs + tile, f'<g clip-path="url(#tile)">{stone}</g>{arch}{edge}')
pathlib.Path("packaging/icon.svg").write_text(icon)
draw(icon, 1024, "packaging/icon.png")
for n in (48, 128, 256, 512):
    draw(icon, n, f"packaging/icons/{n}.png")

# Android cuts the shape itself: 108 points, of which the middle 72 are seen and the middle 66 are safe.
defs, stone, arch = parts(4.1667)
out = pathlib.Path("android/res/drawable-nodpi")
out.mkdir(parents=True, exist_ok=True)
draw(svg("-50 -50 300 300", defs, stone), 432, out / "stone.png")
draw(svg("-50 -50 300 300", defs, arch), 432, out / "arch.png")

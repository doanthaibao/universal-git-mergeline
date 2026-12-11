#!/usr/bin/env python3
"""Draws the app's icon: two branches joining into one line.

The shapes follow the interface: a graphite squircle, a blue accent, round
caps. Run it when the icon needs redrawing; the result is committed as
`crates/mergeline-app/assets/icon.png`.

    python3 scripts/icon.py
"""
import math
import sys

from PIL import Image, ImageDraw

OUT = "crates/mergeline-app/assets/icon.png"
SIZE = 1024
SS = 4  # supersampling, so curves stay smooth


def bez(p0, p1, p2, steps=60):
    """Points along a quadratic bezier."""
    return [
        (
            (1 - t) ** 2 * p0[0] + 2 * (1 - t) * t * p1[0] + t**2 * p2[0],
            (1 - t) ** 2 * p0[1] + 2 * (1 - t) * t * p1[1] + t**2 * p2[1],
        )
        for t in (i / steps for i in range(steps + 1))
    ]


def stroke(draw, points, width, colour):
    """A polyline with round caps and joins, built from circles."""
    r = width / 2
    for a, b in zip(points, points[1:]):
        steps = max(2, int(math.dist(a, b) / 2))
        for i in range(steps + 1):
            x = a[0] + (b[0] - a[0]) * i / steps
            y = a[1] + (b[1] - a[1]) * i / steps
            draw.ellipse([x - r, y - r, x + r, y + r], fill=colour)


def dot(draw, x, y, r, fill, ring=None, ring_width=0):
    draw.ellipse([x - r, y - r, x + r, y + r], fill=fill)
    if ring:
        draw.ellipse(
            [x - r, y - r, x + r, y + r],
            outline=ring,
            width=ring_width,
        )


def main():
    s = SS
    w = SIZE * s
    im = Image.new("RGBA", (w, w), (0, 0, 0, 0))
    d = ImageDraw.Draw(im)

    # The squircle, with a quiet vertical gradient from graphite to near-black.
    pad = 96 * s
    rad = 220 * s
    grad = Image.new("L", (1, w))
    for y in range(w):
        t = y / w
        grad.putpixel((0, y), int(255 * t))
    top = (43, 43, 48, 255)
    bottom = (22, 22, 26, 255)
    bg = Image.new("RGBA", (w, w))
    px = bg.load()
    for y in range(w):
        t = y / w
        row = tuple(int(top[i] + (bottom[i] - top[i]) * t) for i in range(3)) + (255,)
        for x in range(w):
            px[x, y] = row
    mask = Image.new("L", (w, w), 0)
    ImageDraw.Draw(mask).rounded_rectangle(
        [pad, pad, w - pad, w - pad], radius=rad, fill=255
    )
    im.paste(bg, (0, 0), mask)
    d = ImageDraw.Draw(im)

    # The merge, drawn the way Git draws it: one line running straight down,
    # and a branch that leaves the top right and joins it.
    blue = (86, 148, 250, 255)
    bright = (158, 196, 255, 255)
    width = 52 * s
    cx = w / 2
    main_x = cx - 90 * s
    top = (main_x, 280 * s)
    join = (main_x, 600 * s)
    end = (main_x, 800 * s)
    branch = (cx + 200 * s, 280 * s)

    stroke(d, [top, end], width, blue)
    stroke(d, bez(branch, (branch[0], join[1]), join), width, blue)

    # Every end of a line is a node.
    node = 64 * s
    ring_w = 12 * s
    for x, y in (top, branch, end):
        dot(d, x, y, node, bright, ring=blue, ring_width=ring_w)

    im = im.resize((SIZE, SIZE), Image.LANCZOS)
    im.save(OUT)
    print(f"wrote {OUT}", file=sys.stderr)


if __name__ == "__main__":
    main()

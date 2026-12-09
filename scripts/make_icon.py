#!/usr/bin/env python3
"""Draws Mergeline's app icon: two lines that become one, on warm paper.

Writes crates/mergeline-app/assets/icon.png (1024 px). Needs Pillow. The
result is committed, so building the app does not need this script.
"""
from pathlib import Path

from PIL import Image, ImageDraw

SIZE = 1024
SCALE = 4  # draw large, then shrink, for smooth edges
PAPER, PAPER_EDGE = (246, 241, 231), (226, 216, 198)
INK, ACCENT = (43, 36, 32), (160, 68, 29)


def px(value):
    return int(round(value * SCALE))


def curve(start, control_a, control_b, end, steps=200):
    points = []
    for step in range(steps + 1):
        t = step / steps
        u = 1 - t
        points.append(tuple(
            u ** 3 * a + 3 * u * u * t * b + 3 * u * t * t * c + t ** 3 * d
            for a, b, c, d in zip(start, control_a, control_b, end)
        ))
    return points


def stroke(draw, points, width, colour):
    scaled = [(px(x), px(y)) for x, y in points]
    draw.line(scaled, fill=colour, width=px(width), joint="curve")
    radius = px(width) / 2
    for x, y in (scaled[0], scaled[-1]):
        draw.ellipse((x - radius, y - radius, x + radius, y + radius), fill=colour)


def dot(draw, centre, radius, colour, ring):
    x, y = px(centre[0]), px(centre[1])
    outer, inner = px(radius), px(radius - ring)
    draw.ellipse((x - outer, y - outer, x + outer, y + outer), fill=colour)
    draw.ellipse((x - inner, y - inner, x + inner, y + inner), fill=PAPER)


image = Image.new("RGBA", (px(SIZE), px(SIZE)), (0, 0, 0, 0))
draw = ImageDraw.Draw(image)

# The tile: macOS icons sit inside a margin, with rounded corners.
margin, corner = 100, 186
draw.rounded_rectangle((px(margin), px(margin), px(SIZE - margin), px(SIZE - margin)),
                       radius=px(corner), fill=PAPER_EDGE)
draw.rounded_rectangle((px(margin + 6), px(margin + 6), px(SIZE - margin - 6), px(SIZE - margin - 6)),
                       radius=px(corner - 6), fill=PAPER)

# Two branches run in from the left and join into one line.
join, end = (560, 512), (770, 512)
upper = curve((254, 340), (400, 340), (430, 512), join)
lower = curve((254, 684), (400, 684), (430, 512), join)
stroke(draw, lower, 54, INK)
stroke(draw, upper, 54, ACCENT)
stroke(draw, [join, end], 54, INK)
dot(draw, (254, 340), 58, ACCENT, 26)
dot(draw, (254, 684), 58, INK, 26)
dot(draw, end, 58, INK, 26)

out = Path(__file__).resolve().parent.parent / "crates/mergeline-app/assets/icon.png"
image.resize((SIZE, SIZE), Image.LANCZOS).save(out)
print(f"wrote {out}")

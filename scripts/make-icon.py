#!/usr/bin/env python3
"""Draws FluxCtrl's app icon: a green speech bubble with a flowing wave on the dark Ctrl launcher tile.
   python3 -I scripts/make-icon.py data/icons/com.vknxworks.FluxCtrl.png"""
import sys
from PIL import Image, ImageDraw, ImageFilter
S = 1024
out = sys.argv[1]
top, bot = (0x3A, 0x3C, 0x42), (0x23, 0x24, 0x28)
tile = Image.new('RGBA', (S, S))
d = ImageDraw.Draw(tile)
for y in range(S):
    f = y / (S - 1)
    d.line([(0, y), (S, y)], fill=tuple(round(top[i] + (bot[i] - top[i]) * f) for i in range(3)) + (255,))

def bubble_mask(dx=0, dy=0):
    m = Image.new('L', (S, S), 0)
    md = ImageDraw.Draw(m)
    md.rounded_rectangle([0.20 * S + dx, 0.24 * S + dy, 0.80 * S + dx, 0.68 * S + dy], radius=0.12 * S, fill=255)
    # The tail at the bottom left.
    md.polygon([(0.30 * S + dx, 0.62 * S + dy), (0.46 * S + dx, 0.66 * S + dy), (0.27 * S + dx, 0.80 * S + dy)], fill=255)
    return m

shadow = Image.new('RGBA', (S, S), (0, 0, 0, 0))
shadow.putalpha(bubble_mask(18, 26).point(lambda v: v * 110 // 255))
tile.alpha_composite(shadow.filter(ImageFilter.GaussianBlur(28)))
# Green gradient (#86EFAC to #16A34A), seed #4ADE80 in the middle.
grad = Image.new('RGBA', (S, S))
gd = ImageDraw.Draw(grad)
a, b = (0x86, 0xEF, 0xAC), (0x16, 0xA3, 0x4A)
for y in range(S):
    f = min(1, max(0, (y - 0.22 * S) / (0.6 * S)))
    gd.line([(0, y), (S, y)], fill=tuple(round(a[i] + (b[i] - a[i]) * f) for i in range(3)) + (255,))
bubble = Image.new('RGBA', (S, S), (0, 0, 0, 0))
bubble.paste(grad, (0, 0), bubble_mask())
tile.alpha_composite(bubble)
# A flowing wave across the bubble: the flux.
w = ImageDraw.Draw(tile)
dark = (0x14, 0x2A, 0x1C, 255)
import math
for k, yy in enumerate([0.40, 0.52]):
    pts = [(0.30 * S + i * (0.40 * S) / 60, yy * S + math.sin(i / 60 * 2 * math.pi + k * 0.9) * 0.035 * S) for i in range(61)]
    w.line(pts, fill=dark, width=46, joint='curve')
    for p in (pts[0], pts[-1]):
        w.ellipse([p[0] - 23, p[1] - 23, p[0] + 23, p[1] + 23], fill=dark)
m = Image.new('L', (S, S), 0)
ImageDraw.Draw(m).rounded_rectangle([0, 0, S - 1, S - 1], radius=58 * 4, fill=255)
tile.putalpha(m)
tile.resize((256, 256), Image.LANCZOS).save(out)

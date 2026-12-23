#!/usr/bin/env python3
"""Writes png/animated-parts.png: an interlaced 16-bit animation whose frames
are parts of the picture, cleared and put back, which no encoder writes.

Run in this folder, with ImageMagick: python3 animated_png.py
"""

import struct
import subprocess
import zlib

WIDTH, HEIGHT = 96, 64
# Where each pass of an interlaced picture starts, and how far apart its pixels are.
PASSES = [(0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4), (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2)]
KEEP, CLEAR, RESTORE = range(3)
REPLACE, OVER = range(2)

# What is drawn, on which part (x, y, width, height), for how many
# milliseconds, and what becomes of it before the next frame.
WHOLE = (0, 0, WIDTH, HEIGHT)
FRAMES = [
    ("pattern", WHOLE, 100, KEEP, REPLACE),
    ("pattern", (20, 10, 45, 39), 200, KEEP, REPLACE),
    ("pattern-flipped", WHOLE, 300, CLEAR, REPLACE),
    # Puts back an empty picture, not the frame before it.
    ("pattern-mirrored", WHOLE, 400, RESTORE, REPLACE),
    ("pattern-alpha", WHOLE, 500, KEEP, OVER),
]


def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))


def pixels(name, part):
    rgba = subprocess.run(["convert", f"references/{name}.png", "-depth", "8", "RGBA:-"], capture_output=True, check=True).stdout
    left, top, width, height = part
    rows = b""
    for x0, y0, across, down in PASSES:
        for y in range(top + y0, top + height, down):
            row = b""
            for x in range(left + x0, left + width, across):
                at = 4 * (y * WIDTH + x)
                # Each byte twice is the same value in 16 bits.
                row += bytes(byte for value in rgba[at:at + 4] for byte in (value, value))
            rows += b"\0" + row if row else b""
    return zlib.compress(rows, 9)


png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", WIDTH, HEIGHT, 16, 6, 0, 0, 1))
png += chunk(b"acTL", struct.pack(">II", len(FRAMES), 0))
sequence = 0
for name, part, milliseconds, disposal, blend in FRAMES:
    left, top, width, height = part
    control = struct.pack(">IIIIIHHBB", sequence, width, height, left, top, milliseconds, 1000, disposal, blend)
    png += chunk(b"fcTL", control)
    sequence += 1
    if name == "pattern" and part == WHOLE:
        png += chunk(b"IDAT", pixels(name, part))
    else:
        png += chunk(b"fdAT", struct.pack(">I", sequence) + pixels(name, part))
        sequence += 1
open("samples/png/animated-parts.png", "wb").write(png + chunk(b"IEND", b""))

"""Draws the app icon into crates/app/icons (icon.png and a multi-size icon.ico) and the same mark as
ui/public/logo.svg: a blue chip with pins on a dark rounded square (the tile of GarminSync's icon), and from 32 px up
three white slider lines with knobs on the chip (tuning). Run from the repository root: python3 build/make-icon.py"""
import struct
import zlib

CHIP_TOP = (38, 156, 222)
CHIP_BOTTOM = (0, 98, 160)
PIN = (110, 170, 210)
TILE_TOP = (52, 52, 56)
TILE_BOTTOM = (20, 20, 22)
WHITE = (255, 255, 255)
SS = 4
SLIDERS_FROM = 32


def in_rounded(x, y, x0, y0, x1, y1, r):
    if x < x0 or x > x1 or y < y0 or y > y1:
        return False
    cx = min(max(x, x0 + r), x1 - r)
    cy = min(max(y, y0 + r), y1 - r)
    return (x - cx) ** 2 + (y - cy) ** 2 <= r * r


def mix(a, b, t):
    return tuple(round(a[i] + (b[i] - a[i]) * t) for i in range(3))


def pixel(x, y, n):
    """Colour and alpha at (x, y) of an n x n icon, in icon units 0..n."""
    u, v = x / n, y / n
    if not in_rounded(u, v, 0.0, 0.0, 1.0, 1.0, 0.22):
        return None
    col = mix(TILE_TOP, TILE_BOTTOM, v)
    c0, c1 = 0.27, 0.73                      # the chip body
    if in_rounded(u, v, c0, c0, c1, c1, 0.06):
        col = mix(CHIP_TOP, CHIP_BOTTOM, (v - c0) / (c1 - c0))
        if n >= SLIDERS_FROM:
            for k, knob in enumerate((0.62, 0.40, 0.55)):
                ly = 0.375 + k * 0.125
                if abs(v - ly) < 0.012 and 0.34 < u < 0.66:
                    col = mix(col, WHITE, 0.75)
                kx = 0.34 + knob * 0.32
                if (u - kx) ** 2 + (v - ly) ** 2 < 0.032 ** 2:
                    col = WHITE
        return col
    # pins: four on each side, from the tile's edge band to the chip
    for k in range(4):
        p = 0.335 + k * 0.11
        for (x0, y0, x1, y1) in ((p - 0.025, 0.17, p + 0.025, 0.27), (p - 0.025, 0.73, p + 0.025, 0.83),
                                 (0.17, p - 0.025, 0.27, p + 0.025), (0.73, p - 0.025, 0.83, p + 0.025)):
            if x0 <= u <= x1 and y0 <= v <= y1:
                return PIN
    return col


def png(n):
    rows = bytearray()
    for y in range(n):
        rows.append(0)
        for x in range(n):
            acc, cnt = [0, 0, 0], 0
            for sy in range(SS):
                for sx in range(SS):
                    c = pixel(x + (sx + 0.5) / SS, y + (sy + 0.5) / SS, n)
                    if c:
                        cnt += 1
                        for i in range(3):
                            acc[i] += c[i]
            if cnt:
                rows += bytes([acc[0] // cnt, acc[1] // cnt, acc[2] // cnt, round(255 * cnt / SS / SS)])
            else:
                rows += bytes(4)

    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)

    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", n, n, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(bytes(rows), 9)) + chunk(b"IEND", b""))


sizes = [16, 24, 32, 48, 64, 128, 256]
images = [png(s) for s in sizes]
ico = struct.pack("<HHH", 0, 1, len(sizes))
offset = 6 + 16 * len(sizes)
for s, d in zip(sizes, images):
    ico += struct.pack("<BBBBHHII", s % 256, s % 256, 0, 0, 1, 32, len(d), offset)
    offset += len(d)
open("crates/app/icons/icon.ico", "wb").write(ico + b"".join(images))
open("crates/app/icons/icon.png", "wb").write(png(512))

svg = """<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16">
<defs><linearGradient id="t" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#343438"/><stop offset="1" stop-color="#141416"/></linearGradient>
<linearGradient id="c" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#269cde"/><stop offset="1" stop-color="#0062a0"/></linearGradient></defs>
<rect width="16" height="16" rx="3.5" fill="url(#t)"/>
<g fill="#6eaad2">""" + "".join(
    f'<rect x="{5.36 + k * 1.76 - 0.4:.2f}" y="2.7" width="0.8" height="1.6"/><rect x="{5.36 + k * 1.76 - 0.4:.2f}" y="11.7" width="0.8" height="1.6"/>'
    f'<rect x="2.7" y="{5.36 + k * 1.76 - 0.4:.2f}" width="1.6" height="0.8"/><rect x="11.7" y="{5.36 + k * 1.76 - 0.4:.2f}" width="1.6" height="0.8"/>'
    for k in range(4)) + """</g>
<rect x="4.3" y="4.3" width="7.4" height="7.4" rx="1" fill="url(#c)"/>
</svg>
"""
open("ui/public/logo.svg", "w").write(svg)
print("icons written")

#!/usr/bin/env python3
"""Make Sector64's built-in C64 font (gui/assets/sector64-c64.ttf) from Unscii.

Unscii (http://viznut.fi/unscii/) is a bitmap Unicode font by Viznut, who put
it in the public domain (all variants but unscii-16-full, which is GPL and
isn't used here). The C64's characters are looked up by their Unicode
equivalents, as NightCarrier's built-in Commodore font is; no Commodore ROM
is read. The shades are our own.

The TTF draws each lit pixel as a square, with C64 Pro Mono's metrics (an
8 x 8 cell, 256 units a pixel, seven rows above the baseline), and puts the
PETSCII characters where Sector64 asks C64 Pro Mono for them:

  U+0020-...      every 8 x 8 glyph in unscii-8 outside the private use area
  U+E000 + byte   PETSCII $20-$7F and $A0-$FF, upper-case and graphics set
  U+E100 + byte   the same in the lower-case set
  U+EE00 + code   screen codes $00-$FF, upper-case and graphics set
  U+EF00 + code   screen codes $00-$FF, lower-case set
                  ($80-$FF are $00-$7F reversed)

    curl -O http://viznut.fi/unscii/unscii-8.hex
    python3 -m venv venv && venv/bin/pip install fonttools
    venv/bin/python tools/c64-font/make_font.py unscii-8.hex gui/assets/sector64-c64.ttf

Tested with fontTools 4.69 and the unscii-8.hex whose SHA-256 is
  03094f7fbab7085cf6a6b624cee61e47e71ce5d0c2f308c2f4436afdc17f776c
"""
import sys

from fontTools.fontBuilder import FontBuilder
from fontTools.misc.timeTools import timestampFromString
from fontTools.pens.ttGlyphPen import TTGlyphPen

PIXEL = 256
EM = 8 * PIXEL
ASCENT = 7 * PIXEL
DESCENT = -PIXEL

# Unicode for screen codes $40-$7F of the graphics set (the same table as
# NightCarrier's). $65 and $67, the left and right bars, are the two-pixel
# bars, as wide as the sides of the corner pieces, so boxes join.
GRAPHICS = [int(u, 16) for u in """
    2500 2660 1FB72 1FB78 1FB77 1FB76 1FB7A 1FB71 1FB74 256E 2570 256F 1FB7C 2572 2571 1FB7D
    1FB7E 25CF 1FB7B 2665 1FB70 256D 2573 25CB 2663 1FB75 2666 253C 1FB8C 2502 03C0 25E5
    00A0 258C 2584 2594 2581 258E 2592 1FB87 1FB8F 25E4 1FB87 251C 2597 2514 2510 2582
    250C 2534 252C 2524 258E 258D 1FB88 1FB82 1FB83 2583 1FB7F 2596 259D 2518 2598 259A
""".split()]


def letters(first):
    return ([0x40] + list(range(first, first + 26))
            + [0x5B, 0xA3, 0x5D, 0x2191, 0x2190] + list(range(0x20, 0x40)))


UPPER = letters(0x41) + GRAPHICS
LOWER = letters(0x61) + GRAPHICS[:1] + list(range(0x41, 0x5B)) + GRAPHICS[27:]
LOWER[0x5E], LOWER[0x5F] = 0x1FB96, 0x1FB98
LOWER[0x69], LOWER[0x7A] = 0x1FB99, 0x2713

# Our own shades: 2 x 2 blocks, whole, left half and lower half.
FULL = [0xCC, 0xCC, 0x33, 0x33] * 2
SHADES = {0x2592: FULL, 0x1FB8C: [r & 0xF0 for r in FULL], 0x1FB8F: [0] * 4 + FULL[4:]}


def load(path):
    """unscii-8.hex: code point -> eight rows, bit 7 leftmost."""
    font = {}
    for line in open(path, encoding="ascii"):
        code, bits = line.strip().split(":")
        rows = list(bytes.fromhex(bits))
        if len(rows) == 8:
            font[int(code, 16)] = rows
    return font


def screen_code(petscii):
    """The upper-case set's screen code for a printable PETSCII byte."""
    if 0x20 <= petscii <= 0x3F:
        return petscii
    if 0x40 <= petscii <= 0x5F:
        return petscii - 0x40
    if 0x60 <= petscii <= 0x7F:
        return petscii - 0x20
    if 0xA0 <= petscii <= 0xBF:
        return petscii - 0x40
    if 0xC0 <= petscii <= 0xFE:
        return petscii - 0x80
    return 0x5E  # $FF is pi, as $DE


def outline(rows):
    """The glyph's pixels as rectangles: runs of lit pixels in a row, joined
    with the same run in the rows below."""
    open_runs, rects = {}, []
    for r in range(9):
        bits = rows[r] if r < 8 else 0
        runs, x = set(), 0
        while x < 8:
            if bits & (0x80 >> x):
                start = x
                while x < 8 and bits & (0x80 >> x):
                    x += 1
                runs.add((start, x))
            else:
                x += 1
        for run in list(open_runs):
            if run not in runs:
                rects.append((run, open_runs.pop(run), r))
        for run in runs:
            open_runs.setdefault(run, r)
    pen = TTGlyphPen(None)
    for (x0, x1), top, bottom in sorted(rects, key=lambda q: (q[1], q[0])):
        y_top = ASCENT - top * PIXEL
        y_bottom = ASCENT - bottom * PIXEL
        # Clockwise, as TrueType draws an outer contour.
        pen.moveTo((x0 * PIXEL, y_bottom))
        pen.lineTo((x0 * PIXEL, y_top))
        pen.lineTo((x1 * PIXEL, y_top))
        pen.lineTo((x1 * PIXEL, y_bottom))
        pen.closePath()
    return pen.glyph()


def main():
    if len(sys.argv) != 3:
        sys.exit("usage: make_font.py unscii-8.hex out.ttf")
    font = load(sys.argv[1])

    def cell(u):
        return SHADES.get(u) or font[u]

    sets = []
    for chars in (UPPER, LOWER):
        assert len(chars) == 128
        glyphs = [cell(u) for u in chars]
        sets.append(glyphs + [[r ^ 0xFF for r in g] for g in glyphs])

    bitmaps = {u: rows for u, rows in font.items() if not 0xE000 <= u <= 0xF8FF}
    for b in list(range(0x20, 0x80)) + list(range(0xA0, 0x100)):
        bitmaps[0xE000 + b] = sets[0][screen_code(b)]
        bitmaps[0xE100 + b] = sets[1][screen_code(b)]
    for code in range(256):
        bitmaps[0xEE00 + code] = sets[0][code]
        bitmaps[0xEF00 + code] = sets[1][code]

    # One glyph per distinct bitmap; the code points share it.
    order, names, cmap = [".notdef"], {}, {}
    glyf = {".notdef": outline([0, 0x7E, 0x42, 0x42, 0x42, 0x42, 0x7E, 0])}
    for u in sorted(bitmaps):
        key = tuple(bitmaps[u])
        if key not in names:
            names[key] = f"g{len(names)}"
            order.append(names[key])
            glyf[names[key]] = outline(bitmaps[u])
        cmap[u] = names[key]

    fb = FontBuilder(EM, isTTF=True)
    fb.setupGlyphOrder(order)
    fb.setupCharacterMap(cmap)
    fb.setupGlyf(glyf)
    fb.setupHorizontalMetrics({n: (EM, glyf[n].xMin if hasattr(glyf[n], "xMin") else 0)
                               for n in order})
    fb.setupHorizontalHeader(ascent=ASCENT, descent=DESCENT)
    fb.setupNameTable({
        "familyName": "Sector64 C64",
        "styleName": "Regular",
        "copyright": "Public domain: glyphs from Unscii by Viznut "
                     "(http://viznut.fi/unscii/); shades and layout by Sector64",
        "version": "Version 1.0",
    })
    fb.setupOS2(sTypoAscender=ASCENT, sTypoDescender=DESCENT, sTypoLineGap=0,
                usWinAscent=ASCENT, usWinDescent=-DESCENT, xAvgCharWidth=EM,
                fsType=0)
    fb.setupPost(isFixedPitch=1)
    fb.font["head"].flags |= 1 << 3  # integer pixel sizes
    # A fixed date, so the same input makes the same file.
    fb.updateHead(created=timestampFromString("Tue Dec  8 00:00:00 2026"),
                  modified=timestampFromString("Tue Dec  8 00:00:00 2026"))
    fb.save(sys.argv[2])
    print(f"{sys.argv[2]}: {len(cmap)} characters, {len(order)} glyphs")


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Draw the itch.io page's banner (1920 x 560) and cover (630 x 500).

    python3 packaging/itch/make_art.py [OUT_DIR]

Both are in the C64 screen style the app uses, lettered with the built-in
C64 font (gui/assets/sector64-c64.ttf, from the public-domain Unscii), so
nothing here depends on an installed font. The floppy is the app icon,
packaging/sector64.svg, drawn with rsvg-convert. Needs Pillow.
Saved as opaque 8-bit RGB PNGs with no metadata, as itch.io wants.
"""
import os
import subprocess
import sys
import tempfile

from PIL import Image, ImageDraw, ImageFont

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "packaging", "itch")
FONT = os.path.join(ROOT, "gui", "assets", "sector64-c64.ttf")
ICON = os.path.join(ROOT, "packaging", "sector64.svg")
TAGLINE = "Your Commodore disks, opened up."

BORDER = (0x6C, 0x5E, 0xB5)  # C64 light blue
SCREEN = (0x35, 0x28, 0x79)  # C64 blue
WHITE = (0xFF, 0xFF, 0xFF)
CYAN = (0x70, 0xA4, 0xB2)
YELLOW = (0xED, 0xF1, 0x71)
LILAC = (0xA5, 0x9C, 0xF0)


def font(px):
    return ImageFont.truetype(FONT, px)


def icon(px):
    with tempfile.TemporaryDirectory() as d:
        p = os.path.join(d, "icon.png")
        subprocess.run(["rsvg-convert", "-w", str(px), "-h", str(px), ICON, "-o", p], check=True)
        return Image.open(p).convert("RGBA")


def text(draw, xy, s, px, fill, anchor="la"):
    draw.text(xy, s, font=font(px), fill=fill, anchor=anchor)


def save(im, name):
    path = os.path.join(OUT, name)
    im.convert("RGB").save(path, optimize=True)
    print(path, im.size)


def banner():
    W, H, B = 1920, 560, 28
    im = Image.new("RGB", (W, H), BORDER)
    d = ImageDraw.Draw(im)
    d.fontmode = "1"
    d.rectangle((B, B, W - B - 1, H - B - 1), fill=SCREEN)
    title, tpx = "SECTOR64", 176
    tw = d.textlength(title, font=font(tpx))
    ipx = 208
    gap = 48
    x0 = (W - (ipx + gap + tw)) // 2
    im.paste(ic := icon(ipx), (int(x0), 84), ic)
    text(d, (x0 + ipx + gap, 100), title, tpx, WHITE)
    text(d, (x0 + ipx + gap + 6, 300), "C64 DISK & ARCHIVE TOOLKIT", 40, CYAN)
    text(d, (W // 2, 404), TAGLINE, 48, YELLOW, anchor="ma")
    save(im, "sector64-itchio-banner.png")


def cover():
    W, H, B = 630, 500, 22
    im = Image.new("RGB", (W, H), BORDER)
    d = ImageDraw.Draw(im)
    d.fontmode = "1"
    d.rectangle((B, B, W - B - 1, H - B - 1), fill=SCREEN)
    ic = icon(96)
    im.paste(ic, (48, 44), ic)
    text(d, (164, 56), "SECTOR64", 48, WHITE)
    text(d, (166, 116), "C64 DISK & ARCHIVE TOOLKIT", 16, CYAN)
    x, y, pitch, px = 48, 186, 22, 16
    text(d, (x, y), 'LOAD"$",8', px, LILAC)
    y += pitch + 6
    head = '0 "SECTOR64        " S6 2A'
    hw = d.textlength(head, font=font(px))
    d.rectangle((x - 2, y - 2, x + hw + 1, y + px), fill=LILAC)
    text(d, (x, y), head, px, SCREEN)
    rows = [
        (64, "OPEN EVERY DISK", "PRG"),
        (40, "LOOK INSIDE", "PRG"),
        (35, "EDIT AND REPAIR", "PRG"),
        (81, "REAL DRIVES", "PRG"),
        (14, "COMMAND LINE", "SEQ"),
    ]
    for blocks, name, kind in rows:
        y += pitch
        text(d, (x, y), f'{blocks:<5}"{name}"', px, LILAC)
        text(d, (x + 16 * 24, y), kind, px, LILAC)
    y += pitch
    text(d, (x, y), "LINUX  WINDOWS  MAC", px, YELLOW)
    y += pitch + 10
    text(d, (x, y), "READY.", px, LILAC)
    d.rectangle((x, y + pitch, x + 15, y + pitch + 15), fill=LILAC)
    save(im, "sector64-itchio-cover.png")


os.makedirs(OUT, exist_ok=True)
banner()
cover()

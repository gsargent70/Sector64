#!/usr/bin/env python3
"""Make the made-up demo disks shown in the itch.io screenshots.

    python3 packaging/itch/make_demo.py OUT_DIR [S64_BIN_DIR]

Everything on them is drawn or written here: a Koala picture of a sunset,
a sheet of sprites, a few BASIC programs, a short machine-code routine and
a text file. Nothing comes from a commercial disk. Needs the s64write and
s64basic tools (from S64_BIN_DIR, or on PATH) and Pillow for the preview
PNG of the picture.
"""
import math
import os
import subprocess
import sys

out = os.path.abspath(sys.argv[1])
bindir = sys.argv[2] if len(sys.argv) > 2 else ""
os.makedirs(out, exist_ok=True)
work = os.path.join(out, "src")
os.makedirs(work, exist_ok=True)


def tool(name, *args):
    exe = os.path.join(bindir, name) if bindir else name
    subprocess.run([exe, *args], check=True, stdout=subprocess.DEVNULL)


def put(name, data):
    p = os.path.join(work, name)
    with open(p, "wb" if isinstance(data, bytes) else "w") as f:
        f.write(data)
    return p


# --- A Koala picture: a sunset over hills and water -------------------------
# Drawn at 160 x 200 in C64 palette numbers, then fitted into Koala's cells
# (4 x 8 pixels; the background plus three colours per cell).
BLACK, WHITE, RED, CYAN, PURPLE, GREEN, BLUE, YELLOW = 0, 1, 2, 3, 4, 5, 6, 7
ORANGE, BROWN, LRED, DGREY, GREY, LGREEN, LBLUE, LGREY = 8, 9, 10, 11, 12, 13, 14, 15
W, H = 160, 200
BAYER = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]]
SKY = [BLUE, PURPLE, LRED, ORANGE, YELLOW]
HORIZON = 118
SUN = (100, 92, 26)  # x in wide pixels, y and radius in lines


def hill(x, base, amp, f1, f2):
    return base - amp * (0.6 * math.sin(x * f1) + 0.4 * math.sin(x * f2 + 1.3))


def pixel(x, y):
    sx, sy, r = SUN
    if y < HORIZON:
        far = hill(x, 104, 9, 0.045, 0.11)
        near = hill(x, 114, 7, 0.07, 0.023)
        if y > near:
            return BLACK
        if y > far:
            return DGREY
        # Multicolour pixels are twice as wide as they are tall.
        dist = (2 * (x - sx)) ** 2 + (y - sy) ** 2
        if dist < r * r:
            return WHITE if dist < (r - 6) ** 2 else YELLOW
        t = y / HORIZON * (len(SKY) - 1)
        i = int(t)
        frac = t - i
        if i + 1 < len(SKY) and frac * 16 > BAYER[y % 4][x % 4]:
            return SKY[i + 1]
        return SKY[i]
    # Water: dark blue, the sun's reflection broken into ripples.
    d = y - HORIZON
    width = max(1, (r - d // 3) / 2) * (1 + 0.25 * math.sin(y * 1.7))
    if abs(x - sx) < width and (y % 3):
        return YELLOW if abs(x - sx) < width * 0.5 else ORANGE
    return LBLUE if (y + (x // 6)) % 9 == 0 else BLUE


img = [[pixel(x, y) for x in range(W)] for y in range(H)]
bitmap = bytearray(8000)
screen = bytearray(1000)
colour = bytearray(1000)
bg = BLACK
for cy in range(25):
    for cx in range(40):
        counts = {}
        for y in range(cy * 8, cy * 8 + 8):
            for x in range(cx * 4, cx * 4 + 4):
                counts[img[y][x]] = counts.get(img[y][x], 0) + 1
        counts.pop(bg, None)
        top = [c for c, _ in sorted(counts.items(), key=lambda kv: -kv[1])][:3]
        while len(top) < 3:
            top.append(bg)
        cell = cy * 40 + cx
        screen[cell] = (top[0] << 4) | top[1]
        colour[cell] = top[2]
        choices = {bg: 0, top[0]: 1, top[1]: 2, top[2]: 3}
        for row in range(8):
            y = cy * 8 + row
            byte = 0
            for col in range(4):
                c = img[y][cx * 4 + col]
                byte = (byte << 2) | choices.get(c, 1 if c != bg else 0)
                if c not in choices:
                    img[y][cx * 4 + col] = top[0]
            bitmap[cell * 8 + row] = byte
koala = bytes([0x00, 0x60]) + bytes(bitmap) + bytes(screen) + bytes(colour) + bytes([bg])
put("sunset.prg", koala)

try:
    from PIL import Image

    PAL = [0x000000, 0xFFFFFF, 0x68372B, 0x70A4B2, 0x6F3D86, 0x588D43, 0x352879,
           0xB8C76F, 0x6F4F25, 0x433900, 0x9A6759, 0x444444, 0x6C6C6C, 0x9AD284,
           0x6C5EB5, 0x959595]
    im = Image.new("RGB", (W * 2, H))
    for y in range(H):
        for x in range(W):
            v = PAL[img[y][x]]
            for k in (0, 1):
                im.putpixel((x * 2 + k, y), (v >> 16, (v >> 8) & 255, v & 255))
    im.resize((640, 400), Image.NEAREST).save(os.path.join(out, "sunset-preview.png"))
except ImportError:
    pass


# --- Sprites: eight 24 x 21 shapes, loaded at $3000 --------------------------
def sprite(rows):
    data = bytearray(64)
    for y, row in enumerate(rows[:21]):
        bits = int(row.ljust(24, ".").replace("#", "1").replace(".", "0"), 2)
        data[y * 3:y * 3 + 3] = bits.to_bytes(3, "big")
    return bytes(data)


def shape(fn):
    return ["".join("#" if fn(x, y) else "." for x in range(24)) for y in range(21)]


shapes = [
    shape(lambda x, y: (x - 11.5) ** 2 + (y - 10) ** 2 < 90),                     # ball
    shape(lambda x, y: abs(x - 11.5) < (y + 1) / 1.6 and y < 18),                  # ship
    shape(lambda x, y: 2 < x < 21 and 2 < y < 19 and not (8 < x < 15 and 2 < y < 8)),  # floppy
    shape(lambda x, y: abs(x - 11.5) + abs(y - 10) < 10),                          # diamond
    shape(lambda x, y: (x // 3 + y // 3) % 2 == 0),                                # checks
    shape(lambda x, y: 9 < (x - 11.5) ** 2 / 4 + (y - 10) ** 2 / 3 < 30),          # ring
    shape(lambda x, y: abs(x - 11.5) < 3 or abs(y - 10) < 2),                      # cross
    shape(lambda x, y: y > 20 - abs(x - 11.5) * 1.7),                              # arrow
]
put("sprites.prg", bytes([0x00, 0x30]) + b"".join(sprite(s) for s in shapes))

# --- BASIC programs ------------------------------------------------------------
put("hello.txt", """10 rem *** sector64 demo disk ***
20 print chr$(147);chr$(5)
30 print "  hello from the sector64 demo disk!"
40 print
50 for i=1 to 15
60 poke 53280,i:poke 53281,(i+6) and 15
70 for d=1 to 60:next d
80 next i
90 poke 53280,14:poke 53281,6
100 print "  load"chr$(34)"$"chr$(34)",8 to see the rest."
""")
put("stars.txt", """10 rem starfield
20 print chr$(147):poke 53281,0:poke 53280,0
30 dim x(20),y(20),s(20)
40 for i=1 to 20:x(i)=int(rnd(1)*40):y(i)=int(rnd(1)*25):s(i)=1+int(rnd(1)*3):next
50 for i=1 to 20
60 poke 1024+y(i)*40+x(i),32
70 x(i)=x(i)-s(i):if x(i)<0 then x(i)=39:y(i)=int(rnd(1)*25)
80 poke 1024+y(i)*40+x(i),46:poke 55296+y(i)*40+x(i),1+s(i)
90 next i
100 get k$:if k$="" then 50
""")
put("scores.txt", """10 rem high score table
20 data "ann",9200,"bob",8450,"cy",7720,"dee",6100,"eli",5340
30 print chr$(147);"   *** high scores ***":print
40 for i=1 to 5:read n$,s
50 print tab(6);i;tab(12);n$;tab(20);s
60 next i
""")
put("slideshow.txt", """10 rem show the koala picture
20 if a=0 then a=1:load"pic sunset",8,1
30 poke 53265,59:poke 53270,216:poke 53272,120
40 poke 56576,(peek(56576) and 252) or 2
50 for i=0 to 999:poke 17408+i,peek(24576+8000+i)
60 poke 55296+i,peek(24576+9000+i):next
70 poke 53281,peek(24576+10000)
80 get k$:if k$="" then 80
""")
for name in ("hello", "stars", "scores", "slideshow"):
    tool("s64basic", os.path.join(work, name + ".txt"), os.path.join(work, name + ".prg"))

# --- A machine-code routine at $C000: raster colour bars ----------------------
code = bytes([
    0x78,                    # sei
    0xA2, 0x00,              # ldx #0
    0xAD, 0x12, 0xD0,        # loop: lda $d012
    0xCD, 0x12, 0xD0,        # wait: cmp $d012
    0xF0, 0xFB,              #       beq wait
    0x8E, 0x20, 0xD0,        # stx $d020
    0x8E, 0x21, 0xD0,        # stx $d021
    0xE8,                    # inx
    0xAD, 0x8D, 0x02,        # lda $028d (shift keys)
    0xF0, 0xEF,              # beq loop
    0x58,                    # cli
    0x60,                    # rts
])
put("bars.prg", bytes([0x00, 0xC0]) + code)

put("readme.txt", """SECTOR64 DEMO DISK

EVERYTHING ON THIS DISK WAS MADE UP FOR
THE SECTOR64 SCREENSHOTS.

HELLO      FLASHES THE BORDER
STARFIELD  A BASIC STARFIELD
PIC SUNSET A KOALA PICTURE
SPRITES    EIGHT SPRITES AT $3000
BARS       SYS 49152 FOR RASTER BARS
""")

# --- Filler, so the listing looks like a disk in use: level data, a
# character set (letters made from a simple pattern) and a saved game.
import random
rng = random.Random(64)
for n in range(1, 5):
    put(f"level{n}.prg", bytes([0x00, 0x40]) + bytes(rng.randrange(256) for _ in range(700 + n * 450)))
put("charset.prg", bytes([0x00, 0x38]) + bytes(((c * 37 + r * 11) ^ (0x55 if r % 2 else 0xAA)) & 0xFF
                                               for c in range(256) for r in range(8)))
put("save.usr", bytes(rng.randrange(256) for _ in range(380)))

# --- The disks -------------------------------------------------------------------
d64 = os.path.join(out, "demo.d64")
if os.path.exists(d64):
    os.remove(d64)
tool("s64write", "format", d64, "SECTOR64 DEMO", "S6")
for cbm, f, kind in [
    ("HELLO", "hello.prg", "prg"), ("STARFIELD", "stars.prg", "prg"),
    ("PIC SUNSET", "sunset.prg", "prg"), ("SLIDESHOW", "slideshow.prg", "prg"),
    ("SPRITES", "sprites.prg", "prg"), ("BARS", "bars.prg", "prg"),
    ("LEVEL 1", "level1.prg", "prg"), ("LEVEL 2", "level2.prg", "prg"),
    ("LEVEL 3", "level3.prg", "prg"), ("LEVEL 4", "level4.prg", "prg"),
    ("CHARSET", "charset.prg", "prg"), ("SAVE GAME", "save.usr", "usr"),
    ("HIGH SCORES", "scores.prg", "prg"), ("README", "readme.txt", "text"),
]:
    tool("s64write", "add", d64, cbm, os.path.join(work, f), kind)
tool("s64write", "separator", d64, "BARS")
tool("s64write", "lock", d64, "HELLO")

d81 = os.path.join(out, "backup.d81")
if os.path.exists(d81):
    os.remove(d81)
tool("s64write", "format", d81, "BACKUPS 1987", "B7", "d81")
for cbm, f, kind in [
    ("HELLO", "hello.prg", "prg"), ("PIC SUNSET", "sunset.prg", "prg"),
    ("HIGH SCORES", "scores.prg", "prg"), ("README", "readme.txt", "text"),
]:
    tool("s64write", "add", d81, cbm, os.path.join(work, f), kind)
print(d64)
print(d81)

"""Draw the ZombieGuard badge and Kentucky dusk artwork on integer grids."""
import argparse
from pathlib import Path
from random import Random
from struct import pack
import zlib

ROOT = Path(__file__).resolve().parents[1]


class Canvas:
    def __init__(self, w, h):
        self.pixels = [[None] * w for _ in range(h)]
        self.w, self.h = w, h

    def box(self, x, y, w, h, color):
        for j in range(max(0, y), min(self.h, y+h)):
            for i in range(max(0, x), min(self.w, x+w)):
                self.pixels[j][i] = color

    def line(self, x, y, u, v, color):
        n = max(abs(u-x), abs(v-y), 1)
        for i in range(n+1):
            self.box(x+round(i*(u-x)/n), y+round(i*(v-y)/n), 1, 1, color)

    def png(self, scale):
        def chunk(kind, data):
            return pack(">I", len(data)) + kind + data + pack(">I", zlib.crc32(kind+data))

        header = pack(">IIBBBBB", self.w*scale, self.h*scale, 8, 6, 0, 0, 0)
        data = bytearray()
        for row in self.pixels:
            pixels = b"".join((bytes.fromhex(c+"ff") if c else bytes(4))*scale for c in row)
            data.extend((b"\0"+pixels)*scale)
        return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
                + chunk(b"IDAT", zlib.compress(data, 9)) + chunk(b"IEND", b""))


def badge():
    a = Canvas(32, 32)
    b = a.box
    # Shield silhouette, stepped rim and enamel inset.
    for y, w in enumerate([3,6,9,12,14,14,14,14,14,14,14,14,14,14,14,
                           13,13,12,12,11,10,9,8,7,6,5,3,2], 2):
        b(16-w, y, 2*w, 1, "141625")
        if 3 < y < 28:
            b(18-w, y, w-2, 1, "ffda8a" if y < 18 else "ec8e4c")
            b(16, y, w-2, 1, "ec8e4c" if y < 16 else "af493f")
        if 5 < y < 26:
            b(20-w, y, 2*w-8, 1, "662941")
        if 6 < y < 25:
            b(21-w, y, w-5, 1, "ed5140")
            b(16, y, w-5, 1, "c3373b")
    for x, y in [(5, 8), (26, 8), (15, 24)]:
        b(x, y, 1, 2, "fff2c2")
    # Cut the Z diagonally, with a two-pixel cast shadow.
    for dy, color in [(2, "6b2638"), (0, "fff5d6")]:
        b(10, 9+dy, 13, 3, color)
        for i in range(8):
            b(18-i, 11+i+dy, 4, 1, color)
        b(10, 18+dy, 12, 3, color)
    b(10, 9, 1, 1, "ed5140")
    b(21, 20, 1, 1, "c3373b")
    return a


LETTERS = {
    "Z": [31,31,7,14,28,24,31,31], "O": [14,27,27,27,27,27,27,14],
    "M": [51,63,63,63,51,51,51,51], "B": [30,27,27,30,27,27,27,30],
    "I": [3]*8, "E": [31,31,24,30,30,24,31,31],
    "G": [15,31,24,24,27,27,27,15], "U": [27,27,27,27,27,27,27,14],
    "A": [14,27,27,27,31,31,27,27], "R": [30,27,27,30,30,27,27,27],
    "D": [30,27,27,27,27,27,27,30],
}


def landscape():
    a = Canvas(256, 96)
    b, line, r = a.box, a.line, Random(108600)
    ink, pine, dusk = "121a26", "1e2c38", "403344"
    for y, c in [(0,"85506a"), (9,"b35d68"), (19,"df7061"), (31,"fa915b"),
                 (43,"ffb664"), (58,"ffd681")]:
        b(0,y,256,96,c)
    for y in range(-14,15):
        w = int((210-y*y)**0.5)
        b(182-w,40+y,2*w+1,1,"fff0ab")
    for x,y,w,c in [(65,14,57,"85506a"), (203,9,48,"85506a"), (119,24,36,"b35d68"),
                    (164,42,24,"ffb664"), (188,38,42,"fa915b"), (124,47,43,"ffb664")]:
        for _ in range(14):
            b(x+r.randrange(w),y-r.randrange(5),r.randrange(3,w//2),r.randrange(1,4),c)
        b(x-8, y+2, w, 1, c)
    for x,y in [(150,32),(155,29),(159,34),(139,28)]:
        line(x-2,y-1,x,y,dusk)
        line(x,y,x+2,y-1,dusk)

    def fir(x, base, h, c):
        b(x,base-h,1,h,c)
        for i in range(3,h-2):
            w = i//5 - (i%5)//2
            b(x-w,base-h+i,2*w+1,1,c)

    for y,c in [(54,"b95554"), (59,"813f52"), (64,dusk), (70,pine)]:
        for x in range(256):
            top = y - abs(x-179)//10 + r.randrange(4)
            b(x,top,1,96,c)
            if r.randrange(4)==0:
                fir(x,top+2,r.randint(6,16),c)
    # Water tower and a lit roadside house.
    for x in (145,154):
        line(x,42,x,66,dusk)
    line(145,50,154,61,dusk)
    line(154,50,145,61,dusk)
    for i in range(5):
        b(149-2*i,36+i,2+4*i,1,dusk)
    b(143,41,14,8,dusk)
    b(143,41,14,1,"6f3d4b")
    b(155,42,2,6,"f89960")
    b(148,35,1,2,dusk)
    b(145,49,10,1,dusk)
    b(198,59,31,13,ink)
    b(201,51,3,10,ink)
    for i in range(10):
        b(206-i,51+i,15+2*i,1,ink)
        b(207-i,51+i,1,1,"c3614f")
    for x in (201,208,220):
        b(x,63,4,4,"ffac56")
        b(x+2,63,1,4,dusk)
    for x in [133,137,193,231,235,240,247,251,255]:
        fir(x,74,r.randint(28,60),ink)
    # Two-lane blacktop, broken centre line and the reflection of the sunset.
    b(0,72,256,24,ink)
    for i in range(27):
        x = 180-i*2
        b(x-i*2,69+i,6+i*5,1,"433345")
        b(x-i*2,69+i,1+i//10,1,"af5851")
        b(x+i*3+4,69+i,1+i//9,1,"ae5654")
        if i%9 < 5:
            b(x,69+i,1+i//7,1,"ffc374")
        for _ in range(4):
            b(x+r.randint(-i,i*2),69+i,r.randint(1,5),1,"78404a")
    for x,h in [(172,11),(163,21),(126,49),(243,70)]:
        b(x,73-h,1+h//22,h+max(0,h//6),ink)
        b(x-h//7,75-h,h//3+1,2 if h>30 else 1,ink)
    for x,u,y,v in [(126,163,26,54),(163,172,54,64),(243,255,5,-5)]:
        for i in range(u-x+1):
            t = i/(u-x)
            b(x+i,round(y+(v-y)*t+32*t*(1-t)),1,1,ink)
    for x in range(180):
        if x<124:
            fir(x,84,r.randint(14,35),ink)
    for x in range(150):
        if x < 108:
            b(x,0,1,96,ink)
        else:
            fir(x,78,max(3,86-(x-108)*3+r.randrange(-9,10)),ink)
    for x in (4,12,23,41,59,77,94,109):
        fir(x,98,r.randint(33,57),pine)
    # A lone walker and foreground fence.
    b(175,62,3,4,ink)
    b(174,66,5,7,ink)
    line(174,66,171,71,ink)
    line(179,67,181,72,ink)
    for x in (174,175,178,179):
        line(x,72,x-1 if x<176 else x+1,78,ink)
    b(176,62,2,1,"b95554")
    line(173,79,156,94,ink)
    line(178,79,156,94,ink)
    for i in range(6):
        x = 208+10*i
        b(x,69+i*2,2+i//3,9+i*2,ink)
    for i in (72,76):
        line(208,i,255,i+12,ink)
    # Hand-lettered two-colour title.
    for word,y,c in [("ZOMBIE",21,"fff2cb"), ("GUARD",50,"ff9956")]:
        for d,paint in [(2,"733947"),(0,c)]:
            x = 12
            for ch in word:
                rows = LETTERS[ch]
                width = max(rows).bit_length()
                for j,row in enumerate(rows):
                    for k in range(width):
                        if row & (1 << (width-1-k)):
                            b(x+3*k,y+3*j+d,3,3,paint)
                x += 3*(width+1)
    return a


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    icon = badge()
    for name, data in [("42/icon_beta_128.png", icon.png(4)),
                       ("42/icon_beta_256.png", icon.png(8)),
                       ("launcher/landscape.png", landscape().png(3))]:
        if args.check:
            if (ROOT/name).read_bytes() != data:
                raise SystemExit(f"Artwork changed: {name}")
        else:
            (ROOT/name).write_bytes(data)


if __name__ == "__main__":
    main()

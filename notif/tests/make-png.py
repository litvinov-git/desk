"""A 96x96 test picture (a gradient with a ring) as a PNG, for `notify-send -i`: python3 -I make-png.py OUT.png"""
import struct, sys, zlib

n = 96
rows = []
for y in range(n):
    row = bytearray([0])
    for x in range(n):
        d = ((x - n / 2) ** 2 + (y - n / 2) ** 2) ** 0.5
        ring = abs(d - 30) < 2
        row += bytes([255, 255, 255] if ring else [40 + x * 2, 90 + y, 200 - x])
    rows.append(bytes(row))
raw = b"".join(rows)

def chunk(kind, data):
    body = kind + data
    return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", n, n, 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")
open(sys.argv[1], "wb").write(png)

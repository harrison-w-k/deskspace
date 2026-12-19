"""Draws deskspace.ico: three screens on a dark tile. Standard library only."""
import struct
import zlib
from pathlib import Path

SHAPES = [((.04, .04, .96, .96), .215, (22, 26, 38)), ((.15, .25, .36, .78), .045, (86, 204, 164)),
          ((.42, .23, .86, .47), .045, (120, 150, 245)), ((.42, .53, .78, .75), .045, (196, 130, 240))]


def png(n):
    rows = b""
    for j in range(n):
        rows += b"\0"
        for i in range(n):
            color, alpha = (0, 0, 0), 0.0
            for (x0, y0, x1, y1), r, c in SHAPES:
                x, y = (i + .5) / n, (j + .5) / n
                dx, dy = max(x0 + r - x, x - x1 + r, 0), max(y0 + r - y, y - y1 + r, 0)
                cover = min(max((r - (dx * dx + dy * dy) ** .5) * n + .5, 0), 1)
                color = tuple(a + (b - a) * cover for a, b in zip(color, c)) if alpha else c
                alpha = max(alpha, cover)
            rows += bytes([*(round(v) for v in color), round(alpha * 255)])

    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))

    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", n, n, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(rows, 9)) + chunk(b"IEND", b""))


sizes = [16, 20, 24, 32, 48, 256]
images = [png(n) for n in sizes]
out, offset = struct.pack("<HHH", 0, 1, len(sizes)), 6 + 16 * len(sizes)
for n, data in zip(sizes, images):
    out += struct.pack("<BBBBHHII", n % 256, n % 256, 0, 0, 1, 32, len(data), offset)
    offset += len(data)
Path(__file__).with_name("deskspace.ico").write_bytes(out + b"".join(images))

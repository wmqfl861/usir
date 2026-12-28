#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Pictures for the scripts of this directory, on standard output.

pictures.py red             a PNG file, 48 x 32 points, all of them red
pictures.py blue            a BMP file, 64 x 40 points, all of them blue
pictures.py code            a PNG file of a QR code that says usir://u#code
pictures.py screen          a PNG file of what Android's screencap writes, from
                            standard input
pictures.py opaque <file>   takes the alpha channel out of a PNG file, in which
                            nothing may shine through
pictures.py check <file>    says how large a PNG file is, and fails if the stores
                            do not take such a one as a picture of the app
"""

import itertools
import pathlib
import struct
import sys
import zlib

# Version 1, 21 x 21 modules: a row in each number, its first module in the
# highest bit, 1 for black.
CODE = """
1fc57f 104641 17455d 17475d 17415d 105841 1fd57f 000e00 12d3a0 1c8619 08e169
13aed9 057323 001f2f 1fc1d6 105610 1747b8 1759f3 174b91 1041a8 1fdc42
"""


def png(rows: list[bytes], colours: tuple[tuple[bytes, bytes], ...] = ()) -> bytes:
    """A picture of these rows, with a byte each for red, green and blue in a point.

    What these mean say the parts `colours`; without them it is sRGB.
    """

    def part(kind: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    size = struct.pack(">2I5B", len(rows[0]) // 3, len(rows), 8, 2, 0, 0, 0)
    data = zlib.compress(b"".join(b"\0" + row for row in rows))
    parts = [(b"IHDR", size), *colours, (b"IDAT", data), (b"IEND", b"")]
    return b"\x89PNG\r\n\x1a\n" + b"".join(itertools.starmap(part, parts))


def bmp(rows: list[bytes]) -> bytes:
    """The same with blue first and red last. The number of points in a row is a multiple of 4."""
    data = b"".join(reversed(rows))
    size = struct.pack("<I2i2H6I", 40, len(rows[0]) // 3, len(rows), 1, 24, 0, len(data), 0, 0, 0, 0)
    return b"BM" + struct.pack("<3I", 54 + len(data), 0, 54) + size + data


def code() -> list[bytes]:
    """The code, 16 points for a module, with its white margin."""
    modules = [f"{int(row, 16):021b}" for row in CODE.split()]
    margin = ["0" * 21] * 4
    return [
        b"".join((b"\0\0\0" if module == "1" else b"\xff\xff\xff") * 16 for module in f"0000{row}0000")
        for row in margin + modules + margin
        for _ in range(16)
    ]


def screen(data: bytes) -> list[bytes]:
    """A screen: its width, its height and how it says its points, then red, green, blue and alpha of each."""
    width, height, kind = struct.unpack_from("<3I", data)
    # Android 9 added something between these and the points.
    points = data[-width * height * 4 :]
    if kind != 1 or len(points) != width * height * 4:
        sys.exit(f"error: no screen: {width} x {height}, kind {kind}, {len(data)} bytes")
    rows = []
    for start in range(0, len(points), width * 4):
        row = bytearray(width * 3)
        for colour in range(3):
            row[colour::3] = points[start + colour : start + width * 4 : 4]
        rows.append(bytes(row))
    return rows


def plain(kind: int, row: bytearray, above: bytes) -> None:
    """Undoes what the filter `kind` of a PNG file did to a row of 4 bytes for each point."""
    for n in range(len(row)):
        left, corner = (row[n - 4], above[n - 4]) if n >= 4 else (0, 0)
        match kind:
            case 0:
                return
            case 1:
                guess = left
            case 2:
                guess = above[n]
            case 3:
                guess = (left + above[n]) // 2
            case _:
                near = left + above[n] - corner
                guess = min(left, above[n], corner, key=lambda known: abs(near - known))
        row[n] = (row[n] + guess) & 0xFF


def opaque(data: bytes) -> bytes:
    """The picture of a PNG file with an alpha channel, without that."""
    parts = []
    start = 8
    while start < len(data):
        length, kind = struct.unpack_from(">I4s", data, start)
        parts.append((kind, data[start + 8 : start + 8 + length]))
        start += length + 12
    width, height, *kinds = struct.unpack(">2I5B", parts[0][1])
    if kinds != [8, 6, 0, 0, 0]:
        sys.exit(f"error: neither 8 bits of red, green, blue and alpha nor in one go: {kinds}")
    points = zlib.decompress(b"".join(content for kind, content in parts if kind == b"IDAT"))
    rows = []
    above = bytes(width * 4)
    for start in range(0, len(points), width * 4 + 1):
        row = bytearray(points[start + 1 : start + 1 + width * 4])
        plain(points[start], row, above)
        above = bytes(row)
        if row[3::4].strip(b"\xff"):
            sys.exit("error: something shines through")
        del row[3::4]
        rows.append(bytes(row))
    if len(rows) != height:
        sys.exit(f"error: {len(rows)} rows of {height}")
    colours = {b"cHRM", b"cICP", b"gAMA", b"iCCP", b"sRGB"}
    return png(rows, tuple(part for part in parts if part[0] in colours))


def check(file: str) -> None:
    """Google Play wants 24 bits for a point, a longer side of at most 2.3 times the shorter
    one, and at most 8 MB."""
    data = pathlib.Path(file).read_bytes()
    width, height, depth, colours = struct.unpack_from(">2I2B", data, 16)
    print(f"{file}: {width} x {height}, {len(data) // 1024} KB")
    if (depth, colours) != (8, 2):
        sys.exit(f"error: {depth} bits, colour type {colours}; want 8 bits of red, green and blue")
    if min(width, height) < 1080 or max(width, height) > 2.3 * min(width, height) or len(data) > 8 << 20:
        sys.exit("error: the stores do not take this size")


if __name__ == "__main__":
    match sys.argv[1:]:
        case ["red"]:
            sys.stdout.buffer.write(png([b"\xff\0\0" * 48] * 32))
        case ["blue"]:
            sys.stdout.buffer.write(bmp([b"\xff\0\0" * 64] * 40))
        case ["code"]:
            sys.stdout.buffer.write(png(code()))
        case ["screen"]:
            sys.stdout.buffer.write(png(screen(sys.stdin.buffer.read())))
        case ["opaque", file]:
            picture = pathlib.Path(file)
            picture.write_bytes(opaque(picture.read_bytes()))
        case ["check", file]:
            check(file)
        case _:
            sys.exit(__doc__)

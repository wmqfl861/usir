#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
"""Pictures for the tests on an emulator, on standard output.

pictures.py red     a PNG file, 48 x 32 points, all of them red
pictures.py blue    a BMP file, 64 x 40 points, all of them blue
"""

import struct
import sys
import zlib


def png(rows: list[bytes]) -> bytes:
    """A picture of these rows, with a byte each for red, green and blue in a point."""

    def part(kind: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    size = struct.pack(">2I5B", len(rows[0]) // 3, len(rows), 8, 2, 0, 0, 0)
    data = zlib.compress(b"".join(b"\0" + row for row in rows))
    return b"\x89PNG\r\n\x1a\n" + part(b"IHDR", size) + part(b"IDAT", data) + part(b"IEND", b"")


def bmp(rows: list[bytes]) -> bytes:
    """The same with blue first and red last. The number of points in a row is a multiple of 4."""
    data = b"".join(reversed(rows))
    size = struct.pack("<I2i2H6I", 40, len(rows[0]) // 3, len(rows), 1, 24, 0, len(data), 0, 0, 0, 0)
    return b"BM" + struct.pack("<3I", 54 + len(data), 0, 54) + size + data


if __name__ == "__main__":
    match sys.argv[1:]:
        case ["red"]:
            sys.stdout.buffer.write(png([b"\xff\0\0" * 48] * 32))
        case ["blue"]:
            sys.stdout.buffer.write(bmp([b"\xff\0\0" * 64] * 40))
        case _:
            sys.exit(__doc__)

# SPDX-License-Identifier: AGPL-3.0-only
"""Made-up pictures, no two alike."""

import random
import struct
import zlib


def png(chance: random.Random, width: int, height: int) -> bytes:
    """A picture of `width` by `height` pixels: noise, or stripes that pack well."""
    if chance.random() < 0.2:
        rows = [chance.randbytes(3 * width) for _ in range(height)]
    else:
        kinds = [_stripes(chance, width) for _ in range(12)]
        rows = [kinds[at * len(kinds) // height] for at in range(height)]
    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    # Each row says first how it was filtered: not at all.
    pixels = zlib.compress(b"".join(b"\0" + row for row in rows), 1)
    chunks = [(b"IHDR", header), (b"IDAT", pixels), (b"IEND", b"")]
    return b"\x89PNG\r\n\x1a\n" + b"".join(_chunk(*chunk) for chunk in chunks)


def _stripes(chance: random.Random, width: int) -> bytes:
    row = b""
    while len(row) < 3 * width:
        row += chance.randbytes(3) * chance.randrange(20, 200)
    return row[: 3 * width]


def _chunk(kind: bytes, content: bytes) -> bytes:
    check = zlib.crc32(kind + content)
    return struct.pack(">I", len(content)) + kind + content + struct.pack(">I", check)

"""Just enough PNG for sample_check.py: 8-bit RGB without interlacing."""

import struct
import zlib


def write(width, height, pixel):
    """`pixel(x, y)` returns (r, g, b)."""
    rows = b"".join(b"\0" + bytes(v for x in range(width) for v in pixel(x, y)) for y in range(height))
    chunk = lambda name, data: struct.pack(">I", len(data)) + name + data + struct.pack(">I", zlib.crc32(name + data))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


def read(path):
    """(width, height, values)"""
    data = path.read_bytes()
    at, packed = 8, b""
    while at < len(data):
        length, name = struct.unpack(">I4s", data[at:at + 8])
        body = data[at + 8:at + 8 + length]
        if name == b"IHDR":
            width, height, depth, kind, _, _, interlace = struct.unpack(">IIBBBBB", body)
            if (depth, kind, interlace) != (8, 2, 0):
                raise ValueError(f"{path}: not a plain 8-bit RGB image")
        elif name == b"IDAT":
            packed += body
        at += length + 12
    raw, stride = zlib.decompress(packed), width * 3
    out, above = bytearray(), bytearray(stride)
    for y in range(height):
        method, row = raw[y * (stride + 1)], bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        for i in range(stride):
            left, up = (row[i - 3] if i >= 3 else 0), above[i]
            corner = above[i - 3] if i >= 3 else 0
            if method == 4:
                guess = left + up - corner
                add = min((left, up, corner), key=lambda v: abs(guess - v))
            else:
                add = (0, left, up, (left + up) // 2)[method]
            row[i] = (row[i] + add) & 255
        out += row
        above = row
    return width, height, bytes(out)

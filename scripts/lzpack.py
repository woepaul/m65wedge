#!/usr/bin/env python3
"""lzpack.py IN OUT: packs a file for a small unpacker (unpack in apps/m65wedge/install.c).

The packed file: a byte t, then for t = 0 nothing more (the end); 1 to 127: t bytes as they are; 128 to 255: a copy of t - 124 bytes
from an earlier place, the distance (1 to 65535) in the two bytes behind t, low byte first."""
import sys
from collections import defaultdict

SHORTEST, LONGEST = 4, 131


def pack(data):
    places, i, out, plain = defaultdict(list), 0, bytearray(), bytearray()

    def flush():
        for at in range(0, len(plain), 127):
            out.append(len(plain[at:at + 127]))
            out.extend(plain[at:at + 127])
        plain.clear()

    def longest(i):
        best = (0, 0)
        for p in reversed(places[data[i:i + SHORTEST]][-256:]):
            n = SHORTEST
            while n < LONGEST and i + n < len(data) and data[p + n] == data[i + n]:
                n += 1
            if n > best[0] and i - p < 65536:
                best = (n, i - p)
        return best if i + SHORTEST <= len(data) else (0, 0)

    def remember(i):
        places[data[i:i + SHORTEST]].append(i)

    while i < len(data):
        n, distance = longest(i)
        remember(i)
        if n and longest(i + 1)[0] <= n:
            flush()
            out += bytes([n + 124, distance & 255, distance >> 8])
            for k in range(1, n):
                remember(i + k)
            i += n
        else:
            plain.append(data[i])
            i += 1
    flush()
    return bytes(out + b"\0")


def unpack(packed):
    out, i = bytearray(), 0
    while packed[i]:
        t = packed[i]
        if t < 128:
            out += packed[i + 1:i + 1 + t]
            i += t + 1
        else:
            for _ in range(t - 124):
                out.append(out[-(packed[i + 1] | packed[i + 2] << 8)])
            i += 3
    return bytes(out)


data = open(sys.argv[1], "rb").read()
packed = pack(data)
assert unpack(packed) == data
open(sys.argv[2], "wb").write(packed)
print(f"{sys.argv[2]}: {len(data)} -> {len(packed)} bytes")

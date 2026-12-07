#!/usr/bin/env python3
"""Verify static DMA dispatch anchors in ASUS DGX 8.1.8.1823 (read-only)."""
import argparse
import hashlib
import pathlib
import struct
import uuid

EXPECTED = '29f539a3ce770d9b719fcdf055fccd46353fc2a3752dcae95f3c171cb40d1a44'


def verify(path):
    data = path.read_bytes()
    if hashlib.sha256(data).hexdigest() != EXPECTED:
        raise ValueError('Unsupported image SHA256')
    pe = struct.unpack_from('<I', data, 0x3c)[0]
    opt = pe + 24
    base = struct.unpack_from('<Q', data, opt + 24)[0]
    sh = opt + struct.unpack_from('<H', data, pe + 20)[0]
    sections = []
    for i in range(struct.unpack_from('<H', data, pe + 6)[0]):
        _, va, size, offset = struct.unpack_from('<IIII', data, sh + 40*i + 8)
        sections.append((base + va, size, offset))

    def read(va, size):
        for start, n, offset in sections:
            if start <= va and va + size <= start + n:
                return data[offset + va - start:offset + va - start + size]
        raise ValueError(f'Unmapped VA {va:#x}')

    checks = 0

    def check(label, va, expected):
        nonlocal checks
        actual = read(va, len(expected))
        if actual != expected:
            raise ValueError(f'{label} at {va:#x}: {actual.hex()} != {expected.hex()}')
        checks += 1
        print(f'PASS {label}: {va:#x}')

    check('IDmaChannel IID', 0x1f6d28, uuid.UUID('22c6ac61-851b-11d0-9a7f-00aa0038acfe').bytes_le)
    for va, target in [(0x211358, 0x32b1fc), (0x211928, 0x36da4), (0x211a38, 0x37200)]:
        check('vtable target', va, struct.pack('<Q', target))
    for label, va, code in [
        ('hardware pointer', 0x3287a5, '488b4b48'),
        ('exclusive QI', 0x3287d8, 'ff10'),
        ('copy call 1', 0x33932, '41ff5268'),
        ('copy call 2', 0x3396d, '41ff5268'),
        ('normal wrapper slot 2', 0x32b252, '488ba990000000'),
        ('normal wrapper slot 0', 0x32b274, '488ba980000000'),
        ('wrapper underlying engine', 0x32b636, '4c897e48'),
        ('wrapper array assignment', 0x32b693, '48898cc780000000'),
        ('physical engine array', 0x32b533, '48894cc768'),
        ('wrapper engine pointer', 0x36e01, '488b4740'),
        ('wrapper CopyTo delegation', 0x36e26, 'ff5368'),
        ('24-bit discriminator', 0x3720f, '6683b9a600000018'),
        ('non-24-bit branch', 0x3722c, '7521'),
        ('non-24-bit raw copy', 0x3724f, 'e8cc120000'),
        ('raw copy byte load/store', 0x3853c, '8a040a49ffc88801'),
        ('raw copy word load/store', 0x3854d, '668b040a4983e802668901'),
        ('raw copy dword load/store', 0x38561, '8b040a4983e8048901'),
        ('raw copy qword load/store', 0x38580, '488b040a488901'),
    ]:
        check(label, va, bytes.fromhex(code))
    print(f'{checks} static anchors verified; no runtime path or voltage measurement.')


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('kernel', type=pathlib.Path)
    verify(p.parse_args().kernel)

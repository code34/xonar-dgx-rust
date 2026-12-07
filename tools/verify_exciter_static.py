#!/usr/bin/env python3
"""Verify selected static findings against the known ASUS DGX 8.1.8.1823 image.

Only reads the supplied binary. Requires GNU objdump. Does not execute it.
"""
import argparse
import hashlib
import pathlib
import re
import struct
import subprocess

EXPECTED = "29f539a3ce770d9b719fcdf055fccd46353fc2a3752dcae95f3c171cb40d1a44"


def inspect(path):
    data = path.read_bytes()
    if hashlib.sha256(data).hexdigest() != EXPECTED:
        raise ValueError("Unsupported kernel binary: SHA-256 mismatch")
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    count = struct.unpack_from("<H", data, pe + 6)[0]
    optsize = struct.unpack_from("<H", data, pe + 20)[0]
    opt = pe + 24
    base = struct.unpack_from("<Q", data, opt + 24)[0]
    sections = []
    for i in range(count):
        start = opt + optsize + 40 * i
        _, va, size, offset = struct.unpack_from("<IIII", data, start + 8)
        sections.append((base + va, size, offset))

    def qword(va):
        for start, size, offset in sections:
            if start <= va and va + 8 <= start + size:
                return struct.unpack_from("<Q", data, offset + va - start)[0]
        raise ValueError(f"Unmapped VA {va:#x}")

    def disassemble(start, end):
        out = subprocess.check_output([
            "objdump", "-d", "-Mintel", f"--start-address={start:#x}",
            f"--stop-address={end:#x}", str(path.resolve())
        ], text=True)
        return out

    def check(label, start, end, expressions):
        output = disassemble(start, end)
        for expression in expressions:
            if not re.search(expression, output, re.I):
                raise ValueError(f"{label}: missing {expression}")
        print(f"PASS {label}: {start:#x}..{end:#x}")

    for slot, expected in [(0x28, 0x330F88), (0x30, 0x331084),
                           (0x48, 0x330ECC), (0x60, 0x3310E8)]:
        if qword(0x211CD0 + slot) != expected:
            raise ValueError(f"Unexpected codec vtable slot {slot:#x}")
    print("PASS CS4245 vtable")
    check("codec initialization", 0x330ECC, 0x330F44,
          [r"mov\s+edx,0x9e0200", r"mov\s+edx,0x9e0601",
           r"mov\s+edx,0x9e0ce0", r"call\s+0x3310b0"])
    check("DGX initialization selects AUXOUT", 0x32A87F, 0x32A8A5,
          [r"call\s+QWORD PTR \[rax\+0x48\]", r"mov\s+edx,0x9e0621"])
    check("DAC attenuation", 0x3310E8, 0x33113C,
          [r"or\s+edx,0x9e0a00", r"or\s+ebx,0x9e0b00", r"call\s+0x3310b0"])
    check("exclusive PCM conversion", 0x33594, 0x3369F,
          [r"cmp\s+r10w,r9w", r"je\s+0x3369c", r"cmp\s+r10w,0x18",
           r"cmp\s+r9w,0x20", r"mov\s+BYTE PTR \[r9\+0x1\],0x0",
           r"3369c:\s+33 c0\s+xor\s+eax,eax"])
    check("exclusive copy and conversion call", 0x336A8, 0x337A1,
          [r"call\s+0x38520", r"call\s+0x33594"])
    check("exclusive timer callback", 0x339A8, 0x339C0,
          [r"call\s+0x33850"])
    check("SPI idle guard", 0x33DC4, 0x33E22,
          [r"call\s+0x34360", r"mov\s+dl,0x99", r"mov\s+dl,0x98"])
    check("10 us interval", 0x3310B0, 0x3310E1,
          [r"0x1ea2e8", r"0x1ea000", r"cmp\s+rax,0x64"])
    print("Static anchors verified; no runtime hardware or voltage measurement.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kernel", type=pathlib.Path)
    inspect(parser.parse_args().kernel)

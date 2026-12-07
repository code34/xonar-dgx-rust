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

    # Verified property dispatch, independent master/trim consumer.
    for va, expected in [(0x20df80,0x2f71ec),(0x2113e8,0x32d944),
                         (0x2113f8,0x35848),(0x2117b0,0x32dcf8),
                         (0x211cf0,0x331a44),(0x211ce8,0x3316c0),
                         (0x211d30,0x3310e8),(0x2553a0,0x1f7ae8),
                         (0x20f2b0,0x312bb8)]:
        if qword(va) != expected:
            raise ValueError(f"Unexpected dispatch entry {va:#x}")
    def read(va,n):
        for start,size,offset in sections:
            if start <= va and va+n <= start+size:
                return data[offset+va-start:offset+va-start+n]
        raise ValueError(f"Unmapped VA {va:#x}")
    if struct.unpack("<QIIQ",read(0x255238,24)) != (0x1f7cb8,0x76,3,0x300918):
        raise ValueError("Unexpected impedance property entry")
    if read(0x1f7cb8,16) != bytes.fromhex("1f01d05176cc8b4a9098d637d44b60cd"):
        raise ValueError("Unexpected property GUID")
    if read(0x1f7ae8,20).decode("utf-16le").rstrip("\0") != "MasterVol":
        raise ValueError("Unexpected MasterVol entry")
    print("PASS dispatch tables and MasterVol name")
    check("KS impedance SET/GET",0x300918,0x3009b7,[r"cmp\s+DWORD PTR \[rax\+0x8\],0x76",r"mov\s+edx,0x22",r"mov\s+edx,0x21",r"call\s+QWORD PTR \[rax\+0x58\]"])
    check("hardware selector",0x35c70,0x35c7f,[r"cmp\s+edx,0x22",r"je\s+0x35f3b"])
    check("DGX attenuation and state",0x35f3b,0x3605e,[r"\[rcx\+0x7fc\]",r"\[rcx\+0x800\]",r"cmp\s+DWORD PTR \[rsi\+0x6cc\],ebp",r"lea\s+edx,\[rcx-0xe\]",r"mov\s+edx,0xffffffe0",r"call\s+QWORD PTR \[rax\+0x60\]"])
    check("MasterVol registration",0x2f9ee5,0x2f9f36,[r"mov\s+esi,0x14",r"call\s+QWORD PTR \[rax\+0x48\]",r"call\s+0x30a5a0"])
    check("hardware callback selection",0x32d944,0x32d9db,[r"\[rcx\+0xe8\]",r"\[rcx\+0xf0\]",r"call\s+QWORD PTR \[rax\+0x28\]"])
    check("callback vtable creation",0x329b0d,0x329b4a,[r"# 0x211790",r"mov\s+QWORD PTR \[rdi\+0xf8\],rbx"])
    check("DGX codec callback attachment",0x32a7df,0x32a83b,[r"mov\s+QWORD PTR \[rdi\+0xa0\],rax",r"mov\s+edx,0x14",r"call\s+0x32ee78",r"mov\s+rdx,QWORD PTR \[rdi\+0xa0\]",r"mov\s+QWORD PTR \[rax\+0x10\],rdx"])
    check("generic volume dispatch",0x32dcf8,0x32dddd,[r"cmp\s+ebx,0x14",r"je\s+0x32def4"])
    check("generic volume virtual calls",0x32def4,0x32df8d,[r"call\s+QWORD PTR \[rax\+0x20\]",r"call\s+QWORD PTR \[r10\+0x18\]"])
    if read(0x3316c0,3)!=bytes.fromhex("c20000") or read(0x331a44,3)!=bytes.fromhex("32c0c3"):
        raise ValueError("CS4245 generic setters changed")
    print("PASS CS4245 generic setters are no-op")
    check("MasterVol second consumer subscription",0x3129a2,0x3129cc,[r"lea\s+edx,\[r9\+0x15\]",r"lea\s+edx,\[r9\+0x14\]",r"call\s+QWORD PTR \[r11\+0x20\]"])
    check("second volume consumer",0x312bb8,0x312c17,[r"sub\s+r9d,0x14",r"\[rcx\+0x44\]",r"\[rcx\+0x48\]",r"call\s+0x312e48"])
    check("channel trims",0x312e48,0x313017,[r"mov\s+r8d,0xc0000",r"cmovg\s+esi,eax",r"cmovg\s+ebx,eax",r"lea\s+r14d,\[rax\+rsi\*1\]",r"call\s+QWORD PTR \[rax\+0x50\]"])
    for addr,name in [(0x20f1d0,"WaveOutVolL"),(0x20f1e8,"WaveOutVolR"),(0x20f200,"RearVolL"),(0x20f218,"RearVolR"),(0x20f230,"SideVolL"),(0x20f248,"SideVolR"),(0x20f260,"CentreVol"),(0x20f278,"LfeVol")]:
        if read(addr,len(name)*2).decode("utf-16le") != name:
            raise ValueError(f"Unexpected trim name {addr:#x}")
    print("PASS channel trim names")

    print("Static anchors verified; no runtime hardware or voltage measurement.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kernel", type=pathlib.Path)
    inspect(parser.parse_args().kernel)

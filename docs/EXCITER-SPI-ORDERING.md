# Exciter SPI sequencing correction (unvalidated on hardware)

Base: 0.1.18 commit ac70422dd893797145b8249babc2c34ed042afb3. This is an isolated source correction, not an Exciter release.

Reverse-engineering evidence from ASUS cmudaxp64.sys SHA256 29f539a3ce770d9b719fcdf055fccd46353fc2a3752dcae95f3c171cb40d1a44 (8.1.8.1823), image addresses:
- 0x33dc4 three-byte SPI writer calls 0x34360 before writing payload at 0x99 and trigger at 0x98. The latter polls busy bit 0 (bounded to 1024 iterations).
- 0x3310e8 DG/DGX codec gain implementation clamps attenuation in half-dB steps, writes 0x9e0aXX and 0x9e0bXX; calls 0x3310b0 after each.
- 0x3310b0 uses PcGetTimeInterval (IAT 0x1ea2e8) with comparison 0x64 (100 ticks of 100 ns = 10 us), and KeStallExecutionProcessor(1) (IAT 0x1ea000). Microsoft reference: https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/portcls/nf-portcls-pcgettimeinterval
- The Rust driver previously wrote payload without checking bus idle first and waited for completion only. It now checks idle before payload and preserves the existing completion check, then adds a conservative 10 us interval AFTER completion for codec register writes.
- Byte writes retained instead of copying vendor dword OUT at 0x99 (would also cover 0x9c, outside documented SPI_DATA1..3). No GPIO, gain, routing, clock, DSP or PCM changes.
- Mock tests exercise initial busy, completion timeout, retry protection, and write spacing. A complete driver build and hardware verification are distinct from these tests.
- This is a confirmed ordering discrepancy, NOT proof of the cause of the absolute output amplitude mismatch. No end-user installation requested. Do not merge or publish as a resolved Exciter fix.

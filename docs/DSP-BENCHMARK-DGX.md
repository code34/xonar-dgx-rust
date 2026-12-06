# Physical host DSP benchmark

User-reported measurements, Intel Core i5-4690K, 48 kHz, 96 frames/block,
128-tap synthetic FIR, release build, audition workflow 47628131693.

| Channels | Mean us | Observed maximum us | Real-time factor |
|---|---:|---:|---:|
| 6 | 66.369 | 94.800 | 30.13 |
| 8 | 88.622 | 280.800 | 22.57 |

The 2 ms block budget is not an end-to-end latency measurement.
These are convolution-only measurements, not hard real-time guarantees.
512 taps require a separate measurement under realistic load.
No acoustic quality conclusion follows from this benchmark.

## Full-chain native interleaved benchmark (user report)

Windows audition run 47629167249, 48 kHz, 96 frames, synthetic FIR, active
ten-band EQ and output headroom. 5000 timed blocks per configuration.

| Channels | Taps | Mean us | P99 us | Maximum us | Real-time factor | Amplitude overloads |
|---:|---:|---:|---:|---:|---:|---:|
| 6 | 128 | 72.541 | 74.100 | 259.500 | 27.57 | 0 |
| 6 | 256 | 145.839 | 288.500 | 4359.700 | 13.71 | 0 |
| 6 | 512 | 267.628 | 280.400 | 809.700 | 7.47 | 0 |
| 8 | 128 | 94.527 | 103.700 | 198.700 | 21.16 | 0 |
| 8 | 256 | 180.898 | 191.600 | 450.700 | 11.06 | 0 |
| 8 | 512 | 354.210 | 369.200 | 616.300 | 5.65 | 0 |

The 6-channel 256-tap maximum exceeds the 2000 us block budget.
Cause unknown; scheduling interference is a hypothesis, not a finding.
Repeat under game load and measure actual callback deadline misses, DPC
latency and audio discontinuities. Zero amplitude overloads does not imply
zero missed deadlines. Use measured 256-tap HRIRs without unnecessary
padding or truncation. No SIMD requirement established by these results.

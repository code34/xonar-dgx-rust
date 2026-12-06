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

# Audio performance and DSP architecture

## Objective

Preserve the Xonar DGX headphone experience while reducing end-to-end playback latency and avoiding glitches when equalization, spatial processing, and headphone amplification are enabled.

The target is Windows 10 22H2 x64 and the exact ASUS subsystem 1043:8521 (PCI 13F6:8788).

## Important distinction: channel topology

The DGX is a physical 5.1 analog card with a separate stereo headphone output. "Dolby Headphone 7.1" describes virtual surround processing for the stereo headphone endpoint; it does not mean that the DGX has eight physical analog output channels.

The headphone impedance/gain setting (including a 64-ohm use case) is an analog output-level configuration. It is not itself a DSP algorithm and should not add a software buffering stage.

The proprietary Dolby Headphone implementation must not be copied or represented as reproduced without a lawful implementation or license. An independent headphone spatializer can be designed and evaluated, but it must be described as a distinct implementation.

## Verified current state (2026-12-06)

- WaveRT render/capture source and cyclic DMA notification path exist; physical headphone stereo playback and Windows volume were reported working in lab tests.
- Native baseline supports stereo and 5.1 PCM; the separate virtual headphone package exposes a logical 7.1 48 kHz endpoint. Only front L/R were audible in the physical 7.1 test.
- The Rust DSP crate has binaural, EQ, pipeline and prepared modules, fixed headroom and clipping/invalid-sample guards. The native APO calls the Rust engine once per block with preallocated state.
- Standalone installed-DLL tests confirmed nonzero stereo output for all eight independent input channels. Actual APO execution inside audiodg.exe has not been established.
- Synthetic full-chain DSP benchmarks were reported on the Core i5-4690K; see [DSP-BENCHMARK-DGX.md](DSP-BENCHMARK-DGX.md). These do not measure end-to-end latency or prove real-time deadlines under game load.
- No objective physical loopback latency or validated integrated gain/EQ comparison with ASUS exists yet.

## Language and hot-path policy

Rust should own the DSP algorithms and processing state. C++ should remain only where it is needed to implement or bridge Windows WDK/PortCls interfaces.

The C++/Rust boundary must not be crossed per sample. Configuration and control changes may cross the boundary; a processing block should execute within one implementation/runtime domain. C++ interface glue does not inherently add audio latency when it is not called in the sample-processing loop.

No performance claim should be based on language choice alone. Both C++ and Rust compile to native machine code; buffer scheduling, memory traffic, synchronization, and deadline misses dominate this design.

## Latency architecture requirements

1. Keep the hardware DMA ring cyclic and preallocated; no heap allocation, blocking locks, logging, or pageable code in the real-time processing path.
2. Avoid unnecessary format conversions. Keep the device-facing format native to the endpoint and use a deliberate internal DSP format only where required.
3. Use bounded, predictable processing blocks. Measure the actual period size and notification cadence rather than assuming that a small buffer is supported by this controller/driver combination.
4. Do not run expensive DSP in the ISR. The ISR should acknowledge/mask the relevant source and defer work.
5. Do not put an unbounded or blocking DSP workload in the DPC. Any design that processes audio blocks outside the DPC must prove that the block is ready before the DMA engine consumes it.
6. Avoid an additional staging ring unless measurements show it is necessary. A staging ring can make DSP ownership safer but can add at least one block of latency.
7. Precompute filter coefficients when controls change; process samples using fixed coefficients and persistent filter state.
8. Keep channel routing explicit. Headphone stereo virtualization and six-channel speaker rendering are distinct processing paths.
9. Treat analog headphone gain/impedance configuration as hardware control, separate from software DSP gain. Prevent clipping with explicit headroom and output limiting where required.
10. Keep the unprocessed PCM path available as a baseline and recovery mode.

## DSP implementation sequence

- Establish a bit-transparent, no-DSP baseline first.
- Add a low-cost parametric equalizer using stable second-order sections (biquads), with persistent per-channel state.
- Add software gain/headroom management and a limiter only if the requirements and measurements justify it.
- Define the six-channel speaker routing path separately from the stereo headphone path.
- Evaluate an independently designed headphone spatializer only after the equalizer and latency baseline are measured.
- Do not claim Dolby Headphone equivalence without a lawful implementation and objective/subjective validation.

## Measurement plan

Record the same measurements for the ASUS 8.1.8.1823 driver and each Rust-driver build:

- configured sample rate, bit depth, channel count, and actual WaveRT period/buffer size;
- end-to-end round-trip latency using a physical loopback measurement, where available;
- playback-only output latency using a repeatable electrical/measurement loopback;
- CPU usage and worst observed processing time per audio period;
- underruns, glitches, dropouts, and DPC/ISR execution-time distributions;
- results with DSP disabled, EQ enabled, and spatial processing enabled;
- results at 44.1, 48, and 96 kHz, and for headphone stereo versus speaker 5.1.

At 48 kHz, 48 frames equal 1 ms and 96 frames equal 2 ms. These are unit conversions, not claims that the current driver can safely operate at those periods.

## Acceptance gates

- First prove stable native-PCM playback and capture without DSP.
- Establish a measured latency and glitch baseline against ASUS 8.1.8.1823.
- Add each DSP stage independently and quantify its processing time and latency impact.
- Reject any DSP architecture that misses its period deadline or requires a larger period without a justified trade-off.
- Validate on the physical DGX before making claims about latency, sound quality, or stability.

## Current conclusion

The immediate blocker is APO activation in the Windows audio engine, not the standalone DSP arithmetic. Keep the native PCM and rollback paths intact. Version 0.1.7 instruments activation and layout-preserving format negotiation, with block counters emitted only outside the realtime callback. Establish per-channel physical binaural playback before optimizing FIR throughput further. A separate optimization PR is not part of this integration change. Measure latency and CPU/glitches against ASUS under equivalent game load before claiming an improvement.

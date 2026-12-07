# Audio performance and DSP architecture

## Objective

Preserve the Xonar DGX headphone experience while reducing end-to-end playback latency and avoiding glitches when equalization, spatial processing, and headphone amplification are enabled.

The target is Windows 10 22H2 x64 and the exact ASUS subsystem 1043:8521 (PCI 13F6:8788).

## Important distinction: channel topology

The DGX is a physical 5.1 analog card with a separate stereo headphone output. "Dolby Headphone 7.1" describes virtual surround processing for the stereo headphone endpoint; it does not mean that the DGX has eight physical analog output channels.

The headphone impedance/gain setting (including a 64-ohm use case) is an analog output-level configuration. It is not itself a DSP algorithm and should not add a software buffering stage.

The proprietary Dolby Headphone implementation must not be copied or represented as reproduced without a lawful implementation or license. An independent headphone spatializer can be designed and evaluated, but it must be described as a distinct implementation.

## Verified current state (2026-12-07)

0.1.14 ran on a physical DGX: stereo and virtual 7.1, live DSP acknowledgment and manual EQ were reported working. 0.1.15 failed kernel start (Kernel-PnP 411, `0x15 / 0xC00000BB`, STATUS_NOT_SUPPORTED); the installer restored ASUS but left older APO packages. 0.1.16 restores the 0.1.14 kernel source, retains EQ/limiter/Direct downmix fixes and adds verified cross-version cleanup. Physical startup and full cleanup of 0.1.16 remain unvalidated.

- Operator reported clean sound at 0 dB gain, distortion at +5 to +10 dB, and weaker Exciter than ASUS. Not calibrated THD or voltage measurements.
- Retained DSP changes: linked sample-peak ceiling 0.95 (previously 0.5), 30 ms peak hold, 200 ms release, no extra lookahead/buffering. Ten EQ presets update actual controls; Direct multichannel uses a bounded stereo matrix instead of binaural filters. Physical retest pending.
- Live controls use an off-realtime watcher, atomic settings publication and 480-frame transitions at 48 kHz. Acknowledgment covers a processed stream, not every graph.
- Synthetic DSP benchmarks do not measure end-to-end latency. No verified physical latency or sound-quality advantage over ASUS.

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

Verify 0.1.16 startup and complete recovery first, then DSP at low volume. Investigate analog output separately: CS4245 DAC attenuation is not proof of separate amplifier gain. Full-scale digital gain cannot increase maximum output without clipping or compression. Compare measured voltage, distortion, latency, CPU and glitches against ASUS 8.1.8.1823. See [GAIN-AUDIT-0.1.15.md](GAIN-AUDIT-0.1.15.md).

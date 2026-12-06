# ASUS 8.1.8.1823 static audit

Source: user-supplied DGX_8_1_8_1823_Windows10.zip; SHA256 `7fe05a2cb526c91e48d9a0791f6f9305100e604659a6822fcd34b93fe2ac3f27`. ZIP CRC test passed. Authenticity/catalog signatures not verified. No binaries executed or redistributed.

## Observations
- XonarDGX.INF: DriverVer=06/02/2015,8.1.8.1823; PCI VEN_13F6 DEV_8788 SUBSYS_85211043. AMD64 copies cmudaxp64.sys as cmudaxp.sys; demand-start kernel service cmudaxp. Rear, Front, Converter and WaveIn wave/topology interfaces plus UART.
- Kernel PE imports ntoskrnl, HAL and PortCls; PcNewPort, PcNewMiniport, PcNewServiceGroup, PcNewInterruptSync, timer/DPC and spinlock APIs. This does not establish which miniport model or buffering strategy is active.
- Kernel strings include DolbyHeadphone, DolbyVirtualSpeaker, DolbyBoost3dB, Latency, HeadphoneLRXchg. CmDevice.dll imports DeviceIoControl and contains CmDolbyHeadphone, CmEqualizer, CmKernLibHeadphone and PrologicIIx control strings. Evidence of kernel/control coupling, not proof of DSP execution location.
- HsSrv.dll and HsSrv64.dll import DirectSound and DeviceIoControl, contain IKsPropertySet and WASAPI GetBufferSize/GetStreamLatency diagnostic strings. ASIO DLLs cmasiop.dll/cmasiopx.dll contain LatencySel. VMixP8.dll is 32-bit; role unverified.
- No explicit APO/FX registration identified in XonarDGX.INF; installer may register additional components. Profiles include 2/4/6/8-channel and headphone variants. Logical 8-channel input is distinct from physical 5.1 output.

## Design implications
Keep WaveRT hardware path independent of optional DSP. Support logical 8-channel input for independent headphone virtualization; stereo hardware output. Prefer user-mode real-time DSP, preallocated state, no extra buffering period where possible. Do not copy Dolby code or claim compatibility with its algorithm. Confirm codec gain mapping separately; do not implement Exciter as arbitrary digital gain.

## Baseline protocol
On unchanged ASUS driver, record endpoint formats, shared/exclusive mode, actual engine period and buffer size, reported stream latency, and measured analog loopback latency. Compare stereo bypass, EQ only, Dolby only, Dolby+EQ, and each headphone gain setting at fixed sample rate and volume with safe line-level attenuation. Repeat under idle and gaming load; report median/p95/p99 and dropouts. Reported WASAPI latency is not physical end-to-end latency. No physical measurement yet.

## Open items
Trace private KS property identifiers and control paths, inspect installer registrations and runtime loaded modules, establish DSP execution location and actual buffer periods, verify codec gain and measure hardware. Issue #2 remains open. No driver installation, signature, or physical validation performed.

# Roadmap

## Phase 0 — baseline
- [x] Create repository and Rust workspace scaffold.
- [x] Record Windows-reported PCI identity and ASUS driver version.
- [ ] Obtain and inspect the ASUS INF/package.
- [ ] Attach primary sources for exact DGX board components.

## Phase 1 — hardware research
- [ ] Inspect Linux Oxygen driver source for the exact PCI/subsystem match.
- [ ] Compare DG and DGX paths; do not assume related boards are identical.
- [ ] Verify controller model/revision, codec models, clocking, GPIO and routing.
- [ ] Document PCI BARs, DMA constraints, interrupts and power behavior.
- [ ] Record source and confidence for every hardware claim.

## Phase 2 — Windows kernel feasibility
- [ ] Select a Windows 10 22H2-compatible audio driver model.
- [ ] Prototype the smallest Rust kernel integration against documented WDK interfaces.
- [ ] Verify PnP, resource mapping, interrupt and DMA requirements.
- [ ] Determine whether a narrow C ABI/WDK shim is necessary; isolate it if so.
- [ ] Define test-signing, recovery and hardware test procedures.

## Phase 3 — audio engine
- [ ] Implement format conversion and channel mapping.
- [ ] Design bounded, real-time-safe audio processing.
- [ ] Add EQ, gain, bass management and routing.
- [ ] Add repeatable latency, CPU and glitch benchmarks.
- [ ] Evaluate an independent surround/spatializer.

## Phase 4 — hardware streaming
- [ ] Implement initialization only after register behavior is verified.
- [ ] Implement DMA buffers and position reporting.
- [ ] Implement interrupt/DPC completion handling.
- [ ] Validate playback, capture, rates and analog outputs.
- [ ] Add S/PDIF and advanced controls where confirmed.

## Phase 5 — UI and release
- [ ] Build Rust control panel.
- [ ] Package driver, INF, catalog and installer.
- [ ] Validate Windows 10 22H2 install and signing.
- [ ] Run long playback/capture and recovery tests.
- [ ] Compare objectively with ASUS 8.1.8.1823.

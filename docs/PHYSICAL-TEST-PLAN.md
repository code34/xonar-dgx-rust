# Xonar DGX physical validation plan

This plan is a gate for any installation on the user's Windows 10 22H2 system. A successful build, INF check or static analysis is not a substitute for these tests.

## Preconditions

- Use a spare/test Windows installation or a restorable system image; do not begin on the user's primary Windows installation.
- Keep the ASUS package and a verified recovery route available locally.
- Record the PCI hardware ID, resource list, Windows build, ASUS driver version and firmware/BIOS settings.
- Install only an explicitly unsigned test package using an approved test-signing environment. Do not disable Secure Boot or signature enforcement on the primary system.
- Capture kernel dumps and enable Driver Verifier only for a controlled test system with a recovery path.

## Test matrix

| ID | Test | Expected result | Evidence to record |
|---|---|---|---|
| P01 | Device start / stop, 20 cycles | No hang, leak, bug check or stale interrupt | Event log, dump, start/stop duration |
| P02 | Stereo playback, 44.1 kHz, 16-bit | Clean left/right output | Channel sample recording, underruns |
| P03 | Stereo playback, 48 kHz, 16-bit | Clean left/right output | Channel sample recording, underruns |
| P04 | Stereo playback, 96 kHz, 24 valid bits in 32-bit slots | Correct rate and bit alignment | Captured digital/analog output |
| P05 | Six-channel playback, 44.1/48/96 kHz | FL/FR/FC/LFE/BL/BR each reaches only its intended output | Six distinct channel-identification signals |
| P06 | Stereo capture, 44.1/48/96 kHz | Correct ADC input, channel order and sample alignment | Captured WAV plus input stimulus |
| P07 | Simultaneous stereo playback and capture | Both engines run without cross-interference | Two recordings, interrupt/DMA traces |
| P08 | Pause/resume and STOP/RUN, 100 cycles | No stale DMA, lost notification or stuck interrupt | State trace, notification counts |
| P09 | Allocate/free buffers repeatedly, 1,000 cycles | No leak, stale MDL, DMA-after-free or register corruption | Pool/Verifier logs |
| P10 | Sustained playback and capture, 60 minutes | No glitches, drift, lockup or bug check | ETW/audio glitch counters, recordings |
| P11 | System sleep/resume and device idle-power transitions | No register I/O outside D0; speaker-amplifier GPIO disabled before Dx and re-enabled only after the 2.5 s anti-pop delay; Oxygen/CS4245 and active stream configuration restore before PortCls resumes; no pops, lost DMA or bug check | D0/D3 transition trace, GPIO/stream trace, audio before/after |
| P12 | Surprise removal / PnP stop and restart | No access to unmapped I/O resources; clean teardown/restart | PnP and kernel event logs |
| P13 | Recovery utility rollback to ASUS package | ASUS driver returns and device starts normally | Driver store inventory, device status, audio test |

## Required diagnostics

- Kernel memory dump and bug-check code for every crash.
- Driver Verifier results for Special Pool, Pool Tracking, I/O Verification, DMA Verification and Deadlock Detection, enabled incrementally on a disposable test system.
- ETW traces for PortCls, Kernel Streaming, PnP and power transitions.
- Record actual sample format, valid bits, channel mask, period size, DMA position and notification cadence.
- Preserve the exact unsigned package hash and commit SHA used for each test run.

## Pass criteria

A test passes only when the expected audio result and stability result are both demonstrated. "Device started" or "no crash during a short playback" is not sufficient. Any unexplained bug check, DMA corruption, wrong channel routing, lost capture, or failed rollback blocks further deployment.

## Current status

No physical DGX tests have been run. The adapter power interface and software D0/Dx restoration path are implemented but unverified; P11 remains a mandatory hardware test, including CS4361/output mute behavior. The current driver must remain uninstalled on the primary machine.

# Xonar DGX physical validation plan

This plan is a gate for any installation on the user's Windows 10 22H2 system. A successful build, INF check or static analysis is not a substitute for these tests.

## Preconditions

- Use a spare/test Windows installation or a restorable system image; do not begin on the user's primary Windows installation.
- Keep the ASUS package and a verified recovery route available locally.
- Record the PCI hardware ID, resource list, Windows build, ASUS driver version and firmware/BIOS settings.
- Install only the explicitly test-signed laboratory package using an approved test-signing environment. Do not disable Secure Boot or signature enforcement on the primary system.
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

### 2026-12-10 — 0.1.29 Front Panel functional (operator report)

- Corrected laboratory artifact [16377053382](https://github.com/code34/xonar-dgx-rust/actions/runs/48495546742/artifacts/16377053382), run [48495546742](https://github.com/code34/xonar-dgx-rust/actions/runs/48495546742), build `22e61e4afd21d0814c787ab1659bb9c2785ddf46`, SHA-256 `9c710084e72f10d0da7233a906c904dfc33ad38cdcf78f1ac2091963ae3538cf`.
- The operator confirms the driver is functional through the front-panel headphone output on the physical Xonar DGX in Windows Test Mode. Target: Windows 10 22H2 x64. This is a reported playback result, not a recording or a complete P01–P13 pass.
- Previous 0.1.29 feedback: improved gain; audible headphone-mode changes using the dedicated hardware-level button; no audible improvement when selecting 96 kHz. The corrected build separates headphone and microphone transactions. These reports do not measure analog voltage, prove actual negotiated rate, or establish OEM Exciter parity.
- CI: 155 Rust tests and APO, kernel build, catalog signature and historical INF validation passed. Modern WHQL validation failed with INF error 2661. Rear-panel routing, capture, S/PDIF, format matrix, repeated power transitions, long-duration stability and corrected-build rollback are still open. Follow [installation and recovery](INSTALLATION-WINDOWS.md).

### 2026-12-06 — first physical DGX trials

Operator reports from Windows 10 22H2 x64, PCI VEN_13F6 DEV_8788 SUBSYS_85211043:

- Before installation, a reboot after enabling test signing produced bug check 0xA. The experimental DGX driver had not been installed. The cause was not conclusively established.
- v0.1.1: parent oem66.inf, service xonar_dgx_probe running, PnP problem code 0; render and capture endpoints and DGX Binaural SFX software component present. The installer reported a false binding failure. No audible playback at the front-panel jack; speaker setup offered mono/stereo only.
- v0.1.1 rollback: parent and APO removed using corrected recovery utility, original oem22.inf / ASUS 8.1.8.1823 rebound. Initially silent; operator confirmed sound returned after reboot. P13 has one successful manual recovery observation, not a fully automated or offline recovery proof.
- v0.1.2: signed laboratory artifact 15984569436, run 47643164152, SHA256 b6cfc7d8d4329f3c315c52aaa73c9f950975fbcb9c8f6c46fcc8f1cf157806b7. Installation completed with "Experimental package is bound"; operator confirmed audible, clean sound from front-panel headphones and functional Windows volume control. Mono playback is not supported. Stereo sample rate, bit depth, both-channel fidelity, sustained playback, virtual 7.1 selection and DSP execution remain unverified.

- v0.1.3: Windows offered 7.1, but only front-left/right audible. SFX CLSID was present on Wave interface and absent from render endpoint FxProperties.
- v0.1.4: signed lab artifact 15987404701, run 47649779847, SHA256 884620e1a33165aae239903196917edf5186d2726fdad2c9b9c6d8251b4cbeb3. Stereo remains audible; SFX CLSID and Default/Media/Movie modes now present on endpoint 00ce399c-5735-41ce-964b-5cdb18fa1d14. Component-local COM registration and DriverStore DLL path present; Authenticode Valid. tasklist did not report DgxApo.dll; protected-process visibility limits prevent treating this as proof of absence.
- DgxLive diagnostic artifact 15991358442: after finishing speaker setup, GetMixFormat reported 8 channels, float32, 48 kHz, mask 0x63f. Shared 8-channel PCM accepted, exclusive 8-channel 16-bit accepted, 24-valid-in-32-bit exclusive rejected (0x88890008). Non-RAW MEDIA shared-mode test submitted all 768000 frames without error, only channels 1 and 2 audible. Therefore 7.1 transport negotiation works, but the complete binaural path fails. APO loading and format initialization remain unverified. Do not change working codec routing based on these results.

- Installed DLL diagnostic (artifact 15991989897, run 47660871428): operator tested the actual DriverStore binary at dgx_apo.inf_amd64_61f5695765920cd7/DgxApo.dll. LoadLibraryExW, DllGetClassObject, Initialize and LockForProcess succeeded in an ordinary process. All six format pairs (2/6/8 input x 2/8 output) passed; each of the eight multichannel input impulses produced nonzero stereo output. This excludes an ordinary loader failure and a completely broken DSP but not protected-process loading or graph-specific negotiation.
- Kernel image-load ETW trace across Audiosrv restart observed audiodg.exe unload/load (old PID 12580, new PID 13404), with no DgxApo.dll load observed. Endpoint SFX registration is present. No definitive activation HRESULT has yet been obtained.
- Signing boundary: component INF requests SignatureAttributes.PETrust. The CI lab signer only creates an ordinary Authenticode test signature and catalog; it cannot grant Microsoft's additional protected-environment signature. Microsoft documents PETrust as requiring applicable certification features and passing tests: https://learn.microsoft.com/windows-hardware/drivers/install/inf-signatureattributes-section . This is a credible blocker, not proof of the particular activation failure. Do not equate Authenticode Valid with PETrust. Do not disable protected audio on the daily-use system. Also investigate missing KS processing-mode enumeration and graph-specific format contracts before declaring signing the sole cause.

These observations are partial evidence, not full passes of P01/P03/P13. Do not mark the device stable or release-ready. The virtual headphone build is currently limited to 48 kHz; baseline physical speaker/capture tests remain separate. P11 and all stress tests remain outstanding. Modern WHQL validation remains blocked. Only use the signed laboratory build on an isolated, recoverable test OS.

### 2026-12-06 — subsequent test and recovery

- Operator again reported successful package binding and audible stereo, but the Windows speaker test still failed for virtual 7.1. A filtered Code Integrity query and a registry search for explicit disabled effects returned no matching entries. These negative results do not prove protected APO loading. The operator then requested uninstallation and exit from test mode; exact final package identity and a new post-rollback audio test are not independently recorded here.
- The 0.1.7 source adds an ETW provider for COM class factory, initialization, input/output negotiation and LockForProcess HRESULTs, plus a scoped capture script. No event emission in the audio processing callback; no security policy changes. New version not yet built/physically tested at time of this entry.
- Next gate: correlate per-channel WASAPI test with provider events and image-load ETW. If the DLL never loads, prioritize component discovery and PETrust; if it loads but negotiation fails, use logged HRESULT and format details. Preserve working hardware routing and exact ASUS rollback.

### 2026-12-07 — v0.1.7 COM activation investigation

- Lab installation reported successful binding; original ASUS catalog and INF verified and backed up. DgxLive listed the 8-channel 48 kHz endpoint. Non-RAW MEDIA shared playback submitted 768000 frames; only front left/right audible.
- Custom ETW trace initially contained no provider events; Code Integrity query returned no events for the interval. Standalone control trace recorded all six format combinations, 244 successful processing blocks and zero DSP errors. DriverStore SHA256 matched the new package and component-local CLSID pointed at the new DLL; endpoint FxProperties contained the SFX CLSID.
- Temporary global COM and AudioEngine registration copied from the device-relative keys on the lab system, followed by Audiosrv restart. Shared-mode format checks now return 0x80040110 (CLASS_E_NOAGGREGATION), while the custom ETW trace records DllGetClassObject S_OK but no successful CreateInstance. This strongly implicates the factory's unconditional rejection of a non-null outer unknown; it is not evidence that PETrust is solved for production or that the 7.1 path works.
- v0.1.8 implements COM aggregation with a separate nondelegating inner IUnknown and delegation of public interface identity and reference counts to the controlling unknown. It adds a regression test for aggregation, including invalid initial IID rejection and lifetime. CI and physical activation remain to be verified. No global registry entries are added by the package; remove the temporary diagnostic entries before replacing the package to avoid stale DLL references. Do not change protected audio or boot policy.

### 2026-12-07 — v0.1.8 physical activation
- First attempt rolled back to ASUS because no matching active software component was found. After removing the absent DGX software component and the two obsolete code34 INF packages, rebooting, and reinstalling, the parent and component bound successfully. This confirms the combined cleanup was effective, not which individual step was causal.
- Native device-local COM registration: 8-channel float32 48 kHz shared playback submitted 768000 frames; only front L/R heard; no DGX provider events during playback. Temporary global registration on the isolated lab machine produced eleven successful aggregated CreateInstance and Initialize events (eight normal and three discovery-only) and two successful 8->8 input-format checks, all in PID 18260. WASAPI Initialize returned 0x800706BE. No OutputFormat, LockForProcess or processing evidence; Application event query returned no matching crash events and audio services were running. Cause of RPC failure remains unknown; the filtered trace cannot prove or rule out a final crash.
- v0.1.9 adjusts optional media-type output pointer handling and traces format entry, effects discovery, registration properties, pre-lock channel-count queries and lock entry. No changes to protected audio, kernel driver or DSP. New regression checks cover exact-format queries without output pointer and registration properties. CI and physical testing pending.

### 2026-12-07 — v0.1.9 physical trace and v0.1.10 preparation
- Native component-local registration again submitted 768000 frames; only front L/R heard and no DGX ETW events observed. With temporary global registration, the trace showed successful input negotiation, registration properties, effects discovery and entry into LockForProcess with one input and one output. No lock return or processing event was captured; the operator reported no audible tones.
- v0.1.10 moves HRTF coefficient/history storage to the heap and decodes one channel at a time, avoiding the large temporary arrays previously used during preparation. Adds a 128 KiB stack regression and checkpoints inside LockForProcess. Stack exhaustion is a hypothesis, not a confirmed cause. CI and physical tests remain required. Do not retain temporary global registry keys between builds.

- Follow-up: physical Application log query for audiodg/DgxApo/0xc00000fd returned no events; the WASAPI initialization HRESULT was again 0x800706BE. The initial v0.1.10 constrained-stack regression itself failed on the Windows CI runner with STATUS_STACK_OVERFLOW (0xc00000fd; workflow 47723341922, job 146315845066). Subsequent commits replace channel-sized temporary arrays with flat heap storage and scalar decoding; the original 128 KiB regression is retained. A fresh CI pass is required before packaging; this reproduction establishes a stack risk but not the physical RPC failure's root cause.

### 2026-12-07 — v0.1.10 physical success and gain control
- With temporary global COM registration: 8->8 LockForProcess succeeded, capacity 528 frames, 1613 processed blocks, zero reported processing errors and successful unlock. User heard seven quiet tones in DgxLive, then confirmed all eight audible and perceptible spatialization in mmsys.cpl. Volume remains too low. Native local registration still yielded only the two front channels. Do not equate this with production validation.
- v0.1.11 adds an explicitly selected 0..24 dB digital gain, a stereo-linked sample peak guard when gain is enabled, and a Windows Forms panel via the signed lab installer. Default remains 0 dB. The setting is sampled at graph creation; not live. Real codec/amplifier modes remain unimplemented; ASUS documentation lists 0/9/16 dB DAC settings but a register-level mapping is not verified. CI and physical evaluation of gain, clipping and latency are required.

- Follow-up v0.1.11: added bounded DAC presets programmed during codec initialization and cached across D-state transitions (default unchanged), plus ten-band EQ in stereo and surround and ten editable genre presets in the control panel. Changes require new graph (DSP) or device restart (DAC). Actual gain ratios, clipping, acoustic fidelity and latency still require physical validation. All settings remain laboratory-only; native COM registration is unresolved.

### v0.1.12 — native-only APO identity
- Rotated the class GUID from the previous diagnostic/global identity per Microsoft HKCR-to-HKR migration guidance. Kept the Windows 10 SoftwareComponent class, original hardware ID, SFX property keys and PETrust requirements. The new installer verifies exact live PnP parent/child, local registry, DLL location/signature and absence of global registration; rolls back if verification fails. Native audiodg activation on physical Windows 10 22H2 remains the acceptance gate. No global fallback or security policy edits.

### 2026-12-07 — v0.1.14 physical observations

- Operator confirmed Windows 7.1, front-panel headphones, live manual EQ and clean sound at 0 dB. GUI displayed DAC A/B 00/00 and acknowledged a processed DSP stream after transition (not every graph).
- ASUS Exciter was louder subjectively; distortion was audible at +5 to +10 dB digital gain, and Windows exposed only 16-bit PCM. Preset selection did not move sliders or change sound; manual EQ worked. Direct and DSP sounded similar. These are operator reports, not calibrated electrical or THD measurements.

### 2026-12-07 — v0.1.15 startup failure and rollback

| Time (local) | Evidence |
|---|---|
| 13:17:19 | SetupAPI imported parent as oem66.inf successfully; catalog accepted. |
| 13:17:21 | Windows selected the new parent over ASUS; Kernel-PnP 411: problem 0x15, NTSTATUS 0xC00000BB (STATUS_NOT_SUPPORTED), xonar_dgx_probe. |
| 13:17:24 | SetupAPI configuration completed; this does not prove healthy startup. |
| 13:18:21 | System 7040/225: service disabled; audiodg blocked removal. ASUS oem22.inf/cmudaxp started (Kernel-PnP 410). |
| 13:18:23 | Experimental parent removed. |
| After reboot | ASUS active; dgx_apo.inf oem58.inf (0.1.14) and oem65.inf (0.1.15) remained. |

Source: operator-provided SetupAPI, Kernel-PnP/System logs and post-rollback inventory. Exact failing kernel call unknown. OEM identifiers are historical observations, not reusable removal commands.

### v0.1.16 — acceptance tests pending

Restore the three kernel files byte-for-byte from 0.1.14 commit `70eb4bb7fe897883a9d2b119f2f789e9cd932e35`. Keep EQ preset, limiter and Direct downmix fixes; defer 24-bit intersection and extended snapshot. Verify ASUS, external recovery and archive identity before installation. Check active version, service, zero problem code and APO, then playback at low volume. Test ten presets, manual EQ, reset, stereo and 7.1 Direct/DSP switching, gain at 0 dB first. During removal verify ASUS restoration, all DGX packages/component nodes, COM keys, kernel service and known certificates; repeat after reboot when pending. Do not claim physical pass from CI.

### 0.1.18 physical acceptance (pending)
- Use the same WAV in browser and VLC, application gains matched, neutral EQ and 0 dB user gain. Compare stereo and virtual 7.1, Direct and HRTF at 0/50/100%. Observe pre-DSP channel flower and post-DSP L/R peak/RMS; distinguish measured peak from perceived loudness and analog output. Record limiter and near-full-scale flags. Compare at matched listening levels; measure analog RMS/THD separately.
- Verify mic endpoint peak and PGA applied readback; test RAM replay and capped 30-second live return at low headphone volume, confirm stop/close releases capture and playback. Compare recorded peak/RMS/near-full-scale count; no file output. Check no unintended endpoint selected.
- Verify meter absence when no APO graph; confirm disabled/unavailable telemetry does not affect playback. Test cleanup of MeterToken and the normal ASUS recovery procedure. No kernel changes in this lot; 24-bit and hardware Exciter remain separate.

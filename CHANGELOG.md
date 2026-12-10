# Changelog

Development versions are test-signed laboratory builds, not Microsoft-signed releases. Physical observations and CI results are distinguished below.

## 0.1.29 — front-panel playback functional in Test Mode (laboratory)

- 2026-12-10 operator confirmation: functional Front Panel headphone output on physical DGX, Windows 10 22H2 x64 Test Mode. [Corrected signed package](https://github.com/code34/xonar-dgx-rust/actions/runs/48495546742/artifacts/16377053382); [installation and rollback](docs/INSTALLATION-WINDOWS.md). This does not certify every format, rear output, capture, long-run stability or physical Exciter gain parity.
- Corrected 0.1.29: remove 13 duplicate EQ presets, retain the 16 modern presets; preserve configured digital gain with the limiter enabled. Rebalance room-size ordering. Apply headphone correction and room depth live with acknowledgment from a processed APO stream. Both hardware apply buttons use the dedicated headphone command, with independent microphone PGA transaction and rollback.
- 155 Rust tests, native APO, historical Windows 10 INF, kernel build and lab signature checks passed. Modern WHQL INF error 2661 remains. 48 kHz / 24-bit is the recommended starting format; 96 kHz remains optional.


- Stereo headphone and virtual 7.1 WaveRT advertise and validate 16-bit and 24-in-32-bit PCM at 48 and 96 kHz. Keep OEM default 48 kHz. Native APO accepts matched rates only; no resampling of audio samples. Correct timing budget for the negotiated rate.
- Native DSP uses rate-matched HRTFs, 1024-tap maximum heap-backed FIR engine, rate-correct ten-band EQ and headphone correction, limiter hold/release, 10 ms control fades, room delay and decay times, expansion filters and channel movement. All 48 kHz behavior is retained. The new 96 kHz HRTF kernels are derived by causal band-limited interpolation from the existing checksum-verified 48 kHz SADIE II HRIRs (common 32-sample filter delay except the equal-ear LFE). They are not native measured 96 kHz HRIRs and do not claim ultrasonic spatial accuracy. Direct mode retains native PCM samples. Increased CPU demand must be assessed, particularly on the target i5-4690K.
- Test 48/96 kHz COM configurations, mixed-rate rejection, native graph, impulse timing, coefficient interpolation, measured-profile wall-clock timing. The operator reported no audible improvement when selecting 96 kHz on an earlier 0.1.29 build; actual negotiated rate/bit alignment and full physical 96 kHz qualification remain unverified.
- Apply CS4245 DAC A/B values as one hardware Freeze-latch transaction (DS656F5 §6.2.1 / Table 6). Use soft ramp without zero-cross gating (DS656F5 §6.12.1); retain unrelated DAC control bits. Read back the freeze release, both attenuation bytes and transition control, and recheck after a 30 ms guard outside the callback. Reject pre-existing freeze or power-down; attempt rollback on failure. No gain beyond unity, no speculative external amplifier register or GPIO.
- Dedicated bounded playback-only KS property and UI button; does not write microphone PGA. In the corrected build, Full Apply uses the same dedicated headphone path and a separate microphone PGA transaction. Reapply the same DAC transaction at stream format setup and resume; verify DAC clock and AUX output selection readback. The reported register levels are not voltage measurements. This is a hardware-control correction, not proof that the original physical gain deficit or lack of differences is solved.
- Original 0.1.28 CI build fix for C++ variable-name collision also included. Native 96 kHz performance and hardware behavior still pending validation.

## 0.1.28 — regression recovery candidate

- Recover the 0.1.25 adaptive full-band expansion for Windows-padded stereo on an eight-channel graph, with the original content guard and no synthesized LFE. Restore it by default; keep strict stereo-only bass-protected expansion as an explicit opt-in graph policy. Real discrete content is copied without added synthesized channels while the guard is active. The heuristic cannot identify a native multichannel source during long front-only passages.
- Preserve the original 0.1.25 large-room side coefficients as a selectable fourth room-character option. Keep widened and directional variants. Fix directional early-reflection replacement at zero/partial HRTF strength; the Room effect is independent of the HRTF slider.
- Prepare the headphone model curve once and publish model/intensity changes through the registry watcher without graph recreation. Intensity is a bounded dry/full-correction blend, not a rescaling of the individual parametric coefficients. Direct mode bypasses it. Verify 0/50/100% and bypass on the existing context.
- Restore the original 0.1.25 EQ curves as separately named alternatives. Apply the actual displayed bands rather than reloading a selected preset; preserve manual edits. Reference Studio uses neutral EQ so it can have less automatic EQ attenuation than other profiles.
- Distinguish human subjects H3/03 and H4/04 by explicit localized names and pin the source hashes from verified CI.
- Explicit hardware-only Apply button with the existing CS4245 DAC/PGA readback; global Apply still publishes DSP, headphone correction and hardware settings. No new analog gain register or increased digital gain. Actual output voltage and mode differences remain unverified on hardware.
- Clean added settings on uninstall. Full 96 kHz DSP is **not** implemented: the APO, HRIR data, timing and filters still use 48 kHz. Keep format negotiation unchanged rather than advertising unsupported processing.
- All new changes require CI and physical evaluation; no assertion that all user-reported symptoms are resolved.

## 0.1.27 — music DSP laboratory candidate

- Stereo-to-7.1 expansion is restricted to negotiated stereo input and keeps the bass predominantly up front. A native 7.1 stream remains discrete, even when its rear channels stay silent.
- Preserve front level in the Direct surround downmix and protect actual peaks. A settled stereo Direct path uses the dry samples without interpolation.
- Add independent headphone correction, subtle/strong directional room choices, and four measured HRTFs with a blind offline localization test.
- Add listening profiles and an Apply DSP button that does not change the headphone amp, microphone, or hardware routing. Document installation, rollback, and the difference between lab operation and production signing.
- Keep the 48 kHz APO, test-only signing and the existing hardware recovery path. Exciter parity and physical testing of this version are outstanding.

## 0.1.26 — spatial reference, anatomy and bilingual controls candidate

- Physical feedback: 0.1.25 large room felt narrower than medium. Increase early lateral reflection energy without increasing common-mode voice reflection energy. The impulse tests compare early lateral/direct ratios for medium versus large in both precision states. Perceptual width and voice clarity still require listening validation. Synthetic room, not Dolby or measured BRIR.
- Add H3 and H4 human SADIE II measured HRIRs alongside D1 KU100 and D2 KEMAR; source download SHA256 logged, format and geometry checked, source notices packaged. The new human source hashes must be pinned after the first verified retrieval. Four live profiles use at most two concurrent FIR engines, 512-frame warmup and 480-frame blend, queue later requests until the current blend finishes.
- French/English language preference is stored in HKCU. Reopen the panel after language selection. Menus, captions, presets, status messages and graph labels translated; external Windows error and diagnostic output retain source language.
- Replace large genre EQ boosts with moderate curves, add Precision and Natural presets. Display native input peak and automatic EQ reserve (maximum across processed streams) to distinguish attenuation, limiter and source-level problems. No higher maximum DSP gain.
- Existing virtual-headphone routing deliberately hard-coded front-panel AUXOUT for the initial physical tests. Add an explicit bounded front/rear headphone connector preference; default remains front. No relay switching during playback: applied only at stopped stream configuration; restart Windows after changing the route, at low volume. Old ASUS exclusive reference comparison used the same front jack, therefore this routing fix is not proof of an analog Exciter gain correction. Actual gain and physical route validation remain pending.
- Keep 48 kHz and existing rollback. No release without CI; hardware path and listening still need validation.

## 0.1.25 — acoustics and real-time diagnostics candidate

- Physical 0.1.24 feedback: improved sound quality, occasional crackling; causality and physical latency are not established.
- Precision room response preserves the first 15 ms of synthetic reflections and smoothly suppresses late amplitude to 0.025 beyond 100 ms (about -32 dB). No additional render buffering; not dereverberation of the original recording.
- Large room redesigned from 11 strong discrete reflections to 19 weaker arrivals; shorter decay (194.5 ms including right-ear offset). Common-mode reflections smoothly attenuate further after 15–30 ms for voice clarity, while differential stereo cues are retained. Synthetic model, not Dolby or measured BRIR. Impulse tests bound centered reflected energy and late echo amplitude; listening evaluation pending.
- Adaptive expansion belongs to the Scene page, independent of the speaker-position reset.
- Skip exactly silent FIR histories after every nonzero sample has completed its full convolution tail. No coefficient truncation, threshold gating, or added delay.
- Optional host-side APO wall-clock timing, measured with QPC, includes preemption and meter overhead. Display the maximum duration and percentage of audio block duration, observed budget excess and processing error in System. A nominal budget excess is not proof of a missed Windows deadline or measured DAC latency.
- Add a measured HRTF live-graph benchmark (2 and 8 input channels, room, precision, peak telemetry and dual-profile transition). CI is not a measurement of the user's PC.
- Additional HRTF anatomies, multilingual interface, EQ preset redesign, measured BRIRs, directional interpolation and analog Exciter gain remain outstanding. Keep 48 kHz. Laboratory only.

## 0.1.24 — precision DSP and interaction candidate

- Replace relative page-sized track clicks with native thumb-axis mapping to the closest setting for every horizontal and vertical slider; preserve native wheel, keyboard and thumb drag. Regression tests exercise actual WinForms mouse messages.
- Remove modal confirmations from Apply only. Retain gain range checks, DSP transitions, verified codec readback and inline error/warning status; microphone monitor confirmation remains separate.
- Select measured SADIE II D1 (KU100) or D2 (KEMAR) HRTF at runtime. Both are prepared outside the callback; a 512-frame history warmup then 480-frame blend avoids resetting the audible engine. These are anatomical alternatives, not an individualized ear measurement.
- Adaptive front-pair expansion maintains front and discrete-channel amplitude, synthesizes no LFE and uses smoothed mid/side energy to reduce unnecessary spatial spread. True multichannel content temporarily suspends expansion.
- Add a 4x windowed-sinc intersample peak estimate (not a certified BS.1770 meter) and actual worst linked limiter attenuation per telemetry interval; neither changes the audio waveform.
- Keep 48 kHz and existing EQ curves. No kernel gain change or verified analog Exciter improvement. Full measured directional BRIR rendering and time-aligned directional interpolation remain outstanding; existing room models remain synthetic.
- Build and physical verification pending. During HRTF switching two filters run concurrently for a short time; real-time CPU budget on the physical PC must be verified.

## 0.1.23 — room level and measured virtual scene candidate

- Physical 0.1.22 feedback: spatial processing reduces perceived level, room selection is not audibly distinct, stereo playback lights only two input channels whereas the Windows channel test lights eight.
- Improve fixed frontal HRTF level calibration (up to 6 dB above the former conservative frequency bound; actual gain is profile-dependent). Preserve front amplitude during optional expansion. This is not a hardware gain correction or a guarantee of matching perceived loudness.
- Apply independent room models after the HRTF/direct blend and increase reflected energy with energy-based normalization. Direct Hi-Fi bypasses the room after transition. Models remain synthetic, not Dolby or measured BRIRs.
- Separate expansion from speaker-position enable; publish actual post-matrix virtual channel peaks. No synthesized LFE. Preserve native input overload telemetry. Tests cover distinct room impulse tails, independence from HRTF strength, expanded signal and dry bypass.
- Optional precision room mode reduces late reflections while preserving early cues; no EQ changes or harmonic synthesis. Floating-point intermediate HRTF and speaker matrix retain peaks until shared final output protection, with regression tests. No additional block buffering.
- 24 valid bits in 32-bit slots at 48 kHz are already requested by the virtual endpoint OEM format. Actual negotiated resolution and physical analog performance require hardware verification. No DAC clock or gain register changes in this candidate.
- Final output remains bounded; higher spatial gain and stronger reflections can increase limiting or clipping. Physical clarity, latency and Exciter output equivalence remain unverified.

## 0.1.22 — room and stereo spatialization candidate

- Physical 0.1.21 observation: DAC A/B 00/00, live DSP acknowledgment, +24 dB digital gain and active limiter, output peak -0.4 dBFS; user reports roughly ASUS 40–50% loudness and degraded sound, ineffective spatial blend. This is not a calibrated analog voltage measurement.
- Native stereo previously bypassed HRTF entirely; prepare the existing measured 7.1 bank, route stereo to the front pair, apply optional speaker matrix/expansion, and blend with original stereo. Direct and 0% remain dry. Add sample-level regression test.
- Independent small/medium/large room models with bounded early and late stereo reflections, no lookahead, no block delay; models are synthetic rather than Dolby or measured BRIRs. Room effect is part of the spatial blend. No hardware gain changes.
- Compilation and physical validation pending; Exciter output equivalence unresolved.

## 0.1.21 — integrated laboratory candidate

- Integrate bounded 24-valid-bit PCM negotiation, playback-path snapshot and serialized SPI timing/readback. No claim of Exciter analog gain equivalence.
- Add independent speaker shifter with 15-degree offsets, distance attenuation, whole-scene rotation, optional front-pair redistribution on the 7.1 graph, and smooth 10 ms control transitions; no new audio buffering. Direct and native stereo remain independent.
- Add verified rear/front microphone source selection, persisted at startup and D0 restoration; no mux writes while a capture stream owns the device.
- Add capture-only measurement and detect silent/very low signal instead of silently replaying it. Live monitoring reports capture and render frame counts, peak and RMS.
- S/PDIF, true stereo-input upmix, physical Exciter gain, latency and microphone validation remain outstanding. Not a signed production release.

## 0.1.20 — isolated Exciter register readback candidate

- Fixed GET-only versioned playback snapshot, no arbitrary register access, no changes to codec/volume/format programming, no 24-bit negotiation changes. Reports CS4245 playback configuration, GPIO, Oxygen routing, PCM and serial format, and requested control state. Reads under existing stream/power mutex. No interrupt status reads.
- User-mode System button displays and copies snapshot. Physical startup and actual readback pending; do not merge merely on compilation. This is diagnostic only, not a gain fix.

## 0.1.18 — development (physical validation pending)

- Refine HRTF common calibration using measured frontal-pair sinusoidal response plus conservative inter-bin derivative bound; D1 7.1 predicted +20.92 dB (prior +12.04). Linked limiter protects actual sample peaks. No hardware gain claim.

- Add read-only PCM precision/container, OEM default, configured endpoint, endpoint gain controls and device period diagnostics. Measured-HRTF digital residual/limiter sweep and impulse peak timing in CI. Add offline 24-bit stimulus, THD/THD+N proxy, calibrated voltage and synchronous relative-delay analysis; synthetic CI validation. No physical measurements claimed.

- Add live HRTF blend 0–100% for multichannel audio; Direct remains independent. Versioned 72-byte live settings, backward-compatible reader for older records.
- Resolve prior EQ headroom Clippy failure. Kernel implementation unchanged.
- Optional bounded level-only APO telemetry: eight input channel peaks, stereo output peak and maximal block RMS, limiter activity, near-full-scale flags. Per-stream maxima aggregated, no raw audio exported; no allocation, locks, registry or IPC in audio callback.
- New Scène page with channel flower and balance orb, output segmented meters, mic health gauge. Windows endpoint peak fallback is not equivalent to post-DSP data; no claim to measure analog clipping.
- Five-second RAM-only mic capture and replay; 30-second bounded software monitor with stop and capped return level, independent of hardware PGA. No AEC or hardware sidetone.
- Embedded control script passed via UTF-8 stdin to avoid Windows command-line size limit.
- See laboratory validation status; not a production release.

## 0.1.17 — development (physical validation pending)

- Original fixed frontal HRTF reference compensation capped at +12.04 dB; subsequently superseded by measured frontal-pair frequency-bound calibration in 0.1.18.
- Distinct octave-band listening profiles and automatic cascade-aware EQ headroom for live settings, without extra audio buffering. See [EQ-PROFILES.md](docs/EQ-PROFILES.md).
- 0.1.16 migration cleanup physically removed both residual APOs; the new GUI was reached and preset sliders moved. Complete uninstall of an active 0.1.16 remains to be tested.
- Exciter remains an unverified analog-output equivalence issue. No undocumented hardware writes.

## 0.1.16 — 2026-12-07 (physical validation pending)

- Restore the 0.1.14 kernel source after 0.1.15 startup failure. Defer 24-bit intersection and extended topology snapshot; retain original four-register readback.
- Retain ten-profile EQ fix, live DSP transitions, linked sample-peak limiter improvements and Direct multichannel downmix.
- The 0.1.16 cleanup checks healthy ASUS binding and a verified recovery backup, identifies all recorded DGX parent/APO packages by exact identity, SHA-256 of preserved INF bytes and pinned catalog signer, and removes verified component nodes and packages through PnP without force. Known global APO registry keys are removed only if they match verified local registration and signed DLL; ambiguous remnants stop cleanup. It checks for remaining packages, component nodes, global registrations and the kernel service, clears project audio settings, and removes known unused laboratory certificates on explicit uninstall. Recovery backups and manifests are intentionally preserved. A pending removal returns 3010: reboot and rerun. No blanket registry deletion or boot-policy changes.
- Add automated package-selection and PowerShell parsing tests. Full real-device install/removal cycle remains pending.
- Outstanding: analog Exciter gain, physical 24-bit negotiation, objective latency/distortion measurements and Microsoft signing (WHQL INF error 2661).

## 0.1.15 — 2026-12-07 (do not reinstall)

- Fix EQ preset loading and slider/label synchronization; retain manual edits and reset.
- Set sample ceiling to 0.95, peak hold to 30 ms and release to 200 ms; no additional lookahead buffering.
- Add Direct multichannel stereo downmix and transition tests.
- Attempt new PCM intersection handling and expanded read-only codec/Oxygen snapshot.
- CI produced a signed lab archive, but physical startup failed: Kernel-PnP 411, problem 0x15, NTSTATUS 0xC00000BB. ASUS restored; old and new APO packages remained. Exact failing kernel call unknown.

## 0.1.14 — 2026-12-07

- Live DSP publication and acknowledgment after a processed-stream transition; separate codec register verification.
- Physical stereo, virtual 7.1, manual EQ and clean sound at 0 dB reported.
- EQ preset UI defect, weak Exciter versus ASUS, distortion at +5 to +10 dB and 16-bit-only Windows format reported.

## Earlier milestones

- 0.1.13: verified Windows 10 lab global APO registration and live codec level controls.
- 0.1.12: device-relative APO class migration.
- 0.1.10: physical virtual 7.1 via temporary lab global registration; HRTF preparation stack fixes.

See [physical test history](docs/PHYSICAL-TEST-PLAN.md) and [laboratory procedure](docs/LAB-TEST.md).

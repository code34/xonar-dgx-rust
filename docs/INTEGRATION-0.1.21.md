# Integrated 0.1.21 laboratory candidate

Base: 0.1.18 audio/control path plus isolated 0.1.20 diagnostic snapshot. Includes reviewed PCM24 intersection and bounded SPI idle/guard/attenuation readback changes from earlier draft branches. No modification of the installed ASUS driver. No physical result is asserted.

## Virtual speakers

Independent matrix before the existing measured HRTF bank, for 5.1 and 7.1 inputs. Eight seven-bit records carry an offset (15-degree increments) and distance attenuation (0, -3, -6, -9 dB); LFE does not rotate. The 7.1 front-pair redistribution option is not a native two-channel upmixer. Existing HRTF anchors are interpolated, not newly measured angles. Common row-sum headroom protects bounded inputs, and control transitions take 480 samples at 48 kHz. Direct/native stereo are unaffected. No claim of Dolby equivalence. Control settings v4 preserves previous formats in the reader, and acknowledgment waits for both DSP and speaker transition completion. Tests cover identity, interpolation, bounded levels, expansion, and transition.

## Microphone

Previously the CS4245 analog input selector was initialized to zero (rear microphone). Upstream Linux Oxygen DG/DGX board routing also documents front microphone input 2. Add explicit front/rear source selection, register readback, settings persistence and D0 restoration. Preserve all unrelated analog-input bits. Refuse changes while capture owns the device. Separate five-second capture measurement from replay; report peak/RMS and mark peak below -90 dBFS as absent or very low rather than reporting replay success. Monitor reports capture/render counts and levels. The return remains software, capped at -12 dB, not hardware sidetone. Actual reason for reported inaudibility is not established.

## Remaining validation

- Clean Windows CI and signed laboratory artifact, then startup and rollback in recoverable environment.
- PCM negotiation 16/24-bit and extended readback; actual voltage ratio in Exciter versus ASUS, including physical output path.
- Microphone source on both jacks, capture, replay, and full-duplex monitor.
- Speaker localization, rotation, gain, and end-to-end latency/glitch measurement.
- Native two-channel upmix, S/PDIF endpoint, hardware sidetone, production signing remain unimplemented or unvalidated; no claim that these are solved.

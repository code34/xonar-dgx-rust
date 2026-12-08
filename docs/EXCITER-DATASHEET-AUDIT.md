# DGX Exciter — component-level audit, continuation of audit/exciter-asus

Scope: compare primary component documentation, upstream board driver and existing reverse-engineering evidence. No new vendor binary disassembly, physical measurement or speculative register change in this pass.

## Sources
- Cirrus Logic CS4245 DS656F5, Oct 2022: https://statics.cirrus.com/pubs/proDatasheet/CS4245_F5.pdf (pp. 10, 17–19, 35, 41–50).
- TI DRV601 SLOS553C, rev C: https://www.ti.com/lit/ds/symlink/drv601.pdf (pp. 1–3, 9).
- C-Media CMI8786 rev 0.1, 2010: https://www.silicondevice.com/file.upload/images/Gid1496Pdf_CMI8786_Datasheet_v0_1.pdf (pp. 4–11). Public datasheet describes routing, DMA, GPIO and electrical timing, not a complete register-programming reference.
- Linux DG/DGX board controls: https://raw.githubusercontent.com/torvalds/linux/master/sound/pci/oxygen/xonar_dg_mixer.c
- Linux Oxygen PCM setup: https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/oxygen_pcm.c
- ASUS DGX manual E7798: https://dlcdnet.asus.com/pub/ASUS/Audio_Card/Xonar_DGX/E7798_Xonar_DGX.pdf
- Original ASUS static audit: branch audit/exciter-asus, docs/ASUS-EXCITER-AUDIT.md (kernel SHA256 29f539a3ce770d9b719fcdf055fccd46353fc2a3752dcae95f3c171cb40d1a44).
- Physical identification of two DRV601 parts: https://arstechnica.com/gadgets/2012/08/music-to-your-ears-reviewing-asus-budget-xonar-dgx-and-dsx-sound-cards/

## Register-level findings
CS4245:
- 0x02=00: power-up, no freeze, no converter power-down.
- 0x03=00: single speed, left justified, slave, no mute/de-emphasis.
- 0x05=00: default divider fields; 48 kHz reference MCLK 256fs.
- 0x06=21: asynchronous serial ports and AUXOUT from DAC (not PGA). Rear uses 01. PGA 0x07/08 controls analog input only; using it cannot amplify DAC playback.
- 0x0A/B=00: max DAC digital volume; 0x20/-16 dB, 0x0e/-7 dB, 0x00/0 dB. ASUS marketing boost +16 dB is relative to VOIP. Predicted voltage ratios at identical signal/load: Exciter/VOIP 6.3096, Exciter/Pro 2.2387. Power ratios 39.8107 and 5.0119, only in a linear system with identical load.
- 0x0C=e0: ramp, zero crossing and polarity inversion. Both outputs inverted; not a gain increase. Datasheet allows zero-cross timeout 512–1024 frames per 1/8 dB step in combined ramp+zero-cross mode; a readback is a commanded value, not immediate effective analog level. At 48 kHz a 16 dB transition with no zero crossing could take roughly 1.37–2.73 s. A normal alternating tone crosses much sooner. Wait for steady state; do not disable anti-pop to raise output.
- DAC full-scale typical 0.65*VA Vpp (AOUT, specified load >=3 kohm). AUXOUT specified with >=100 kohm input load. Neither is a headphone drive voltage rating. No adjustable playback analog gain documented.
DRV601:
- Gain magnitude = external Rfb/Rin; independent active-low shutdown inputs, no serial register interface. 2 Vrms spec is at 600 ohm, not 64 ohm; datasheet absolute minimum load 100 ohm for the bare part. Cannot infer the actual card's 64-ohm capability or safe output level from that number, given unknown board circuitry. No evidence of software-switched feedback resistors from public documents.
Oxygen:
- Linux board source uses GPIO7 for rear relay, GPIO8 for analog enable; GPIO5/6 are input routing. No documented separate amplifier gain GPIO in those sources.
- Public CMI8786 sheet has no complete register map or playback-gain block. Do not equate absence in public documentation with proof no undocumented features exist.
- Rust format 0x019a at 48 kHz/24 bits and 0x011a at 16 bits match Linux definitions (48k=2, left justified=8, MCLK256=0x10, 24 bits=0x80, master=0x100, BCLK64=0). No evidence of a fixed bit shift.
- ASUS audit establishes a shared software trim path capped at +12 dB, and an identified PCM16 exclusive raw copy path. Neither demonstrates a hardware boost above unity.

## Additional confirmed software attenuation, separate from Exciter
crates/dgx-apo-ffi/src/lib.rs downmix() divides by worst-case sum even if only FL/FR carry a signal: 5.1 divisor 2.9142 (-9.29 dB); 7.1 divisor 3.6213 (-11.18 dB). Native stereo does not do this. The effect applies to Direct and dry fraction of HRTF blend in multichannel graphs, not to the earlier 16-bit stereo exclusive comparison. This can explain part of shared-mode subjective level difference. A later correction should preserve front-only unity and use a deliberate bounded overload strategy for genuinely multichannel mixes; do not present this as a hardware amplifier fix or silently raise existing volume.

## Remaining discriminator
Existing read-only snapshot showed mode 3, DAC A/B=00/00, PGA=00/00, signal=21, GPIO=0168 and serial format=019a. This does not measure output amplitude. Compare equal PCM16/48k reference at steady state for the three modes and both drivers, same physical connector/load, with an appropriate calibrated external measurement method. The already-existing reference generator can be reused; no additional invasive driver or unsafe generic register writes. Verify relative ratios separately from absolute voltage; use a high-impedance calibrated analyzer and safe loading method, not the microphone input. If the ratios match but absolute level does not, focus on actual PCM data at DAC input and analog routing/supply. Without measured signals, do not claim a solved gain difference.

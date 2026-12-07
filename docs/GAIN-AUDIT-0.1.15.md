# Gain and EQ audit, 0.1.15

Physical observations on 0.1.14: front-panel headphones, ASUS markedly louder in Exciter; Rust readback DAC A/B 00/00, live acknowledgment received. Rust signal clean at 0 dB digital gain, audible distortion at +5 to +10 dB; 16-bit only visible in Windows; preset selection did not load sliders or change sound, manual EQ worked.

ASUS manual E7798 p.24 (PDF page 30) specifies relative 0, +9, +16 dB settings for headphone and front-panel headphone. Cirrus DS656F5 section 6.11.1 documents DAC A/B attenuation only, 0 to -127 dB. Linux xonar_dg_mixer.c implements headphone volume with the CS4245 registers; it does not demonstrate a separate programmable Exciter amplifier mode. The Rust DAC presets reproduce relative attenuation only, not verified absolute analog output. Do not write undocumented GPIO/codec registers or enable mic boost on playback.

Sources:
- https://dlcdnet.asus.com/pub/ASUS/Audio_Card/Xonar_DGX/E7798_Xonar_DGX.pdf
- https://statics.cirrus.com/pubs/proDatasheet/CS4245_F5.pdf
- https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/xonar_dg_mixer.c
- https://arstechnica.com/gadgets/2012/08/music-to-your-ears-reviewing-asus-budget-xonar-dgx-and-dsx-sound-cards/

This changes sample-peak protection from 0.5 to 0.95 with a 30 ms peak hold and 200 ms release; no added audio buffer or lookahead. It does not guarantee transparent gain under overload. A full-scale input cannot be made louder digitally without compression/clipping. Direct multichannel uses a bounded stereo matrix, not binaural filters; this conservative matrix may attenuate correlated/front-only content and is not Dolby emulation. The original binaural normalization stays intact pending measured calibration.

Next hardware comparison: identical source file, volume, front panel jack, same output format, EQ disabled, all ASUS DSP effects disabled, three modes; measure RMS voltage into a suitable dummy load with an external audio interface or meter, not the user's ears. Check CS4245 signal select, DAC control and clock registers, Oxygen GPIO/route/PCM format against actual ASUS state if obtainable by documented read-only means. Do not introduce raw arbitrary register access or install a second driver on the live device. Distinguish relative mode gain from absolute output and compare at low listening volume. No claim of hardware equivalence or physical validation in this commit.

A fixed GET-only KS property (id 1 of the existing private topology property set) now reads four gain registers, DAC_CTRL1, MCLK, SIGNAL, DAC_CTRL2, GPIO data/direction, playback routing, I2S format, and PCM format/channel register. No user-selected register offsets and no arbitrary writes. The System page copies the snapshot. It only works with our experimental driver, not ASUS; this is one side of the comparison. The DRV601 data sheet https://www.ti.com/product/DRV601 specifies external feedback resistors and shutdown control, not a directly programmable gain register. A board-level switched gain network remains possible but unproven.

The virtual render pin now handles stereo intersections explicitly as well as 7.1, with the correct stereo mask 0x3 and 24 valid bits in a 32-bit container when the exact range allows it. Capture and baseline stereo fallback are unchanged. The OEM format already advertised 24/32, so Windows format selection still requires a physical check; the existing signed diagnostics/DgxLive.exe --list reports shared and exclusive support for 16/16 and 24/32 in both layouts. Do not equate 24/32 with packed 24-bit support.

## 0.1.16 hardware regression containment
Physical 0.1.15 install: SetupAPI staged and selected oem66.inf successfully, but Kernel-PnP event 411 reported problem 0x15 and NTSTATUS 0xC00000BB (STATUS_NOT_SUPPORTED) at 13:17:21. The installer restored ASUS. System event 225 also showed audiodg holding the device during rollback. The exact failing kernel call is not yet isolated. Restore the three changed kernel source files byte-for-byte from physically working commit 70eb4bb7fe897883a9d2b119f2f789e9cd932e35; remove the new diagnostic property consumer, retain the original four-register readback. The 24-bit intersection change and extended snapshot are deferred. The 0.1.15 APO/EQ/limiter/downmix changes remain. Physical validation is required; do not infer success from CI alone.

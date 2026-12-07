# ASUS DG/DGX Exciter static audit — 8.1.8.1823

## Evidence and scope

Original user-supplied DGX_8_1_8_1823_Windows10.zip, SHA-256 `7fe05a2cb526c91e48d9a0791f6f9305100e604659a6822fcd34b93fe2ac3f27`. Inspected statically with GNU objdump -d -Mintel, PE address mapping, string references and vtable resolution. No proprietary binaries included here or executed. Addresses are linked VAs, not runtime addresses. Kernel image SHA-256 `29f539a3ce770d9b719fcdf055fccd46353fc2a3752dcae95f3c171cb40d1a44`.

| Component | Evidence |
|---|---|
| AsusAudioCenter.exe | CM_SetImpedanceMode reference at 0x4262d0, interface 28e8fcae-7295-447d-8767-a11fbdcd249c, method slot +0x10 |
| CmDevice.dll | CCmHPImpedance vtable 0x1004dcb4, setter 0x1001f9a0, KS property ID 0x76 with 4-byte value; transport IOCTL_KS_PROPERTY via 0x10005f90 |
| cmudaxp64.sys board selection | 0x32949f..0x329535 maps ASUS subdevices 0x8467 (DG), 0x8521 (DGX) to flag at full object +0xab4 |
| Kernel headphone mode | 0x35f3b..0x36117, DG/DGX branch 0x36018..0x36059, rear/front mode state, conditional headphone state; values -32, -14, 0 in half-dB units |
| Board codec | init 0x32a7c2, CS4245 constructor 0x330e34, vtable 0x211cd0; slot +0x60 -> 0x3310e8 |
| Codec gain method | DAC object branch 0x3310e8..0x33113c: clamps signed attenuation, negates value, writes SPI 0x9e0a00 OR value and 0x9e0b00 OR value. ADC branch is unrelated. |

The semantic control path is strongly supported by string references, class layout and mode handling; the complete dispatch mapping from user-mode KS property 0x76 to kernel internal selector 0x22 has not yet been proved. The DG/DGX branch itself does not write GPIO gain selection. Other board families do; these are not evidence of DGX behavior.

| Headphone mode | ASUS DG/DGX DAC | Rust 0.1.18 |
|---|---:|---:|
| VOIP | 0x20 | 0x20 |
| Pro-gaming | 0x0e | 0x0e |
| Exciter | 0x00 | 0x00 |

CS4245 signal select 0x21 is present in ASUS at 0x32a897 and in Rust. GPIO direction masked write 0x01f8/0x01e0 at 0x32c4ac agrees with Rust for those pins. ASUS function register setup at 0x32a87a sets 0x82, whereas Rust explicitly clears bit 7. Linux Oxygen register definitions identify bit 7 as enabling SPI chip selects 4/5 instead of EEPROM; no evidence this is a DGX gain control. Do not copy this bit without evidence of an actual attached gain device.

Sources: original binaries, [Linux Oxygen register definitions](https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/oxygen_regs.h), [Linux DGX mixer](https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/xonar_dg_mixer.c), [CS4245 datasheet](https://statics.cirrus.com/pubs/proDatasheet/CS4245_F5.pdf).

## Conclusion and diagnostic

Static analysis establishes that the identifiable DG/DGX impedance setter and our driver agree on DAC attenuation; it does not establish equality of all playback paths or electrical voltage. No new hardware write is justified yet. Do not boost the DSP or alter unrelated GPIOs to hide the discrepancy. Original vendor DSP/mixing or volume control, codec state and actual analog path remain distinct hypotheses.

The standalone DgxExciterReference.exe tool enumerates endpoint metadata and plays a fixed 5 s, 997 Hz, -36 dBFS, 48 kHz stereo PCM16 reference using WASAPI exclusive mode, with no shared-mode fallback. No APO or driver installation, no endpoint setting changes. Exclusive playback bypasses normal shared-mode APO processing, but vendor kernel processing may remain. Windows software volume may not apply in exclusive mode. Do not wear headphones on the first trial; start with this quiet reference and stop if unexpected sound occurs. Close other audio applications, choose the actual DGX endpoint, stereo 48 kHz; disable vendor processing, select Exciter. Repeat with the same physical front jack, same hardware load and the same endpoint settings on each driver. For objective electrical comparison use a suitable calibrated audio analyzer or high-impedance measurement equipment and the safe method in docs/AUDIO-MEASUREMENT.md. No direct microphone connection, no changes to amplifier hardware. A listening comparison is not a voltage measurement.

Commands: `DgxExciterReference.exe --list` then `DgxExciterReference.exe --tone INDEX`. It refuses endpoints without Xonar DGX in the friendly name. A failure to open exclusive mode is reported rather than silently falling back. `--self-test` tests the digital reference generator without audio hardware. Compare each mode on each driver; actual gain/THD still requires measurements. 

## Physical exclusive reference and relay follow-up (2026-12-07)

Operator used the same reference tool and front headphone jack on both drivers. Both accepted exclusive 48 kHz stereo PCM16 and submitted 240000 frames (997 Hz, -36.006 dBFS peak, -39.022 dBFS RMS). Rust 0.1.18: master 100%, 0 dB, hardware support 0x0, range -96..0 dB step 1.5. ASUS 8.1.8.1823: master 33%, -16.8 dB, hardware support 0x3 (volume and mute), range -96..0 dB step 1.0. Operator reports ASUS louder even at 33%. Subjective comparative result, not calibrated analog voltage. Ordinary shared-mode APO is not the cause of this exclusive-test discrepancy; vendor kernel processing remains possible. Reported hardware support is an endpoint capability, not proof of how the vendor implements volume.

Operator also reports mechanical click when ASUS activates. Linux DGX board documentation identifies GPIO7 as the rear-jack mechanical relay selecting CS4245 vs CS4361; GPIO8 enables analog outputs; front headphones use CS4245 AUXOUT. Static ASUS output-selection path 0x366c4..0x36868: DG/DGX mode-dependent DAC attenuation call at 0x36749; masked GPIO DATA (0xA6) write at 0x36791 uses mask 0x0080 for DG/DGX; controller PLAY_ROUTING high byte (0xC1) gets 0xe4 in headphone branch (0x367fa..0x36808) vs Rust 0x18. Both selectors route source 0 to DAC0; the other pairs differ and this is not evidence of a front gain change. For supported branch the signal select byte is 0x01 or 0x21 depending on route state (0x36819..0x36863). Rust fixes front AUXOUT in virtual-headphone mode, forces GPIO7 low and mutes other DAC pairs. Do not copy entire routing register or toggle unrelated GPIOs to force a click. Original relay source and gain difference not yet proven identical. The serial formatter constants for Rust PCM16/24 match the published Oxygen bit definitions and Linux PCM setup; no proven bit-alignment fault.

ASUS manual E7798 p24 (PDF p30) distinguishes Headphone and FP Headphone and documents relative DAC settings, not measured output voltage. With original driver active, stop playback, remove headphones from ears, compare whether the chassis relay clicks on FP Headphone vs Headphone vs 2 Speakers and on impedance selection separately. Restore FP Headphone/Exciter afterward. Do not infer voltage from the click. Read-only endpoint capability and analog measurements remain necessary.

S/PDIF: original manual E7798 p2 lists optical 44.1/48/96 kHz PCM16/24 and encoded formats. The Rust 0.1.18 miniport and INF expose no S/PDIF render endpoint or S/PDIF stream programming. Register constants alone are not implementation. Missing endpoint in --list is expected. Separate future implementation: dedicated digital pin/topology, DMA ownership, clock/status and transmitter control, then actual PCM test; encoded passthrough requires independent validation. No S/PDIF or kernel patch in this audit.

Physical relay follow-up: operator confirms an audible mechanical click when switching Headphone to FP Headphone under ASUS, but no click when changing impedance modes while remaining on FP Headphone. This supports a route-selection relay rather than a mechanical gain selector; silent electronic gain switching is not excluded. No new hardware write justified by this observation. Prioritize front-path initialization and vendor volume handling; exclusive reference loudness discrepancy remains unresolved.

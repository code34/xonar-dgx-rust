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

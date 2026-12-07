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

## Deeper static inspection — 2026-12-07

The exact archive and kernel SHA-256 were reverified. Resolving the CS4245 vtable at 0x211cd0 gives slot +0x48 = 0x330ecc (initialization), +0x28 = 0x330f88 (format/rate), +0x60 = 0x3310e8 (attenuation). The initialization writes 0x02=0x00, 0x06=0x01, 0x0C=0xE0; the DG/DGX board initialization then writes 0x06=0x21. At 48 kHz the codec DAC-format branch writes 0x03=0x00 (left-justified slave, single speed) and sets the MCLK2 divider field to 0 while preserving MCLK1. These match the Rust configured values for those documented fields. The vendor PCM width/rate branch at 0x32fd0f..0x32fdb2 selects controller PCM16=0, serial width=0, 48 kHz=2; the multichannel writer 0x33036f uses format field bits 3:2, and 0x330533 uses serial width bits 7:6. No evidence of a fixed bit shift for PCM16 in the inspected paths. The original controller initialization writes some bits differently (previous section); do not conflate this with proof of a gain setting.

New finding: the binary contains a separate software volume class, identified by debug strings CVolumeControl::Set and CreateVolumeControl. Constructor vtable 0x1ede40 has process method at slot +0x30 (0x6aba0), which multiplies signed PCM16 samples by stored floating coefficients at 0x6ac06 and clips/rounds via 0x6afc0. Setter 0x6b140 calls 0x6bae0, which clamps positive Q16.16 dB requests to zero and uses an interpolated attenuation lookup table at 0x249820; the first entry and scaling constants imply unity at 0 dB. It is not a hidden positive-gain Exciter. The binary also declares KSPROPERTY_AUDIO_VOLUMELEVEL in multiple topology tables. In particular table entry 0x255280 points to 0x2fe364; the basic-support branch at 0x2fe7c2..0x2fe7cc advertises -96..0 dB, step 1 dB, consistent with the physical ASUS report. Its SET helper 0x2fdca0 dispatches node ID 0x14 (among others) to 0x30a3a0. That routine saves the control value and invokes registered consumer callbacks at 0x30a3f2 / 0x30a432. The registry name lookup table at 0x255300 has MasterVol at index 0x14. The complete runtime association of that node with CVolumeControl or a physical register writer is NOT proven by static references alone. The Windows hardware support flag must not be interpreted as proof of analog gain. This is a more precise lead than changing GPIO3 or boosting the APO.

Added standalone --topology INDEX to inspect the actual upstream endpoint topology through IDeviceTopology, IPart and advertised IAudioVolumeLevel/IAudioMute interfaces. It reports node IDs, subtype GUIDs, per-channel dB and supported ranges, without setting controls or playing. Microsoft [device topology API](https://learn.microsoft.com/en-us/windows/win32/coreaudio/device-topologies) and [volume support](https://learn.microsoft.com/en-us/windows-hardware/drivers/audio/software-volume-control-support). On the currently installed ASUS, capture --topology at the existing 33% volume, FP Headphone/Exciter. Repeat in VOIP at the same master setting, then restore Exciter. If available, repeat at a lower master volume (never raise it to compare). The output will distinguish endpoint/master attenuation from any exposed separate controls. It cannot read physical CS4245 or Oxygen registers under the ASUS driver or measure analog voltage. No kernel changes, no proprietary commands sent, no DSP gain changes.


## Continued audit: topology, exclusive DMA, SPI ordering

Operator confirmed the ASUS --topology result in both VOIP and Exciter: volume node local ID 0x0002000B and mute node 0x0002000C, both channels -16.796 dB, range -96..0 dB, 1 dB step, unmuted. Identical 48 kHz PCM16 exclusive tone is substantially louder in Exciter than VOIP. The mode is independent of the reported Windows master level; subjective comparison does not quantify the voltage gain.

Additional static findings, all linked VAs in the same hashed binary:
- At 0x36018..0x36059, interface pointer is full object +0x10; interface flag +0xaa4 corresponds to board flag +0xab4. The DG/DGX constructor branch sets that flag at 0x329535. This supports the applicability of the identified three attenuation values to DGX.
- The DG/DGX route branch at 0x366ef..0x36749 reapplies the stored headphone attenuation through the codec slot +0x60; 0x36791 uses GPIO mask 0x80, and 0x36819..0x36863 uses 0x9e0601/0x9e0621. Output-enable sequence at 0x34ae4..0x34bda restores AUXOUT and GPIO bits. This is a sequence distinction, not proof of an extra analog gain switch.
- CExclStreamDma::OnCreateDma at 0x328604: 0x3286ff..0x328739 expands 24-bit samples to a 32-bit DMA container; the PCM16 path does not use this conversion. The 48 kHz serial-width and clock field match the inspected Rust PCM16 settings. No identified fixed PCM16 bit-shift.
- CVolumeControl factory 0x6a910 called at 0x3069cc; callback registered for IDs 0x17, 0x18..0x23 at 0x306a5d..0x306a9b; 0x306adc accepts 0x17 and 0x18..0x22. It has NOT been shown to consume the MasterVol ID 0x14 directly. The positive-gain clamp at 0x6bae0 remains established for this class, not for every vendor signal processing path.
- Separately, the low-level codec-control table at 0x24d420 contains selector 0x14 at 0x24d480 and 0x15 at 0x24d5b8. DG/DGX initialization 0x32a800..0x32a86e attaches the CS4245 object to both entries. The selector-0x14 handler 0x32def4..0x32df88 calls codec vtable slots +0x20 and +0x18. For CS4245 these resolve to 0x331a44 (returns zero) and 0x3316c0 (returns immediately). The low-level generic volume operation is a no-op on that codec class, unlike its dedicated attenuation method +0x60. These internal selector IDs must not automatically be equated to the similarly numbered topological property IDs.
- Confirmed SPI sequencing discrepancy: ASUS three-byte writer 0x33dc4 calls 0x34360 to wait for SPI_CONTROL bit 0 to clear before writing the payload. Dedicated attenuation function 0x3310e8 calls delay helper 0x3310b0 after each of the two register writes. PE imports resolve to PcGetTimeInterval and KeStallExecutionProcessor. The comparison against 0x64 100-ns units gives a minimum elapsed interval of 10 us, not 100 us (see Microsoft PcGetTimeInterval documentation). Original Rust 0.1.18 waits after trigger but does not check idle before overwriting payload or enforce a codec write guard. Isolated correction and regression tests in commit 8014c849a4aff317b49d7e6d3352b2a8a33ff18b on fix/exciter-spi-ordering. This is a protocol robustness fix, NOT established to explain the observed amplitude gap; no hardware validation or deployment requested.
- Static analysis cannot establish live register states or the electrical output of either driver. At this stage no hidden positive-gain operation specific to DGX has been identified. No DSP compensation or speculative GPIO changes are justified.



## Continued audit: exclusive PCM and codec initialization

Exact original cmudaxp64.sys hash rechecked: 29f539a3ce770d9b719fcdf055fccd46353fc2a3752dcae95f3c171cb40d1a44. Reproducible read-only static anchor verifier: tools/verify_exciter_static.py. Run with the extracted original sys as its sole argument; GNU objdump is required. Nine anchor checks passed locally, including vtable slots. This verifies selected instruction patterns, not runtime execution or electrical gain.

- CExclStreamDma vtable 0x210e90 slot +0x30 -> 0x328604 initializes source and destination format fields. 0x3286ff..0x328739 expands packed PCM24 into 32-bit slots. PCM16 does not take this expansion.
- Timer callback 0x339a8 -> 0x33850 -> 0x336a8. Copy routine 0x38520 followed by converter call at 0x33780 -> 0x33594. Equal source/destination widths (comparison at 0x335bb) branch directly to 0x3369c, returning without modifying samples. The 24-to-16 and 24-to-32 paths implement width conversion, not gain. Subsequent virtual calls remain unresolved; this does not establish that all WASAPI exclusive streams take this path, nor exclude other processing.
- CS4245 vtable 0x211cd0 slots +0x28 = 0x330f88, +0x30 = 0x331084, +0x48 = 0x330ecc, +0x60 = 0x3310e8. Init writes 0x02=00, 0x06=01, 0x0c=e0; the DG/DGX board sequence at 0x32a87f..0x32a8a0 calls init then writes 0x06=21 explicitly. Rust instead performs a fuller shadow restore with PDN sequencing. Retain the datasheet-based PDN sequencing; no evidence yet that the differing init sequence causes the level gap.
- The 48 kHz controller format callback 0x331084 returns 0x10 for the MCLK field. Masked formatter at 0x330525 preserves the left-justified bit. The generic controller shadow at 0x24d940 is not a live DGX register dump. Both ASUS high PLAY_ROUTING byte e4 and Rust 18 map DAC0 to source0; other pairs differ. No established gain consequence for the front DAC.
- Internal debug registry name Dump_BM8788 is referenced at 0x32acc3 and its value stored at 0x32ad07 (object +0x724). No proven safe accessible register-dump output path. Do not enable undocumented debug settings blindly.
- Windows topology handler 0x2fe364 maps exposed node IDs to internal control IDs; the observed external volume node 0x0b cannot be equated directly to internal MasterVol ID 0x14. The complete callback association remains unproved.
- Dedicated Rust protocol CI run 47930054013 job 147015760627 passed for commit ba27a6ce1ea58f856964595b4459329701e2e611. Native APO and historical INF jobs passed; integrated package failed at the existing modern WHQL gate. No hardware equivalence demonstrated.

Conclusion: the examined equal-width exclusive copy path does not contain a fixed sample attenuation; the two driver initialization sequences differ, but a specific cause of the absolute amplitude discrepancy is still not established. Static findings cannot substitute for live register state or analog voltage measurement. No speculative hardware programming or deployment in this pass.


## 2026-12-08: verified impedance dispatch and independent master/trim consumer

Re-extracted original user-supplied ASUS 8.1.8.1823 archive (SHA256 7fe05a2cb526c91e48d9a0791f6f9305100e604659a6822fcd34b93fe2ac3f27); cmudaxp64.sys SHA256 29f539a3ce770d9b719fcdf055fccd46353fc2a3752dcae95f3c171cb40d1a44; CmDevice.dll SHA256 5ac8a61aa02cee6620c85e7b94f7de3850e89a305f82e59b59b6138e680632d5. Static inspection only. Addresses are linked VAs.

### Impedance property dispatch
- DLL vtable 0x1004dcb4 slot +0x10 -> 0x1001f9a0 passes ID 0x76 and a four-byte value. Transport at 0x10006020..0x10006032 is IOCTL_KS_PROPERTY 0x2f0003, SET flag 2. Kernel property table at 0x255238 is (GUID pointer 0x1f7cb8, ID 0x76, flags 3, handler 0x300918). GUID 51d0011f-cc76-4a8b-9098-d637d44b60cd occurs in both images; exact DLL runtime parent GUID selection remains unverified.
- Kernel handler 0x300918 selects SET 0x22 (0x300975) or GET 0x21 (0x30099b), via hardware vtable +0x58. Topology initialization slot 0x20df80 -> 0x2f71ec queries the hardware IID at 0x2f7254 and stores the interface at full topology object +0x1d8. Hardware QI returns full object +0x10 at 0x33a8c; vtable 0x2113a0 slot +0x58 -> 0x35848. Selector 0x22 branches at 0x35c70 to 0x35f3b.
- Handler stores rear/front mode at interface +0x7fc/+0x800. DG/DGX subsystem flag selects 0x36018..0x36059. With headphone state active (+0x6cc == 1), ASUS mode 0/1/2 selects -32/-14/0 half-dB attenuation. CS4245 callback +0x60 (slot 0x211d30 -> 0x3310e8) writes DAC A/B. Rust's attenuation mapping already matches. No positive gain in this specific command.

### Master volume and independent channel trims
- Registry table entry 0x2553a0 -> UTF16 MasterVol at 0x1f7ae8 (internal ID 0x14). Registration at 0x2f9ee5..0x2f9f36 requests 0x14 through hardware slot +0x48 (0x2113e8 -> 0x32d944) and calls 0x30a5a0.
- Default hardware callback selected from interface +0xe8 (full +0xf8), constructed at 0x329b0d..0x329b43 with vtable 0x211790. Slot +0x20 -> 0x32dcf8 dispatches ID 0x14 to 0x32def4. DG/DGX initialization associates CS4245 with that control table at 0x32a7df..0x32a837.
- Generic codec volume calls slots +0x20 and +0x18. CS4245 targets 0x331a44 (xor al,al; ret) and 0x3316c0 (ret 0) are no-ops. This is NOT proof that master volume has no effect: another registered consumer exists.
- Independent object created via 0x3128ec at 0x302630..0x30264d. Vtable 0x20f290, slot +0x20 -> 0x312bb8. Registration 0x3129a2..0x3129c8 subscribes to both master mute 0x15 and volume 0x14. Handler saves left/right master values at +0x44/+0x48 and mute at +0x3c/+0x40, then calls 0x312e48.
- Registry reads at 0x312a45..0x312b86 populate WaveOutVolL/R, RearVolL/R, SideVolL/R, CentreVol, LfeVol (UTF16 strings 0x20f1d0..0x20f278). Routine 0x312e48 clamps master to <=0 and each trim to <=0xc0000 (+12 dB in Q16.16). Depending on a per-channel mask, adds master attenuation to trim with mute/overflow protection. At 0x312fe9 passes eight signed values to virtual slot +0x50 of object at +0x28; optionally calls another interface +0x20 at 0x313014.
- This is a separate positive trim control capability, not a proven Exciter-specific boost. Actual registry values, downstream implementation, routing through the exclusive DMA path, and electrical gain remain unverified. External topology node 0xb cannot be equated to internal ID 0x14 without runtime node mapping. Do not copy +12 dB into Rust DSP or change hardware on this evidence.

### Debug flag
Dump_BM8788 string referenced at 0x32acc3 and value stored at 0x32ad07 (full hardware +0x724). Direct displacement search of the full disassembly found no other access; aliasing/indirect access not excluded. No verified safe live register dump interface. Do not enable undocumented key.

### Verification
15 local static anchor checks passed against the exact kernel image, including eight-channel trim dispatch and independent CS4245 generic callback targets. No installation, binary redistribution, hardware writes or gain change. Separate SPI protocol CI for a92443f passed (run 47939693418); Windows native APO run 47939693522 failed, cause not established in this audit.


## Continued audit: eight-channel software gain and exclusive path (2026-12-08)

Source: original cmudaxp64.sys, SHA256 29f539a3ce770d9b719fcdf055fccd46353fc2a3752dcae95f3c171cb40d1a44. All addresses below are preferred image VAs. Static disassembly; no code execution on the card.

### Resolving the downstream engine

- The topology interface vtable 0x20df90 slot +0x28 (0x20dfb8 -> 0x301ca8) returns full topology +0x2d0, populated at 0x30236f..0x302376 by factory 0x1c0010. Factory calls constructor 0x1c2600, initializer 0x1c07a0 and queries IID dd8cf725-08d5-45e4-a2e5-36af3aea85e4. QI 0x1c02f0 returns engine full +0x610 (at 0x1c0343..0x1c037e). Constructor 0x1c263b installs vtable 0x1ea790 at that offset.
- Consequently the call at 0x312fe9 (slot +0x50) resolves via 0x1ea7e0 to 0x1c0b60. It stores eight Q16.16 dB values at offsets +0x520..0x53c of engine's subordinate object (engine full +0x68), and marks +0x508 dirty. The object is allocated via 0x40120 at 0x1c07dc and stored at 0x1c07e8.
- 0x40b60 returns the volume array and clears dirty flags. 0x1c7d60 converts eight levels to coefficients stored at stream processor +0x244..0x260; call at 0x1c82ed to 0x38c10 copies them to processing state +0x90.
- 0x44510 also reads front L/R +0x520/+0x524, calls 0x1c5bd0 at 0x44561/0x44586, converts with scale 1/1024, multiplies by other channel gains (+0x80/+0x88 initially unity), then applies signed PCM16 multiplication at 0x44726. The examined conversion truncates and writes the low word; do not assume saturation or absence of upstream clipping.
- Conversion routine 0x1c5bd0 uses table 0x222390, clamps <= -100 dB to zero and >= +23 dB to 0x3880. Integer dB lookup results are shifted right by eight and normalized by 1024 (double constant at 0x212588, float at 0x2127c8). Extracted values: -20 dB table 26214 -> 102/1024; -7 dB 117095 -> 457/1024; 0 dB 262144 -> 1024/1024; +6 dB 523046 -> 2043/1024; +12 dB 1043614 -> 4076/1024. This proves a positive software gain capability, not its use on the DGX exclusive path.

### Master attenuation mask and numerical limitation

- Hardware QI for IID at 0x1f6e78 returns full hardware +0x10. Its vtable 0x2113a0 slot +0x30 resolves to capability function 0x32b79c. Topology initialization at 0x2f72be..0x2f72d5 passes output pointer topology interface +0x440 (full +0x448) and selector. Both selector 0 and 1 branches store 0xff at output +4 (0x32b81e and 0x32b990). At 0x302640 full topology +0x44c is read into r9d for constructor 0x3128ec; this saves the mask at +0x38. This supports initialized mask 0xff; later indirect mutation not excluded.
- Routine 0x312e48 tests mask bits and adds master L/R to corresponding channel trims. The +12 dB trim ceiling is not a guaranteed default. No WaveOutVolL/R default was found in the inspected archive INF/INI/REG/XML files. Registry values on the live PC remain unknown.
- Conditional prediction: if the observed Windows ASUS master level (-16.796 dB) equals the internal master used by this class, and the mask remains 0xff, maximum trim yields -4.796 dB (~0.576 amplitude). That cannot, by itself, explain ASUS sounding louder than Rust at unity using otherwise identical electrical output. Actual live master mapping, trims, path selection and electrical output remain unverified.

### Exclusive buffering

- Exclusive object allocates a circular system buffer via 0x32890b..0x32890f -> 0x314c98 (out pointer object +0x60). Constructor 0x314d70 installs primary vtable 0x20f710 and secondary 0x20f750 at +8; QI 0x1e3b4 returns primary interface for IID at 0x1f6e28.
- Primary vtable +0x18 -> 0x1e414 (returns raw buffer), +0x28 -> 0x1e438 (updates cursor at buffer +4, no sample math). These resolve virtual calls 0x336f7/0x3379d in the previously inspected exclusive copy routine. That routine uses 0x38520 for copying and 0x33594 for width conversion; equal PCM widths take the no-conversion branch.
- Final transfer at 0x33932/0x3396d is via exclusive object's +0x58 interface (obtained by QI at 0x3287d1..0x3287d8 using IID at 0x1f6d28), slot +0x68. Actual concrete DMA implementation not yet resolved. No evidence that this specific exclusive copy path invokes the identified software gain engine; neither all exclusive path selection nor end-to-end bit transparency is established.
- No changes to stable driver, no added DSP compensation, no installation or electrical measurement in this pass.

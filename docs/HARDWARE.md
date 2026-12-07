# Hardware research record

## Confirmed by the owner's Windows Device Manager

| Field | Value |
|---|---|
| Device name | ASUS Xonar DGX Audio Device |
| Hardware ID | `PCI\\VEN_13F6&DEV_8788&SUBSYS_85211043&REV_00` |
| PCI vendor/device | `13F6:8788` |
| ASUS subsystem | `85211043` |
| Revision | `00` |
| OS | Windows 10 22H2 x64 |
| Driver provider | ASUSTeK |
| Driver version | `8.1.8.1823` |
| Driver date | `2015-06-02` |
| Signature publisher shown | C-MEDIA ELECTRONICS INC. |

## Strongly supported by the upstream Linux driver

The upstream Linux Oxygen driver matches ASUS subsystem `1043:8521` to the Xonar DGX. Its board-specific source documents:

- Oxygen controller, PCI identity `13F6:8788`.
- CS4245 codec connected through SPI codec-select 0.
- CS4245 stereo DAC/headphone output and ADC capture.
- CS4361 multichannel DAC outputs.
- I2S playback routes to CS4245 and CS4361; capture returns from CS4245.
- GPIO 4 is headphone detect; GPIO 5/6 enable the ADC analog circuit; GPIO 7 switches the rear green jack; GPIO 8 enables speaker output.
- The Linux CS4245 shadow covers register addresses 1 through 16. Our initialization validates the Chip ID part nibble (0Ch) before reading configuration, skips Interrupt Status (0Dh) because it is read-to-clear, and skips read-only Chip ID (01h) on write-back. It asserts global PDN before writing configuration and clears PDN only in the final register write, as required by Cirrus DS656F5 §4.1.
- DGX initialization sets GPIO direction, waits 2.5 seconds for anti-pop, then enables speaker output.

Sources:
- Linux PCI match and Oxygen family: https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/oxygen.c
- DG/DGX topology, codec initialization, rate programming and routing: https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/xonar_dg.c
- DGX GPIO assignments: https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/xonar_dg.h
- CS4245 register definitions and bit fields: https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/cs4245.h
- Oxygen register map and SPI transport: https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/oxygen_regs.h and https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/oxygen_io.c

The upstream DG/DGX model explicitly identifies the audio processor as CMI8786. The PCI device ID remains 8788; these are different identifiers. For hardware matching, retain the exact PCI and subsystem IDs, and use the board-specific Linux model plus C-Media's CMI8786 datasheet to identify the silicon.

## Implemented Rust model

`crates/dgx-hw/src/oxygen.rs` contains side-effect-free definitions and calculations:
- Oxygen DMA base/count/period register offsets, per-channel register mapping, SPI/GPIO offsets and DGX GPIO masks;
- CS4245 register addresses and 16-register shadow range;
- SPI payload byte order and control bits;
- a platform-neutral `RegisterIo` contract and Oxygen SPI transaction engine, including 200 µs timeout handling;
- CS4245 register reads, writes and shadow initialization (validate the part ID, skip the read-to-clear Interrupt Status register, skip read-only Chip ID on write-back, assert PDN during configuration and clear it last);
- only the CS4245 register values explicitly overwritten by the Linux initialization (other values are retained from the codec's initial read);
- separate DAC and ADC speed/MCLK calculations, including the 50 kHz and 100 kHz boundaries;
- the DGX anti-pop GPIO plan;
- DMA ring validation and register programming: 32-bit base address, dword counts, 64-byte minimum period, distinct 16-bit stereo / 24-bit multichannel counters, channel mismatch protection and flush-bit sequencing;
- DMA prepare/interrupt-mask update, start/stop/pause/resume state transitions and current-address position reporting;
- unit tests for the calculations.

The portable SPI and DMA engines execute against mock RegisterIo in tests. The WDK adapter implements physical I/O-port access (not MMIO) and contiguous DMA allocation, with Rust policies used on the physical DGX. Lab playback on 0.1.14 establishes partial hardware operation, not full register-level validation.

## Still unknown / requiring physical-card validation

- Actual CS4245 and CS4361 silicon revisions detected at runtime.
- Exact clock source and clock stability under all rates.
- PCI BAR/resource layout as exposed on this Windows machine.
- Runtime confirmation of DMA address width/alignment, buffer constraints and interrupt behavior on the DGX revision in the user's PC.
- Supported formats/rates per endpoint as exposed by the Windows stack.
- Whether the Linux board wiring description exactly matches every DGX hardware revision.

## Evidence standard

For each claim, record source, exact DGX applicability, and confidence (confirmed, strongly supported, tentative, unknown). Do not transfer assumptions from Xonar DG, D2, DX or other Oxygen boards without checking subsystem IDs and board differences.

## CMI8786 silicon versus DGX board limits

The PCI ID is `13F6:8788`, but the upstream Linux DG/DGX board model identifies the audio processor as **CMI8786**. The C-Media CMI8786 datasheet is documented in [CMI8786-DATASHEET.md](CMI8786-DATASHEET.md); the earlier CMI8788 datasheet was not the correct silicon reference and has been removed.

The CMI8786 silicon can carry up to eight channels in its multichannel playback DMA at 24-bit/96 kHz. This is not the DGX analog endpoint contract. ASUS specifies a 5.1 card, and the Linux DGX model advertises six-channel PCM. The board uses the six-channel CS4361 for multichannel speaker output and the CS4245 stereo DAC for a separate headphone path. The headphone stereo pair is not an extra simultaneous pair that turns the 5.1 endpoint into 7.1.

The DGX's published endpoint rates remain 44.1/48/96 kHz and 16/24-bit. The driver therefore advertises stereo headphone, six-channel 5.1 speaker output and stereo analog capture; it must not expose 7.1 analog output merely because the silicon DMA can transport eight channels.

Sources:
- C-Media CMI8786 datasheet revision 0.1: https://www.silicondevice.com/file.upload/images/Gid1496Pdf_CMI8786_Datasheet_v0_1.pdf
- ASUS Xonar DGX User Manual: https://dlcdnets.asus.com/pub/ASUS/Audio_Card/Xonar_DGX/E11106_Xonar_DGX_UM_V5_web.pdf
- Linux DG/DGX board model and routing: https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/xonar_dg.c and https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/xonar_dg_mixer.c

## PCI register resource: Linux-confirmed, Windows-pending

The upstream Linux PCI probe requires BAR0 to be an I/O-port resource and at least 0x100 bytes; the shared Oxygen header defines OXYGEN_IO_SIZE as 0x100. This confirms the register access model used by the upstream driver: 256 bytes of port I/O, not MMIO. The exact translated resource assignment on the user's Windows 10 machine is still unknown and must be read from its PnP resource list before any port access is attempted. See [PCI-RESOURCES.md](PCI-RESOURCES.md).

## Windows power-management implementation (not yet hardware-validated)

The adapter's shared IUnknown object now implements and registers `IAdapterPowerManagement` with PortCls during StartDevice, and unregisters it during miniport teardown. The callback caches D0/D1/D2/D3 state. Stream format changes, DMA allocation/programming, DMA start and position reads are gated on D0 and a successfully initialized controller.

On a transition out of D0, the adapter disables the DGX speaker-amplifier output-enable GPIO (matching the upstream `dg_suspend` cleanup), masks Oxygen interrupt sources, stops both implemented DMA engines, sets their pause bits, and then marks controller registers inaccessible. On return to D0, it reinitializes the Oxygen controller and CS4245 through the existing Rust initialization path; that path preserves the upstream 2.5-second anti-pop delay before re-enabling the output GPIO. It then restores each extant stream's sample-rate/codec clock, I2S format, routing and DMA base/count/period descriptors, and leaves both engines stopped and paused. Only after successful restoration does it mark the hardware ready; PortCls can then resume the streams. A failed restoration leaves the device not ready and prevents stream start.

This closes the previous missing-interface and missing-stream-descriptor restoration gaps in source code. It does not establish that the board's complete low-power sequence is correct. The current initialization path has no separately verified CS4361 codec state restore or explicit board-level output-mute/anti-pop shutdown sequence. The callback also has not been exercised on the physical DGX. Treat D1/D2/D3 transitions as unvalidated until P11 passes on a disposable Windows 10 22H2 installation.

Required physical validation:
1. Repeated D0-D3-D0 cycles with no streams, stereo playback, six-channel playback, capture, and simultaneous playback/capture.
2. Confirm that no register access occurs while the device is outside D0.
3. Confirm that stream format, routing, DMA descriptors, interrupt notifications and positions resume correctly.
4. Exercise stream destruction and buffer freeing during power transitions, then run surprise-removal and restart tests.
5. Listen for output pops/clicks and verify that the analog outputs enter a safe state during power-down.

Microsoft references:
- https://learn.microsoft.com/en-us/windows-hardware/drivers/audio/implementing-iadapterpowermanagement
- https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/portcls/nf-portcls-iadapterpowermanagement-powerchangestate
- https://learn.microsoft.com/en-us/windows-hardware/drivers/audio/power-management-for-audio-devices

## Validation status and remaining gates

The complete WDK pipeline passed on commit `6593bb5d53d064d75abbb5057c9d82fbb024fa35` (workflow [47623467976](https://github.com/code34/xonar-dgx-rust/actions/runs/47623467976)): WDK compile, x64 ApiValidator, InfVerif `/w`, x64 PE verification and unsigned INF/CAT/SYS package generation. Rust tests, Clippy and the recovery utility build also passed. The subsequent DGX amplifier-GPIO shutdown and best-effort D-state quiesce changes, plus a best-effort pause attempt if the DMA run-bit write fails, are in commit `ecbf199c72684bf76dedc5b4996ef130f1e2f9d8`. Its full CI run [47623697579](https://github.com/code34/xonar-dgx-rust/actions/runs/47623697579) is running; workflow [47623588695](https://github.com/code34/xonar-dgx-rust/actions/runs/47623588695) is still validating the preceding GPIO/quiesce commit.

The workflow references above are historical development milestones. 0.1.14 ran on a physical DGX: stereo and virtual 7.1, live DSP acknowledgment and manual EQ were reported working. 0.1.15 failed kernel start (Kernel-PnP 411, `0x15 / 0xC00000BB`, STATUS_NOT_SUPPORTED); the installer restored ASUS but left older APO packages. 0.1.16 restores the 0.1.14 kernel source, retains EQ/limiter/Direct downmix fixes and adds verified cross-version cleanup. Physical startup and full cleanup of 0.1.16 remain unvalidated. Exact Exciter output gain is unresolved. The extended snapshot and 24-bit changes are deferred. See [GAIN-AUDIT-0.1.15.md](GAIN-AUDIT-0.1.15.md) and [PHYSICAL-TEST-PLAN.md](PHYSICAL-TEST-PLAN.md). Compilation is not a guarantee against bugchecks.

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
- CS4245 shadow storage covers register addresses 1 through 16. The driver reads the existing codec state first, changes selected registers, then writes the shadow back.
- DGX initialization sets GPIO direction, waits 2.5 seconds for anti-pop, then enables speaker output.

Sources:
- Linux PCI match and Oxygen family: https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/oxygen.c
- DG/DGX topology, codec initialization, rate programming and routing: https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/xonar_dg.c
- DGX GPIO assignments: https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/xonar_dg.h
- CS4245 register definitions and bit fields: https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/cs4245.h
- Oxygen register map and SPI transport: https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/oxygen_regs.h and https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/oxygen_io.c

The DGX model metadata has historically used the CMI8786 label, while the PCI device ID is 8788 and the driver belongs to the Oxygen family. For hardware matching, retain the exact PCI and subsystem IDs rather than relying on marketing chip names.

## Implemented Rust model

`crates/dgx-hw/src/oxygen.rs` contains side-effect-free definitions and calculations:
- Oxygen DMA base/count/period register offsets, per-channel register mapping, SPI/GPIO offsets and DGX GPIO masks;
- CS4245 register addresses and 16-register shadow range;
- SPI payload byte order and control bits;
- a platform-neutral `RegisterIo` contract and Oxygen SPI transaction engine, including 200 µs timeout handling;
- CS4245 register reads, writes and full shadow initialization (read existing registers, apply DGX overrides, write the resulting shadow);
- only the CS4245 register values explicitly overwritten by the Linux initialization (other values are retained from the codec's initial read);
- separate DAC and ADC speed/MCLK calculations, including the 50 kHz and 100 kHz boundaries;
- the DGX anti-pop GPIO plan;
- DMA ring validation and register programming: 32-bit base address, dword counts, 64-byte minimum period, distinct 16-bit stereo / 24-bit multichannel counters, channel mismatch protection and flush-bit sequencing;
- DMA prepare/interrupt-mask update, start/stop/pause/resume state transitions and current-address position reporting;
- unit tests for the calculations.

The SPI and DMA transaction engines can execute against a test/mock `RegisterIo` implementation, but there is not yet a Windows MMIO implementation. The DMA code emits the documented register writes to the abstraction and models position/state transitions; it does not allocate memory or program the physical card. The project still does not access PCI configuration space, map a BAR, perform physical port I/O, initialize the real codec, or start DMA.

## Still unknown / requiring physical-card validation

- Actual CS4245 and CS4361 silicon revisions detected at runtime.
- Exact clock source and clock stability under all rates.
- PCI BAR/resource layout as exposed on this Windows machine.
- Runtime confirmation of DMA address width/alignment, buffer constraints and interrupt behavior on the DGX revision in the user's PC.
- Supported formats/rates per endpoint as exposed by the Windows stack.
- Whether the Linux board wiring description exactly matches every DGX hardware revision.

## Evidence standard

For each claim, record source, exact DGX applicability, and confidence (confirmed, strongly supported, tentative, unknown). Do not transfer assumptions from Xonar DG, D2, DX or other Oxygen boards without checking subsystem IDs and board differences.

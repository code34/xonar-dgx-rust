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

The upstream Linux Oxygen driver identifies PCI device `13F6:8788` as the C-Media Oxygen HD family and matches ASUS subsystem `1043:8521` to the Xonar DGX model. The Linux model source documents the following DG/DGX board topology:

- Oxygen/CMI8788 controller.
- CS4245 codec connected through SPI codec-select 0.
- CS4245 handles stereo DAC/headphone output and ADC capture.
- CS4361 handles the multichannel DAC outputs.
- I2S playback routes to CS4245 and CS4361; capture returns from CS4245.
- GPIO 4 is headphone detect; GPIO 5/6 enable the ADC analog circuit; GPIO 7 switches the rear green jack; GPIO 8 enables speaker output.
- CS4245 register shadow has 17 slots, with codec registers 0x02 through 0x10 used.
- DGX initialization configures the CS4245 and applies a 2.5-second anti-pop delay before enabling output.

Sources:
- Linux PCI match and Oxygen family: https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/oxygen.c
- DG/DGX topology and codec initialization: https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/xonar_dg.c
- DGX GPIO assignments: https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/xonar_dg.h
- CS4245 register definitions: https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/cs4245.h
- Oxygen register map and SPI transport: https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/oxygen_regs.h and https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/oxygen_io.c

The upstream model labels the chip `CMI8786` in its model metadata, while the PCI ID and general Oxygen driver identify the family as CMI8788. Treat the marketing/package designation as ambiguous; the PCI identity and exact DGX subsystem match are the reliable identifiers.

## Implemented as side-effect-free Rust models

`crates/dgx-hw/src/oxygen.rs` currently contains:
- selected Oxygen register offsets used in DGX initialization;
- DGX GPIO masks;
- CS4245 register addresses;
- CS4245 SPI write packet layout (three bytes, least-significant byte first);
- the SPI control byte used by the Linux DGX path;
- initial CS4245 shadow values;
- codec speed-family selection by sample rate;
- unit tests for those pure calculations.

This is protocol modelling only. It does not access PCI configuration space, map a BAR, perform port I/O, program the SPI controller, initialize a codec, or start DMA.

## Still unknown / requiring validation on the physical card

- Actual CS4245 and CS4361 silicon revisions detected at runtime.
- Exact clock source and clock stability under all rates.
- PCI BAR/resource layout as exposed on this Windows machine.
- DMA address width, alignment, buffer constraints and interrupt behavior.
- Supported formats/rates per endpoint as exposed by the Windows stack.
- Whether the Linux board wiring description exactly matches every DGX hardware revision.

## Evidence standard

For each claim, record source, exact DGX applicability, and confidence (confirmed, strongly supported, tentative, unknown). Do not transfer assumptions from Xonar DG, D2, DX or other Oxygen boards without checking subsystem IDs and board differences.

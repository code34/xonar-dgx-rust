# CMI8788 technical datasheet notes

## Sources and scope

This note separates the C-Media silicon capabilities from the capabilities ASUS documents for the Xonar DGX board. They are not interchangeable.

Primary silicon source: C-Media, Oxygen HD CMI8788 — High Performance PCI Audio Processor, datasheet revision 1.2 (2010-04-08):
https://www.silicondevice.com/file.upload/images/Gid1506Pdf_CMI8788_Datasheet_v1.2.pdf

Board-level source: ASUS, Xonar DGX User Manual, specifications:
https://dlcdnets.asus.com/pub/ASUS/Audio_Card/Xonar_DGX/E11106_Xonar_DGX_UM_V5_web.pdf

Register-level implementation reference: upstream Linux Oxygen driver, with the Xonar DG/DGX board-specific layer:
- https://github.com/torvalds/linux/tree/master/sound/pci/oxygen
- https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/xonar_dg.c
- https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/oxygen_regs.h
- https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/oxygen_io.c

The public CMI8788 datasheet is a silicon overview, pin assignment and electrical/timing document. It does not publish the complete host register map, DMA programming model, or a full software programming guide. Those register-level details are therefore cross-checked against the Linux driver rather than attributed to the datasheet.

## Silicon capabilities stated by C-Media

The CMI8788 is a PCI 2.2 bus-master audio processor. The datasheet describes:
- PCI bus mastering and burst transfers;
- four synchronous I2S output pairs behind a flexible multichannel playback DMA and programmable channel routing;
- four I2S input pairs distributed across three recording DMA engines;
- I2S PCM transfer up to 32 bits and sample rates up to 192 kHz;
- a dedicated S/PDIF output DMA and integrated S/PDIF transmitter/receiver;
- SPI / 2-wire master control for external codecs, a separate 2-wire slave interface for an MCU, GPIO/jack-detect, EEPROM and MPU-401 UART;
- a nominal 24.576 MHz oscillator.

The datasheet's block-level description gives a maximum silicon architecture of 12 output channels and 8 input channels. It describes the multichannel output as 8 channels / 32-bit / 192 kHz, S/PDIF output as 2 channels / 32-bit / 192 kHz, and the front-panel AC'97 path as 2 channels / 16-bit / 48 kHz. The recording A/B/C paths are described as 32-bit and up to 192 kHz.

These are chip-level architectural ceilings, not a promise that every board exposes every path or rate.

## Xonar DGX board constraints

ASUS's DGX manual documents the following public endpoint capabilities:
- Analog playback: 44.1, 48 and 96 kHz, 16/24-bit, all channels.
- Analog recording: 44.1, 48 and 96 kHz, 16/24-bit.
- S/PDIF output: 44.1, 48 and 96 kHz, 16/24-bit.
- ASIO support: 44.1, 48 and 96 kHz, 16/24-bit in the published specifications.

The manual also lists the CS4245 and CS4361 DACs, and CS4245 ADC, each with a component maximum of 192 kHz / 24-bit. Component maximums do not override the board's published 96 kHz endpoint specifications.

Accordingly, the Rust protocol crate's SampleRate represents the published DGX endpoint rates, not every rate the CMI8788 silicon might theoretically process. 88.2 kHz is not listed in the cited DGX specifications and must not be advertised as supported without direct verification. Likewise, do not expose 176.4/192 kHz simply because the chip and codecs have higher theoretical limits.

## DGX signal topology

The DGX-specific Linux driver identifies this wiring:
- CMI8788 SPI codec-select 0 controls the CS4245.
- I2S playback pair 1 feeds the CS4245 (front/headphone path).
- I2S pairs 2, 3 and 4 feed the CS4361 (center/LFE, surround and front routing as configured by the board driver).
- I2S ADC input 1 receives capture from the CS4245.
- GPIO 4 is headphone detect; GPIO 5 and 6 enable the ADC analog circuit; GPIO 7 controls the rear green-jack relay; GPIO 8 enables speaker output.

This is board-specific evidence from the DG/DGX driver, not a generic CMI8788 pin assignment. GPIO use must not be generalized to other Oxygen cards.

## Consequences for this driver

1. Keep the hardware-independent Rust protocol and DSP crates free of raw pointer access and unsafe code.
2. Keep the CMI8788 register protocol separate from DGX board policy (codec routing, GPIO and anti-pop).
3. Treat the CMI8788 datasheet as authority for silicon-level interfaces and timing; use the DGX board documentation for advertised endpoints; use the Linux driver as a transparent register-level implementation reference.
4. Do not copy the silicon's 192 kHz ceiling into Windows endpoint descriptors until the board route, codec clocking, driver path and physical card have all been validated.
5. The existing mock register tests establish deterministic register sequencing only. They do not prove PCI resource mapping, DMA correctness on real hardware, audio quality or latency.

## Open verification items

- Read the Windows-exposed PCI resource list and confirm the actual BAR type, length and address at runtime before implementing MMIO.
- Cross-check all register widths, reserved bits and read/write side effects against the Linux register definitions and the chip datasheet where it contains relevant electrical timing.
- Validate DMA bus addresses, cache/coherency requirements, interrupt behavior and ring pointer semantics on the physical DGX.
- Validate the CS4245 and CS4361 clock configuration at each board-supported sample rate. The DGX Linux source warns that invalid clock ratios can mute codec outputs.

## Serial-interface electrical timing

The datasheet's 3-wire control timing table (test condition: SPI clock period 160 ns) specifies:
- SPI clock period: at least 160 ns (6.25 MHz maximum implied by that period);
- clock high and low pulse widths: at least 80 ns each;
- data setup and hold: at least 40 ns;
- clock-to-chip-enable setup interval: at least 120 ns.

The 2-wire master fast-mode table specifies a maximum SCL frequency of 400 kHz. These are electrical interface timing constraints, not the software SPI busy timeout. The Rust protocol crate now records these limits as constants so later low-level implementations can check divider and waveform choices against the silicon specification.

The datasheet's I2S timing tables are characterized at 96 kHz, MCLK = 512 × fs and 24-bit data; they include minimum MCLK period and I2S data propagation timing. This is a characterization condition, not a restriction of the broader 192 kHz architectural capability stated elsewhere in the datasheet.

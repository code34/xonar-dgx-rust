# CMI8786 technical datasheet notes

## Sources and scope

The Xonar DGX reports PCI ID `13F6:8788`, but the upstream Linux Oxygen driver identifies the DG/DGX board model's audio processor as **C-Media CMI8786**. A PCI device ID must not be treated as the silicon part number.

Primary silicon source: C-Media, Oxygen HD CMI8786, datasheet revision 0.1:
https://www.silicondevice.com/file.upload/images/Gid1496Pdf_CMI8786_Datasheet_v0_1.pdf

Board-level source: ASUS, Xonar DGX User Manual:
https://dlcdnets.asus.com/pub/ASUS/Audio_Card/Xonar_DGX/E11106_Xonar_DGX_UM_V5_web.pdf

Register-level implementation reference: upstream Linux Oxygen driver:
- https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/oxygen.c
- https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/xonar_dg.c
- https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/xonar_dg_mixer.c
- https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/oxygen_regs.h
- https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/oxygen_io.c

The CMI8786 datasheet is a silicon architecture, pin and electrical/timing document. It is not a complete host-register or DMA programming guide. It also contains an internal naming discrepancy for the recording paths (overview A/B versus block diagram C for S/PDIF). Register-level behavior is therefore cross-checked against Linux Oxygen source, but Linux remains an implementation reference rather than a silicon specification. Any undocumented register semantics remain provisional until confirmed against additional vendor documentation or controlled hardware tests.

## CMI8786 silicon capabilities

The CMI8786 datasheet describes:
- PCI 2.2 bus mastering and burst transfers;
- one multichannel playback DMA supporting up to 8 PCM channels, 24-bit, 96 kHz;
- four synchronous I2S stereo output pairs with programmable routing;
- a dedicated S/PDIF output DMA for 2 channels, up to 192 kHz;
- up to four input channels and multiple recording paths. The datasheet overview names recording DMA A/B, while its block diagram labels the S/PDIF receiver path as recording channel C. This A/B-versus-C discrepancy is unresolved; do not infer the physical DMA assignment from the overview text alone;
- I2S transfer up to 24 bits and 96 kHz;
- SPI / 2-wire codec control, GPIO/jack detect, EEPROM and MPU-401 UART;
- a nominal 24.576 MHz oscillator.

**The silicon's eight-channel playback capacity does not mean the Xonar DGX exposes 7.1 analog playback.**

## Xonar DGX board endpoint limits

ASUS describes the DGX as a 5.1-channel card. Its manual publishes analog playback and recording at 44.1, 48 and 96 kHz, 16/24-bit. The board uses:
- CS4361, a six-channel DAC, for the multichannel speaker output;
- CS4245, a stereo codec/DAC/ADC, for the headphone path and analog capture.

The upstream Linux DG/DGX model sets `dac_channels_pcm = 6`. Its board-specific routing selects the headphone DAC path or the multichannel DAC path and mutes the unused DAC groups. The headphone stereo path is therefore a separate output mode, not channels 7 and 8 of a simultaneous 7.1 analog endpoint.

## CS4245 clock-register discrepancy

Cirrus DS656F5 Figure 12 (page 29) assigns MCLK2 to digital playback/serial port 2 (DAC input) and MCLK1 to digital capture/serial port 1 (ADC output). Register 05h independently configures MCLK1 in bits 6:4 and MCLK2 in bits 2:0. The DGX Linux helper does the opposite in its rate callbacks: its DAC callback updates MCLK1, while its ADC callback updates MCLK2.

The Windows/Rust implementation now follows the component datasheet rather than copying that Linux mapping: DAC rate changes MCLK2 (mask 07h); ADC rate changes MCLK1 (mask 70h). This discrepancy needs a physical 44.1/48/96 kHz capture/playback test on the DGX before the clock path can be considered confirmed.

## Oxygen playback routing evidence

The CMI8786 datasheet confirms four synchronous I2S output pairs and programmable routing, but does not publish the host register bit layout for `PLAY_ROUTING`. The current register fields are therefore reconstructed from the Linux Oxygen `oxygen_regs.h` definitions and the DG/DGX `adjust_dg_dac_routing` callback.

The current implementation uses source selectors `0x1800` for the DGX permutation (DAC0 source 0, DAC1 source 2, DAC2 source 1, DAC3 source 0), with low-nibble mute masks `0x0E` for headphone mode and `0x01` for 5.1 speaker mode. The generic startup source order is `0xE400`. These values now replace earlier unverified literals `0x18EE`, `0x24E5` and `0x00E4`.

This is a register-level reconstruction, not a datasheet-confirmed fact. The six output channels must be identified with physical test signals before this mapping is considered validated.

For the Windows driver, advertise at most:
- stereo headphone output;
- six-channel (5.1) speaker output;
- stereo analog capture.

Do not advertise eight-channel/7.1 analog playback unless the board wiring, simultaneous DAC operation and physical outputs are independently demonstrated. The PCI device ID `13F6:8788` is not evidence of a CMI8788 chip or of 7.1 board support.

## DGX signal topology

The DGX-specific Linux driver identifies:
- SPI codec-select 0 controls the CS4245;
- I2S playback pair 1 feeds the CS4245 headphone path;
- I2S pairs 2, 3 and 4 feed the CS4361 multichannel DAC (center/LFE, surround and front routing as configured by the board driver);
- I2S ADC input 1 receives capture from the CS4245;
- GPIO 4 is headphone detect; GPIO 5/6 enable the ADC analog circuit; GPIO 7 controls the rear green-jack relay; GPIO 8 enables speaker output.

This is board-specific evidence from the DG/DGX driver. GPIO and codec routing must not be generalized to other Oxygen cards.

## Consequences for this driver

1. Use the CMI8786 datasheet for silicon architecture and timing; do not use the CMI8788 datasheet as a proxy.
2. Keep the PCI identity (`13F6:8788`) separate from the silicon model name (CMI8786).
3. Keep the board endpoint contract narrower than the silicon architecture: stereo headphone, six-channel 5.1 speaker output, stereo capture.
4. Use the DG/DGX Linux source only to fill gaps that the public datasheet does not cover; label register-level interpretations as provisional and independently test them.
5. CS4245 register 01h is read-only. Register 0Dh is read-to-clear; initialization therefore validates 01h, skips reading 0Dh, and skips writing 01h/0Dh, even though the Linux shadow helper iterates across the whole register range.
6. CS4245 DS656F5 §4.1 requires configuration while global PDN is asserted, then clearing PDN last. The driver now enforces and tests that order rather than copying the Linux write order.
7. The mock register tests establish deterministic register sequencing only. They do not prove physical DMA, interrupt behavior, audio quality or latency.

## Open verification items

- Confirm the translated BAR and interrupt descriptors on Windows before hardware access.
- Validate DMA bus addresses, cache/coherency requirements, interrupt behavior and ring pointer semantics on the physical DGX.
- Validate CS4245/CS4361 clock configuration and output routing at each supported rate.
- Verify all six speaker channels and the separate headphone mode physically; verify whether the headphone and 5.1 modes are mutually exclusive as in the Linux driver.


# WaveRT implementation status

## Implemented in source

The PortCls adapter now registers a WaveRT render/capture filter and a topology filter. The implementation is based on Microsoft's SYSVAD WaveRT sample and the upstream Linux Oxygen driver for the exact ASUS subsystem ID 1043:8521.

### Stream pins and topology

The WaveRT filter exposes:
- Pin 0: render stream input.
- Pin 1: render bridge to the topology speaker path.
- Pin 2: capture stream output.
- Pin 3: capture bridge from the topology microphone path.

The topology filter connects the render bridge to a speaker endpoint and a microphone input to the capture bridge. The topology has no standard volume/mute, jack-detection or input-source selector nodes. A bounded private KS property controls DAC attenuation, balance and mic PGA and reads four codec registers.

Render and capture have independent stream slots and can run simultaneously. The shared DMA running mask and interrupt mask are serialized with a kernel mutex; the ISR/DPC path uses the adapter spin lock when dereferencing active streams.

### Supported PCM formats (native baseline build)

| Path | Channels | Rates | Sample representation |
|---|---:|---|---|
| Headphone render | 2 | 44.1, 48, 96 kHz | PCM 16-bit; extensible 24 valid bits in a 32-bit container |
| Speaker render | 6 | 44.1, 48, 96 kHz | PCM 16-bit; extensible 24 valid bits in a 32-bit container |
| Microphone capture | 2 | 44.1, 48, 96 kHz | PCM 16-bit; extensible 24 valid bits in a 32-bit container |

Six-channel render requires the Windows `KSAUDIO_SPEAKER_5POINT1` channel mask. The route register maps Windows channel order (front L/R, center/LFE, back L/R) to the DGX's CS4361 I2S wiring. This mapping is derived from the upstream board routing and still requires a physical 5.1 channel-identification test.

The capture path is initially fixed to the CS4245's default microphone input. The CS4245 ADC and DAC speed-family/MCLK fields are updated independently through the Rust no_std FFI.

### Experimental virtual headphone build

Logical 7.1 at 48 kHz (mask 0x63f), physical stereo headphones. Early tests heard only front L/R; later lab APO registration enabled all eight virtual channels. 0.1.14 playback and manual live EQ worked. Native production registration remains unverified.

The baseline advertises 24 valid bits in a 32-bit container, not packed 24-bit. Windows exposed only 16-bit in 0.1.14. 0.1.15 changed intersection and added a read-only topology property, then failed startup. 0.1.16 restores 0.1.14 kernel source, including original intersection and four-register gain readback. The newer changes are deferred until separately isolated and retested. See [PHYSICAL-TEST-PLAN.md](PHYSICAL-TEST-PLAN.md).

### DMA and position

- Playback uses the CMI8786/Oxygen multichannel DMA engine, channel bit 0x10, with 24-bit dword counters and a 64 MiB theoretical engine limit.
- Capture uses recording DMA A, channel bit 0x01, with 16-bit dword counters and a 256 KiB engine limit.
- Both allocate contiguous, nonpaged physical pages below 4 GiB through `IPortWaveRTStream::AllocateContiguousPagesForMdl`.
- Buffer alignment accounts for page size, frame size and notification-period count.
- Playback and capture program their own base/count/period registers.
- `GetPosition` reads the controller's current DMA address register and returns the byte offset in the cyclic buffer.
- `SetState` implements STOP, ACQUIRE, PAUSE and RUN; stream teardown stops only its own DMA engine and preserves the other stream's state.
- WaveRT notification events are signalled from the serialized DPC after the matching DMA channel interrupt.

The stream does not expose a directly mapped hardware position or clock register; `GetPositionRegister` and `GetClockRegister` return `STATUS_NOT_SUPPORTED`. The miniport uses the software `GetPosition` path instead.

### Deliberate limits

- No S/PDIF playback/capture, MIDI, GPIO event controls or AC'97 path.
- No input source selector, volume/mute controls or headphone jack detection.
- PortCls D-state callbacks and software restoration of the current Oxygen/CS4245/stream configuration are implemented, but CS4361/output mute sequencing and all physical sleep/resume behavior remain unverified.
- No DSP or software resampling inside the WaveRT kernel path. The separate user-mode SFX was activated in the isolated lab via verified global registration; native production registration remains unresolved.
- No measured latency, CPU, glitch or sound-quality claims.
- Test-signed experimental builds were exercised on physical DGX hardware; clean stereo, virtual 7.1 and ASUS rollback were reported. 0.1.15 failed startup; 0.1.16 awaits physical validation. Full validation remains outstanding. Do not install unsigned artifacts or lab builds on daily-use Windows.

## Validation still required

1. Confirm the translated BAR0 and interrupt descriptors on Windows 10 22H2.
2. Test the 2-channel headphone output at all advertised rates and bit depths.
3. Identify each of the six analog output channels with a channel-test signal.
4. Test microphone capture, level, noise and clipping at all advertised rates.
5. Test simultaneous playback/capture, pause/resume, repeated stream creation and teardown.
6. Test DMA wraparound, notification cadence, long-duration playback, suspend/resume and surprise removal.
7. Run Windows driver API validation with a working ApiValidator toolchain, then test-sign and install only on a recoverable test system.

## References

- Microsoft, [WaveRT miniport driver](https://learn.microsoft.com/en-us/windows-hardware/drivers/audio/wavert-miniport-driver).
- Microsoft, [SYSVAD audio sample](https://learn.microsoft.com/en-us/windows-hardware/drivers/audio/sample-audio-drivers).
- Microsoft, [IMiniportWaveRTStream::AllocateAudioBuffer](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/portcls/nf-portcls-iminiportwavertstream-allocateaudiobuffer).
- Microsoft, [IMiniportWaveRTStreamNotification::RegisterNotificationEvent](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/portcls/nf-portcls-iminiportwavertstreamnotification-registernotificationevent).
- Linux, [oxygen_pcm.c](https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/oxygen_pcm.c), [oxygen_regs.h](https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/oxygen_regs.h), [xonar_dg.c](https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/xonar_dg.c), [xonar_dg_mixer.c](https://github.com/torvalds/linux/blob/master/sound/pci/oxygen/xonar_dg_mixer.c).

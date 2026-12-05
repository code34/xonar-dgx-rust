//! Silicon-level CMI8788 capabilities from the C-Media datasheet v1.2.
//!
//! These constants describe the controller, not the ASUS DGX endpoint contract.
//! The DGX board intentionally exposes a narrower set of rates (see SampleRate).

/// Maximum PCM word width on the CMI8788 I2S interfaces.
pub const I2S_MAX_SAMPLE_BITS: u8 = 32;
/// Maximum I2S sample rate stated in the CMI8788 datasheet.
pub const I2S_MAX_SAMPLE_RATE_HZ: u32 = 192_000;
/// Number of synchronous stereo I2S output pairs.
pub const I2S_OUTPUT_PAIRS: u8 = 4;
/// Number of I2S input pairs in the silicon block diagram.
pub const I2S_INPUT_PAIRS: u8 = 4;
/// Number of input DMA engines (recording A, B and C).
pub const RECORDING_DMA_ENGINES: u8 = 3;
/// Maximum input channels described by the chip overview.
pub const MAX_INPUT_CHANNELS: u8 = 8;
/// Multichannel playback DMA width.
pub const MULTICHANNEL_PLAYBACK_CHANNELS: u8 = 8;
/// Dedicated S/PDIF output DMA channel count.
pub const SPDIF_OUTPUT_CHANNELS: u8 = 2;
/// Nominal oscillator frequency described by C-Media.
pub const NOMINAL_OSCILLATOR_HZ: u32 = 24_576_000;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn datasheet_architecture_limits_are_consistent() {
        assert_eq!(I2S_OUTPUT_PAIRS * 2, MULTICHANNEL_PLAYBACK_CHANNELS);
        assert_eq!(I2S_INPUT_PAIRS * 2, MAX_INPUT_CHANNELS);
        assert_eq!(I2S_MAX_SAMPLE_BITS, 32);
        assert_eq!(I2S_MAX_SAMPLE_RATE_HZ, 192_000);
        assert_eq!(RECORDING_DMA_ENGINES, 3);
        assert_eq!(SPDIF_OUTPUT_CHANNELS, 2);
        assert_eq!(NOMINAL_OSCILLATOR_HZ, 24_576_000);
    }
}

//! Silicon-level CMI8786 capabilities from the C-Media datasheet revision 0.1.
//!
//! These are chip limits, not the ASUS Xonar DGX board's exposed endpoint
//! contract. The DGX Linux model advertises six-channel PCM playback; ASUS
//! specifies a 5.1 analog endpoint. Do not expose eight-channel output merely
//! because the CMI8786 playback DMA can carry eight channels.

/// Maximum PCM width on the CMI8786 I2S interfaces.
pub const I2S_MAX_SAMPLE_BITS: u8 = 24;
/// Maximum I2S sample rate stated in the CMI8786 datasheet.
pub const I2S_MAX_SAMPLE_RATE_HZ: u32 = 96_000;
/// Number of synchronous stereo I2S output pairs.
pub const I2S_OUTPUT_PAIRS: u8 = 4;
/// Number of synchronous stereo I2S input pairs.
pub const I2S_INPUT_PAIRS: u8 = 1;
/// Recording DMA engines (I2S capture A and S/PDIF capture B).
pub const RECORDING_DMA_ENGINES: u8 = 2;
/// Total capture channels across I2S and S/PDIF input paths.
pub const MAX_INPUT_CHANNELS: u8 = 4;
/// CMI8786 multichannel playback DMA capacity (not the DGX board endpoint).
pub const MULTICHANNEL_PLAYBACK_CHANNELS: u8 = 8;
/// Dedicated S/PDIF output DMA channel count.
pub const SPDIF_OUTPUT_CHANNELS: u8 = 2;
/// Nominal oscillator frequency described by C-Media.
pub const NOMINAL_OSCILLATOR_HZ: u32 = 24_576_000;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cmi8786_datasheet_architecture_is_consistent() {
        assert_eq!(I2S_OUTPUT_PAIRS * 2, MULTICHANNEL_PLAYBACK_CHANNELS);
        assert_eq!(
            I2S_INPUT_PAIRS * 2 + SPDIF_OUTPUT_CHANNELS,
            MAX_INPUT_CHANNELS
        );
        assert_eq!(I2S_MAX_SAMPLE_BITS, 24);
        assert_eq!(I2S_MAX_SAMPLE_RATE_HZ, 96_000);
        assert_eq!(RECORDING_DMA_ENGINES, 2);
        assert_eq!(NOMINAL_OSCILLATOR_HZ, 24_576_000);
    }
}

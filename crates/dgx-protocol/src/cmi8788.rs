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
/// Minimum SPI clock cycle time in the datasheet's 3-wire timing table.
pub const SPI_MIN_CLOCK_PERIOD_NS: u16 = 160;
/// Minimum SPI high and low pulse widths.
pub const SPI_MIN_HIGH_LOW_NS: u8 = 80;
/// Minimum SPI data setup and hold times.
pub const SPI_DATA_SETUP_HOLD_NS: u8 = 40;
/// Minimum clock-to-chip-enable deassertion setup interval.
pub const SPI_CEN_SETUP_NS: u16 = 120;
/// Maximum 2-wire master clock frequency in fast mode.
pub const TWO_WIRE_MAX_CLOCK_HZ: u32 = 400_000;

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
        assert_eq!(SPI_MIN_CLOCK_PERIOD_NS, 160);
        assert_eq!(SPI_MIN_HIGH_LOW_NS, 80);
        assert_eq!(SPI_DATA_SETUP_HOLD_NS, 40);
        assert_eq!(SPI_CEN_SETUP_NS, 120);
        assert_eq!(TWO_WIRE_MAX_CLOCK_HZ, 400_000);
    }
}

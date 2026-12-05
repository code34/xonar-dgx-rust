//! Verified, side-effect-free description of the CMI8788/Oxygen and Xonar DGX controls.
//!
//! Register offsets and board wiring are transcribed from the Linux kernel's
//! GPL-2.0-only Oxygen/Xonar DGX driver as hardware documentation. This module
//! performs no port I/O, PCI access, DMA setup, or device initialization.
//! Reference: https://github.com/torvalds/linux/tree/master/sound/pci/oxygen

/// CMI8788 register offsets used by the DGX bring-up path.
pub mod reg {
    pub const DMA_STATUS: u8 = 0x40;
    pub const DMA_PAUSE: u8 = 0x41;
    pub const DMA_RESET: u8 = 0x42;
    pub const PLAY_CHANNELS: u8 = 0x43;
    pub const INTERRUPT_MASK: u8 = 0x44;
    pub const FUNCTION: u8 = 0x50;
    pub const SPI_CONTROL: u8 = 0x98;
    pub const SPI_DATA1: u8 = 0x99;
    pub const SPI_DATA2: u8 = 0x9A;
    pub const SPI_DATA3: u8 = 0x9B;
    pub const GPIO_DATA: u8 = 0xA6;
    pub const GPIO_CONTROL: u8 = 0xA8;
    pub const PLAY_ROUTING: u8 = 0xC0;
    pub const REVISION: u8 = 0xE6;
}

/// DGX GPIO assignments documented by the Linux model driver.
pub mod gpio {
    pub const HP_DETECT: u16 = 0x0010;
    pub const INPUT_ROUTE: u16 = 0x0060;
    pub const HP_REAR: u16 = 0x0080;
    pub const OUTPUT_ENABLE: u16 = 0x0100;
}

/// CS4245 register addresses. Register zero is not part of the shadow array.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Cs4245Register {
    PowerControl = 0x02,
    DacControl1 = 0x03,
    AdcControl = 0x04,
    MclkFrequency = 0x05,
    SignalSelect = 0x06,
    PgaBControl = 0x07,
    PgaAControl = 0x08,
    AnalogInput = 0x09,
    DacAControl = 0x0A,
    DacBControl = 0x0B,
    DacControl2 = 0x0C,
    InterruptStatus = 0x0D,
    InterruptMask = 0x0E,
    InterruptModeMsb = 0x0F,
    InterruptModeLsb = 0x10,
}

/// Three-byte SPI write payload, in the order written to OXYGEN_SPI_DATA1..3.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cs4245Write {
    pub bytes: [u8; 3],
}

impl Cs4245Write {
    pub const fn new(register: Cs4245Register, value: u8) -> Self {
        Self {
            bytes: [value, register as u8, 0x9E],
        }
    }

    /// Packed little-endian payload expected by the Oxygen SPI data registers.
    pub const fn packed(self) -> u32 {
        self.bytes[0] as u32
            | ((self.bytes[1] as u32) << 8)
            | ((self.bytes[2] as u32) << 16)
    }
}

/// SPI control value for the DGX's CS4245, as used by the Linux driver.
pub const CS4245_SPI_CONTROL: u8 = 0x01 | 0x02 | 0x0C | 0x80;
pub const CS4245_SPI_ADDRESS_WRITE: u8 = 0x9E;

/// Register writes used to initialize the DGX's CS4245 codec.
pub const fn cs4245_initialization_writes() -> [Cs4245Write; 10] {
    let shadow = cs4245_initial_shadow();
    [
        Cs4245Write::new(Cs4245Register::PowerControl, shadow[0x02]),
        Cs4245Write::new(Cs4245Register::SignalSelect, shadow[0x06]),
        Cs4245Write::new(Cs4245Register::DacControl1, shadow[0x03]),
        Cs4245Write::new(Cs4245Register::DacControl2, shadow[0x0C]),
        Cs4245Write::new(Cs4245Register::AdcControl, shadow[0x04]),
        Cs4245Write::new(Cs4245Register::AnalogInput, shadow[0x09]),
        Cs4245Write::new(Cs4245Register::PgaBControl, shadow[0x07]),
        Cs4245Write::new(Cs4245Register::PgaAControl, shadow[0x08]),
        Cs4245Write::new(Cs4245Register::DacAControl, shadow[0x0A]),
        Cs4245Write::new(Cs4245Register::DacBControl, shadow[0x0B]),
    ]
}

/// Safe description of the board's documented anti-pop startup sequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DgxPowerOnPlan {
    pub gpio_direction: u16,
    pub gpio_data_after_anti_pop: u16,
    pub anti_pop_delay_ms: u16,
}

pub const DGX_POWER_ON_PLAN: DgxPowerOnPlan = DgxPowerOnPlan {
    gpio_direction: gpio::OUTPUT_ENABLE | gpio::HP_REAR | gpio::INPUT_ROUTE,
    gpio_data_after_anti_pop: gpio::OUTPUT_ENABLE | gpio::INPUT_ROUTE,
    anti_pop_delay_ms: 2_500,
};

/// Initial CS4245 shadow values used by the DG/DGX driver.
/// Index 0 is intentionally unused; indexes 1..=16 are codec registers.
pub const fn cs4245_initial_shadow() -> [u8; 17] {
    let mut shadow = [0; 17];
    shadow[0x02] = 0x00; // power control: powered up
    shadow[0x06] = 0x21; // DAC output selected, asynchronous mode
    shadow[0x03] = 0x00; // single-speed, left-justified DAC
    shadow[0x0C] = 0xE0; // soft ramp, zero-cross, inverted DAC output
    shadow[0x04] = 0x00; // single-speed, left-justified ADC
    shadow[0x09] = 0x18; // soft PGA ramp and zero-cross
    shadow[0x07] = 0x00;
    shadow[0x08] = 0x00;
    shadow[0x0A] = 0x08; // headphone DAC channel A initial attenuation
    shadow[0x0B] = 0x08; // headphone DAC channel B initial attenuation
    shadow
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodecSpeed {
    Single,
    Double,
    Quad,
}

/// CS4245 clock family selection used for both ADC and DAC.
pub const fn codec_speed_for_rate(rate_hz: u32) -> Option<CodecSpeed> {
    if rate_hz == 0 {
        None
    } else if rate_hz <= 50_000 {
        Some(CodecSpeed::Single)
    } else if rate_hz <= 100_000 {
        Some(CodecSpeed::Double)
    } else if rate_hz <= 200_000 {
        Some(CodecSpeed::Quad)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dgx_gpio_masks_match_board_driver() {
        assert_eq!(gpio::HP_DETECT, 0x0010);
        assert_eq!(gpio::INPUT_ROUTE, 0x0060);
        assert_eq!(gpio::HP_REAR, 0x0080);
        assert_eq!(gpio::OUTPUT_ENABLE, 0x0100);
    }

    #[test]
    fn cs4245_write_is_lsb_first_and_has_expected_address() {
        let write = Cs4245Write::new(Cs4245Register::DacControl2, 0xE0);
        assert_eq!(write.bytes, [0xE0, 0x0C, 0x9E]);
        assert_eq!(write.packed(), 0x9E0CE0);
        assert_eq!(CS4245_SPI_CONTROL, 0x8F);
    }

    #[test]
    fn initial_codec_shadow_contains_safe_documented_defaults() {
        let shadow = cs4245_initial_shadow();
        assert_eq!(shadow[0x02], 0x00);
        assert_eq!(shadow[0x06], 0x21);
        assert_eq!(shadow[0x0C], 0xE0);
        assert_eq!(shadow[0x0A], 0x08);
        assert_eq!(shadow[0x0B], 0x08);
    }

    #[test]
    fn startup_plan_matches_documented_anti_pop_sequence() {
        assert_eq!(DGX_POWER_ON_PLAN.gpio_direction, 0x01E0);
        assert_eq!(DGX_POWER_ON_PLAN.gpio_data_after_anti_pop, 0x0160);
        assert_eq!(DGX_POWER_ON_PLAN.anti_pop_delay_ms, 2_500);
        let writes = cs4245_initialization_writes();
        assert_eq!(writes.len(), 10);
        assert_eq!(writes[1].bytes, [0x21, 0x06, 0x9E]);
        assert_eq!(writes[3].bytes, [0xE0, 0x0C, 0x9E]);
    }

    #[test]
    fn codec_speed_boundaries_are_explicit() {
        assert_eq!(codec_speed_for_rate(44_100), Some(CodecSpeed::Single));
        assert_eq!(codec_speed_for_rate(96_000), Some(CodecSpeed::Double));
        assert_eq!(codec_speed_for_rate(192_000), Some(CodecSpeed::Quad));
        assert_eq!(codec_speed_for_rate(0), None);
        assert_eq!(codec_speed_for_rate(384_000), None);
    }
}

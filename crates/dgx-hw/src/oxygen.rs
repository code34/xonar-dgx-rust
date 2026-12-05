//! Side-effect-free register and codec protocol model for the Xonar DGX.
//!
//! Register definitions are cross-checked against the Linux kernel's
//! Oxygen/Xonar DGX implementation. This module does not perform hardware I/O.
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

pub mod gpio {
    pub const HP_DETECT: u16 = 0x0010;
    pub const INPUT_ROUTE: u16 = 0x0060;
    pub const HP_REAR: u16 = 0x0080;
    pub const OUTPUT_ENABLE: u16 = 0x0100;
}

/// CS4245 register addresses. The codec shadow spans addresses 1 through 16.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Cs4245Register {
    ChipId = 0x01,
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

pub const CS4245_SHADOW_FIRST_REGISTER: u8 = 0x01;
pub const CS4245_SHADOW_LAST_REGISTER: u8 = 0x10;
pub const CS4245_SHADOW_REGISTER_COUNT: usize = 16;
pub const CS4245_SPI_ADDRESS_WRITE: u8 = 0x9E;

/// SPI control bits used by the Linux DGX path:
/// trigger | 3-byte transfer | clock divisor 1280 | latch clock high.
pub const CS4245_SPI_CONTROL: u8 = 0x01 | 0x02 | 0x0C | 0x80;

/// Three-byte SPI payload in the order placed in Oxygen SPI_DATA1..3.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cs4245Write {
    pub bytes: [u8; 3],
}

impl Cs4245Write {
    pub const fn new(register: Cs4245Register, value: u8) -> Self {
        Self {
            bytes: [value, register as u8, CS4245_SPI_ADDRESS_WRITE],
        }
    }

    /// The three payload bytes packed into the low 24 bits.
    pub const fn packed(self) -> u32 {
        self.bytes[0] as u32
            | ((self.bytes[1] as u32) << 8)
            | ((self.bytes[2] as u32) << 16)
    }
}

/// Values explicitly overwritten by the Linux DG/DGX CS4245 initialization.
/// None means the value is first read from the codec and retained in shadow.
pub const fn cs4245_initial_overrides() -> [Option<u8>; 17] {
    let mut values = [None; 17];
    values[0x02] = Some(0x00); // power up codec internals
    values[0x03] = Some(0x00); // single-speed, left-justified DAC
    values[0x04] = Some(0x00); // single-speed, left-justified ADC
    values[0x06] = Some(0x21); // DAC output, asynchronous mode
    values[0x07] = Some(0x00); // PGA B gain
    values[0x08] = Some(0x00); // PGA A gain
    values[0x09] = Some(0x18); // PGA soft ramp and zero-cross
    values[0x0A] = Some(0x08); // DAC channel A attenuation
    values[0x0B] = Some(0x08); // DAC channel B attenuation
    values[0x0C] = Some(0xE0); // DAC soft ramp, zero-cross, inverted output
    values
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodecSpeed {
    Single,
    Double,
    Quad,
}

/// CS4245 speed family selection. This is a clock-mode calculation, not
/// a statement that every non-zero sample rate is supported by the whole card.
pub const fn codec_speed_for_rate(rate_hz: u32) -> Option<CodecSpeed> {
    if rate_hz == 0 {
        None
    } else if rate_hz <= 50_000 {
        Some(CodecSpeed::Single)
    } else if rate_hz <= 100_000 {
        Some(CodecSpeed::Double)
    } else {
        Some(CodecSpeed::Quad)
    }
}

const fn speed_bits(speed: CodecSpeed) -> u8 {
    match speed {
        CodecSpeed::Single => 0x00,
        CodecSpeed::Double => 0x40,
        CodecSpeed::Quad => 0x80,
    }
}

/// Update DAC speed bits (0xC0) and MCLK1 selector (0x70).
pub const fn configure_dac_clock(
    current_dac_control: u8,
    current_mclk: u8,
    rate_hz: u32,
) -> Option<(u8, u8)> {
    let speed = match codec_speed_for_rate(rate_hz) {
        Some(speed) => speed,
        None => return None,
    };
    let mclk1 = if rate_hz <= 100_000 { 0x00 } else { 0x20 };
    Some((
        (current_dac_control & !0xC0) | speed_bits(speed),
        (current_mclk & !0x70) | mclk1,
    ))
}

/// Update ADC speed bits (0xC0) and MCLK2 selector (0x07).
pub const fn configure_adc_clock(
    current_adc_control: u8,
    current_mclk: u8,
    rate_hz: u32,
) -> Option<(u8, u8)> {
    let speed = match codec_speed_for_rate(rate_hz) {
        Some(speed) => speed,
        None => return None,
    };
    let mclk2 = if rate_hz <= 100_000 { 0x00 } else { 0x02 };
    Some((
        (current_adc_control & !0xC0) | speed_bits(speed),
        (current_mclk & !0x07) | mclk2,
    ))
}

/// DGX GPIO and anti-pop sequence documented by the Linux model driver.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spi_write_packet_matches_wire_order() {
        let write = Cs4245Write::new(Cs4245Register::DacControl2, 0xE0);
        assert_eq!(write.bytes, [0xE0, 0x0C, 0x9E]);
        assert_eq!(write.packed(), 0x9E0CE0);
        assert_eq!(CS4245_SPI_CONTROL, 0x8F);
    }

    #[test]
    fn initialization_only_overrides_documented_registers() {
        let values = cs4245_initial_overrides();
        assert_eq!(values.len(), 17);
        assert_eq!(values[0x02], Some(0x00));
        assert_eq!(values[0x03], Some(0x00));
        assert_eq!(values[0x04], Some(0x00));
        assert_eq!(values[0x06], Some(0x21));
        assert_eq!(values[0x0C], Some(0xE0));
        assert_eq!(values[0x01], None);
        assert_eq!(values[0x05], None);
        assert_eq!(values[0x0D], None);
    }

    #[test]
    fn codec_shadow_covers_registers_one_through_sixteen() {
        assert_eq!(CS4245_SHADOW_FIRST_REGISTER, 1);
        assert_eq!(CS4245_SHADOW_LAST_REGISTER, 16);
        assert_eq!(CS4245_SHADOW_REGISTER_COUNT, 16);
    }

    #[test]
    fn dac_clock_matches_linux_mode_and_mclk_selection() {
        assert_eq!(configure_dac_clock(0x13, 0xA5, 44_100), Some((0x13, 0x85)));
        assert_eq!(configure_dac_clock(0x13, 0xA5, 96_000), Some((0x53, 0x85)));
        assert_eq!(configure_dac_clock(0x13, 0xA5, 192_000), Some((0x93, 0xA5)));
        assert_eq!(configure_dac_clock(0x13, 0xA5, 0), None);
    }

    #[test]
    fn adc_clock_matches_linux_mode_and_mclk_selection() {
        assert_eq!(configure_adc_clock(0x11, 0xA5, 44_100), Some((0x11, 0xA0)));
        assert_eq!(configure_adc_clock(0x11, 0xA5, 96_000), Some((0x51, 0xA0)));
        assert_eq!(configure_adc_clock(0x11, 0xA5, 192_000), Some((0x91, 0xA2)));
        assert_eq!(configure_adc_clock(0x11, 0xA5, 0), None);
    }

    #[test]
    fn power_on_plan_matches_dgx_gpio_sequence() {
        assert_eq!(gpio::HP_DETECT, 0x0010);
        assert_eq!(DGX_POWER_ON_PLAN.gpio_direction, 0x01E0);
        assert_eq!(DGX_POWER_ON_PLAN.gpio_data_after_anti_pop, 0x0160);
        assert_eq!(DGX_POWER_ON_PLAN.anti_pop_delay_ms, 2_500);
    }
}

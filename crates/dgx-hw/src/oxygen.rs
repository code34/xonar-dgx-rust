//! Side-effect-free register and codec protocol model for the Xonar DGX.
//!
//! Register definitions are cross-checked against the Linux kernel's
//! Oxygen/Xonar DGX implementation. This module does not perform hardware I/O.

pub mod reg {
    pub const DMA_A_ADDRESS: u8 = 0x00;
    pub const DMA_A_COUNT: u8 = 0x04;
    pub const DMA_A_TCOUNT: u8 = 0x06;
    pub const DMA_B_ADDRESS: u8 = 0x08;
    pub const DMA_B_COUNT: u8 = 0x0C;
    pub const DMA_B_TCOUNT: u8 = 0x0E;
    pub const DMA_C_ADDRESS: u8 = 0x10;
    pub const DMA_C_COUNT: u8 = 0x14;
    pub const DMA_C_TCOUNT: u8 = 0x16;
    pub const DMA_SPDIF_ADDRESS: u8 = 0x18;
    pub const DMA_SPDIF_COUNT: u8 = 0x1C;
    pub const DMA_SPDIF_TCOUNT: u8 = 0x1E;
    pub const DMA_MULTICH_ADDRESS: u8 = 0x20;
    pub const DMA_MULTICH_COUNT: u8 = 0x24;
    pub const DMA_MULTICH_TCOUNT: u8 = 0x28;
    pub const DMA_AC97_ADDRESS: u8 = 0x30;
    pub const DMA_AC97_COUNT: u8 = 0x34;
    pub const DMA_AC97_TCOUNT: u8 = 0x36;
    pub const DMA_STATUS: u8 = 0x40;
    pub const DMA_PAUSE: u8 = 0x41;
    pub const PLAY_CHANNELS: u8 = 0x43;
    pub const INTERRUPT_MASK: u8 = 0x44;
    pub const MISC: u8 = 0x48;
    pub const REC_FORMAT: u8 = 0x4A;
    pub const PLAY_FORMAT: u8 = 0x4B;
    pub const REC_CHANNELS: u8 = 0x4C;
    pub const FUNCTION: u8 = 0x50;
    pub const I2S_MULTICH_FORMAT: u8 = 0x60;
    pub const I2S_A_FORMAT: u8 = 0x62;
    pub const REC_ROUTING: u8 = 0xC2;
    pub const ADC_MONITOR: u8 = 0xC3;
    pub const A_MONITOR_ROUTING: u8 = 0xC4;
    pub const DMA_RESET: u8 = 0x42;
    pub const INTERRUPT_STATUS: u8 = 0x46;
    pub const SPI_CONTROL: u8 = 0x98;
    pub const SPI_DATA1: u8 = 0x99;
    pub const SPI_DATA2: u8 = 0x9A;
    pub const SPI_DATA3: u8 = 0x9B;
    pub const GPIO_DATA: u8 = 0xA6;
    pub const GPIO_CONTROL: u8 = 0xA8;
    pub const PLAY_ROUTING: u8 = 0xC0;
    pub const REVISION: u8 = 0xE6;
    pub const DMA_FLUSH: u8 = 0xE1;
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
pub const CS4245_SPI_ADDRESS_READ: u8 = 0x9F;
pub const CS4245_SPI_CONTROL_READ: u8 = CS4245_SPI_CONTROL & !SPI_DATA_LENGTH_3;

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
        self.bytes[0] as u32 | ((self.bytes[1] as u32) << 8) | ((self.bytes[2] as u32) << 16)
    }
}

pub const SPI_BUSY: u8 = 0x01;
pub const SPI_DATA_LENGTH_3: u8 = 0x02;
pub const SPI_WAIT_ATTEMPTS: u8 = 50;
pub const SPI_WAIT_DELAY_US: u32 = 4;
/// Guard between completed codec writes, matching the vendor's 10 us interval.
pub const CS4245_WRITE_GUARD_US: u32 = 10;

/// Minimal register access contract implemented by the eventual Windows PCI layer.
pub trait RegisterIo {
    fn read8(&mut self, register: u8) -> u8;
    fn read32(&mut self, register: u8) -> u32;
    fn write8(&mut self, register: u8, value: u8);
    fn write16(&mut self, register: u8, value: u16);
    fn write32(&mut self, register: u8, value: u32);
    fn delay_us(&mut self, microseconds: u32);
    fn delay_ms(&mut self, milliseconds: u32);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpiError {
    Timeout,
    UnexpectedDeviceId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DmaTrigger {
    Start,
    Stop,
    Pause,
    Resume,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DmaPositionError {
    EngineChannelMismatch,
    OutsideBuffer,
}

/// Oxygen SPI transaction sequencing, separated from platform-specific MMIO.
pub struct OxygenController<I> {
    io: I,
}

impl<I: RegisterIo> OxygenController<I> {
    pub const fn new(io: I) -> Self {
        Self { io }
    }

    pub fn write_spi(&mut self, control: u8, data: u32) -> Result<(), SpiError> {
        // Do not overwrite SPI_DATA while an earlier transaction is active.
        // This also protects a retry after a previous completion timeout.
        let mut idle = false;
        for _ in 0..SPI_WAIT_ATTEMPTS {
            if self.io.read8(reg::SPI_CONTROL) & SPI_BUSY == 0 {
                idle = true;
                break;
            }
            self.io.delay_us(SPI_WAIT_DELAY_US);
        }
        if !idle {
            return Err(SpiError::Timeout);
        }
        self.io.write8(reg::SPI_DATA1, data as u8);
        self.io.write8(reg::SPI_DATA2, (data >> 8) as u8);
        if control & SPI_DATA_LENGTH_3 != 0 {
            self.io.write8(reg::SPI_DATA3, (data >> 16) as u8);
        }
        self.io.write8(reg::SPI_CONTROL, control);

        for _ in 0..SPI_WAIT_ATTEMPTS {
            self.io.delay_us(SPI_WAIT_DELAY_US);
            if self.io.read8(reg::SPI_CONTROL) & SPI_BUSY == 0 {
                return Ok(());
            }
        }
        Err(SpiError::Timeout)
    }

    pub fn read_cs4245_register(&mut self, register: Cs4245Register) -> Result<u8, SpiError> {
        let control = CS4245_SPI_CONTROL_READ;
        self.write_spi(
            control,
            (u32::from(CS4245_SPI_ADDRESS_WRITE) << 8) | u32::from(register as u8),
        )?;
        self.write_spi(control, u32::from(CS4245_SPI_ADDRESS_READ) << 8)?;
        Ok(self.io.read8(reg::SPI_DATA1))
    }

    pub fn write_cs4245_register(
        &mut self,
        register: Cs4245Register,
        value: u8,
    ) -> Result<(), SpiError> {
        self.write_spi(
            CS4245_SPI_CONTROL,
            Cs4245Write::new(register, value).packed(),
        )?;
        // Completion of the controller transfer is not the same as the
        // codec settling interval. Do not write another register immediately.
        self.io.delay_us(CS4245_WRITE_GUARD_US);
        Ok(())
    }

    /// Reapply the requested DAC attenuation while the physical output is muted.
    /// No gain above unity and no modification of the microphone PGA or routing.
    /// A failed transaction or mismatching register readback keeps the caller muted.
    pub fn reapply_headphone_dac(&mut self, mode: u32, balance: u32) -> bool {
        if mode > 3 || balance > 48 {
            return false;
        }
        let (a, b) = headphone_dac_pair(mode, balance);
        self.write_cs4245_register(Cs4245Register::DacAControl, a)
            .is_ok()
            && self
                .write_cs4245_register(Cs4245Register::DacBControl, b)
                .is_ok()
            && self.read_cs4245_register(Cs4245Register::DacAControl) == Ok(a)
            && self.read_cs4245_register(Cs4245Register::DacBControl) == Ok(b)
    }

    /// Apply both DAC attenuations using the DS656F5 Freeze latch.
    /// Caller serializes codec access, at PASSIVE_LEVEL. Keep the hardware
    /// soft ramp active, but remove zero-cross gating so a sustained signal
    /// cannot stall the gain transition. No analog switch, boost or DMA reset.
    pub fn commit_headphone_dac(&mut self, mode:u32, balance:u32)->bool {
        if mode>3 || balance>48{return false;}
        let (a,b)=headphone_dac_pair(mode,balance);
        self.commit_dac_pair(a,b)
    }

    /// Internal bounded register transaction; also permits restoring the exact
    /// previous attenuation pair. Never writes the microphone PGA.
    pub fn commit_dac_pair(&mut self,a:u8,b:u8)->bool {
        use Cs4245Register::{ChipId,PowerControl,DacControl2,DacAControl,DacBControl};
        let Ok(id)=self.read_cs4245_register(ChipId) else{return false;};
        let Ok(power)=self.read_cs4245_register(PowerControl) else{return false;};
        // A pre-existing freeze or power-down is an error, not permission to
        // commit another transaction's pending ADC/mute settings.
        if id&0xf0!=0xc0 || power&0x83!=0{return false;}
        let Ok(control)=self.read_cs4245_register(DacControl2) else{return false;};
        let Ok(old_a)=self.read_cs4245_register(DacAControl) else{return false;};
        let Ok(old_b)=self.read_cs4245_register(DacBControl) else{return false;};
        let ramp=(control&!0xc0)|0x80;
        let ok=self.write_cs4245_register(DacControl2,ramp).is_ok()
            && self.read_cs4245_register(DacControl2)==Ok(ramp)
            && self.write_cs4245_register(PowerControl,power|0x80).is_ok()
            && self.read_cs4245_register(PowerControl)==Ok(power|0x80)
            && self.write_cs4245_register(DacAControl,a).is_ok()
            && self.write_cs4245_register(DacBControl,b).is_ok()
            && self.read_cs4245_register(DacAControl)==Ok(a)
            && self.read_cs4245_register(DacBControl)==Ok(b)
            && self.write_cs4245_register(PowerControl,power).is_ok()
            && self.read_cs4245_register(PowerControl)==Ok(power);
        if ok {
            // 1 dB per eight LRCKs; even a full 127.5 dB sweep needs <22 ms
            // at 48 kHz. A 30 ms guard is outside the real-time path.
            self.io.delay_ms(30);
            if self.read_cs4245_register(DacAControl)==Ok(a)
                && self.read_cs4245_register(DacBControl)==Ok(b)
                && self.read_cs4245_register(PowerControl)==Ok(power)
                && self.read_cs4245_register(DacControl2)==Ok(ramp){return true;}
        }
        // Attempt a stereo rollback; always attempt to release the freeze.
        // On any bus failure report failure, never claim hardware gain applied.
        let _=self.write_cs4245_register(PowerControl,power|0x80);
        let _=self.write_cs4245_register(DacAControl,old_a);
        let _=self.write_cs4245_register(DacBControl,old_b);
        let _=self.write_cs4245_register(PowerControl,power);
        let _=self.write_cs4245_register(DacControl2,control);
        false
    }

    /// Bounded input selector only: rear microphone = 0, front panel = 2.
    /// Caller must serialize SPI with stream/power changes and stop capture.
    pub fn select_microphone(&mut self, front: bool) -> bool {
        let reg = Cs4245Register::AnalogInput;
        let Ok(old) = self.read_cs4245_register(reg) else { return false };
        let next = (old & !7) | if front { 2 } else { 0 };
        if old == next {
            return true;
        }
        if self.write_cs4245_register(reg, next).is_ok()
            && self.read_cs4245_register(reg) == Ok(next)
        {
            return true;
        }
        let _ = self.write_cs4245_register(reg, old);
        false
    }

    pub fn program_dma(
        &mut self,
        channel: DmaChannel,
        config: DmaTransferConfig,
    ) -> Result<(), DmaConfigError> {
        if channel.engine() != config.engine {
            return Err(DmaConfigError::EngineChannelMismatch);
        }
        let registers = channel.registers();
        self.io.write32(registers.base_address, config.base_address);
        match config.engine {
            DmaEngine::Stereo => {
                self.io.write16(
                    registers.buffer_count,
                    config.buffer_count_dwords_minus_one as u16,
                );
                self.io.write16(
                    registers.period_count,
                    config.period_count_dwords_minus_one as u16,
                );
            }
            DmaEngine::Multichannel => {
                self.io
                    .write32(registers.buffer_count, config.buffer_count_dwords_minus_one);
                self.io
                    .write32(registers.period_count, config.period_count_dwords_minus_one);
            }
        }
        Ok(())
    }

    /// Toggle the selected DMA channel's flush bit, as the upstream prepare path does.
    pub fn flush_dma(&mut self, channel: DmaChannel) {
        let mask = channel.channel_mask();
        let current = self.io.read8(reg::DMA_FLUSH);
        self.io.write8(reg::DMA_FLUSH, current | mask);
        let current = self.io.read8(reg::DMA_FLUSH);
        self.io.write8(reg::DMA_FLUSH, current & !mask);
    }

    /// Prepare a DMA channel and return the updated shared interrupt mask.
    pub fn prepare_dma(
        &mut self,
        channel: DmaChannel,
        no_period_wakeup: bool,
        current_interrupt_mask: u16,
    ) -> u16 {
        self.flush_dma(channel);
        let mask = u16::from(channel.channel_mask());
        let next_mask = if no_period_wakeup {
            current_interrupt_mask & !mask
        } else {
            current_interrupt_mask | mask
        };
        self.io.write16(reg::INTERRUPT_MASK, next_mask);
        next_mask
    }

    /// Update the running/paused state for a DMA channel.
    /// The caller owns the shared running mask, as the Linux driver does.
    pub fn trigger_dma(
        &mut self,
        channel: DmaChannel,
        trigger: DmaTrigger,
        current_running_mask: u8,
    ) -> u8 {
        let mask = channel.channel_mask();
        match trigger {
            DmaTrigger::Start => {
                let next_mask = current_running_mask | mask;
                self.io.write8(reg::DMA_STATUS, next_mask);
                next_mask
            }
            DmaTrigger::Stop => {
                let next_mask = current_running_mask & !mask;
                self.io.write8(reg::DMA_STATUS, next_mask);
                next_mask
            }
            DmaTrigger::Pause => {
                let current = self.io.read8(reg::DMA_PAUSE);
                self.io.write8(reg::DMA_PAUSE, current | mask);
                current_running_mask
            }
            DmaTrigger::Resume => {
                let current = self.io.read8(reg::DMA_PAUSE);
                self.io.write8(reg::DMA_PAUSE, current & !mask);
                current_running_mask
            }
        }
    }

    /// Return the current DMA pointer as a byte offset from the ring-buffer base.
    pub fn dma_position_bytes(
        &mut self,
        channel: DmaChannel,
        config: DmaTransferConfig,
    ) -> Result<u32, DmaPositionError> {
        if channel.engine() != config.engine {
            return Err(DmaPositionError::EngineChannelMismatch);
        }
        let current_address = self.io.read32(channel.registers().base_address);
        let offset = current_address.wrapping_sub(config.base_address);
        if offset >= config.buffer_bytes {
            return Err(DmaPositionError::OutsideBuffer);
        }
        Ok(offset)
    }

    pub fn into_inner(self) -> I {
        self.io
    }
}

// Readable shadow registers, excluding 0Dh: reading Interrupt Status clears
// its latched event flags, so initialization must not consume diagnostics.
pub const CS4245_REGISTERS: [Cs4245Register; 15] = [
    Cs4245Register::ChipId,
    Cs4245Register::PowerControl,
    Cs4245Register::DacControl1,
    Cs4245Register::AdcControl,
    Cs4245Register::MclkFrequency,
    Cs4245Register::SignalSelect,
    Cs4245Register::PgaBControl,
    Cs4245Register::PgaAControl,
    Cs4245Register::AnalogInput,
    Cs4245Register::DacAControl,
    Cs4245Register::DacBControl,
    Cs4245Register::DacControl2,
    Cs4245Register::InterruptMask,
    Cs4245Register::InterruptModeMsb,
    Cs4245Register::InterruptModeLsb,
];

/// CS4245 register profile selected by this driver for the DGX board.
/// These values are interpreted using Cirrus Logic DS656F5; they are not a
/// byte-for-byte copy of the Linux defaults. None means read and retain the
/// codec's current value. The AUX output and input-mux choices need board-level
/// validation before exposing them as user-selectable controls.
/// CS4245 DAC attenuation in half-dB steps. Mode 0 retains the tested default.
pub const fn headphone_dac_attenuation(mode: u32) -> u8 {
    match mode {
        1 => 0x20, // VOIP: -16 dB
        2 => 0x0e, // Pro-gaming: -7 dB
        3 => 0x00, // Exciter: 0 dB
        _ => 0x08, // existing -4 dB default
    }
}

/// Bounded 0..48 encoding, with 24 representing 0 dB. PGA uses six-bit two's complement.
pub const fn mic_pga_register(code: u32) -> u8 {
    if code > 48 {
        return 0;
    }
    ((code as i32 - 24) & 0x3f) as u8
}

/// Balance attenuates only the opposite channel; never boosts above the selected DAC level.
pub const fn headphone_dac_pair(mode: u32, balance: u32) -> (u8, u8) {
    let base = headphone_dac_attenuation(mode);
    match balance {
        0..=23 => (base, base + (24 - balance) as u8),
        25..=48 => (base + (balance - 24) as u8, base),
        _ => (base, base),
    }
}

pub const fn cs4245_initial_overrides() -> [Option<u8>; 17] {
    let mut values = [None; 17];
    values[0x02] = Some(0x00);
    values[0x03] = Some(0x00);
    values[0x04] = Some(0x00);
    // AUXOUT selects the DAC output; asynchronous ADC/DAC clocks enabled.
    values[0x06] = Some(0x21);
    values[0x07] = Some(0x00);
    values[0x08] = Some(0x00);
    // PGA soft-ramp + zero-cross; input selector 000 = mic path (+32 dB).
    values[0x09] = Some(0x18);
    // Both headphone DAC channels attenuated by 4 dB.
    values[0x0A] = Some(0x08);
    values[0x0B] = Some(0x08);
    // DAC soft-ramp + zero-cross, with DAC output polarity inverted.
    values[0x0C] = Some(0xE0);
    values
}

/// Cached CS4245 register state. Initial values are read from the physical codec
/// before the DGX-specific register overrides are applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cs4245Shadow {
    values: [u8; 17],
}

impl Cs4245Shadow {
    pub fn read_from<I: RegisterIo>(
        controller: &mut OxygenController<I>,
    ) -> Result<Self, SpiError> {
        let mut values = [0; 17];
        // DS656F5: Chip ID register 01h has PART[3:0] = 0xC and is
        // read-only. Validate the part before touching any other codec state.
        let chip_id = controller.read_cs4245_register(Cs4245Register::ChipId)?;
        if chip_id & 0xF0 != 0xC0 {
            return Err(SpiError::UnexpectedDeviceId);
        }
        values[Cs4245Register::ChipId as usize] = chip_id;
        for register in CS4245_REGISTERS.iter().copied().skip(1) {
            values[register as usize] = controller.read_cs4245_register(register)?;
        }
        Ok(Self { values })
    }

    pub fn apply_dgx_defaults(&mut self) {
        let overrides = cs4245_initial_overrides();
        for (index, value) in overrides.iter().enumerate().skip(1) {
            if let Some(value) = value {
                self.values[index] = *value;
            }
        }
    }

    pub fn write_to<I: RegisterIo>(
        &self,
        controller: &mut OxygenController<I>,
    ) -> Result<(), SpiError> {
        // DS656F5 §4.1: program the codec while global PDN is set, then
        // clear PDN only after every configuration register is ready.
        let power_control = self.values[Cs4245Register::PowerControl as usize];
        controller.write_cs4245_register(Cs4245Register::PowerControl, power_control | 0x01)?;

        for register in CS4245_REGISTERS {
            // Chip ID (01h) is read-only; Power Control (02h) is sequenced
            // separately; Interrupt Status (0Dh) is read-to-clear and must
            // not be read into or written back from the configuration shadow.
            if matches!(
                register,
                Cs4245Register::ChipId
                    | Cs4245Register::PowerControl
                    | Cs4245Register::InterruptStatus
            ) {
                continue;
            }
            controller.write_cs4245_register(register, self.values[register as usize])?;
        }

        // Power-up is deliberately the final codec register write.
        controller.write_cs4245_register(Cs4245Register::PowerControl, power_control & !0x01)?;
        Ok(())
    }

    pub const fn value(&self, register: Cs4245Register) -> u8 {
        self.values[register as usize]
    }
}

impl<I: RegisterIo> OxygenController<I> {
    pub fn initialize_dgx_cs4245(&mut self) -> Result<Cs4245Shadow, SpiError> {
        self.initialize_dgx_cs4245_with_settings(0, 24, 24, false)
    }

    fn initialize_dgx_cs4245_with_settings(
        &mut self,
        mode: u32,
        balance: u32,
        mic_gain: u32,
        front_mic: bool,
    ) -> Result<Cs4245Shadow, SpiError> {
        let mut shadow = Cs4245Shadow::read_from(self)?;
        shadow.apply_dgx_defaults();
        let (left, right) = headphone_dac_pair(mode, balance);
        shadow.values[Cs4245Register::DacAControl as usize] = left;
        shadow.values[Cs4245Register::DacBControl as usize] = right;
        let pga = mic_pga_register(mic_gain);
        shadow.values[Cs4245Register::PgaAControl as usize] = pga;
        shadow.values[Cs4245Register::PgaBControl as usize] = pga;
        let analog = &mut shadow.values[Cs4245Register::AnalogInput as usize];
        *analog = (*analog & !7) | if front_mic { 2 } else { 0 };
        shadow.write_to(self)?;
        Ok(shadow)
    }

    /// Run the documented DGX codec and anti-pop GPIO startup sequence.
    /// The caller must invoke this at a context where a millisecond sleep is legal.
    pub fn initialize_dgx(&mut self) -> Result<Cs4245Shadow, SpiError> {
        self.initialize_dgx_with_mode(0)
    }

    pub fn initialize_dgx_with_mode(&mut self, mode: u32) -> Result<Cs4245Shadow, SpiError> {
        self.initialize_dgx_with_settings(mode, 24, 24)
    }

    pub fn initialize_dgx_with_settings(
        &mut self,
        mode: u32,
        balance: u32,
        mic_gain: u32,
    ) -> Result<Cs4245Shadow, SpiError> {
        self.initialize_dgx_with_input(mode, balance, mic_gain, false)
    }

    pub fn initialize_dgx_with_input(
        &mut self,
        mode: u32,
        balance: u32,
        mic_gain: u32,
        front_mic: bool,
    ) -> Result<Cs4245Shadow, SpiError> {
        // Put the Oxygen controller into the same quiescent baseline used by
        // the upstream Linux driver before touching the board codecs.
        let function = self.io.read8(reg::FUNCTION);
        // Match the DGX model's Oxygen setup: select SPI mode, keep the
        // codec-reset control asserted as in the upstream initialization,
        // and leave SPI chip-selects 4/5 disabled (EEPROM pins).
        self.io.write8(reg::FUNCTION, (function & !0xC2) | 0x02);
        self.io.write8(reg::DMA_STATUS, 0);
        self.io.write8(reg::DMA_PAUSE, 0);
        self.io.write8(reg::PLAY_CHANNELS, 0);
        self.io.write16(reg::INTERRUPT_MASK, 0);
        let misc = self.io.read8(reg::MISC);
        self.io.write8(reg::MISC, misc & !0x5C);
        self.io.write8(reg::REC_FORMAT, 0);
        self.io.write8(reg::PLAY_FORMAT, 0);
        self.io.write8(reg::REC_CHANNELS, 0);
        // DGX CS4245 uses left-justified I2S, master clock, 256fs at 48 kHz.
        const I2S_DEFAULT_48K_16BIT: u16 = 0x011A;
        self.io
            .write16(reg::I2S_MULTICH_FORMAT, I2S_DEFAULT_48K_16BIT);
        self.io.write16(reg::I2S_A_FORMAT, I2S_DEFAULT_48K_16BIT);
        // Four DAC source pairs are wired in order; the DGX headphone path
        // later mutes unused DAC pairs while retaining this routing map.
        // Generic Oxygen DAC source order: DAC0=0, DAC1=1, DAC2=2, DAC3=3.
        // Board-specific DGX permutation is applied when a stream format is set.
        self.io.write16(reg::PLAY_ROUTING, 0xE400);
        self.io.write8(reg::REC_ROUTING, 0x00); // DMA A <- I2S ADC 1
        self.io.write8(reg::ADC_MONITOR, 0x00);
        self.io.write8(reg::A_MONITOR_ROUTING, 0xE4);

        let shadow = self.initialize_dgx_cs4245_with_settings(mode, balance, mic_gain, front_mic)?;
        self.io
            .write16(reg::GPIO_CONTROL, DGX_POWER_ON_PLAN.gpio_direction);
        self.io
            .delay_ms(u32::from(DGX_POWER_ON_PLAN.anti_pop_delay_ms));
        self.io
            .write16(reg::GPIO_DATA, DGX_POWER_ON_PLAN.gpio_data_after_anti_pop);
        Ok(shadow)
    }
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

/// Update DAC speed bits (0xC0) and MCLK2 selector (0x07).
/// DS656F5 maps the DAC input serial port to MCLK2 (register 05h bits 2:0).
pub const fn configure_dac_clock(
    current_dac_control: u8,
    current_mclk: u8,
    rate_hz: u32,
) -> Option<(u8, u8)> {
    let speed = match codec_speed_for_rate(rate_hz) {
        Some(speed) => speed,
        None => return None,
    };
    let mclk2 = if rate_hz <= 100_000 { 0x00 } else { 0x02 };
    Some((
        (current_dac_control & !0xC0) | speed_bits(speed),
        (current_mclk & !0x07) | mclk2,
    ))
}

/// Update ADC speed bits (0xC0) and MCLK1 selector (0x70).
/// DS656F5 maps the ADC output serial port to MCLK1 (register 05h bits 6:4).
pub const fn configure_adc_clock(
    current_adc_control: u8,
    current_mclk: u8,
    rate_hz: u32,
) -> Option<(u8, u8)> {
    let speed = match codec_speed_for_rate(rate_hz) {
        Some(speed) => speed,
        None => return None,
    };
    let mclk1 = if rate_hz <= 100_000 { 0x00 } else { 0x20 };
    Some((
        (current_adc_control & !0xC0) | speed_bits(speed),
        (current_mclk & !0x70) | mclk1,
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

/// Oxygen DMA engine variants. The multichannel engine has a wider counter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DmaChannel {
    A = 0,
    B = 1,
    C = 2,
    Spdif = 3,
    Multichannel = 4,
    Ac97 = 5,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DmaRegisters {
    pub base_address: u8,
    pub buffer_count: u8,
    pub period_count: u8,
}

impl DmaChannel {
    pub const fn engine(self) -> DmaEngine {
        match self {
            Self::Multichannel => DmaEngine::Multichannel,
            _ => DmaEngine::Stereo,
        }
    }

    pub const fn registers(self) -> DmaRegisters {
        match self {
            Self::A => DmaRegisters {
                base_address: reg::DMA_A_ADDRESS,
                buffer_count: reg::DMA_A_COUNT,
                period_count: reg::DMA_A_TCOUNT,
            },
            Self::B => DmaRegisters {
                base_address: reg::DMA_B_ADDRESS,
                buffer_count: reg::DMA_B_COUNT,
                period_count: reg::DMA_B_TCOUNT,
            },
            Self::C => DmaRegisters {
                base_address: reg::DMA_C_ADDRESS,
                buffer_count: reg::DMA_C_COUNT,
                period_count: reg::DMA_C_TCOUNT,
            },
            Self::Spdif => DmaRegisters {
                base_address: reg::DMA_SPDIF_ADDRESS,
                buffer_count: reg::DMA_SPDIF_COUNT,
                period_count: reg::DMA_SPDIF_TCOUNT,
            },
            Self::Multichannel => DmaRegisters {
                base_address: reg::DMA_MULTICH_ADDRESS,
                buffer_count: reg::DMA_MULTICH_COUNT,
                period_count: reg::DMA_MULTICH_TCOUNT,
            },
            Self::Ac97 => DmaRegisters {
                base_address: reg::DMA_AC97_ADDRESS,
                buffer_count: reg::DMA_AC97_COUNT,
                period_count: reg::DMA_AC97_TCOUNT,
            },
        }
    }

    pub const fn channel_mask(self) -> u8 {
        1 << (self as u8)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DmaEngine {
    Stereo,
    Multichannel,
}

impl DmaEngine {
    pub const fn max_buffer_bytes(self) -> u32 {
        match self {
            Self::Stereo => (1 << 16) * 4,
            Self::Multichannel => (1 << 24) * 4,
        }
    }

    pub const fn counter_bits(self) -> u8 {
        match self {
            Self::Stereo => 16,
            Self::Multichannel => 24,
        }
    }
}

/// Minimum period advertised by the upstream Linux driver, not a proven silicon limit.
pub const DMA_MIN_PERIOD_BYTES: u32 = 64;
pub const DMA_ADDRESS_BITS: u8 = 32;
pub const DMA_WORD_BYTES: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DmaConfigError {
    ZeroBuffer,
    PeriodTooSmall,
    PeriodExceedsBuffer,
    BufferExceedsEngineLimit,
    NotDwordAligned,
    AddressNotDwordAligned,
    AddressExceeds32Bit,
    EngineChannelMismatch,
}

/// Validated values for the Oxygen base-address and dword-count registers.
/// The hardware receives one base address and cycles through one contiguous buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DmaTransferConfig {
    engine: DmaEngine,
    base_address: u32,
    buffer_count_dwords_minus_one: u32,
    period_count_dwords_minus_one: u32,
    buffer_bytes: u32,
}

impl DmaTransferConfig {
    pub const fn engine(self) -> DmaEngine {
        self.engine
    }

    pub const fn base_address(self) -> u32 {
        self.base_address
    }

    pub const fn buffer_count_dwords_minus_one(self) -> u32 {
        self.buffer_count_dwords_minus_one
    }

    pub const fn period_count_dwords_minus_one(self) -> u32 {
        self.period_count_dwords_minus_one
    }
}

impl DmaTransferConfig {
    pub fn new(
        engine: DmaEngine,
        dma_address: u64,
        buffer_bytes: u32,
        period_bytes: u32,
    ) -> Result<Self, DmaConfigError> {
        if buffer_bytes == 0 {
            return Err(DmaConfigError::ZeroBuffer);
        }
        if period_bytes < DMA_MIN_PERIOD_BYTES {
            return Err(DmaConfigError::PeriodTooSmall);
        }
        if period_bytes > buffer_bytes {
            return Err(DmaConfigError::PeriodExceedsBuffer);
        }
        if buffer_bytes > engine.max_buffer_bytes() {
            return Err(DmaConfigError::BufferExceedsEngineLimit);
        }
        if !buffer_bytes.is_multiple_of(DMA_WORD_BYTES)
            || !period_bytes.is_multiple_of(DMA_WORD_BYTES)
        {
            return Err(DmaConfigError::NotDwordAligned);
        }
        if !dma_address.is_multiple_of(u64::from(DMA_WORD_BYTES)) {
            return Err(DmaConfigError::AddressNotDwordAligned);
        }
        let last_byte = dma_address
            .checked_add(u64::from(buffer_bytes) - 1)
            .ok_or(DmaConfigError::AddressExceeds32Bit)?;
        if last_byte > u64::from(u32::MAX) {
            return Err(DmaConfigError::AddressExceeds32Bit);
        }

        Ok(Self {
            engine,
            base_address: dma_address as u32,
            buffer_count_dwords_minus_one: buffer_bytes / DMA_WORD_BYTES - 1,
            period_count_dwords_minus_one: period_bytes / DMA_WORD_BYTES - 1,
            buffer_bytes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::*;
    use std::{vec, vec::Vec};

    struct MockIo {
        writes: Vec<(u8, u8)>,
        writes16: Vec<(u8, u16)>,
        writes32: Vec<(u8, u32)>,
        registers8: Vec<u8>,
        current_address: u32,
        busy_reads_remaining: u8,
        busy_after_trigger: u8,
        spi_data1: u8,
        delays_us: Vec<u32>,
        delays_ms: Vec<u32>,
    }

    #[test]
    fn reapply_exciter_writes_both_dac_registers_before_readback() {
        let mut controller = OxygenController::new(MockIo::default());
        assert!(controller.reapply_headphone_dac(3, 24));
        let io = controller.into_inner();
        assert_eq!(
            &io.writes[..8],
            &[
                (reg::SPI_DATA1, 0x00),
                (reg::SPI_DATA2, 0x0a),
                (reg::SPI_DATA3, 0x9e),
                (reg::SPI_CONTROL, CS4245_SPI_CONTROL),
                (reg::SPI_DATA1, 0x00),
                (reg::SPI_DATA2, 0x0b),
                (reg::SPI_DATA3, 0x9e),
                (reg::SPI_CONTROL, CS4245_SPI_CONTROL),
            ]
        );
    }

    #[test]
    fn reapply_dac_preserves_requested_attenuation_and_rejects_bad_readback() {
        let mut controller = OxygenController::new(MockIo {
            spi_data1: 0x20,
            ..MockIo::default()
        });
        assert!(controller.reapply_headphone_dac(1, 24));
        assert!(!controller.reapply_headphone_dac(3, 24));
    }

    #[test]
    fn reapply_dac_rejects_invalid_settings_without_writes() {
        let mut controller = OxygenController::new(MockIo::default());
        assert!(!controller.reapply_headphone_dac(4, 24));
        assert!(!controller.reapply_headphone_dac(3, 49));
        assert!(controller.into_inner().writes.is_empty());
    }

    // Unlike MockIo's constant SPI_DATA1 response, this model tracks the
    // selected CS4245 address and each independent register. It can emulate a
    // successful bus transaction that silently fails to update one DAC channel.
    struct CodecModelIo {
        bus: MockIo,
        codec: [u8; 17],
        address: usize,
        stuck_register: Option<usize>,
    }

    impl CodecModelIo {
        fn new() -> Self {
            let mut codec = [0; 17];
            codec[0x0a] = 0x20;
            codec[0x0b] = 0x20;
            codec[0x07] = 0x11;
            codec[0x08] = 0x12;
            Self {
                bus: MockIo::default(),
                codec,
                address: 0,
                stuck_register: None,
            }
        }
    }

    impl RegisterIo for CodecModelIo {
        fn read8(&mut self, register: u8) -> u8 {
            self.bus.read8(register)
        }

        fn read32(&mut self, register: u8) -> u32 {
            self.bus.read32(register)
        }

        fn write8(&mut self, register: u8, value: u8) {
            self.bus.write8(register, value);
            if register != reg::SPI_CONTROL {
                return;
            }
            let data = &self.bus.registers8;
            let d1 = data[usize::from(reg::SPI_DATA1)];
            let d2 = data[usize::from(reg::SPI_DATA2)];
            let d3 = data[usize::from(reg::SPI_DATA3)];
            if value & SPI_DATA_LENGTH_3 != 0 {
                assert_eq!(d3, CS4245_SPI_ADDRESS_WRITE);
                let address = usize::from(d2);
                assert!(address > 0 && address < self.codec.len());
                if self.stuck_register != Some(address) {
                    self.codec[address] = d1;
                }
            } else if d2 == CS4245_SPI_ADDRESS_WRITE {
                self.address = usize::from(d1);
                assert!(self.address > 0 && self.address < self.codec.len());
            } else {
                assert_eq!(d2, CS4245_SPI_ADDRESS_READ);
                self.bus.spi_data1 = self.codec[self.address];
            }
        }

        fn write16(&mut self, register: u8, value: u16) {
            self.bus.write16(register, value);
        }

        fn write32(&mut self, register: u8, value: u32) {
            self.bus.write32(register, value);
        }

        fn delay_us(&mut self, microseconds: u32) {
            self.bus.delay_us(microseconds);
        }

        fn delay_ms(&mut self, milliseconds: u32) {
            self.bus.delay_ms(milliseconds);
        }
    }

    #[test]
    fn microphone_selector_preserves_pga_mode_and_other_registers() {
        let mut controller = OxygenController::new(CodecModelIo::new());
        assert!(controller.write_cs4245_register(Cs4245Register::AnalogInput, 0x18).is_ok());
        assert!(controller.select_microphone(true));
        assert_eq!(controller.read_cs4245_register(Cs4245Register::AnalogInput), Ok(0x1a));
        assert!(controller.select_microphone(false));
        assert_eq!(controller.read_cs4245_register(Cs4245Register::AnalogInput), Ok(0x18));
    }

    #[test]
    fn codec_model_reapplies_all_presets_and_asymmetric_balance() {
        let mut controller = OxygenController::new(CodecModelIo::new());
        for (mode, balance, expected) in [
            (3, 24, (0x00, 0x00)),
            (2, 24, (0x0e, 0x0e)),
            (1, 24, (0x20, 0x20)),
            (0, 24, (0x08, 0x08)),
            (3, 0, (0x00, 0x18)),
            (3, 48, (0x18, 0x00)),
            (3, 24, (0x00, 0x00)),
        ] {
            assert!(controller.reapply_headphone_dac(mode, balance));
            assert_eq!(controller.read_cs4245_register(Cs4245Register::DacAControl), Ok(expected.0));
            assert_eq!(controller.read_cs4245_register(Cs4245Register::DacBControl), Ok(expected.1));
        }
        let io = controller.into_inner();
        assert_eq!((io.codec[0x07], io.codec[0x08]), (0x11, 0x12));
    }

    #[test]
    fn atomic_headphone_modes_release_freeze_and_keep_soft_ramp() {
        let mut io=CodecModelIo::new();
        io.codec[1]=0xc3;io.codec[0xc]=0xe0;
        let mut c=OxygenController::new(io);
        for (mode,want) in [(1,0x20),(2,0x0e),(3,0),(1,0x20)] {
            assert!(c.commit_headphone_dac(mode,24));
            assert_eq!(c.read_cs4245_register(Cs4245Register::DacAControl),Ok(want));
            assert_eq!(c.read_cs4245_register(Cs4245Register::DacBControl),Ok(want));
            assert_eq!(c.read_cs4245_register(Cs4245Register::PowerControl),Ok(0));
            assert_eq!(c.read_cs4245_register(Cs4245Register::DacControl2),Ok(0xa0));
        }
        let io=c.into_inner();
        assert_eq!((io.codec[7],io.codec[8]),(0x11,0x12));
        assert_eq!(io.bus.delays_ms,[30,30,30,30]);
    }

    #[test]
    fn atomic_headphone_rejects_stuck_register_and_rolls_back() {
        for stuck in [0x02,0x0a,0x0b,0x0c] {
            let mut io=CodecModelIo::new();io.codec[1]=0xc3;io.codec[0xc]=0xe0;
            io.stuck_register=Some(stuck);
            let mut c=OxygenController::new(io);
            assert!(!c.commit_headphone_dac(3,24));
            let io=c.into_inner();
            assert_eq!((io.codec[2],io.codec[10],io.codec[11],io.codec[12]),(0,0x20,0x20,0xe0));
        }
        let mut io=CodecModelIo::new();io.codec[1]=0xc3;io.codec[2]=0x80;
        let mut c=OxygenController::new(io);
        assert!(!c.commit_headphone_dac(3,24));
        assert_eq!(c.into_inner().codec[2],0x80);
    }

    #[test]
    fn codec_model_rejects_a_stuck_dac_channel_independently() {
        for stuck in [0x0a, 0x0b] {
            let mut io = CodecModelIo::new();
            io.stuck_register = Some(stuck);
            let mut controller = OxygenController::new(io);
            assert!(!controller.reapply_headphone_dac(3, 24));
            let io = controller.into_inner();
            assert_eq!(io.codec[stuck], 0x20);
            assert_eq!(io.codec[if stuck == 0x0a { 0x0b } else { 0x0a }], 0);
        }
    }

    impl Default for MockIo {
        fn default() -> Self {
            Self {
                writes: Vec::new(),
                writes16: Vec::new(),
                writes32: Vec::new(),
                registers8: vec![0; 256],
                current_address: 0,
                busy_reads_remaining: 0,
                busy_after_trigger: 0,
                spi_data1: 0,
                delays_us: Vec::new(),
                delays_ms: Vec::new(),
            }
        }
    }

    impl RegisterIo for MockIo {
        fn read8(&mut self, register: u8) -> u8 {
            if register == reg::SPI_CONTROL && self.busy_reads_remaining > 0 {
                self.busy_reads_remaining -= 1;
                SPI_BUSY
            } else if register == reg::SPI_DATA1 {
                self.spi_data1
            } else {
                self.registers8[usize::from(register)]
            }
        }

        fn read32(&mut self, _register: u8) -> u32 {
            self.current_address
        }

        fn write8(&mut self, register: u8, value: u8) {
            self.writes.push((register, value));
            if register == reg::SPI_CONTROL {
                self.busy_reads_remaining = self.busy_after_trigger;
            }
            self.registers8[usize::from(register)] = if register == reg::SPI_CONTROL {
                value & !SPI_BUSY
            } else {
                value
            };
        }

        fn write16(&mut self, register: u8, value: u16) {
            self.writes16.push((register, value));
        }

        fn write32(&mut self, register: u8, value: u32) {
            self.writes32.push((register, value));
        }

        fn delay_us(&mut self, microseconds: u32) {
            self.delays_us.push(microseconds);
        }

        fn delay_ms(&mut self, milliseconds: u32) {
            self.delays_ms.push(milliseconds);
        }
    }

    #[test]
    fn spi_controller_writes_payload_before_trigger_and_waits_for_completion() {
        let io = MockIo {
            busy_reads_remaining: 2,
            busy_after_trigger: 2,
            ..MockIo::default()
        };
        let mut controller = OxygenController::new(io);
        assert_eq!(
            controller.write_spi(CS4245_SPI_CONTROL, 0x009E_0CE0),
            Ok(())
        );
        let io = controller.into_inner();
        assert_eq!(
            io.writes,
            vec![
                (reg::SPI_DATA1, 0xE0),
                (reg::SPI_DATA2, 0x0C),
                (reg::SPI_DATA3, 0x9E),
                (reg::SPI_CONTROL, CS4245_SPI_CONTROL),
            ]
        );
        assert_eq!(io.delays_us, vec![SPI_WAIT_DELAY_US; 5]);
    }

    #[test]
    fn cs4245_read_uses_two_two_byte_spi_transactions() {
        let io = MockIo {
            spi_data1: 0x5A,
            ..MockIo::default()
        };
        let mut controller = OxygenController::new(io);
        assert_eq!(
            controller.read_cs4245_register(Cs4245Register::DacControl1),
            Ok(0x5A)
        );
        let io = controller.into_inner();
        assert_eq!(
            io.writes,
            vec![
                (reg::SPI_DATA1, 0x03),
                (reg::SPI_DATA2, 0x9E),
                (reg::SPI_CONTROL, CS4245_SPI_CONTROL_READ),
                (reg::SPI_DATA1, 0x00),
                (reg::SPI_DATA2, 0x9F),
                (reg::SPI_CONTROL, CS4245_SPI_CONTROL_READ),
            ]
        );
    }

    #[test]
    fn cs4245_register_write_uses_the_three_byte_protocol() {
        let mut controller = OxygenController::new(MockIo::default());
        assert_eq!(
            controller.write_cs4245_register(Cs4245Register::DacControl2, 0xE0),
            Ok(())
        );
        let io = controller.into_inner();
        assert_eq!(
            io.writes,
            vec![
                (reg::SPI_DATA1, 0xE0),
                (reg::SPI_DATA2, 0x0C),
                (reg::SPI_DATA3, 0x9E),
                (reg::SPI_CONTROL, CS4245_SPI_CONTROL),
            ]
        );
    }

    #[test]
    fn cs4245_write_waits_for_codec_after_completion() {
        let mut controller = OxygenController::new(MockIo::default());
        controller
            .write_cs4245_register(Cs4245Register::DacControl2, 0xE0)
            .expect("codec write");
        assert_eq!(
            controller.into_inner().delays_us,
            vec![SPI_WAIT_DELAY_US, CS4245_WRITE_GUARD_US]
        );
    }

    #[test]
    fn spi_controller_times_out_after_fifty_polls() {
        let io = MockIo {
            busy_reads_remaining: u8::MAX,
            ..MockIo::default()
        };
        let mut controller = OxygenController::new(io);
        assert_eq!(
            controller.write_spi(CS4245_SPI_CONTROL, 0x009E_0CE0),
            Err(SpiError::Timeout)
        );
        let io = controller.into_inner();
        assert_eq!(io.delays_us.len(), usize::from(SPI_WAIT_ATTEMPTS));
        assert!(io.writes.is_empty(), "busy bus must not receive payload or trigger");
    }

    #[test]
    fn spi_completion_timeout_never_reports_success_or_retriggers_busy_bus() {
        let io = MockIo {
            busy_after_trigger: u8::MAX,
            ..MockIo::default()
        };
        let mut controller = OxygenController::new(io);
        assert_eq!(
            controller.write_cs4245_register(Cs4245Register::DacControl2, 0xE0),
            Err(SpiError::Timeout)
        );
        assert_eq!(
            controller.write_cs4245_register(Cs4245Register::DacControl2, 0xE0),
            Err(SpiError::Timeout)
        );
        let io = controller.into_inner();
        assert_eq!(io.writes.len(), 4, "only the first command may be triggered");
        assert_eq!(io.delays_us.len(), 2 * usize::from(SPI_WAIT_ATTEMPTS));
    }

    #[test]
    fn cs4245_shadow_rejects_wrong_part_id_before_reading_configuration() {
        let mut controller = OxygenController::new(MockIo {
            spi_data1: 0x5A,
            ..MockIo::default()
        });
        assert_eq!(
            Cs4245Shadow::read_from(&mut controller),
            Err(SpiError::UnexpectedDeviceId)
        );
        let io = controller.into_inner();
        // Only the two SPI read transactions for register 01h occurred.
        assert_eq!(io.writes.len(), 6);
        assert_eq!(io.delays_us.len(), 2);
    }

    #[test]
    fn dgx_codec_initialization_reads_then_overrides_then_writes_shadow() {
        let mut controller = OxygenController::new(MockIo {
            spi_data1: 0xC1,
            ..MockIo::default()
        });
        let shadow = controller
            .initialize_dgx_cs4245()
            .expect("codec initialization sequence");
        assert_eq!(shadow.value(Cs4245Register::ChipId), 0xC1);
        assert_eq!(shadow.value(Cs4245Register::PowerControl), 0x00);
        assert_eq!(shadow.value(Cs4245Register::SignalSelect), 0x21);
        assert_eq!(shadow.value(Cs4245Register::MclkFrequency), 0xC1);
        assert_eq!(shadow.value(Cs4245Register::DacControl2), 0xE0);
        let io = controller.into_inner();
        // 15 readable registers are fetched (30 SPI transactions). The
        // configuration write sequence contains 13 ordinary registers and
        // two Power Control writes: PDN set first, PDN cleared last.
        assert_eq!(io.writes.len(), 150);
        let write_transactions = &io.writes[90..];
        let write_chunks = write_transactions.as_chunks::<4>().0;
        let written_codec_registers: Vec<u8> = write_chunks
            .iter()
            .map(|transaction| transaction[1].1)
            .collect();
        assert_eq!(written_codec_registers.len(), 15);
        assert_eq!(written_codec_registers[0], 0x02); // PDN asserted first
        assert_eq!(write_chunks[0][0].1, 0x01);
        assert_eq!(written_codec_registers[14], 0x02); // PDN cleared last
        assert_eq!(write_chunks[14][0].1, 0x00);
        assert!(!written_codec_registers.contains(&0x01)); // Chip ID
        assert!(!written_codec_registers.contains(&0x0D)); // Interrupt Status
        assert_eq!(io.delays_us.len(), 60);
        assert_eq!(
            io.delays_us.iter().filter(|&&us| us == CS4245_WRITE_GUARD_US).count(),
            15
        );
    }

    #[test]
    fn dgx_startup_sets_gpio_then_waits_before_enabling_output() {
        let mut controller = OxygenController::new(MockIo {
            spi_data1: 0xC1,
            ..MockIo::default()
        });
        assert!(controller.initialize_dgx().is_ok());
        let io = controller.into_inner();
        assert_eq!(io.writes[0], (reg::FUNCTION, 0x02));
        assert_eq!(
            io.writes16,
            vec![
                (reg::INTERRUPT_MASK, 0),
                (reg::I2S_MULTICH_FORMAT, 0x011A),
                (reg::I2S_A_FORMAT, 0x011A),
                (reg::PLAY_ROUTING, 0xE400),
                (reg::GPIO_CONTROL, 0x01E0),
                (reg::GPIO_DATA, 0x0160),
            ]
        );
        assert_eq!(io.delays_ms, vec![2_500]);
    }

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
    fn dac_clock_uses_datasheet_mclk2_for_playback_port() {
        assert_eq!(configure_dac_clock(0x13, 0xA5, 44_100), Some((0x13, 0xA0)));
        assert_eq!(configure_dac_clock(0x13, 0xA5, 96_000), Some((0x53, 0xA0)));
        assert_eq!(configure_dac_clock(0x13, 0xA5, 192_000), Some((0x93, 0xA2)));
        assert_eq!(configure_dac_clock(0x13, 0xA5, 0), None);
    }

    #[test]
    fn adc_clock_uses_datasheet_mclk1_for_capture_port() {
        assert_eq!(configure_adc_clock(0x11, 0xA5, 44_100), Some((0x11, 0x85)));
        assert_eq!(configure_adc_clock(0x11, 0xA5, 96_000), Some((0x51, 0x85)));
        assert_eq!(configure_adc_clock(0x11, 0xA5, 192_000), Some((0x91, 0xA5)));
        assert_eq!(configure_adc_clock(0x11, 0xA5, 0), None);
    }

    #[test]
    fn power_on_plan_matches_dgx_gpio_sequence() {
        assert_eq!(gpio::HP_DETECT, 0x0010);
        assert_eq!(DGX_POWER_ON_PLAN.gpio_direction, 0x01E0);
        assert_eq!(DGX_POWER_ON_PLAN.gpio_data_after_anti_pop, 0x0160);
        assert_eq!(DGX_POWER_ON_PLAN.anti_pop_delay_ms, 2_500);
    }

    #[test]
    fn dma_programming_uses_channel_registers_and_correct_counter_widths() {
        let mut controller = OxygenController::new(MockIo::default());
        let stereo = DmaTransferConfig::new(DmaEngine::Stereo, 0x0010_0000, 4096, 1024)
            .expect("valid stereo DMA ring");
        assert_eq!(controller.program_dma(DmaChannel::A, stereo), Ok(()));
        let io = controller.into_inner();
        assert_eq!(io.writes32, vec![(reg::DMA_A_ADDRESS, 0x0010_0000)]);
        assert_eq!(
            io.writes16,
            vec![(reg::DMA_A_COUNT, 1023), (reg::DMA_A_TCOUNT, 255)]
        );
    }

    #[test]
    fn multichannel_dma_uses_24_bit_dword_counters() {
        let mut controller = OxygenController::new(MockIo::default());
        let multichannel =
            DmaTransferConfig::new(DmaEngine::Multichannel, 0x0020_0000, 1_048_576, 1024)
                .expect("valid multichannel DMA ring");
        assert_eq!(
            controller.program_dma(DmaChannel::Multichannel, multichannel),
            Ok(())
        );
        let io = controller.into_inner();
        assert_eq!(
            io.writes32,
            vec![
                (reg::DMA_MULTICH_ADDRESS, 0x0020_0000),
                (reg::DMA_MULTICH_COUNT, 262_143),
                (reg::DMA_MULTICH_TCOUNT, 255),
            ]
        );
    }

    #[test]
    fn dma_programming_rejects_engine_channel_mismatch() {
        let mut controller = OxygenController::new(MockIo::default());
        let config = DmaTransferConfig::new(DmaEngine::Multichannel, 0x1000, 4096, 1024)
            .expect("valid multichannel config");
        assert_eq!(
            controller.program_dma(DmaChannel::A, config),
            Err(DmaConfigError::EngineChannelMismatch)
        );
        assert!(controller.into_inner().writes32.is_empty());
    }

    #[test]
    fn dma_flush_toggles_the_selected_channel_bit() {
        let mut controller = OxygenController::new(MockIo::default());
        controller.flush_dma(DmaChannel::Multichannel);
        assert_eq!(
            controller.into_inner().writes,
            vec![(reg::DMA_FLUSH, 0x10), (reg::DMA_FLUSH, 0x00)]
        );
    }

    #[test]
    fn dma_prepare_flushes_channel_and_updates_interrupt_mask() {
        let mut controller = OxygenController::new(MockIo::default());
        let next_mask = controller.prepare_dma(DmaChannel::Multichannel, false, 0x0001);
        assert_eq!(next_mask, 0x0011);
        let io = controller.into_inner();
        assert_eq!(
            io.writes,
            vec![(reg::DMA_FLUSH, 0x10), (reg::DMA_FLUSH, 0x00)]
        );
        assert_eq!(io.writes16, vec![(reg::INTERRUPT_MASK, 0x0011)]);
    }

    #[test]
    fn dma_trigger_updates_running_and_pause_registers() {
        let mut controller = OxygenController::new(MockIo::default());
        let running = controller.trigger_dma(DmaChannel::A, DmaTrigger::Start, 0);
        let running = controller.trigger_dma(DmaChannel::B, DmaTrigger::Start, running);
        let running = controller.trigger_dma(DmaChannel::A, DmaTrigger::Stop, running);
        assert_eq!(running, 0x02);
        assert_eq!(
            controller.trigger_dma(DmaChannel::B, DmaTrigger::Pause, running),
            running
        );
        assert_eq!(
            controller.trigger_dma(DmaChannel::B, DmaTrigger::Resume, running),
            running
        );
        let io = controller.into_inner();
        assert_eq!(
            io.writes,
            vec![
                (reg::DMA_STATUS, 0x01),
                (reg::DMA_STATUS, 0x03),
                (reg::DMA_STATUS, 0x02),
                (reg::DMA_PAUSE, 0x02),
                (reg::DMA_PAUSE, 0x00),
            ]
        );
    }

    #[test]
    fn dma_position_reports_offset_and_rejects_out_of_range_pointer() {
        let config = DmaTransferConfig::new(DmaEngine::Stereo, 0x0010_0000, 4096, 1024)
            .expect("valid DMA ring");
        let mut controller = OxygenController::new(MockIo {
            current_address: 0x0010_0800,
            ..MockIo::default()
        });
        assert_eq!(
            controller.dma_position_bytes(DmaChannel::A, config),
            Ok(2048)
        );
        let mut controller = OxygenController::new(MockIo {
            current_address: 0x0010_2000,
            ..MockIo::default()
        });
        assert_eq!(
            controller.dma_position_bytes(DmaChannel::A, config),
            Err(DmaPositionError::OutsideBuffer)
        );
    }

    #[test]
    fn dma_register_offsets_match_oxygen_register_map() {
        assert_eq!(reg::DMA_A_ADDRESS, 0x00);
        assert_eq!(reg::DMA_MULTICH_ADDRESS, 0x20);
        assert_eq!(reg::DMA_MULTICH_COUNT, 0x24);
        assert_eq!(reg::DMA_MULTICH_TCOUNT, 0x28);
        assert_eq!(reg::DMA_STATUS, 0x40);
        assert_eq!(reg::DMA_FLUSH, 0xE1);
    }

    #[test]
    fn dma_engine_limits_match_oxygen_counter_widths() {
        assert_eq!(DmaEngine::Stereo.counter_bits(), 16);
        assert_eq!(DmaEngine::Stereo.max_buffer_bytes(), 262_144);
        assert_eq!(DmaEngine::Multichannel.counter_bits(), 24);
        assert_eq!(DmaEngine::Multichannel.max_buffer_bytes(), 67_108_864);
        assert_eq!(DMA_MIN_PERIOD_BYTES, 64);
    }

    #[test]
    fn dma_counts_are_programmed_as_dwords_minus_one() {
        let config = DmaTransferConfig::new(DmaEngine::Stereo, 0x0010_0000, 4096, 1024)
            .expect("valid DMA ring");
        assert_eq!(config.base_address(), 0x0010_0000);
        assert_eq!(config.buffer_count_dwords_minus_one(), 1023);
        assert_eq!(config.period_count_dwords_minus_one(), 255);
    }

    #[test]
    fn dma_validation_rejects_unsupported_buffer_sizes_and_addresses() {
        assert_eq!(
            DmaTransferConfig::new(DmaEngine::Stereo, 0x1000, 262_148, 1024),
            Err(DmaConfigError::BufferExceedsEngineLimit)
        );
        assert_eq!(
            DmaTransferConfig::new(DmaEngine::Stereo, 0x1000, 4096, 60),
            Err(DmaConfigError::PeriodTooSmall)
        );
        assert_eq!(
            DmaTransferConfig::new(DmaEngine::Stereo, 0x1000, 4096, 1022),
            Err(DmaConfigError::NotDwordAligned)
        );
        assert_eq!(
            DmaTransferConfig::new(DmaEngine::Stereo, 0xFFFF_F000, 8192, 1024),
            Err(DmaConfigError::AddressExceeds32Bit)
        );
    }
}

#[cfg(test)]
#[test]
fn headphone_presets_are_bounded_and_keep_default() {
    assert_eq!(
        [0, 1, 2, 3, 4, u32::MAX].map(headphone_dac_attenuation),
        [8, 32, 14, 0, 8, 8]
    );
}

#[cfg(test)]
#[test]
fn codec_gain_encodings_preserve_neutral_and_bounds() {
    assert_eq!([0, 24, 48, 49].map(mic_pga_register), [40, 0, 24, 0]);
    assert_eq!(headphone_dac_pair(3, 0), (0, 24));
    assert_eq!(headphone_dac_pair(3, 48), (24, 0));
    assert_eq!(headphone_dac_pair(0, 24), (8, 8));
    assert_eq!(headphone_dac_pair(1, u32::MAX), (32, 32));
}

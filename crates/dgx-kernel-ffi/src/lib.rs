//! Small no_std ABI boundary used by the WDK C++ glue.
#![no_std]
#![deny(unsafe_code)]
#[cfg(test)]
extern crate std;

use core::ffi::c_void;

#[cfg(not(test))]
use core::panic::PanicInfo;
use dgx_hw::interrupt::OxygenInterruptPlan;
use dgx_hw::oxygen::{
    configure_adc_clock, configure_dac_clock, headphone_dac_pair, mic_pga_register, Cs4245Register,
    DmaEngine, DmaTransferConfig, OxygenController, RegisterIo, SpiError,
};

pub type DgxRead8 = extern "system" fn(*mut c_void, u8) -> u8;
pub type DgxRead32 = extern "system" fn(*mut c_void, u8) -> u32;
pub type DgxWrite8 = extern "system" fn(*mut c_void, u8, u8);
pub type DgxWrite16 = extern "system" fn(*mut c_void, u8, u16);
pub type DgxWrite32 = extern "system" fn(*mut c_void, u8, u32);
pub type DgxDelay = extern "system" fn(*mut c_void, u32);

#[repr(C)]
pub struct DgxRegisterIoCallbacks {
    pub context: *mut c_void,
    pub read8: DgxRead8,
    pub read32: DgxRead32,
    pub write8: DgxWrite8,
    pub write16: DgxWrite16,
    pub write32: DgxWrite32,
    pub delay_us: DgxDelay,
    pub delay_ms: DgxDelay,
}

struct CallbackRegisterIo {
    callbacks: DgxRegisterIoCallbacks,
}

impl RegisterIo for CallbackRegisterIo {
    fn read8(&mut self, register: u8) -> u8 {
        (self.callbacks.read8)(self.callbacks.context, register)
    }

    fn read32(&mut self, register: u8) -> u32 {
        (self.callbacks.read32)(self.callbacks.context, register)
    }

    fn write8(&mut self, register: u8, value: u8) {
        (self.callbacks.write8)(self.callbacks.context, register, value);
    }

    fn write16(&mut self, register: u8, value: u16) {
        (self.callbacks.write16)(self.callbacks.context, register, value);
    }

    fn write32(&mut self, register: u8, value: u32) {
        (self.callbacks.write32)(self.callbacks.context, register, value);
    }

    fn delay_us(&mut self, microseconds: u32) {
        (self.callbacks.delay_us)(self.callbacks.context, microseconds);
    }

    fn delay_ms(&mut self, milliseconds: u32) {
        (self.callbacks.delay_ms)(self.callbacks.context, milliseconds);
    }
}

/// Initialize the DGX CS4245 codec and its anti-pop GPIO sequence.
/// The caller must provide WDK callbacks and invoke this at PASSIVE_LEVEL.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn dgx_oxygen_initialize(
    callbacks: DgxRegisterIoCallbacks,
    mode: u32,
    balance: u32,
    mic_gain: u32,
    mic_source: u32,
) -> u32 {
    if mic_source > 1 { return 0; }
    let mut controller = OxygenController::new(CallbackRegisterIo { callbacks });
    match controller.initialize_dgx_with_input(mode, balance, mic_gain, mic_source == 1) {
        Ok(_) => 1,
        Err(SpiError::Timeout) => 0,
        Err(SpiError::UnexpectedDeviceId) => 2,
    }
}

// Only the documented gain registers; never reset the codec or DMA.
// Serialized with stream/power changes by the caller.
const LEVEL_REGS: [Cs4245Register; 4] = [
    Cs4245Register::DacAControl,
    Cs4245Register::DacBControl,
    Cs4245Register::PgaAControl,
    Cs4245Register::PgaBControl,
];
fn read_levels<I: RegisterIo>(c: &mut OxygenController<I>) -> Result<[u8; 4], SpiError> {
    let mut values = [0; 4];
    for (i, reg) in LEVEL_REGS.iter().copied().enumerate() {
        values[i] = c.read_cs4245_register(reg)?;
    }
    Ok(values)
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn dgx_oxygen_read_levels(callbacks: DgxRegisterIoCallbacks) -> u32 {
    let mut c = OxygenController::new(CallbackRegisterIo { callbacks });
    read_levels(&mut c)
        .map(u32::from_le_bytes)
        .unwrap_or(u32::MAX)
}

// Fixed read-only codec playback snapshot. No register selector is supplied
// by user mode. SPI read commands do not change codec configuration.
// Serialized with stream and power changes by the caller.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn dgx_oxygen_read_playback_path(callbacks: DgxRegisterIoCallbacks) -> u32 {
    let mut c = OxygenController::new(CallbackRegisterIo { callbacks });
    let mut result = [0; 4];
    for (i, reg) in [
        Cs4245Register::DacControl1,
        Cs4245Register::MclkFrequency,
        Cs4245Register::SignalSelect,
        Cs4245Register::DacControl2,
    ]
    .into_iter()
    .enumerate()
    {
        let Ok(value) = c.read_cs4245_register(reg) else {
            return u32::MAX;
        };
        result[i] = value;
    }
    u32::from_le_bytes(result)
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn dgx_oxygen_read_codec_state(callbacks: DgxRegisterIoCallbacks) -> u32 {
    let mut c = OxygenController::new(CallbackRegisterIo { callbacks });
    let mut result = [0; 4];
    for (i, reg) in [
        Cs4245Register::ChipId,
        Cs4245Register::PowerControl,
        Cs4245Register::AdcControl,
        Cs4245Register::AnalogInput,
    ]
    .into_iter()
    .enumerate()
    {
        let Ok(value) = c.read_cs4245_register(reg) else {
            return u32::MAX;
        };
        result[i] = value;
    }
    u32::from_le_bytes(result)
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn dgx_oxygen_set_levels(
    callbacks: DgxRegisterIoCallbacks,
    mode: u32,
    balance: u32,
    mic: u32,
) -> u32 {
    if mode > 3 || balance > 48 || mic > 48 {
        return 0;
    }
    let mut c = OxygenController::new(CallbackRegisterIo { callbacks });
    let Ok(old) = read_levels(&mut c) else {
        return 0;
    };
    let [old_a, old_b, old_pga_a, old_pga_b] = old;
    let (a, b) = headphone_dac_pair(mode, balance);
    let pga = mic_pga_register(mic);
    // Keep this no_std kernel path scalar and statically bounded. In
    // particular, avoid Iterator::skip/advance_by and indexed rollback:
    // pulling host core helpers into the WDK link can require the user-mode
    // exception/float runtime. The WDK link must pass without stub symbols.
    if !c.commit_dac_pair(a, b) {
        return 0;
    }
    let capture_ok = (old_pga_a == pga
        || c.write_cs4245_register(Cs4245Register::PgaAControl, pga).is_ok())
        && (old_pga_b == pga
            || c.write_cs4245_register(Cs4245Register::PgaBControl, pga).is_ok());
    if capture_ok && read_levels(&mut c) == Ok([a, b, pga, pga]) {
        return 1;
    }
    // Both previous capture bytes and the exact stereo pair are restored
    // best-effort; do not report success when the bus or readback failed.
    let _ = c.write_cs4245_register(Cs4245Register::PgaAControl, old_pga_a);
    let _ = c.write_cs4245_register(Cs4245Register::PgaBControl, old_pga_b);
    let _ = c.commit_dac_pair(old_a, old_b);
    0
}

/// Apply playback only. No capture PGA, GPIO, DSP, DMA or clock writes.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn dgx_oxygen_set_headphone_levels(callbacks:DgxRegisterIoCallbacks,mode:u32,balance:u32)->u32 {
    let mut c=OxygenController::new(CallbackRegisterIo {callbacks});
    u32::from(c.commit_headphone_dac(mode,balance))
}

/// Capture-only PGA transaction. Never touches the headphone DAC or freeze latch.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn dgx_oxygen_set_mic_gain(callbacks: DgxRegisterIoCallbacks, mic: u32) -> u32 {
    if mic > 48 { return 0; }
    use Cs4245Register::{PgaAControl, PgaBControl};
    let mut c = OxygenController::new(CallbackRegisterIo { callbacks });
    let Ok(a) = c.read_cs4245_register(PgaAControl) else { return 0; };
    let Ok(b) = c.read_cs4245_register(PgaBControl) else { return 0; };
    let pga = mic_pga_register(mic);
    let ok = (a == pga || c.write_cs4245_register(PgaAControl, pga).is_ok())
        && (b == pga || c.write_cs4245_register(PgaBControl, pga).is_ok())
        && c.read_cs4245_register(PgaAControl) == Ok(pga)
        && c.read_cs4245_register(PgaBControl) == Ok(pga);
    if ok { return 1; }
    let _ = c.write_cs4245_register(PgaAControl, a);
    let _ = c.write_cs4245_register(PgaBControl, b);
    0
}

/// Apply the CS4245 DAC speed-family and MCLK settings for a supported rate.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn dgx_oxygen_configure_dac_rate(
    callbacks: DgxRegisterIoCallbacks,
    rate_hz: u32,
) -> u32 {
    let mut controller = OxygenController::new(CallbackRegisterIo { callbacks });
    let Ok(dac_control) = controller.read_cs4245_register(Cs4245Register::DacControl1) else {
        return 0;
    };
    let Ok(mclk) = controller.read_cs4245_register(Cs4245Register::MclkFrequency) else {
        return 0;
    };
    let Some((next_dac_control, next_mclk)) = configure_dac_clock(dac_control, mclk, rate_hz)
    else {
        return 0;
    };
    if controller
        .write_cs4245_register(Cs4245Register::DacControl1, next_dac_control)
        .is_err()
        || controller
            .write_cs4245_register(Cs4245Register::MclkFrequency, next_mclk)
            .is_err()
    {
        return 0;
    }
    u32::from(controller.read_cs4245_register(Cs4245Register::DacControl1)==Ok(next_dac_control)
        && controller.read_cs4245_register(Cs4245Register::MclkFrequency)==Ok(next_mclk))
}

/// Select front-panel AUX DAC output or rear output, preserving unrelated bits.
/// Caller holds the stream-state mutex and mutes the analog output.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn dgx_oxygen_select_output(
    callbacks: DgxRegisterIoCallbacks,
    front_panel: u32,
) -> u32 {
    if front_panel > 1 {
        return 0;
    }
    let mut controller = OxygenController::new(CallbackRegisterIo { callbacks });
    let Ok(signal) = controller.read_cs4245_register(Cs4245Register::SignalSelect) else {
        return 0;
    };
    // CS4245 A_OUT_SEL: 0x20 routes DAC to AUXOUT (front headphone amp);
    // 0x00 disables AUXOUT for rear headphone or speaker paths.
    let next = (signal & !0x60) | if front_panel == 1 { 0x20 } else { 0 };
    if next != signal
        && controller
            .write_cs4245_register(Cs4245Register::SignalSelect, next)
            .is_err()
    {
        return 0;
    }
    u32::from(controller.read_cs4245_register(Cs4245Register::SignalSelect)==Ok(next))
}

/// Reapply the configured headphone attenuation with analog output disabled.
/// Caller holds the stream-state mutex and keeps the output disabled on failure.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn dgx_oxygen_reapply_headphone(
    callbacks: DgxRegisterIoCallbacks,
    mode: u32,
    balance: u32,
) -> u32 {
    let mut controller = OxygenController::new(CallbackRegisterIo { callbacks });
    u32::from(controller.commit_headphone_dac(mode, balance))
}

/// Return the physical microphone mux selection, not the cached setting.
/// No arbitrary register offsets or raw port access.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn dgx_oxygen_read_mic_source(callbacks: DgxRegisterIoCallbacks) -> u32 {
    let mut c = OxygenController::new(CallbackRegisterIo { callbacks });
    match c.read_cs4245_register(Cs4245Register::AnalogInput) {
        Ok(v) if v & 7 == 0 => 0,
        Ok(v) if v & 7 == 2 => 1,
        _ => u32::MAX,
    }
}

#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn dgx_oxygen_select_mic(callbacks: DgxRegisterIoCallbacks, source: u32) -> u32 {
    if source > 1 { return 0; }
    let mut c = OxygenController::new(CallbackRegisterIo { callbacks });
    u32::from(c.select_microphone(source == 1))
}

/// Apply the CS4245 ADC speed-family and MCLK settings for a supported rate.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn dgx_oxygen_configure_adc_rate(
    callbacks: DgxRegisterIoCallbacks,
    rate_hz: u32,
) -> u32 {
    let mut controller = OxygenController::new(CallbackRegisterIo { callbacks });
    let Ok(adc_control) = controller.read_cs4245_register(Cs4245Register::AdcControl) else {
        return 0;
    };
    let Ok(mclk) = controller.read_cs4245_register(Cs4245Register::MclkFrequency) else {
        return 0;
    };
    let Some((next_adc_control, next_mclk)) = configure_adc_clock(adc_control, mclk, rate_hz)
    else {
        return 0;
    };
    if controller
        .write_cs4245_register(Cs4245Register::AdcControl, next_adc_control)
        .is_err()
        || controller
            .write_cs4245_register(Cs4245Register::MclkFrequency, next_mclk)
            .is_err()
    {
        return 0;
    }
    1
}

/// Packed result bits returned to the WDK ISR:
/// - bit 63: claimed
/// - bits 0..7: elapsed DMA channels
/// - bits 8..23: next persistent interrupt mask
/// - bits 24..39: status bits to mask-toggle acknowledge
/// - bits 40..43: SPDIF/GPIO/MIDI/AC97 deferred flags
const CLAIMED: u64 = 1 << 63;

/// Decode one CMI8788 interrupt-status sample without allocation or hardware I/O.
///
/// The WDK boundary performs port reads/writes and owns the interrupt lifetime;
/// this function keeps the controller's policy in the Rust core.
// The exported symbol name is required by the WDK C++ linker; the function itself remains safe.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn dgx_oxygen_interrupt_plan(
    interrupt_status: u16,
    running_channels: u8,
    current_interrupt_mask: u16,
) -> u64 {
    let Some(plan) =
        OxygenInterruptPlan::decode(interrupt_status, running_channels, current_interrupt_mask)
    else {
        return 0;
    };

    let deferred_flags = (u64::from(plan.inspect_spdif_control as u8) << 40)
        | (u64::from(plan.schedule_gpio_work as u8) << 41)
        | (u64::from(plan.service_midi as u8) << 42)
        | (u64::from(plan.wake_ac97_waiter as u8) << 43);

    CLAIMED
        | u64::from(plan.elapsed_stream_mask)
        | (u64::from(plan.next_interrupt_mask) << 8)
        | (u64::from(plan.mask_ack_status) << 24)
        | deferred_flags
}

/// Validate a CMI8788 DMA buffer and pack its dword-count registers.
/// Engine 0 is a stereo DMA engine; engine 1 is the multichannel engine.
/// Bit 63 indicates success, bits 24..47 hold buffer-count-minus-one, and
/// bits 0..23 hold period-count-minus-one. Zero indicates invalid parameters.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "system" fn dgx_oxygen_dma_plan(
    engine: u8,
    dma_address: u64,
    buffer_bytes: u32,
    period_bytes: u32,
) -> u64 {
    let engine = match engine {
        0 => DmaEngine::Stereo,
        1 => DmaEngine::Multichannel,
        _ => return 0,
    };

    let Ok(config) = DmaTransferConfig::new(engine, dma_address, buffer_bytes, period_bytes) else {
        return 0;
    };

    (1 << 63)
        | (u64::from(config.buffer_count_dwords_minus_one()) << 24)
        | u64::from(config.period_count_dwords_minus_one())
}

#[cfg(not(test))]
#[panic_handler]
fn panic(_info: &PanicInfo<'_>) -> ! {
    // A kernel panic must never unwind across the C ABI boundary.
    loop {
        core::hint::spin_loop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dgx_hw::interrupt::status;
    use std::prelude::v1::*;

    // Exercise the real exported ABI without hardware, through a stateful
    // SPI register model. This is separate from the portable controller test.
    use dgx_hw::oxygen::{reg, CS4245_SPI_ADDRESS_READ, CS4245_SPI_ADDRESS_WRITE, SPI_DATA_LENGTH_3};
    use std::cell::RefCell;

    struct TestCodec {
        io: [u8; 256],
        codec: [u8; 17],
        address: usize,
        stuck: Option<usize>,
    }

    impl TestCodec {
        fn new() -> Self {
            let mut codec = [0; 17];
            codec[1] = 0xc3;
            codec[7] = 0x11;
            codec[8] = 0x12;
            codec[10] = 0x20;
            codec[11] = 0x20;
            codec[12] = 0xe0;
            Self { io: [0; 256], codec, address: 0, stuck: None }
        }

        fn write(&mut self, r: u8, value: u8) {
            self.io[usize::from(r)] = value;
            if r != reg::SPI_CONTROL {
                return;
            }
            let d1 = self.io[usize::from(reg::SPI_DATA1)];
            let d2 = self.io[usize::from(reg::SPI_DATA2)];
            if value & SPI_DATA_LENGTH_3 != 0 {
                let address = usize::from(d2);
                if address > 0 && address < self.codec.len() &&
                    self.io[usize::from(reg::SPI_DATA3)] == CS4245_SPI_ADDRESS_WRITE &&
                    self.stuck != Some(address) {
                    self.codec[address] = d1;
                }
            } else if d2 == CS4245_SPI_ADDRESS_WRITE {
                self.address = usize::from(d1);
            } else if d2 == CS4245_SPI_ADDRESS_READ {
                self.io[usize::from(reg::SPI_DATA1)] = self.codec.get(self.address).copied().unwrap_or(0xff);
            }
            // The mock bus completes immediately; no real I/O or sleep.
            self.io[usize::from(reg::SPI_CONTROL)] = 0;
        }
    }

    std::thread_local! {
        static CODEC: RefCell<TestCodec> = RefCell::new(TestCodec::new());
    }

    extern "system" fn read8(_: *mut c_void, r: u8) -> u8 {
        CODEC.with(|m| m.borrow().io[usize::from(r)])
    }
    extern "system" fn write8(_: *mut c_void, r: u8, v: u8) {
        CODEC.with(|m| m.borrow_mut().write(r, v));
    }
    extern "system" fn read32(_: *mut c_void, _: u8) -> u32 { 0 }
    extern "system" fn write16(_: *mut c_void, _: u8, _: u16) {}
    extern "system" fn write32(_: *mut c_void, _: u8, _: u32) {}
    extern "system" fn delay(_: *mut c_void, _: u32) {}

    fn callbacks() -> DgxRegisterIoCallbacks {
        DgxRegisterIoCallbacks {
            context: core::ptr::null_mut(),
            read8, read32, write8, write16, write32,
            delay_us: delay, delay_ms: delay,
        }
    }

    #[test]
    fn headphone_only_abi_keeps_capture_and_commits_all_three_modes() {
        CODEC.with(|m| *m.borrow_mut() = TestCodec::new());
        for (mode, wanted) in [(1, 0x20u8), (2, 0x0e), (3, 0), (1, 0x20)] {
            assert_eq!(dgx_oxygen_set_headphone_levels(callbacks(), mode, 24), 1);
            assert_eq!(dgx_oxygen_read_levels(callbacks()).to_le_bytes(), [wanted, wanted, 0x12, 0x11]);
            CODEC.with(|m| assert_eq!(m.borrow().codec[2], 0));
        }
    }

    #[test]
    fn combined_abi_restores_original_dac_pair_on_capture_failure() {
        for stuck in [7, 8] {
            CODEC.with(|m| {
                let mut codec = TestCodec::new();
                // Preserve unequal old DAC levels, including balance.
                codec.codec[10] = 0x24;
                codec.stuck = Some(stuck);
                *m.borrow_mut() = codec;
            });
            assert_eq!(dgx_oxygen_set_levels(callbacks(), 3, 24, 24), 0);
            assert_eq!(dgx_oxygen_read_levels(callbacks()).to_le_bytes(), [0x24, 0x20, 0x12, 0x11]);
            CODEC.with(|m| assert_eq!(m.borrow().codec[2], 0));
        }
    }

    #[test]
    fn separate_capture_failure_does_not_undo_successful_exciter() {
        for stuck in [7, 8] {
            CODEC.with(|m| *m.borrow_mut() = TestCodec::new());
            assert_eq!(dgx_oxygen_set_headphone_levels(callbacks(), 3, 24), 1);
            CODEC.with(|m| m.borrow_mut().stuck = Some(stuck));
            assert_eq!(dgx_oxygen_set_mic_gain(callbacks(), 24), 0);
            assert_eq!(dgx_oxygen_read_levels(callbacks()).to_le_bytes(), [0, 0, 0x12, 0x11]);
            CODEC.with(|m| m.borrow_mut().stuck = None);
            assert_eq!(dgx_oxygen_set_mic_gain(callbacks(), 24), 1);
            assert_eq!(dgx_oxygen_read_levels(callbacks()).to_le_bytes(), [0, 0, 0, 0]);
        }
    }

    #[test]
    fn combined_abi_updates_capture_and_playback_on_success() {
        CODEC.with(|m| *m.borrow_mut() = TestCodec::new());
        assert_eq!(dgx_oxygen_set_levels(callbacks(), 2, 30, 24), 1);
        assert_eq!(dgx_oxygen_read_levels(callbacks()).to_le_bytes(), [0x14, 0x0e, 0, 0]);
        assert_eq!(dgx_oxygen_set_levels(callbacks(), 4, 24, 24), 0);
        assert_eq!(dgx_oxygen_read_levels(callbacks()).to_le_bytes(), [0x14, 0x0e, 0, 0]);
    }

    #[test]
    fn packs_shared_interrupt_and_acknowledgement_plan() {
        let packed = dgx_oxygen_interrupt_plan(
            status::CHANNEL_A | status::SPDIF_INPUT_DETECT | status::GPIO,
            status::CHANNEL_A as u8,
            status::SPDIF_INPUT_DETECT | status::GPIO,
        );

        assert_ne!(packed & CLAIMED, 0);
        assert_eq!(packed as u8, status::CHANNEL_A as u8);
        assert_eq!(((packed >> 8) & 0xffff) as u16, status::GPIO);
        assert_eq!(
            ((packed >> 24) & 0xffff) as u16,
            status::CHANNEL_A | status::SPDIF_INPUT_DETECT | status::GPIO
        );
        assert_ne!(packed & (1 << 40), 0);
        assert_ne!(packed & (1 << 41), 0);
    }

    #[test]
    fn zero_status_is_not_claimed() {
        assert_eq!(dgx_oxygen_interrupt_plan(0, 0x3f, 0xffff), 0);
    }

    #[test]
    fn dma_plan_packs_valid_stereo_counts() {
        let plan = dgx_oxygen_dma_plan(0, 0x1000, 4096, 1024);
        assert_ne!(plan & CLAIMED, 0);
        assert_eq!(((plan >> 24) & 0x00ff_ffff) as u32, 1023);
        assert_eq!((plan & 0x00ff_ffff) as u32, 255);
    }

    #[test]
    fn dma_plan_rejects_addresses_outside_32_bit_window() {
        assert_eq!(dgx_oxygen_dma_plan(0, 0xFFFF_F000, 8192, 1024), 0);
    }

    #[test]
    fn dma_plan_rejects_misaligned_or_unsupported_inputs() {
        assert_eq!(dgx_oxygen_dma_plan(0, 0x1001, 4096, 1024), 0);
        assert_eq!(dgx_oxygen_dma_plan(0, 0x1000, 4096, 63), 0);
        assert_eq!(dgx_oxygen_dma_plan(7, 0x1000, 4096, 1024), 0);
    }
}

//! Small no_std ABI boundary used by the WDK C++ glue.
#![no_std]
#![deny(unsafe_code)]
#[cfg(test)]
extern crate std;

#[cfg(not(test))]
use core::panic::PanicInfo;
use dgx_hw::interrupt::OxygenInterruptPlan;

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
}

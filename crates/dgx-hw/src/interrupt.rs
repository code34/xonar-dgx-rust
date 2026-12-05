//! Pure interrupt-status decoding for the CMI8788 Oxygen controller.
//!
//! The register values and acknowledgement sequence mirror the upstream Linux
//! Oxygen handler. This module does not register an ISR or perform port I/O.

pub const OXYGEN_INTERRUPT_STATUS_REGISTER: u8 = 0x46;
pub const OXYGEN_INTERRUPT_MASK_REGISTER: u8 = 0x44;
pub const OXYGEN_SPDIF_CONTROL_REGISTER: u8 = 0x70;

pub mod status {
    pub const CHANNEL_A: u16 = 0x0001;
    pub const CHANNEL_B: u16 = 0x0002;
    pub const CHANNEL_C: u16 = 0x0004;
    pub const CHANNEL_SPDIF: u16 = 0x0008;
    pub const CHANNEL_MULTICH: u16 = 0x0010;
    pub const CHANNEL_AC97: u16 = 0x0020;
    pub const CHANNEL_MASK: u16 = 0x003f;

    pub const SPDIF_INPUT_DETECT: u16 = 0x0100;
    pub const MCU: u16 = 0x0200;
    pub const TWO_WIRE: u16 = 0x0400;
    pub const GPIO: u16 = 0x0800;
    pub const MIDI: u16 = 0x1000;
    pub const MCB: u16 = 0x2000;
    pub const AC97: u16 = 0x4000;

    /// Bits acknowledged by temporarily masking them, as in oxygen_interrupt().
    pub const MASK_TOGGLE_ACK: u16 =
        CHANNEL_MASK | SPDIF_INPUT_DETECT | GPIO | AC97;
}

pub mod spdif_control {
    /// Write-one-to-clear status bits in OXYGEN_SPDIF_CONTROL.
    pub const SENSE_INTERRUPT: u32 = 0x0000_2000;
    pub const LOCK_INTERRUPT: u32 = 0x0000_4000;
    pub const RATE_INTERRUPT: u32 = 0x0000_8000;
    pub const INTERRUPT_MASK: u32 =
        SENSE_INTERRUPT | LOCK_INTERRUPT | RATE_INTERRUPT;

    /// Return only the asserted W1C bits; callers must preserve unrelated control bits.
    pub const fn acknowledged_bits(control_value: u32) -> u32 {
        control_value & INTERRUPT_MASK
    }
}

/// Work and acknowledgement decisions derived from one status-register read.
///
/// The PortCls ISR must perform the register operations at the correct IRQL and
/// synchronize shared mask state. Deferred work must run outside the ISR.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OxygenInterruptPlan {
    /// A nonzero status means this device asserted an interrupt on the shared line.
    pub claimed: bool,
    /// DMA channels whose period completion should be reported to stream clients.
    pub elapsed_stream_mask: u8,
    /// Whether the SPDIF input-detect path needs its control register inspected.
    pub inspect_spdif_control: bool,
    pub schedule_gpio_work: bool,
    pub service_midi: bool,
    pub wake_ac97_waiter: bool,
    /// Persistent interrupt mask after the Linux driver's SPDIF re-arm policy.
    pub next_interrupt_mask: u16,
    /// If present, write these two values in order to acknowledge status bits.
    pub mask_ack_writes: Option<[u16; 2]>,
    /// Status bits handled by the mask-toggle acknowledgement sequence.
    pub mask_ack_status: u16,
}

impl OxygenInterruptPlan {
    pub const fn decode(
        interrupt_status: u16,
        running_channels: u8,
        current_interrupt_mask: u16,
    ) -> Option<Self> {
        if interrupt_status == 0 {
            return None;
        }

        let mask_ack_status = interrupt_status & status::MASK_TOGGLE_ACK;
        let next_interrupt_mask = if interrupt_status & status::SPDIF_INPUT_DETECT != 0 {
            current_interrupt_mask & !status::SPDIF_INPUT_DETECT
        } else {
            current_interrupt_mask
        };

        let mask_ack_writes = if mask_ack_status != 0 {
            Some([
                next_interrupt_mask & !mask_ack_status,
                next_interrupt_mask,
            ])
        } else {
            None
        };

        Some(Self {
            claimed: true,
            elapsed_stream_mask: (interrupt_status & status::CHANNEL_MASK) as u8
                & running_channels,
            inspect_spdif_control: interrupt_status & status::SPDIF_INPUT_DETECT != 0,
            schedule_gpio_work: interrupt_status & status::GPIO != 0,
            service_midi: interrupt_status & status::MIDI != 0,
            wake_ac97_waiter: interrupt_status & status::AC97 != 0,
            next_interrupt_mask,
            mask_ack_writes,
            mask_ack_status,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_status_is_a_shared_interrupt_not_owned_by_this_device() {
        assert_eq!(OxygenInterruptPlan::decode(0, 0x3f, 0xffff), None);
    }

    #[test]
    fn dma_period_events_are_limited_to_running_channels() {
        let plan = OxygenInterruptPlan::decode(
            status::CHANNEL_A | status::CHANNEL_C | status::CHANNEL_MULTICH,
            0b0000_0101,
            0,
        )
        .unwrap();

        assert!(plan.claimed);
        assert_eq!(plan.elapsed_stream_mask, 0b0000_0101);
        assert_eq!(
            plan.mask_ack_status,
            status::CHANNEL_A | status::CHANNEL_C | status::CHANNEL_MULTICH
        );
        assert_eq!(
            plan.mask_ack_writes,
            Some([0, 0])
        );
    }

    #[test]
    fn spdif_detect_is_masked_until_deferred_status_work_rearms_it() {
        let current_mask = status::SPDIF_INPUT_DETECT | status::GPIO;
        let plan = OxygenInterruptPlan::decode(
            status::SPDIF_INPUT_DETECT,
            0,
            current_mask,
        )
        .unwrap();

        assert!(plan.inspect_spdif_control);
        assert_eq!(plan.next_interrupt_mask, status::GPIO);
        assert_eq!(
            plan.mask_ack_writes,
            Some([0, status::GPIO])
        );
    }

    #[test]
    fn gpio_midi_and_ac97_events_are_decoded_separately() {
        let plan = OxygenInterruptPlan::decode(
            status::GPIO | status::MIDI | status::AC97,
            0,
            0,
        )
        .unwrap();

        assert!(plan.schedule_gpio_work);
        assert!(plan.service_midi);
        assert!(plan.wake_ac97_waiter);
        assert_eq!(plan.mask_ack_status, status::GPIO | status::AC97);
    }

    #[test]
    fn spdif_control_acknowledges_only_asserted_write_one_to_clear_bits() {
        let control = 0xA5A5_2000 | spdif_control::LOCK_INTERRUPT;
        assert_eq!(
            spdif_control::acknowledged_bits(control),
            spdif_control::SENSE_INTERRUPT | spdif_control::LOCK_INTERRUPT
        );
    }

    #[test]
    fn unknown_nonzero_status_is_still_claimed_without_fabricated_work() {
        let plan = OxygenInterruptPlan::decode(0x8000, 0, 0).unwrap();
        assert!(plan.claimed);
        assert_eq!(plan.elapsed_stream_mask, 0);
        assert!(!plan.inspect_spdif_control);
        assert!(!plan.schedule_gpio_work);
        assert!(!plan.service_midi);
        assert!(!plan.wake_ac97_waiter);
        assert_eq!(plan.mask_ack_writes, None);
    }
}

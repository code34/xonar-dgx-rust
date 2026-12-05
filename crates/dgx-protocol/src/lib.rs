//! Shared, hardware-independent project types.
#![no_std]
#![forbid(unsafe_code)]
#[cfg(test)]
extern crate std;

pub mod cmi8788;

/// PCI identity captured from the owner's Windows Device Manager.
pub const PCI_VENDOR_ID: u16 = 0x13F6;
pub const PCI_DEVICE_ID: u16 = 0x8788;
pub const ASUS_SUBSYSTEM_ID: u32 = 0x8521_1043;
pub const DEVICE_REVISION: u8 = 0x00;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleFormat {
    S16,
    S24,
    S32,
    F32,
}

/// Sample rates published by ASUS for DGX analog and S/PDIF endpoints.
/// This is deliberately narrower than the CMI8788 silicon's 192 kHz ceiling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SampleRate {
    Hz44100,
    Hz48000,
    Hz96000,
}

/// ASUS-published rates for the DGX analog and S/PDIF endpoints, in Hz.
pub const DGX_PUBLISHED_SAMPLE_RATES_HZ: [u32; 3] = [44_100, 48_000, 96_000];

impl SampleRate {
    pub const fn as_hz(self) -> u32 {
        match self {
            Self::Hz44100 => 44_100,
            Self::Hz48000 => 48_000,
            Self::Hz96000 => 96_000,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::*;

    #[test]
    fn pci_identity_matches_device_manager() {
        assert_eq!((PCI_VENDOR_ID, PCI_DEVICE_ID), (0x13F6, 0x8788));
        assert_eq!(ASUS_SUBSYSTEM_ID, 0x8521_1043);
        assert_eq!(DEVICE_REVISION, 0);
    }

    #[test]
    fn sample_rates_are_exact() {
        assert_eq!(SampleRate::Hz44100.as_hz(), 44_100);
        assert_eq!(SampleRate::Hz48000.as_hz(), 48_000);
        assert_eq!(SampleRate::Hz96000.as_hz(), 96_000);
        assert_eq!(DGX_PUBLISHED_SAMPLE_RATES_HZ, [44_100, 48_000, 96_000]);
    }
}

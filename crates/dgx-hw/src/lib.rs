//! Hardware identity and verified, side-effect-free hardware protocol models.
#![no_std]
#![forbid(unsafe_code)]
#[cfg(test)]
extern crate std;

pub mod interrupt;
pub mod oxygen;
pub mod pci;

pub use dgx_protocol::{ASUS_SUBSYSTEM_ID, DEVICE_REVISION, PCI_DEVICE_ID, PCI_VENDOR_ID};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceIdentity {
    pub vendor_id: u16,
    pub device_id: u16,
    pub subsystem_id: u32,
    pub revision: u8,
}

pub const XONAR_DGX_IDENTITY: DeviceIdentity = DeviceIdentity {
    vendor_id: PCI_VENDOR_ID,
    device_id: PCI_DEVICE_ID,
    subsystem_id: ASUS_SUBSYSTEM_ID,
    revision: DEVICE_REVISION,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::*;

    #[test]
    fn board_identity_is_consistent() {
        assert_eq!(XONAR_DGX_IDENTITY.vendor_id, 0x13F6);
        assert_eq!(XONAR_DGX_IDENTITY.device_id, 0x8788);
        assert_eq!(XONAR_DGX_IDENTITY.subsystem_id, 0x8521_1043);
    }
}

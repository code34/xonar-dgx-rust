//! PCI resource validation for the CMI8788 register port.
//!
//! The upstream Oxygen driver requires BAR0 to be an I/O-port resource of at
//! least 0x100 bytes. This module validates translated PnP resource metadata;
//! it does not claim or access the resource itself.

/// Required size of the CMI8788 I/O register window (OXYGEN_IO_SIZE).
pub const OXYGEN_IO_WINDOW_BYTES: u32 = 0x100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PciResourceKind {
    Port,
    Memory,
    Interrupt,
    Dma,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PciResourceDescriptor {
    /// Resource type reported by the Windows translated resource list.
    pub kind: PciResourceKind,
    /// Translated system resource start supplied by Plug and Play.
    pub start: u64,
    /// Length in bytes (or the resource-specific length).
    pub length: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PciResourceError {
    Bar0IsNotPortIo,
    PortWindowTooSmall { actual: u32, required: u32 },
    EmptyPortWindow,
    AddressOverflow,
    RegisterOutsideWindow { offset: u8, width: u8, length: u32 },
    MisalignedRegisterAccess { offset: u8, width: u8 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortAccessWidth {
    U8,
    U16,
    U32,
}

impl PortAccessWidth {
    pub const fn bytes(self) -> u8 {
        match self {
            Self::U8 => 1,
            Self::U16 => 2,
            Self::U32 => 4,
        }
    }
}

/// A validated view of the translated BAR0 port range.
///
/// Construction must happen only after the Windows PnP layer has identified
/// the descriptor corresponding to PCI BAR0. Do not select a resource merely
/// because it happens to be the first descriptor of a convenient size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OxygenPortWindow {
    start: u64,
    length: u32,
}

impl OxygenPortWindow {
    pub fn from_bar0(descriptor: PciResourceDescriptor) -> Result<Self, PciResourceError> {
        if descriptor.kind != PciResourceKind::Port {
            return Err(PciResourceError::Bar0IsNotPortIo);
        }
        if descriptor.length == 0 {
            return Err(PciResourceError::EmptyPortWindow);
        }
        if descriptor.length < OXYGEN_IO_WINDOW_BYTES {
            return Err(PciResourceError::PortWindowTooSmall {
                actual: descriptor.length,
                required: OXYGEN_IO_WINDOW_BYTES,
            });
        }
        descriptor
            .start
            .checked_add(u64::from(descriptor.length - 1))
            .ok_or(PciResourceError::AddressOverflow)?;

        Ok(Self {
            start: descriptor.start,
            length: descriptor.length,
        })
    }

    /// Returns the absolute port address for one register access.
    /// The caller must use the matching Windows READ_PORT/WRITE_PORT width.
    pub fn port_address(
        self,
        register_offset: u8,
        width: PortAccessWidth,
    ) -> Result<u64, PciResourceError> {
        let access_width = width.bytes();
        let end = u32::from(register_offset) + u32::from(access_width);
        if end > self.length {
            return Err(PciResourceError::RegisterOutsideWindow {
                offset: register_offset,
                width: access_width,
                length: self.length,
            });
        }
        if !register_offset.is_multiple_of(access_width) {
            return Err(PciResourceError::MisalignedRegisterAccess {
                offset: register_offset,
                width: access_width,
            });
        }
        self.start
            .checked_add(u64::from(register_offset))
            .ok_or(PciResourceError::AddressOverflow)
    }

    pub const fn length(self) -> u32 {
        self.length
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::*;

    fn bar0(kind: PciResourceKind, start: u64, length: u32) -> PciResourceDescriptor {
        PciResourceDescriptor {
            kind,
            start,
            length,
        }
    }

    #[test]
    fn accepts_linux_documented_bar0_port_window() {
        let window = OxygenPortWindow::from_bar0(bar0(PciResourceKind::Port, 0xD000, 0x100))
            .expect("valid BAR0 I/O range");
        assert_eq!(window.length(), 0x100);
        assert_eq!(window.port_address(0x98, PortAccessWidth::U8), Ok(0xD098));
        assert_eq!(window.port_address(0x20, PortAccessWidth::U32), Ok(0xD020));
        assert_eq!(window.port_address(0x44, PortAccessWidth::U16), Ok(0xD044));
    }

    #[test]
    fn rejects_memory_bar_instead_of_mapping_it_as_mmio() {
        assert_eq!(
            OxygenPortWindow::from_bar0(bar0(PciResourceKind::Memory, 0xF000_0000, 0x100)),
            Err(PciResourceError::Bar0IsNotPortIo)
        );
    }

    #[test]
    fn rejects_short_or_empty_port_ranges() {
        assert_eq!(
            OxygenPortWindow::from_bar0(bar0(PciResourceKind::Port, 0xD000, 0xFF)),
            Err(PciResourceError::PortWindowTooSmall {
                actual: 0xFF,
                required: OXYGEN_IO_WINDOW_BYTES
            })
        );
        assert_eq!(
            OxygenPortWindow::from_bar0(bar0(PciResourceKind::Port, 0xD000, 0)),
            Err(PciResourceError::EmptyPortWindow)
        );
    }

    #[test]
    fn rejects_accesses_that_cross_the_resource_boundary() {
        let window =
            OxygenPortWindow::from_bar0(bar0(PciResourceKind::Port, 0xD000, 0x100)).unwrap();
        assert_eq!(
            window.port_address(0xFF, PortAccessWidth::U16),
            Err(PciResourceError::RegisterOutsideWindow {
                offset: 0xFF,
                width: 2,
                length: 0x100
            })
        );
    }

    #[test]
    fn rejects_misaligned_word_and_dword_accesses() {
        let window =
            OxygenPortWindow::from_bar0(bar0(PciResourceKind::Port, 0xD000, 0x100)).unwrap();
        assert_eq!(
            window.port_address(0x99, PortAccessWidth::U16),
            Err(PciResourceError::MisalignedRegisterAccess {
                offset: 0x99,
                width: 2
            })
        );
        assert_eq!(
            window.port_address(0x22, PortAccessWidth::U32),
            Err(PciResourceError::MisalignedRegisterAccess {
                offset: 0x22,
                width: 4
            })
        );
    }

    #[test]
    fn rejects_absolute_address_overflow() {
        assert_eq!(
            OxygenPortWindow::from_bar0(bar0(PciResourceKind::Port, u64::MAX - 0x7F, 0x100)),
            Err(PciResourceError::AddressOverflow)
        );
    }
}

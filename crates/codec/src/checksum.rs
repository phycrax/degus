const MODBUS: crc::Crc<u16> = crc::Crc::<u16>::new(&crc::CRC_16_MODBUS);

/// Computes the CRC-16/MODBUS checksum of a frame's content.
///
/// [`Crc`] computes it in software. Implement this trait to use a CRC peripheral instead. 
/// Implementors should return the checksum as a plain little-endian `u16`.
pub trait Checksum {
    /// Returns the checksum of `content`.
    fn compute(&mut self, content: &[u8]) -> u16;
}

impl<T: Checksum + ?Sized> Checksum for &mut T {
    fn compute(&mut self, content: &[u8]) -> u16 {
        (**self).compute(content)
    }
}

/// Computes CRC-16/MODBUS with the [`crc`](https://docs.rs/crc) crate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Crc;

impl Crc {
    /// Returns `Some(Crc)`, for frames that carry CRC.
    #[must_use]
    pub const fn on() -> Option<Self> {
        Some(Self)
    }

    /// Returns `None`, for frames without CRC.
    #[must_use]
    pub const fn off() -> Option<Self> {
        None
    }
}

impl Checksum for Crc {
    fn compute(&mut self, content: &[u8]) -> u16 {
        MODBUS.checksum(content)
    }
}

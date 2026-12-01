//! What both gray font files share: the index entries, the sealed
//! header, and where glyphs may sit in flash.

use crc::{CRC_16_MODBUS, Crc};

use super::font::GrayChar;
use crate::error::{Error, Result};

pub(super) const ENTRY_LEN: usize = 5;
/// The CRC and the length cover the file from here on.
pub(super) const CRC_START: usize = 8;
/// The top nibble of an entry's address word.
const GLYPH: u8 = 0xF;
const CARRIAGE_RETURN: u8 = 1;
const LINE_FEED: u8 = 2;
const SPACE: u8 = 3;
/// Glyph addresses take the low 28 bits of an entry's address word.
const ADDRESS_MASK: u32 = 0x0FFF_FFFF;
/// Flash bytes per file number: the display stores file N at N × 256 KB.
pub(super) const SLOT_SIZE: u64 = 256 * 1024;
/// A glyph must not cross a multiple of this in flash.
const FLASH_BANK: u64 = 16 * 1024 * 1024;

/// What an index entry holds.
pub(super) enum Entry {
    Empty,
    /// A space, carriage return or line feed.
    Char(GrayChar),
    /// A glyph `width` wide at `address` in the file.
    Glyph {
        width: u8,
        address: usize,
    },
}

/// Reads the index entry of `code`: a width, then the kind in the top
/// nibble of a big-endian address word.
pub(super) fn read_entry(code: u16, [width, a, b, c, d]: [u8; ENTRY_LEN]) -> Result<Entry> {
    let word = u32::from_be_bytes([a, b, c, d]);
    Ok(match (word >> 28) as u8 {
        0 => Entry::Empty,
        CARRIAGE_RETURN => Entry::Char(GrayChar::CarriageReturn { width }),
        LINE_FEED => Entry::Char(GrayChar::LineFeed { width }),
        SPACE => Entry::Char(GrayChar::Space { width }),
        GLYPH => Entry::Glyph {
            width,
            address: (word & ADDRESS_MASK) as usize,
        },
        kind => return Err(Error::GrayEntry { code, kind }),
    })
}

/// The index entry of `char`, whose glyph, if it has one, is at `address`.
pub(super) fn entry(char: &GrayChar, address: u32) -> [u8; ENTRY_LEN] {
    let (width, kind) = match char {
        GrayChar::CarriageReturn { width } => (*width, CARRIAGE_RETURN),
        GrayChar::LineFeed { width } => (*width, LINE_FEED),
        GrayChar::Space { width } => (*width, SPACE),
        GrayChar::Glyph(glyph) => (glyph.width, GLYPH),
    };
    let [a, b, c, d] = (u32::from(kind) << 28 | address).to_be_bytes();
    [width, a, b, c, d]
}

/// The address of a glyph `at` bytes into the file. An entry holds 28
/// bits of it.
pub(super) fn glyph_address(at: usize) -> Result<u32> {
    u32::try_from(at)
        .ok()
        .filter(|&address| address <= ADDRESS_MASK)
        .ok_or(Error::GrayTooLarge)
}

/// Writes the length, less 8, and the CRC into a finished file's header,
/// as fontbit4 and Font0_16 do.
pub(super) fn seal(bytes: &mut [u8]) -> Result<()> {
    let length = u32::try_from(bytes.len() - CRC_START).map_err(|_| Error::GrayTooLarge)?;
    bytes[8..12].copy_from_slice(&length.to_be_bytes());
    let crc = checksum(&bytes[CRC_START..]);
    bytes[6..8].copy_from_slice(&crc.to_le_bytes());
    Ok(())
}

/// Zero bytes to insert before a glyph of `len` bytes that would start at
/// flash address `start`, so that it does not cross a 16 MB boundary.
pub(super) fn bank_padding(start: u64, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    let last = start + len as u64 - 1;
    if start / FLASH_BANK == last / FLASH_BANK {
        0
    } else {
        (last / FLASH_BANK * FLASH_BANK - start) as usize
    }
}

/// CRC-16/MODBUS, as the ICL and WAE files have it.
pub(super) fn checksum(bytes: &[u8]) -> u16 {
    Crc::<u16>::new(&CRC_16_MODBUS).checksum(bytes)
}

pub(super) fn be32(bytes: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bank_padding_moves_glyphs_that_cross_16_mb() {
        // File 63 starts 256 KB below the first 16 MB boundary.
        let file = 63 * SLOT_SIZE;
        assert_eq!(bank_padding(file, 128), 0);
        assert_eq!(bank_padding(file + SLOT_SIZE - 128, 128), 0);
        assert_eq!(bank_padding(file + SLOT_SIZE - 127, 128), 127);
        assert_eq!(bank_padding(file, 0), 0);
    }
}

use std::collections::BTreeMap;
use std::fmt;
use std::ops::RangeInclusive;

use crate::error::{Error, Result};
use crate::gray::{
    CRC_START, Depth, ENTRY_LEN, Entry, GRAY_MAGIC, GrayChar, GrayEncoding, GrayFont, GrayGlyph,
    SLOT_SIZE, bank_padding, be32, checksum, entry, glyph_address, read_entry, seal,
};

/// The sizes a gray font 0 can hold: the size a control reads it at.
pub const GRAY_FONT0_SIZES: RangeInclusive<u8> = 4..=255;
/// The version byte of a gray font 0. Gray fonts have 1 there.
pub const GRAY_FONT0_VERSION: u8 = 2;

/// The header, which holds the table of sizes: the entry of size *s* at
/// *s* × 8.
const HEADER_LEN: usize = 0x800;
const SIZE_ENTRY_LEN: usize = 8;
/// The first byte of a size's entry.
const SIZE_MARK: u8 = 0x5A;
/// Entries in a size's index: one per byte.
const CODES: usize = 0x100;
/// The depth byte of a 4-bit gray font 0.
const FOUR_BITS: u8 = 0;

/// A gray font 0 (`DGUS_2`, version 2), as DWIN's `Font0_16.exe`
/// ("16级灰度字库生成工具") writes it: ASCII in any of the sizes 4 to 255,
/// each an ASCII [`GrayFont`] with 16 levels of coverage.
///
/// The file is a 2 KB header holding a table of the sizes, then a block for
/// each size: an index of 256 entries, as a gray font has, and the glyphs.
/// Unlike a gray font's, a glyph is stored only as wide as its entry gives,
/// its rows one run of pixels, not over the whole cell; pixels past its
/// width are not stored. The file has no glyph alignment: its sizes read
/// back left aligned.
///
/// Panels read it at any file number, by size: data variables and data
/// inputs at their font size, one-byte text whose ASCII font it is at half
/// the font height, and the ASCII of two-byte text. Text with any other
/// encoding, and gray texts, can't read it. A size the font lacks draws
/// garbage. Panels lay characters out by the size the control asks for, so
/// size *s* places exactly with cells of *s* × 2*s*, as
/// [`GrayFont0::render`] draws them.
///
/// `Font0_16.exe` also writes 8-bit gray fonts 0, but panels draw their
/// pixels as if they were 4-bit, broken, so a gray font 0 here is always
/// 4-bit.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct GrayFont0 {
    sizes: BTreeMap<u8, GrayFont>,
}

/// `GrayFont0 { sizes [8, 16] }`: the full font is too big to print.
impl fmt::Debug for GrayFont0 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sizes: Vec<u8> = self.sizes.keys().copied().collect();
        write!(f, "GrayFont0 {{ sizes {sizes:?} }}")
    }
}

impl GrayFont0 {
    /// A gray font 0 without sizes.
    pub fn new() -> Self {
        Self::default()
    }

    /// The font of `size`. `None` when the font 0 lacks it.
    pub fn size(&self, size: u8) -> Option<&GrayFont> {
        self.sizes.get(&size)
    }

    /// Every size with its font, by size.
    pub fn sizes(&self) -> impl Iterator<Item = (u8, &GrayFont)> {
        self.sizes.iter().map(|(&size, font)| (size, font))
    }

    /// Sets the font of `size`, returning the one it replaces. Fails on a
    /// size outside 4 to 255 and on a font that isn't ASCII or isn't 4-bit.
    pub fn insert(&mut self, size: u8, font: GrayFont) -> Result<Option<GrayFont>> {
        if !GRAY_FONT0_SIZES.contains(&size) {
            return Err(Error::GrayFont0Size(size));
        }
        if font.encoding() != GrayEncoding::Ascii {
            return Err(Error::GrayFont0Font {
                size,
                reason: "its font is not an ASCII gray font",
            });
        }
        if font.depth != Depth::Four {
            return Err(Error::GrayFont0Font {
                size,
                reason: "its font is not 4-bit, as panels draw a gray font 0",
            });
        }
        Ok(self.sizes.insert(size, font))
    }

    pub fn remove(&mut self, size: u8) -> Option<GrayFont> {
        self.sizes.remove(&size)
    }

    /// Reads a 4-bit gray font 0, as `Font0_16.exe` writes it: with its
    /// CRC, and its length less 8.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() <= 12 || bytes[..6] != GRAY_MAGIC {
            return Err(Error::NotGray);
        }
        if bytes[12] != GRAY_FONT0_VERSION {
            return Err(Error::GrayFont0Version(bytes[12]));
        }
        if bytes.len() < HEADER_LEN {
            return Err(Error::GrayDamaged("it is shorter than its header"));
        }
        if u16::from_le_bytes([bytes[6], bytes[7]]) != checksum(&bytes[CRC_START..]) {
            return Err(Error::GrayDamaged("its CRC does not match"));
        }
        if be32(bytes, 8) as usize != bytes.len() - CRC_START {
            return Err(Error::GrayDamaged(
                "its length field does not match its length",
            ));
        }
        if bytes[14] != FOUR_BITS {
            return Err(Error::GrayFont0Depth(bytes[14]));
        }

        let mut font = GrayFont0::new();
        for size in GRAY_FONT0_SIZES {
            let at = usize::from(size) * SIZE_ENTRY_LEN;
            let [mark, width, height, one, a, b, c, d]: [u8; SIZE_ENTRY_LEN] = bytes
                [at..at + SIZE_ENTRY_LEN]
                .try_into()
                .expect("the table is in the header");
            if mark == 0 {
                continue;
            }
            if mark != SIZE_MARK || one != 1 || width == 0 || height == 0 {
                return Err(Error::GrayDamaged("a size's table entry is not one"));
            }
            let start = u32::from_be_bytes([a, b, c, d]) as usize;
            let index = bytes
                .get(start..start + ENTRY_LEN * CODES)
                .ok_or(Error::GrayDamaged("a size's index runs past its end"))?;
            let mut sized = GrayFont::new(width, height, GrayEncoding::Ascii, Depth::Four);
            let (entries, _) = index.as_chunks::<ENTRY_LEN>();
            for (code, &entry) in (0..=u16::MAX).zip(entries) {
                let char = match read_entry(code, entry)? {
                    Entry::Empty => continue,
                    Entry::Char(char) => char,
                    Entry::Glyph {
                        width: glyph_width,
                        address,
                    } => {
                        let len = stored_len(glyph_width, height);
                        let data = bytes
                            .get(address..address + len)
                            .ok_or(Error::GrayDamaged("a glyph runs past its end"))?;
                        GrayChar::Glyph(read_glyph(data, glyph_width, width, height))
                    }
                };
                sized
                    .insert(code, char)
                    .expect("an ASCII code, and a glyph of the size's cell");
            }
            font.sizes.insert(size, sized);
        }
        if font.sizes.len() != usize::from(bytes[13]) {
            return Err(Error::GrayDamaged(
                "its count of sizes does not match its table",
            ));
        }
        Ok(font)
    }

    /// Writes the gray font 0 for file number `file`, as `Font0_16.exe`
    /// does: the header and its table, then each size's index and glyphs, by
    /// size, the glyphs by code, each padded to an even length.
    ///
    /// The display stores file `file` at `file` × 256 KB in flash. A glyph
    /// must not cross a multiple of 16 MB there, so a glyph that would is
    /// moved forward to start on it. `Font0_16.exe` doesn't do this.
    pub fn to_bytes(&self, file: u16) -> Result<Vec<u8>> {
        let mut bytes = vec![0; HEADER_LEN];
        bytes[..6].copy_from_slice(&GRAY_MAGIC);
        bytes[12] = GRAY_FONT0_VERSION;
        bytes[13] = u8::try_from(self.sizes.len()).expect("at most 252 sizes");
        bytes[14] = FOUR_BITS;
        let base = u64::from(file) * SLOT_SIZE;
        for (&size, font) in &self.sizes {
            let start = bytes.len();
            let [a, b, c, d] = glyph_address(start)?.to_be_bytes();
            let at = usize::from(size) * SIZE_ENTRY_LEN;
            bytes[at..at + SIZE_ENTRY_LEN].copy_from_slice(&[
                SIZE_MARK,
                font.width(),
                font.height(),
                1,
                a,
                b,
                c,
                d,
            ]);
            bytes.resize(start + ENTRY_LEN * CODES, 0);
            for (code, char) in font.chars() {
                let mut address = 0;
                if let GrayChar::Glyph(glyph) = char {
                    let data = glyph_bytes(glyph, font.height());
                    let padding = bank_padding(base + bytes.len() as u64, data.len());
                    bytes.resize(bytes.len() + padding, 0);
                    address = glyph_address(bytes.len())?;
                    bytes.extend(data);
                }
                let at = start + ENTRY_LEN * usize::from(code);
                bytes[at..at + ENTRY_LEN].copy_from_slice(&entry(char, address));
            }
        }
        seal(&mut bytes)?;
        Ok(bytes)
    }
}

/// The bytes a glyph `width` wide and `height` high takes, unpadded.
fn stored_len(width: u8, height: u8) -> usize {
    (usize::from(width) * usize::from(height)).div_ceil(2)
}

/// A glyph `width` wide in a `cell_width` × `height` cell, from its stored
/// pixels: one run, row by row from the top, two to a byte, the left one in
/// the high nibble.
fn read_glyph(data: &[u8], width: u8, cell_width: u8, height: u8) -> GrayGlyph {
    GrayGlyph::from_fn(width, cell_width, height, |x, y| {
        if x >= width {
            return 0;
        }
        let i = usize::from(y) * usize::from(width) + usize::from(x);
        let byte = data[i / 2];
        let level = if i % 2 == 0 { byte >> 4 } else { byte & 0x0F };
        Depth::Four.coverage(level)
    })
}

/// The stored pixels of `glyph`, `height` rows of its width, padded to an
/// even length.
fn glyph_bytes(glyph: &GrayGlyph, height: u8) -> Vec<u8> {
    let levels: Vec<u8> = (0..height)
        .flat_map(|y| (0..glyph.width).map(move |x| glyph.get(x, y) >> 4))
        .collect();
    let mut bytes: Vec<u8> = levels
        .chunks(2)
        .map(|pair| pair[0] << 4 | pair.get(1).copied().unwrap_or(0))
        .collect();
    if !bytes.len().is_multiple_of(2) {
        bytes.push(0);
    }
    bytes
}

use std::collections::BTreeMap;
use std::fmt;
use std::ops::RangeInclusive;
use std::sync::Arc;

use super::file::{
    CRC_START, ENTRY_LEN, Entry, SLOT_SIZE, bank_padding, be32, checksum, entry, glyph_address,
    read_entry, seal,
};
use super::font::{GrayChar, GrayEncoding, GrayFont};
use super::glyph::{Depth, GrayGlyph};
use crate::error::{Error, Result};

/// The header, which holds the table of sizes: the entry of size *s* at
/// *s* × 8.
const HEADER_LEN: usize = 0x800;
const SIZE_ENTRY_LEN: usize = 8;
/// The first byte of a size's entry.
const SIZE_MARK: u8 = 0x5A;
/// Entries in a size's index: one per byte.
const CODES: usize = 0x100;
/// The depth byte of a 4-bit multi-size gray font.
const FOUR_BITS: u8 = 0;

/// A multi-size gray font (`DGUS_2`, version 2): ASCII in any of the sizes
/// 4 to 255, each an ASCII [`GrayFont`] with 16 levels of coverage. DWIN
/// calls it a gray font 0, and its `Font0_16.exe` ("16级灰度字库生成工具")
/// writes it.
///
/// The file is a 2 KB header holding a table of the sizes, then a block for
/// each size: an index of 256 entries, as a gray font has, and the glyphs.
/// Unlike a gray font's, a glyph is stored only as wide as its entry gives,
/// its rows one run of pixels, not over the whole cell; pixels past its
/// width are not stored. The file has no glyph alignment: its sizes read
/// back left aligned.
///
/// Sizes can share a block: their table entries point at the same one, and
/// they draw the same glyphs. The one panels come with at file 0 names
/// every size from 4 to 255 so, in 17 blocks; [`MultiSizeGrayFont::share`]
/// and [`MultiSizeGrayFont::fill_sizes`] make such sizes, and the file
/// holds each block once.
///
/// Panels read it at any file number, by size: data variables and data
/// inputs at their font size, one-byte text whose ASCII font it is at half
/// the font height, and the ASCII of two-byte text. Text with any other
/// encoding, and gray texts, can't read it. A size the font lacks draws
/// garbage. Panels lay characters out by the size the control asks for, so
/// size *s* places exactly with cells of *s* × 2*s*, as
/// [`MultiSizeGrayFont::render`] draws them, and a size drawn with
/// another's glyphs lands a little off.
///
/// `Font0_16.exe` also writes 8-bit multi-size gray fonts, but panels draw
/// their pixels as if they were 4-bit, broken, so a multi-size gray font
/// here is always 4-bit.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct MultiSizeGrayFont {
    /// Sizes that share a block share its font.
    sizes: BTreeMap<u8, Arc<GrayFont>>,
}

/// `MultiSizeGrayFont { sizes [8, 16] }`, and `MultiSizeGrayFont { sizes
/// [8, 16], 10 sharing }` when 10 more sizes share their glyphs: the full
/// font is too big to print.
impl fmt::Debug for MultiSizeGrayFont {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (shared, own): (Vec<u8>, Vec<u8>) = self
            .sizes
            .keys()
            .partition(|&&size| self.shares(size).is_some());
        write!(f, "MultiSizeGrayFont {{ sizes {own:?}")?;
        if !shared.is_empty() {
            write!(f, ", {} sharing", shared.len())?;
        }
        write!(f, " }}")
    }
}

impl MultiSizeGrayFont {
    /// The sizes it can hold: the size a control reads it at.
    pub const SIZES: RangeInclusive<u8> = 4..=255;
    /// Its version byte. Gray fonts have 1 there.
    pub const VERSION: u8 = 2;

    /// A multi-size gray font without sizes.
    pub fn new() -> Self {
        Self::default()
    }

    /// The font of `size`. `None` when the font lacks it.
    pub fn size(&self, size: u8) -> Option<&GrayFont> {
        self.sizes.get(&size).map(Arc::as_ref)
    }

    /// Every size with its font, by size, those that share a block
    /// included.
    pub fn sizes(&self) -> impl Iterator<Item = (u8, &GrayFont)> {
        self.sizes.iter().map(|(&size, font)| (size, font.as_ref()))
    }

    /// The size whose glyphs `size` draws, sharing its block, when that is
    /// another size: the one of the sizes sharing it whose cells are twice
    /// it high, which the glyphs were drawn for, or else the smallest. In a
    /// font whose sizes 4 to 7 share a block of 6 × 12 cells, 6 for 4, 5
    /// and 7, and `None` for 6 itself, and for a size the font lacks.
    pub fn shares(&self, size: u8) -> Option<u8> {
        let font = self.sizes.get(&size)?;
        let sharing = || {
            self.sizes
                .iter()
                .filter(|(_, other)| Arc::ptr_eq(other, font))
                .map(|(&shared, _)| shared)
        };
        let drawn_for = |shared: u8| u16::from(font.height()) == 2 * u16::from(shared);
        let own = sharing()
            .find(|&shared| drawn_for(shared))
            .or_else(|| sharing().next())?;
        (own != size).then_some(own)
    }

    /// Sets the font of `size`, returning the one it replaces. Fails on a
    /// size outside 4 to 255 and on a font that isn't ASCII or isn't 4-bit.
    pub fn insert(&mut self, size: u8, font: GrayFont) -> Result<Option<GrayFont>> {
        if !Self::SIZES.contains(&size) {
            return Err(Error::MultiSizeGraySize(size));
        }
        if font.encoding() != GrayEncoding::Ascii {
            return Err(Error::MultiSizeGraySizeFont {
                size,
                reason: "its font is not an ASCII gray font",
            });
        }
        if font.depth != Depth::Four {
            return Err(Error::MultiSizeGraySizeFont {
                size,
                reason: "its font is not 4-bit, as panels draw a multi-size gray font",
            });
        }
        Ok(self
            .sizes
            .insert(size, Arc::new(font))
            .map(Arc::unwrap_or_clone))
    }

    /// Makes `size` draw the glyphs of size `with`, sharing its block,
    /// returning the font `size` had. Fails on a size outside 4 to 255, and
    /// when the font lacks `with`.
    pub fn share(&mut self, size: u8, with: u8) -> Result<Option<GrayFont>> {
        if !Self::SIZES.contains(&size) {
            return Err(Error::MultiSizeGraySize(size));
        }
        let font = self
            .sizes
            .get(&with)
            .cloned()
            .ok_or(Error::MultiSizeGrayLacks(with))?;
        Ok(self.sizes.insert(size, font).map(Arc::unwrap_or_clone))
    }

    /// Gives every size from 4 to 255 that the font lacks the glyphs of the
    /// nearest smaller size it has, or of its smallest size below that, as
    /// the one panels come with at file 0 does. Then no size draws garbage,
    /// though one drawn with another's glyphs lands a little off. It costs
    /// no flash: the header holds an entry for every size anyway.
    pub fn fill_sizes(&mut self) {
        let Some(&smallest) = self.sizes.keys().next() else {
            return;
        };
        let mut nearest = smallest;
        for size in Self::SIZES {
            if self.sizes.contains_key(&size) {
                nearest = size;
            } else {
                let font = Arc::clone(&self.sizes[&nearest]);
                self.sizes.insert(size, font);
            }
        }
    }

    /// Takes size `size` out, its glyphs staying with any size that shares
    /// them.
    pub fn remove(&mut self, size: u8) -> Option<GrayFont> {
        self.sizes.remove(&size).map(Arc::unwrap_or_clone)
    }

    /// Reads a 4-bit multi-size gray font, as `Font0_16.exe` writes it:
    /// with its CRC, and its length less 8. Sizes whose entries point at
    /// the same block share it.
    ///
    /// The file ends where its length field says. Bytes past that are
    /// padding, such as the `0xFF` that fills a file's flash for the
    /// display's download check.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() <= 12 || bytes[..6] != GrayFont::MAGIC {
            return Err(Error::NotGray);
        }
        if bytes[12] != Self::VERSION {
            return Err(Error::MultiSizeGrayVersion(bytes[12]));
        }
        if bytes.len() < HEADER_LEN {
            return Err(Error::GrayDamaged("it is shorter than its header"));
        }
        let end = (be32(bytes, 8) as usize).saturating_add(CRC_START);
        if end > bytes.len() {
            return Err(Error::GrayDamaged("its length field runs past its end"));
        }
        if end < HEADER_LEN {
            return Err(Error::GrayDamaged(
                "its length field ends it inside its header",
            ));
        }
        let bytes = &bytes[..end];
        if u16::from_le_bytes([bytes[6], bytes[7]]) != checksum(&bytes[CRC_START..]) {
            return Err(Error::GrayDamaged("its CRC does not match"));
        }
        if bytes[14] != FOUR_BITS {
            return Err(Error::MultiSizeGrayDepth(bytes[14]));
        }

        let mut font = MultiSizeGrayFont::new();
        let mut blocks: BTreeMap<(usize, u8, u8), Arc<GrayFont>> = BTreeMap::new();
        for size in Self::SIZES {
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
            if let Some(block) = blocks.get(&(start, width, height)) {
                font.sizes.insert(size, Arc::clone(block));
                continue;
            }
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
            let sized = Arc::new(sized);
            blocks.insert((start, width, height), Arc::clone(&sized));
            font.sizes.insert(size, sized);
        }
        if font.sizes.len() != usize::from(bytes[13]) {
            return Err(Error::GrayDamaged(
                "its count of sizes does not match its table",
            ));
        }
        Ok(font)
    }

    /// Writes the multi-size gray font for file number `file`, as
    /// `Font0_16.exe` does: the header and its table, then each size's
    /// index and glyphs, by size, the glyphs by code, each padded to an
    /// even length. Sizes that share a block, or hold the same glyphs,
    /// point at one block.
    ///
    /// The display stores file `file` at `file` × 256 KB in flash. A glyph
    /// must not cross a multiple of 16 MB there, so a glyph that would is
    /// moved forward to start on it. `Font0_16.exe` doesn't do this.
    pub fn to_bytes(&self, file: u16) -> Result<Vec<u8>> {
        let mut bytes = vec![0; HEADER_LEN];
        bytes[..6].copy_from_slice(&GrayFont::MAGIC);
        bytes[12] = Self::VERSION;
        bytes[13] = u8::try_from(self.sizes.len()).expect("at most 252 sizes");
        bytes[14] = FOUR_BITS;
        let base = u64::from(file) * SLOT_SIZE;
        let mut written: Vec<(&Arc<GrayFont>, u32)> = Vec::new();
        for (&size, font) in &self.sizes {
            let same =
                |(other, _): &&(&Arc<GrayFont>, u32)| Arc::ptr_eq(other, font) || other == &font;
            let start = match written.iter().find(same) {
                Some(&(_, start)) => start,
                None => {
                    let start = glyph_address(bytes.len())?;
                    write_block(&mut bytes, font, base)?;
                    written.push((font, start));
                    start
                }
            };
            let [a, b, c, d] = start.to_be_bytes();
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
        }
        seal(&mut bytes)?;
        Ok(bytes)
    }
}

/// Writes a size's block at the end of `bytes`, for a file at `base` in
/// flash: its index, then its glyphs, by code.
fn write_block(bytes: &mut Vec<u8>, font: &GrayFont, base: u64) -> Result<()> {
    let start = bytes.len();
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
    Ok(())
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

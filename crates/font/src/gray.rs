use std::collections::BTreeMap;
use std::fmt;

use crc::{CRC_16_MODBUS, Crc};

use crate::error::{Error, Result};

/// The magic a gray font starts with, which WAE files share.
pub const GRAY_MAGIC: [u8; 6] = *b"DGUS_2";
/// The version byte of gray fonts. WAE files have 3 there.
pub const GRAY_VERSION: u8 = 1;

const HEADER_LEN: usize = 0x100;
pub(crate) const ENTRY_LEN: usize = 5;
/// The CRC and the length cover the file from here on.
pub(crate) const CRC_START: usize = 8;
/// The top nibble of an entry's address word.
const GLYPH: u8 = 0xF;
const CARRIAGE_RETURN: u8 = 1;
const LINE_FEED: u8 = 2;
const SPACE: u8 = 3;
/// Glyph addresses take the low 28 bits of an entry's address word.
const ADDRESS_MASK: u32 = 0x0FFF_FFFF;
/// Flash bytes per file number: the display stores file N at N × 256 KB.
pub(crate) const SLOT_SIZE: u64 = 256 * 1024;
/// A glyph must not cross a multiple of this in flash.
const FLASH_BANK: u64 = 16 * 1024 * 1024;

/// A gray font (`DGUS_2`): glyphs with 16 or 256 levels of coverage, which
/// display control 0x16 ("DGUSII Text") draws with smooth edges.
///
/// The file is a 256-byte header, an index with an entry for every code of
/// its encoding, and the glyphs. Each entry gives a glyph's width and
/// address, or marks a space, carriage return or line feed. Each glyph
/// covers the whole cell, `width` × `height`.
#[derive(Clone, PartialEq, Eq)]
pub struct GrayFont {
    width: u8,
    height: u8,
    encoding: GrayEncoding,
    /// Bits per pixel in the file. Coverage is kept as 0 to 255 either way.
    pub depth: Depth,
    pub align: GlyphAlign,
    chars: BTreeMap<u16, GrayChar>,
}

/// Bits per pixel of a gray font's glyphs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Depth {
    /// 16 levels, two pixels a byte: what DWIN's tools write by default.
    #[default]
    Four,
    /// 256 levels, a byte a pixel.
    Eight,
}

/// The encoding of a gray font's codes, which decides its index: one entry
/// per byte for ASCII, per 16-bit code for the others. The numbers are the
/// font's own, not those of the text controls' encodings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GrayEncoding {
    /// One byte a character: 256 codes.
    Ascii,
    /// Two-byte codes, lead byte × 256 + trail byte.
    Gb2312,
    Gbk,
    ShiftJis,
    /// UTF-16 code units, the Basic Multilingual Plane.
    #[default]
    Unicode,
}

/// How the display places a gray font's glyphs, from the font's header.
/// DWIN's tools offer it as "alignment"; what the display does with it is
/// not known yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GlyphAlign {
    #[default]
    Left,
    Right,
}

/// What a gray font holds for a code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GrayChar {
    Glyph(GrayGlyph),
    /// A space `width` pixels wide, which draws nothing.
    Space {
        width: u8,
    },
    CarriageReturn {
        width: u8,
    },
    LineFeed {
        width: u8,
    },
}

/// A gray glyph: coverage over the font's whole cell, and its width.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct GrayGlyph {
    /// The character's width in pixels. DWIN's tools give the width of the
    /// glyph's ink, which they move to the cell's left edge.
    pub width: u8,
    cell_width: u8,
    cell_height: u8,
    /// Row by row from the top: 0 is the background, 255 the text colour.
    coverage: Vec<u8>,
}

impl GrayGlyph {
    /// A blank glyph of width 0 for a `cell_width` × `cell_height` cell.
    pub fn new(cell_width: u8, cell_height: u8) -> Self {
        Self {
            width: 0,
            cell_width,
            cell_height,
            coverage: vec![0; usize::from(cell_width) * usize::from(cell_height)],
        }
    }

    /// A glyph of width `width` whose pixel `(x, y)` has coverage `f(x, y)`.
    pub fn from_fn(
        width: u8,
        cell_width: u8,
        cell_height: u8,
        mut f: impl FnMut(u8, u8) -> u8,
    ) -> Self {
        let coverage = (0..cell_height)
            .flat_map(|y| (0..cell_width).map(move |x| (x, y)))
            .map(|(x, y)| f(x, y))
            .collect();
        Self {
            width,
            cell_width,
            cell_height,
            coverage,
        }
    }

    pub fn cell_width(&self) -> u8 {
        self.cell_width
    }

    pub fn cell_height(&self) -> u8 {
        self.cell_height
    }

    /// The coverage of pixel `(x, y)`: 0 outside the cell.
    pub fn get(&self, x: u8, y: u8) -> u8 {
        if x < self.cell_width && y < self.cell_height {
            self.coverage[self.index(x, y)]
        } else {
            0
        }
    }

    /// Sets the coverage of pixel `(x, y)`.
    ///
    /// # Panics
    ///
    /// If `(x, y)` is outside the cell.
    pub fn set(&mut self, x: u8, y: u8, coverage: u8) {
        assert!(
            x < self.cell_width && y < self.cell_height,
            "pixel ({x}, {y}) is outside a {}x{} cell",
            self.cell_width,
            self.cell_height
        );
        let index = self.index(x, y);
        self.coverage[index] = coverage;
    }

    /// The coverage, row by row from the top.
    pub fn coverage(&self) -> &[u8] {
        &self.coverage
    }

    /// Whether no pixel is covered.
    pub fn is_blank(&self) -> bool {
        self.coverage.iter().all(|&c| c == 0)
    }

    fn index(&self, x: u8, y: u8) -> usize {
        usize::from(y) * usize::from(self.cell_width) + usize::from(x)
    }
}

/// `GrayGlyph(16x20, width 9)`; with `{:#?}`, also the pixels, from ` `
/// for none to `@` for full coverage.
impl fmt::Debug for GrayGlyph {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "GrayGlyph({}x{}, width {})",
            self.cell_width, self.cell_height, self.width
        )?;
        if f.alternate() {
            const SHADES: &[u8] = b" .:-=+*#%@";
            for row in self.coverage.chunks(self.cell_width.max(1).into()) {
                f.write_str("\n|")?;
                for &c in row {
                    let shade = SHADES[usize::from(c) * (SHADES.len() - 1) / 255];
                    write!(f, "{}", char::from(shade))?;
                }
                f.write_str("|")?;
            }
        }
        Ok(())
    }
}

/// `GrayFont { 16x20, 4-bit, Unicode, 95 glyphs }`: the full font is too
/// big to print.
impl fmt::Debug for GrayFont {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let glyphs = self.glyphs().count();
        write!(
            f,
            "GrayFont {{ {}x{}, {}-bit, {:?}, {glyphs} glyphs }}",
            self.width,
            self.height,
            self.depth.bits(),
            self.encoding
        )
    }
}

impl Depth {
    pub fn bits(self) -> u8 {
        match self {
            Depth::Four => 4,
            Depth::Eight => 8,
        }
    }

    /// Bytes a glyph `width` × `height` takes.
    fn glyph_len(self, width: u8, height: u8) -> usize {
        let row = match self {
            Depth::Four => usize::from(width).div_ceil(2),
            Depth::Eight => usize::from(width),
        };
        row * usize::from(height)
    }

    /// The coverage of a pixel stored as `level`.
    pub(crate) fn coverage(self, level: u8) -> u8 {
        match self {
            Depth::Four => level * 17,
            Depth::Eight => level,
        }
    }
}

impl GrayEncoding {
    /// The header's code size: 0 for one byte, 1 for Unicode, 2 for two
    /// bytes.
    fn code_size(self) -> u8 {
        match self {
            GrayEncoding::Ascii => 0,
            GrayEncoding::Unicode => 1,
            GrayEncoding::Gb2312 | GrayEncoding::Gbk | GrayEncoding::ShiftJis => 2,
        }
    }

    fn number(self) -> u8 {
        match self {
            GrayEncoding::Ascii => 0,
            GrayEncoding::Gb2312 => 1,
            GrayEncoding::Gbk => 2,
            GrayEncoding::ShiftJis => 3,
            GrayEncoding::Unicode => 4,
        }
    }

    fn from_number(number: u8) -> Option<Self> {
        Some(match number {
            0 => GrayEncoding::Ascii,
            1 => GrayEncoding::Gb2312,
            2 => GrayEncoding::Gbk,
            3 => GrayEncoding::ShiftJis,
            4 => GrayEncoding::Unicode,
            _ => return None,
        })
    }

    /// Entries in the index: one per code.
    fn entries(self) -> usize {
        if self == GrayEncoding::Ascii {
            0x100
        } else {
            0x1_0000
        }
    }
}

impl GrayFont {
    /// An empty font whose glyphs are `width` × `height`.
    pub fn new(width: u8, height: u8, encoding: GrayEncoding, depth: Depth) -> Self {
        Self {
            width,
            height,
            encoding,
            depth,
            align: GlyphAlign::default(),
            chars: BTreeMap::new(),
        }
    }

    /// The width of every glyph's cell.
    pub fn width(&self) -> u8 {
        self.width
    }

    /// The height of every glyph's cell.
    pub fn height(&self) -> u8 {
        self.height
    }

    pub fn encoding(&self) -> GrayEncoding {
        self.encoding
    }

    /// What the font holds for `code`.
    pub fn get(&self, code: u16) -> Option<&GrayChar> {
        self.chars.get(&code)
    }

    /// The glyph of `code`, if it has one.
    pub fn glyph(&self, code: u16) -> Option<&GrayGlyph> {
        match self.chars.get(&code) {
            Some(GrayChar::Glyph(glyph)) => Some(glyph),
            _ => None,
        }
    }

    /// Sets what the font holds for `code`, returning what it replaces.
    /// Fails on a code the encoding doesn't have and on a glyph that isn't
    /// the font's cell size.
    pub fn insert(&mut self, code: u16, char: GrayChar) -> Result<Option<GrayChar>> {
        if usize::from(code) >= self.encoding.entries() {
            return Err(Error::GrayCode {
                code,
                encoding: self.encoding,
            });
        }
        if let GrayChar::Glyph(glyph) = &char
            && (glyph.cell_width, glyph.cell_height) != (self.width, self.height)
        {
            return Err(Error::GrayGlyphSize {
                code,
                width: self.width,
                height: self.height,
                got_width: glyph.cell_width,
                got_height: glyph.cell_height,
            });
        }
        Ok(self.chars.insert(code, char))
    }

    pub fn remove(&mut self, code: u16) -> Option<GrayChar> {
        self.chars.remove(&code)
    }

    /// Everything the font holds, by code.
    pub fn chars(&self) -> impl Iterator<Item = (u16, &GrayChar)> {
        self.chars.iter().map(|(&code, char)| (code, char))
    }

    /// The glyphs, by code.
    pub fn glyphs(&self) -> impl Iterator<Item = (u16, &GrayGlyph)> {
        self.chars().filter_map(|(code, char)| match char {
            GrayChar::Glyph(glyph) => Some((code, glyph)),
            _ => None,
        })
    }

    /// Reads a gray font, as either of DWIN's tools writes it:
    /// UnicodeGrayFont leaves the CRC 0 and gives the whole file's length,
    /// fontbit4 computes the CRC and gives the length less 8. An entry
    /// whose glyph would start at the end of the file has no glyph, as
    /// fontbit4 writes the codes from FFF0 on.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < HEADER_LEN || bytes[..6] != GRAY_MAGIC {
            return Err(Error::NotGray);
        }
        if bytes[12] != GRAY_VERSION {
            return Err(Error::GrayVersion(bytes[12]));
        }
        let crc = u16::from_le_bytes([bytes[6], bytes[7]]);
        if crc != 0 && crc != checksum(&bytes[CRC_START..]) {
            return Err(Error::GrayDamaged("its CRC does not match"));
        }
        let length = be32(bytes, 8) as usize;
        if length != bytes.len() && length != bytes.len() - CRC_START {
            return Err(Error::GrayDamaged(
                "its length field does not match its length",
            ));
        }
        let encoding =
            GrayEncoding::from_number(bytes[16]).ok_or(Error::GrayEncoding(bytes[16]))?;
        if bytes[15] != encoding.code_size() {
            return Err(Error::GrayDamaged(
                "its code size does not match its encoding",
            ));
        }
        let depth = match bytes[19] {
            4 => Depth::Four,
            8 => Depth::Eight,
            bits => return Err(Error::GrayDepth(bits)),
        };
        let align = match bytes[22] {
            1 => GlyphAlign::Left,
            2 => GlyphAlign::Right,
            align => return Err(Error::GrayAlign(align)),
        };
        let (width, height) = (bytes[20], bytes[21]);
        let mut font = GrayFont::new(width, height, encoding, depth);
        font.align = align;

        let entries = encoding.entries();
        let index = bytes
            .get(HEADER_LEN..HEADER_LEN + ENTRY_LEN * entries)
            .ok_or(Error::GrayDamaged("its index runs past its end"))?;
        let glyph_len = depth.glyph_len(width, height);
        let (entries, _) = index.as_chunks::<ENTRY_LEN>();
        for (code, &entry) in (0..=u16::MAX).zip(entries) {
            let char = match read_entry(code, entry)? {
                Entry::Empty => continue,
                Entry::Char(char) => char,
                Entry::Glyph {
                    width: char_width,
                    address,
                } => {
                    if address == bytes.len() {
                        continue;
                    }
                    let data = bytes
                        .get(address..address + glyph_len)
                        .ok_or(Error::GrayDamaged("a glyph runs past its end"))?;
                    GrayChar::Glyph(read_glyph(data, char_width, width, height, depth))
                }
            };
            font.chars.insert(code, char);
        }
        Ok(font)
    }

    /// Writes the gray font for file number `file`, as fontbit4 does: with
    /// its CRC, and its length less 8.
    ///
    /// The display stores file `file` at `file` × 256 KB in flash. A glyph
    /// must not cross a multiple of 16 MB there, so a glyph that would is
    /// moved forward to start on it.
    pub fn to_bytes(&self, file: u16) -> Result<Vec<u8>> {
        let entries = self.encoding.entries();
        let glyphs_start = HEADER_LEN + ENTRY_LEN * entries;
        let mut bytes = vec![0; glyphs_start];
        bytes[..6].copy_from_slice(&GRAY_MAGIC);
        bytes[12] = GRAY_VERSION;
        let count = u16::try_from(self.glyphs().count()).map_err(|_| Error::GrayTooLarge)?;
        bytes[13..15].copy_from_slice(&count.to_be_bytes());
        bytes[15] = self.encoding.code_size();
        bytes[16] = self.encoding.number();
        bytes[17] = 0x80;
        bytes[19] = self.depth.bits();
        bytes[20] = self.width;
        bytes[21] = self.height;
        bytes[22] = match self.align {
            GlyphAlign::Left => 1,
            GlyphAlign::Right => 2,
        };

        let base = u64::from(file) * SLOT_SIZE;
        let glyph_len = self.depth.glyph_len(self.width, self.height);
        for (&code, char) in &self.chars {
            let mut address = 0;
            if let GrayChar::Glyph(glyph) = char {
                let padding = bank_padding(base + bytes.len() as u64, glyph_len);
                bytes.resize(bytes.len() + padding, 0);
                address = glyph_address(bytes.len())?;
                write_glyph(&mut bytes, glyph, self.depth);
            }
            let at = HEADER_LEN + ENTRY_LEN * usize::from(code);
            bytes[at..at + ENTRY_LEN].copy_from_slice(&entry(char, address));
        }
        seal(&mut bytes)?;
        Ok(bytes)
    }
}

/// What an index entry holds.
pub(crate) enum Entry {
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
pub(crate) fn read_entry(code: u16, [width, a, b, c, d]: [u8; ENTRY_LEN]) -> Result<Entry> {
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
pub(crate) fn entry(char: &GrayChar, address: u32) -> [u8; ENTRY_LEN] {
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
pub(crate) fn glyph_address(at: usize) -> Result<u32> {
    u32::try_from(at)
        .ok()
        .filter(|&address| address <= ADDRESS_MASK)
        .ok_or(Error::GrayTooLarge)
}

/// Writes the length, less 8, and the CRC into a finished file's header,
/// as fontbit4 and Font0_16 do.
pub(crate) fn seal(bytes: &mut [u8]) -> Result<()> {
    let length = u32::try_from(bytes.len() - CRC_START).map_err(|_| Error::GrayTooLarge)?;
    bytes[8..12].copy_from_slice(&length.to_be_bytes());
    let crc = checksum(&bytes[CRC_START..]);
    bytes[6..8].copy_from_slice(&crc.to_le_bytes());
    Ok(())
}

fn read_glyph(data: &[u8], width: u8, cell_width: u8, cell_height: u8, depth: Depth) -> GrayGlyph {
    let row = depth.glyph_len(cell_width, 1);
    GrayGlyph::from_fn(width, cell_width, cell_height, |x, y| {
        let line = &data[usize::from(y) * row..];
        let level = match depth {
            Depth::Four => {
                let byte = line[usize::from(x / 2)];
                if x % 2 == 0 { byte >> 4 } else { byte & 0x0F }
            }
            Depth::Eight => line[usize::from(x)],
        };
        depth.coverage(level)
    })
}

fn write_glyph(bytes: &mut Vec<u8>, glyph: &GrayGlyph, depth: Depth) {
    for row in glyph.coverage.chunks(glyph.cell_width.max(1).into()) {
        match depth {
            Depth::Four => {
                for pair in row.chunks(2) {
                    let high = pair[0] >> 4;
                    let low = pair.get(1).map_or(0, |c| c >> 4);
                    bytes.push(high << 4 | low);
                }
            }
            Depth::Eight => bytes.extend_from_slice(row),
        }
    }
}

/// Zero bytes to insert before a glyph of `len` bytes that would start at
/// flash address `start`, so that it does not cross a 16 MB boundary.
pub(crate) fn bank_padding(start: u64, len: usize) -> usize {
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
pub(crate) fn checksum(bytes: &[u8]) -> u16 {
    Crc::<u16>::new(&CRC_16_MODBUS).checksum(bytes)
}

pub(crate) fn be32(bytes: &[u8], at: usize) -> u32 {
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

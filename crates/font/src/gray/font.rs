use std::collections::BTreeMap;
use std::fmt;

use super::file::{
    CRC_START, ENTRY_LEN, Entry, SLOT_SIZE, bank_padding, be32, entry, glyph_address, read_entry,
    seal,
};
use super::glyph::{Depth, GrayGlyph, read_glyph, write_glyph};
use crate::error::{Error, Result};

const HEADER_LEN: usize = 0x100;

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
/// DWIN's tools offer it as "alignment". Panels whose kernel reports DGUS
/// 112 draw nothing with a font aligned right.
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
    /// The magic a gray font starts with, which WAE files share.
    pub const MAGIC: [u8; 6] = *b"DGUS_2";
    /// The version byte of gray fonts. WAE files have 3 there.
    pub const VERSION: u8 = 1;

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

    pub fn depth(&self) -> Depth {
        self.depth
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
            && (glyph.cell_width(), glyph.cell_height()) != (self.width, self.height)
        {
            return Err(Error::GrayGlyphSize {
                code,
                width: self.width,
                height: self.height,
                got_width: glyph.cell_width(),
                got_height: glyph.cell_height(),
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
    /// fontbit4 computes the CRC and gives the length less 8. Panels ignore
    /// the CRC, the length and the glyph count, and so does this. An entry
    /// whose glyph would start at the end of the file has no glyph, as
    /// fontbit4 writes the codes from FFF0 on.
    ///
    /// A file padded past its end, such as with the `0xFF` that fills a
    /// file's flash for the display's download check, ends where its length
    /// field says, less 8 as fontbit4 gives it.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < HEADER_LEN || bytes[..6] != Self::MAGIC {
            return Err(Error::NotGray);
        }
        if bytes[12] != Self::VERSION {
            return Err(Error::GrayVersion(bytes[12]));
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
        // Either length is within the file unless it is padded.
        let end = bytes
            .len()
            .min((be32(bytes, 8) as usize).saturating_add(CRC_START));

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
                    if address == end {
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
        bytes[..6].copy_from_slice(&Self::MAGIC);
        bytes[12] = Self::VERSION;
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

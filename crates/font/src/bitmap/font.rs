use std::fmt;

use super::glyph::{BitmapGlyph, row_len};
use crate::error::{Error, Result};

/// A bitmap font of one glyph size: glyphs of `width` × `height`, 1 bit
/// per pixel, for codes 0 on, one after the other with no header. The
/// glyph of code *c* starts at *c* × `height` × ⌈`width`/8⌉ bytes.
///
/// Panels read a file this way wherever they don't read it by size or by
/// width: data variables and data inputs at *s* × 2*s* for font size *s*,
/// one-byte text whose ASCII font isn't a
/// [`MultiSizeGrayFont`](crate::MultiSizeGrayFont) at its font width ×
/// height, and Unicode text by UTF-16 unit. A font whose glyphs are another
/// size than the control asks for comes out garbled.
///
/// A glyph's code is the code a text control reads: the byte of one-byte
/// text, the UTF-16 unit of Unicode text, which for ASCII is the
/// character itself.
#[derive(Clone, PartialEq, Eq)]
pub struct BitmapFont {
    width: u16,
    height: u16,
    glyphs: Vec<BitmapGlyph>,
}

/// `BitmapFont(16x32, 128 glyphs, 95 drawn)`: the glyphs are too many to
/// print.
impl fmt::Debug for BitmapFont {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let drawn = self.glyphs.iter().filter(|g| !g.is_blank()).count();
        write!(
            f,
            "BitmapFont({}x{}, {} glyphs, {drawn} drawn)",
            self.width,
            self.height,
            self.glyphs.len()
        )
    }
}

impl BitmapFont {
    /// A font of `len` blank glyphs of `width` × `height`, for codes 0 to
    /// `len` − 1.
    pub fn new(width: u16, height: u16, len: usize) -> Self {
        Self {
            width,
            height,
            glyphs: vec![BitmapGlyph::new(width, height); len],
        }
    }

    pub fn width(&self) -> u16 {
        self.width
    }

    pub fn height(&self) -> u16 {
        self.height
    }

    /// How many glyphs the font holds: codes 0 to `len` − 1.
    pub fn len(&self) -> usize {
        self.glyphs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.glyphs.is_empty()
    }

    /// The bytes a glyph takes in the file.
    pub fn glyph_len(&self) -> usize {
        glyph_len(self.width, self.height)
    }

    /// The glyph of `code`. `None` past the font's last code.
    pub fn glyph(&self, code: u32) -> Option<&BitmapGlyph> {
        self.glyphs.get(usize::try_from(code).ok()?)
    }

    /// Sets the glyph of `code`, returning the one it replaces. Fails on a
    /// code past the font's last one, and on a glyph of another size.
    pub fn set(&mut self, code: u32, glyph: BitmapGlyph) -> Result<BitmapGlyph> {
        let (width, height) = (self.width, self.height);
        if (glyph.width(), glyph.height()) != (width, height) {
            return Err(Error::GlyphSize {
                width,
                height,
                got_width: glyph.width(),
                got_height: glyph.height(),
            });
        }
        let len = self.glyphs.len();
        let slot = usize::try_from(code)
            .ok()
            .and_then(|code| self.glyphs.get_mut(code))
            .ok_or(Error::Code { code, len })?;
        Ok(std::mem::replace(slot, glyph))
    }

    /// Every glyph with its code, by code.
    pub fn glyphs(&self) -> impl Iterator<Item = (u32, &BitmapGlyph)> {
        (0..).zip(&self.glyphs)
    }

    /// Reads a font of `width` × `height` glyphs. The file has no header,
    /// so the size is the caller's to know. Fails on an empty glyph size
    /// and on a file that isn't whole glyphs. Bits past a glyph's width
    /// are ignored.
    pub fn from_bytes(width: u16, height: u16, bytes: &[u8]) -> Result<Self> {
        let len = glyph_len(width, height);
        if len == 0 {
            return Err(Error::EmptyGlyphs { width, height });
        }
        if !bytes.len().is_multiple_of(len) {
            return Err(Error::Length {
                width,
                height,
                len: bytes.len(),
            });
        }
        let glyphs = bytes
            .chunks(len)
            .map(|rows| BitmapGlyph::from_rows(width, height, rows))
            .collect::<Result<_>>()?;
        Ok(Self {
            width,
            height,
            glyphs,
        })
    }

    /// Writes the font's file.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.glyphs.len() * self.glyph_len());
        for glyph in &self.glyphs {
            bytes.extend_from_slice(glyph.as_bytes());
        }
        bytes
    }
}

/// The bytes a glyph of `width` × `height` takes.
pub(super) fn glyph_len(width: u16, height: u16) -> usize {
    usize::from(height) * row_len(width)
}

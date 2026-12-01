use std::fmt;
use std::ops::RangeInclusive;

use super::font::{BitmapFont, glyph_len};
use super::glyph::BitmapGlyph;
use crate::error::{Error, Result};

/// Glyphs at each width.
const CODE_COUNT: usize = *MultiSizeBitmapFont::CODES.end() as usize + 1;

const fn file_len() -> usize {
    let mut len = 0;
    let mut w = *MultiSizeBitmapFont::WIDTHS.start() as usize;
    while w <= *MultiSizeBitmapFont::WIDTHS.end() as usize {
        len += CODE_COUNT * 2 * w * w.div_ceil(8);
        w += 1;
    }
    len
}

/// A multi-size bitmap font: ASCII in every width from 4 to 64, each glyph
/// *w* × 2*w*, 1 bit per pixel. DWIN calls it font 0, and its
/// `DW_0Font.exe` and `fontLibrary.exe` write it, as `0_DWIN_ASC.HZK`.
///
/// The file has no header. It holds a [`BitmapFont`] of each width, 128
/// glyphs of *w* × 2*w*, from width 4 to width 64: [`Self::LEN`] bytes,
/// which take file numbers 0 to 11.
///
/// Panels read it by width only at file 0, and only for numbers (data
/// variables and data inputs) and the ASCII of two-byte text, at half the
/// font width. Anywhere else, and for one-byte and Unicode text, they read
/// it as glyphs of one size, garbled. A
/// [`MultiSizeGrayFont`](crate::MultiSizeGrayFont) does everything a
/// multi-size bitmap font does, smooth, at any file number, and draws
/// one-byte text too.
#[derive(Clone, PartialEq, Eq)]
pub struct MultiSizeBitmapFont {
    /// By width, from 4.
    sizes: Vec<BitmapFont>,
}

impl Default for MultiSizeBitmapFont {
    fn default() -> Self {
        Self::new()
    }
}

/// `MultiSizeBitmapFont { glyphs: 4562 drawn }`: the full font is too big
/// to print.
impl fmt::Debug for MultiSizeBitmapFont {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let drawn = self.glyphs().filter(|(_, _, g)| !g.is_blank()).count();
        write!(f, "MultiSizeBitmapFont {{ glyphs: {drawn} drawn }}")
    }
}

impl MultiSizeBitmapFont {
    /// The glyph widths it holds. Width *w* has glyphs of *w* × 2*w*.
    pub const WIDTHS: RangeInclusive<u8> = 4..=64;
    /// The codes it holds at every width: ASCII.
    pub const CODES: RangeInclusive<u8> = 0..=127;
    /// The length of its file.
    pub const LEN: usize = file_len();

    /// A font whose glyphs are all blank.
    pub fn new() -> Self {
        let sizes = Self::WIDTHS
            .map(|w| BitmapFont::new(w.into(), 2 * u16::from(w), CODE_COUNT))
            .collect();
        Self { sizes }
    }

    /// The glyphs of `width`, `width` × 2 `width`: what a display reads
    /// when it looks the font up at that width. `None` when the font has no
    /// such width.
    pub fn size(&self, width: u8) -> Option<&BitmapFont> {
        let index = width.checked_sub(*Self::WIDTHS.start())?;
        self.sizes.get(usize::from(index))
    }

    pub(super) fn size_mut(&mut self, width: u8) -> Option<&mut BitmapFont> {
        let index = width.checked_sub(*Self::WIDTHS.start())?;
        self.sizes.get_mut(usize::from(index))
    }

    /// The glyph of `code` at `width`. `None` when the font has no such
    /// width or code.
    pub fn glyph(&self, width: u8, code: u8) -> Option<&BitmapGlyph> {
        self.size(width)?.glyph(code.into())
    }

    /// Sets the glyph of `code` at `width`, returning the one it replaces.
    /// Fails on a width or code the font doesn't have, and on a glyph that
    /// isn't `width` × 2 `width`.
    pub fn set(&mut self, width: u8, code: u8, glyph: BitmapGlyph) -> Result<BitmapGlyph> {
        if !Self::CODES.contains(&code) {
            return Err(Error::MultiSizeBitmapCode(code));
        }
        let size = self
            .size_mut(width)
            .ok_or(Error::MultiSizeBitmapWidth(width))?;
        size.set(code.into(), glyph)
    }

    /// Every glyph with its width and code, by width, then code.
    pub fn glyphs(&self) -> impl Iterator<Item = (u8, u8, &BitmapGlyph)> {
        Self::WIDTHS.zip(&self.sizes).flat_map(|(w, size)| {
            Self::CODES
                .zip(size.glyphs())
                .map(move |(code, (_, glyph))| (w, code, glyph))
        })
    }

    /// Reads the file. Bits past a glyph's width are ignored.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() != Self::LEN {
            return Err(Error::MultiSizeBitmapLength(bytes.len()));
        }
        let mut sizes = Vec::with_capacity(Self::WIDTHS.len());
        let mut rest = bytes;
        for w in Self::WIDTHS {
            let (width, height) = (u16::from(w), 2 * u16::from(w));
            let (block, after) = rest.split_at(CODE_COUNT * glyph_len(width, height));
            sizes.push(BitmapFont::from_bytes(width, height, block)?);
            rest = after;
        }
        Ok(Self { sizes })
    }

    /// Writes the file.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(Self::LEN);
        for size in &self.sizes {
            bytes.extend(size.to_bytes());
        }
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_length_is_the_spec_s() {
        assert_eq!(MultiSizeBitmapFont::LEN, 3_082_752);
    }
}

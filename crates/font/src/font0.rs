use std::fmt;
use std::ops::RangeInclusive;

use crate::bitmap::Bitmap;
use crate::bitmap_font::{BitmapFont, glyph_len};
use crate::error::{Error, Result};

/// The glyph widths font 0 holds. Width *w* has glyphs of *w* × 2*w*.
pub const FONT0_WIDTHS: RangeInclusive<u8> = 4..=64;

/// The codes font 0 holds at every width: ASCII.
pub const FONT0_CODES: RangeInclusive<u8> = 0..=127;

/// The length of a font 0 file.
pub const FONT0_LEN: usize = file_len();

const CODES: usize = *FONT0_CODES.end() as usize + 1;

const fn file_len() -> usize {
    let mut len = 0;
    let mut w = *FONT0_WIDTHS.start() as usize;
    while w <= *FONT0_WIDTHS.end() as usize {
        len += CODES * 2 * w * w.div_ceil(8);
        w += 1;
    }
    len
}

/// Font 0: ASCII in every width from 4 to 64, each glyph *w* × 2*w*.
///
/// The file has no header. It holds a [`BitmapFont`] of each width, 128
/// glyphs of *w* × 2*w*, from width 4 to width 64: [`FONT0_LEN`] bytes,
/// which take file numbers 0 to 11.
///
/// Font 0 is the one font a display reads by width: data variables and the
/// ASCII of two-byte text using font 0 take the glyphs of their width.
/// Only at file 0, where displays come with one: any other file, even a
/// copy of font 0, they read as glyphs of one size. One-byte and Unicode
/// text read font 0 that way too, so in font 0 they come out garbled.
#[derive(Clone, PartialEq, Eq)]
pub struct Font0 {
    /// By width, from 4.
    sizes: Vec<BitmapFont>,
}

impl Default for Font0 {
    fn default() -> Self {
        Self::new()
    }
}

/// `Font0 { glyphs: 4562 drawn }`: the full font is too big to print.
impl fmt::Debug for Font0 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let drawn = self.glyphs().filter(|(_, _, g)| !g.is_blank()).count();
        write!(f, "Font0 {{ glyphs: {drawn} drawn }}")
    }
}

impl Font0 {
    /// A font 0 whose glyphs are all blank.
    pub fn new() -> Self {
        let sizes = FONT0_WIDTHS
            .map(|w| BitmapFont::new(w.into(), 2 * u16::from(w), CODES))
            .collect();
        Self { sizes }
    }

    /// The glyphs of `width`, `width` × 2 `width`: what a display reads when
    /// it looks font 0 up at that width. `None` when font 0 has no such
    /// width.
    pub fn size(&self, width: u8) -> Option<&BitmapFont> {
        let index = width.checked_sub(*FONT0_WIDTHS.start())?;
        self.sizes.get(usize::from(index))
    }

    pub(crate) fn size_mut(&mut self, width: u8) -> Option<&mut BitmapFont> {
        let index = width.checked_sub(*FONT0_WIDTHS.start())?;
        self.sizes.get_mut(usize::from(index))
    }

    /// The glyph of `code` at `width`. `None` when the font has no such
    /// width or code.
    pub fn glyph(&self, width: u8, code: u8) -> Option<&Bitmap> {
        self.size(width)?.glyph(code.into())
    }

    /// Sets the glyph of `code` at `width`, returning the one it replaces.
    /// Fails on a width or code font 0 doesn't have, and on a glyph that
    /// isn't `width` × 2 `width`.
    pub fn set(&mut self, width: u8, code: u8, glyph: Bitmap) -> Result<Bitmap> {
        if !FONT0_CODES.contains(&code) {
            return Err(Error::Font0Code(code));
        }
        let size = self.size_mut(width).ok_or(Error::Font0Width(width))?;
        size.set(code.into(), glyph)
    }

    /// Every glyph with its width and code, by width, then code.
    pub fn glyphs(&self) -> impl Iterator<Item = (u8, u8, &Bitmap)> {
        FONT0_WIDTHS.zip(&self.sizes).flat_map(|(w, size)| {
            FONT0_CODES
                .zip(size.glyphs())
                .map(move |(code, (_, glyph))| (w, code, glyph))
        })
    }

    /// Reads a font 0 file. Bits past a glyph's width are ignored.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() != FONT0_LEN {
            return Err(Error::Font0Length(bytes.len()));
        }
        let mut sizes = Vec::with_capacity(FONT0_WIDTHS.len());
        let mut rest = bytes;
        for w in FONT0_WIDTHS {
            let (width, height) = (u16::from(w), 2 * u16::from(w));
            let (block, after) = rest.split_at(CODES * glyph_len(width, height));
            sizes.push(BitmapFont::from_bytes(width, height, block)?);
            rest = after;
        }
        Ok(Self { sizes })
    }

    /// Writes the font 0 file.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(FONT0_LEN);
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
        assert_eq!(FONT0_LEN, 3_082_752);
    }
}

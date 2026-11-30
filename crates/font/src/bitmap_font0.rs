use std::fmt;
use std::ops::RangeInclusive;

use crate::bitmap::Bitmap;
use crate::bitmap_font::{BitmapFont, glyph_len};
use crate::error::{Error, Result};

/// The glyph widths font 0 holds. Width *w* has glyphs of *w* × 2*w*.
pub const BITMAP_FONT0_WIDTHS: RangeInclusive<u8> = 4..=64;

/// The codes font 0 holds at every width: ASCII.
pub const BITMAP_FONT0_CODES: RangeInclusive<u8> = 0..=127;

/// The length of a font 0 file.
pub const BITMAP_FONT0_LEN: usize = file_len();

const CODES: usize = *BITMAP_FONT0_CODES.end() as usize + 1;

const fn file_len() -> usize {
    let mut len = 0;
    let mut w = *BITMAP_FONT0_WIDTHS.start() as usize;
    while w <= *BITMAP_FONT0_WIDTHS.end() as usize {
        len += CODES * 2 * w * w.div_ceil(8);
        w += 1;
    }
    len
}

/// A bitmap font 0: ASCII in every width from 4 to 64, each glyph *w* ×
/// 2*w*, 1 bit per pixel, as DWIN's `DW_0Font.exe` and `fontLibrary.exe`
/// write it (`0_DWIN_ASC.HZK`).
///
/// The file has no header. It holds a [`BitmapFont`] of each width, 128
/// glyphs of *w* × 2*w*, from width 4 to width 64: [`BITMAP_FONT0_LEN`]
/// bytes, which take file numbers 0 to 11.
///
/// Panels read it by width only at file 0, and only for numbers (data
/// variables and data inputs) and the ASCII of two-byte text, at half the
/// font width. Anywhere else, and for one-byte and Unicode text, they read
/// it as glyphs of one size, garbled. A [`GrayFont0`](crate::GrayFont0)
/// does everything a bitmap font 0 does, smooth, and draws one-byte text
/// too.
#[derive(Clone, PartialEq, Eq)]
pub struct BitmapFont0 {
    /// By width, from 4.
    sizes: Vec<BitmapFont>,
}

impl Default for BitmapFont0 {
    fn default() -> Self {
        Self::new()
    }
}

/// `BitmapFont0 { glyphs: 4562 drawn }`: the full font is too big to print.
impl fmt::Debug for BitmapFont0 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let drawn = self.glyphs().filter(|(_, _, g)| !g.is_blank()).count();
        write!(f, "BitmapFont0 {{ glyphs: {drawn} drawn }}")
    }
}

impl BitmapFont0 {
    /// A font 0 whose glyphs are all blank.
    pub fn new() -> Self {
        let sizes = BITMAP_FONT0_WIDTHS
            .map(|w| BitmapFont::new(w.into(), 2 * u16::from(w), CODES))
            .collect();
        Self { sizes }
    }

    /// The glyphs of `width`, `width` × 2 `width`: what a display reads when
    /// it looks font 0 up at that width. `None` when font 0 has no such
    /// width.
    pub fn size(&self, width: u8) -> Option<&BitmapFont> {
        let index = width.checked_sub(*BITMAP_FONT0_WIDTHS.start())?;
        self.sizes.get(usize::from(index))
    }

    pub(crate) fn size_mut(&mut self, width: u8) -> Option<&mut BitmapFont> {
        let index = width.checked_sub(*BITMAP_FONT0_WIDTHS.start())?;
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
        if !BITMAP_FONT0_CODES.contains(&code) {
            return Err(Error::BitmapFont0Code(code));
        }
        let size = self.size_mut(width).ok_or(Error::BitmapFont0Width(width))?;
        size.set(code.into(), glyph)
    }

    /// Every glyph with its width and code, by width, then code.
    pub fn glyphs(&self) -> impl Iterator<Item = (u8, u8, &Bitmap)> {
        BITMAP_FONT0_WIDTHS.zip(&self.sizes).flat_map(|(w, size)| {
            BITMAP_FONT0_CODES
                .zip(size.glyphs())
                .map(move |(code, (_, glyph))| (w, code, glyph))
        })
    }

    /// Reads a font 0 file. Bits past a glyph's width are ignored.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() != BITMAP_FONT0_LEN {
            return Err(Error::BitmapFont0Length(bytes.len()));
        }
        let mut sizes = Vec::with_capacity(BITMAP_FONT0_WIDTHS.len());
        let mut rest = bytes;
        for w in BITMAP_FONT0_WIDTHS {
            let (width, height) = (u16::from(w), 2 * u16::from(w));
            let (block, after) = rest.split_at(CODES * glyph_len(width, height));
            sizes.push(BitmapFont::from_bytes(width, height, block)?);
            rest = after;
        }
        Ok(Self { sizes })
    }

    /// Writes the font 0 file.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(BITMAP_FONT0_LEN);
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
        assert_eq!(BITMAP_FONT0_LEN, 3_082_752);
    }
}

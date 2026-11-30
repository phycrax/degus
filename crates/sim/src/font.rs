//! Characters, from the set's fonts as a panel reads them:
//!
//! - A font is read as glyphs of one size, the control's: data variables
//!   at `font_size` × 2 `font_size`, one-byte and Unicode text at its font
//!   width × height, the ASCII of two-byte text at half its font width.
//! - Except font 0 as the font of numbers and of two-byte text's ASCII,
//!   which is read by width: the glyph of the width, `w` × 2`w`.
//!
//! Where the panel would read anything else, it draws whatever its flash
//! holds there: garbled glyphs of another font or size, or the erased
//! flash past the set's files. The simulator draws a solid block, as erased
//! flash, all bits set, would: for a font the set doesn't have, a font of
//! another glyph size, one-byte text in font 0, and a code past the font's
//! last glyph. A set without font 0 draws its font 0 characters so too.
//!
//! Gray texts read gray fonts, whose index gives each glyph; see
//! `text.rs`.

use degus_set::DwinSet;
use degus_set::font::{Bitmap, GrayGlyph};
use degus_set::icl::image::{Rgb, RgbImage};

use crate::draw::{Rect, blend, fill, plot, stroke};

/// What a character draws as.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Mark<'a> {
    /// A glyph of the set's fonts.
    Glyph(&'a Bitmap),
    /// A glyph of a gray font drawn at `scale` sixteenths of its size, its
    /// coverage mixing the text colour into the page.
    Gray { glyph: &'a GrayGlyph, scale: u8 },
    /// A block of `w` × `h`, all set: what the panel reads from erased
    /// flash, standing in for what it would read from elsewhere.
    Solid { w: u16, h: u16 },
    /// An outlined box standing in for a character the simulator can't
    /// draw: a two-byte one.
    Box { w: u16, h: u16 },
}

impl<'a> Mark<'a> {
    /// Character `code` of font `font` read as a glyph of `w` × `h`.
    pub fn sized(set: &'a DwinSet, font: u8, code: u32, w: u16, h: u16) -> Self {
        let glyph = set
            .bitmap_font(font.into())
            .filter(|found| (found.width(), found.height()) == (w, h))
            .and_then(|found| found.glyph(code));
        match glyph {
            Some(glyph) if font != 0 => Mark::Glyph(glyph),
            _ => Mark::Solid { w, h },
        }
    }

    /// Character `code` of font `font` as the font of numbers, `w` wide:
    /// font 0's glyph of width `w`, or another font's glyph of `w` × `h`.
    // ASSUME: font 0's glyph draws at its own size, `w` × 2 `w`, whatever
    // height the control gives.
    pub fn number(set: &'a DwinSet, font: u8, code: u32, w: u8, h: u16) -> Self {
        if font != 0 {
            return Self::sized(set, font, code, w.into(), h);
        }
        let glyph = set
            .bitmap_font0()
            .zip(u8::try_from(code).ok())
            .and_then(|(font0, code)| font0.glyph(w, code));
        match glyph {
            Some(glyph) => Mark::Glyph(glyph),
            None => Mark::Solid { w: w.into(), h },
        }
    }

    /// The width of the whole cell.
    pub fn width(&self) -> u16 {
        match *self {
            Mark::Glyph(glyph) => glyph.width(),
            Mark::Gray { glyph, scale } => scaled(glyph.cell_width().into(), scale),
            Mark::Solid { w, .. } | Mark::Box { w, .. } => w,
        }
    }

    /// The columns that draw anything, as `start..end`; `None` when none
    /// does. Blocks and boxes fill their cell, and a gray glyph's ink is
    /// its width, from its first column.
    pub fn ink(&self) -> Option<(u16, u16)> {
        match *self {
            Mark::Glyph(glyph) => {
                let column = |x: u16| (0..glyph.height()).any(|y| glyph.get(x, y));
                let start = (0..glyph.width()).find(|&x| column(x))?;
                let end = (0..glyph.width()).rev().find(|&x| column(x))? + 1;
                Some((start, end))
            }
            Mark::Gray { glyph, scale } => {
                let width = scaled(glyph.width.into(), scale);
                (!glyph.is_blank() && width > 0).then_some((0, width))
            }
            Mark::Solid { w, .. } | Mark::Box { w, .. } => (w > 0).then_some((0, w)),
        }
    }

    /// Draws columns `from..` of the mark with its top left corner at
    /// `(x, y)`, inside `clip`.
    pub fn draw(&self, fb: &mut RgbImage, x: i32, y: i32, from: u16, clip: Rect, color: Rgb<u8>) {
        match *self {
            Mark::Glyph(glyph) => {
                for gy in 0..glyph.height() {
                    for gx in from..glyph.width() {
                        if glyph.get(gx, gy) {
                            let px = x + i32::from(gx - from);
                            plot(fb, clip, px, y + i32::from(gy), color);
                        }
                    }
                }
            }
            // ASSUME: a scaled gray glyph takes the nearest of its pixels.
            Mark::Gray { glyph, scale } => {
                if scale == 0 {
                    return;
                }
                let (w, h) = (
                    scaled(glyph.cell_width().into(), scale),
                    scaled(glyph.cell_height().into(), scale),
                );
                let source = |at: u16| (u32::from(at) * 16 / u32::from(scale)) as u8;
                for gy in 0..h {
                    for gx in from..w {
                        let coverage = glyph.get(source(gx), source(gy));
                        let px = x + i32::from(gx - from);
                        blend(fb, clip, px, y + i32::from(gy), color, coverage);
                    }
                }
            }
            Mark::Solid { w, h } => {
                let block = Rect::new(x, y, i32::from(w - from.min(w)), i32::from(h));
                fill(fb, block.intersect(clip), color);
            }
            Mark::Box { w, h } => {
                // Inset a little, so neighbouring boxes stay apart.
                let inset = i32::from(w.min(h) / 8);
                let cell = Rect::new(
                    x + inset,
                    y + inset,
                    i32::from(w) - 2 * inset,
                    i32::from(h) - 2 * inset,
                );
                stroke(fb, cell, clip, color);
            }
        }
    }
}

/// `pixels` of a gray font drawn at `scale` sixteenths of its size.
// ASSUME: scaled sizes round down.
pub(crate) fn scaled(pixels: u16, scale: u8) -> u16 {
    (u32::from(pixels) * u32::from(scale) / 16) as u16
}

#[cfg(test)]
mod tests {
    use std::assert_matches;

    use degus_set::font::{BitmapFont, BitmapFont0};
    use degus_set::{Device, Size};

    use super::*;

    /// Font 0 with one glyph, 'I' at width 4, a column at x = 1, and font
    /// 3, 8 × 2: code 1 a dot top right over a full row.
    fn set() -> DwinSet {
        let mut set = DwinSet::new(Device::new(Size::new(20, 20)));
        let mut font0 = BitmapFont0::new();
        font0
            .set(4, b'I', Bitmap::from_fn(4, 8, |x, _| x == 1))
            .unwrap();
        set.fonts.insert(0, font0.into());
        let mut cells = BitmapFont::new(8, 2, 2);
        cells
            .set(1, Bitmap::from_rows(8, 2, &[0x01, 0xFF]).unwrap())
            .unwrap();
        set.fonts.insert(3, cells.into());
        set
    }

    #[test]
    fn reads_fonts_as_glyphs_of_the_control_s_size() {
        let set = set();
        let mark = Mark::sized(&set, 3, 1, 8, 2);
        assert_matches!(mark, Mark::Glyph(_));
        assert_eq!(mark.ink(), Some((0, 8)));
        // Past the font's last code, another size, a font the set lacks,
        // and font 0, which holds every size.
        for (font, code, w, h) in [(3, 2, 8, 2), (3, 1, 8, 4), (4, 1, 8, 2), (0, 73, 4, 8)] {
            assert_matches!(
                Mark::sized(&set, font, code, w, h),
                Mark::Solid { .. },
                "font {font}, code {code}, {w}x{h}"
            );
        }
    }

    #[test]
    fn reads_font_0_by_width_for_numbers() {
        let set = set();
        let mark = Mark::number(&set, 0, 'I'.into(), 4, 8);
        assert_matches!(mark, Mark::Glyph(_));
        assert_eq!(mark.ink(), Some((1, 2)));
        // A blank glyph draws nothing.
        assert_eq!(Mark::number(&set, 0, 'J'.into(), 4, 8).ink(), None);
        // A width font 0 lacks and a code past ASCII.
        for (code, w) in [('I' as u32, 3), ('中' as u32, 4)] {
            assert_matches!(Mark::number(&set, 0, code, w, 8), Mark::Solid { .. });
        }
        // Another font is read as glyphs of the size.
        assert_matches!(Mark::number(&set, 3, 1, 8, 2), Mark::Glyph(_));
        // Without font 0.
        let mut none = set.clone();
        none.fonts.remove(&0);
        assert_matches!(
            Mark::number(&none, 0, 'I'.into(), 4, 8),
            Mark::Solid { w: 4, h: 8 }
        );
    }

    #[test]
    fn draws_glyphs_blocks_and_boxes_inside_the_clip() {
        let set = set();
        let white = Rgb([255, 255, 255]);
        let black = Rgb([0, 0, 0]);
        let all = Rect::new(0, 0, 20, 20);
        let mut fb = RgbImage::new(20, 20);
        Mark::number(&set, 0, 'I'.into(), 4, 8).draw(&mut fb, 2, 2, 0, all, white);
        assert_eq!(fb.get_pixel(3, 2), &white);
        assert_eq!(fb.get_pixel(2, 2), &black);
        // Drawn from its inked column on.
        let mut fb = RgbImage::new(20, 20);
        Mark::number(&set, 0, 'I'.into(), 4, 8).draw(&mut fb, 2, 2, 1, all, white);
        assert_eq!(fb.get_pixel(2, 2), &white);

        let mut fb = RgbImage::new(20, 20);
        Mark::Solid { w: 4, h: 8 }.draw(&mut fb, 2, 2, 0, Rect::new(0, 0, 4, 20), white);
        assert_eq!(fb.get_pixel(3, 9), &white);
        assert_eq!(fb.get_pixel(4, 2), &black, "clipped");
        assert_eq!(fb.get_pixel(3, 10), &black, "8 high");

        let mut fb = RgbImage::new(20, 20);
        Mark::Box { w: 16, h: 16 }.draw(&mut fb, 0, 0, 0, Rect::new(0, 0, 8, 20), white);
        assert_eq!(fb.get_pixel(2, 2), &white);
        assert_eq!(fb.get_pixel(13, 2), &black);
        assert_eq!(fb.get_pixel(8, 8), &black);
    }
}

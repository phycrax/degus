//! Characters, from the set's fonts as a panel reads them, which
//! [`DwinSet::number_font`] and [`DwinSet::text_font`] say: a multi-size
//! gray font by size, a multi-size bitmap font by width, anything else as
//! glyphs of one size.
//!
//! Where the panel would read anything else, it draws whatever its flash
//! holds there: garbled glyphs of another font or size, or the erased flash
//! past the set's files. The simulator draws a solid block, as erased
//! flash, all bits set, would: for a font the set doesn't have, a font of
//! another glyph size, a size a multi-size gray font lacks, one-byte text
//! in font 0, and a code past the font's last glyph. A set without font 0
//! draws its font 0 characters so too.
//!
//! Gray texts read gray fonts, whose index gives each glyph; see
//! `text.rs`.

use degus_set::font::{BitmapGlyph, GrayChar, GrayGlyph};
use degus_set::icl::image::{Rgb, RgbImage};
use degus_set::{DwinSet, FontRead};

use crate::draw::{Rect, blend, fill, plot, stroke};

/// What a character draws as.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Mark<'a> {
    /// A glyph of the set's fonts.
    Glyph(&'a BitmapGlyph),
    /// A glyph of a gray font drawn at `scale` sixteenths of its size, its
    /// coverage mixing the text colour into the page.
    Gray { glyph: &'a GrayGlyph, scale: u8 },
    /// A block of `w` × `h`, all set: what the panel reads from erased
    /// flash, standing in for what it would read from elsewhere.
    Solid { w: u16, h: u16 },
    /// A cell `w` wide that draws nothing: a multi-size gray font's space,
    /// or 0 wide for a code it has no entry for.
    Blank { w: u16 },
    /// An outlined box standing in for a character the simulator can't
    /// draw: a two-byte one.
    Box { w: u16, h: u16 },
}

impl<'a> Mark<'a> {
    /// Character `code` as a panel reads it by `read`. A multi-size gray
    /// font's glyph draws at its stored width in its cell, its space in a
    /// whole cell whatever width its entry gives, and a code it has no
    /// entry for draws nothing and takes no room.
    pub fn read(set: &'a DwinSet, read: FontRead, code: u32) -> Self {
        let (w, h) = cell(set, read);
        let solid = Mark::Solid { w, h };
        match read {
            FontRead::MultiSizeGray { file, size } => {
                let Some(sized) = set
                    .multi_size_gray_font(file)
                    .and_then(|font| font.size(size))
                else {
                    return solid;
                };
                match u16::try_from(code).ok().and_then(|code| sized.get(code)) {
                    Some(GrayChar::Glyph(glyph)) => Mark::Gray { glyph, scale: 16 },
                    Some(_) => Mark::Blank { w },
                    None => Mark::Blank { w: 0 },
                }
            }
            FontRead::MultiSizeBitmap { width } => set
                .multi_size_bitmap_font()
                .zip(u8::try_from(code).ok())
                .and_then(|(font0, code)| font0.glyph(width, code))
                .map_or(solid, Mark::Glyph),
            FontRead::Bitmap {
                file,
                width,
                height,
            } => set
                .bitmap_font(file)
                .filter(|found| (found.width(), found.height()) == (width, height))
                .and_then(|found| found.glyph(code))
                .map_or(solid, Mark::Glyph),
        }
    }

    /// The width of the whole cell.
    pub fn width(&self) -> u16 {
        match *self {
            Mark::Glyph(glyph) => glyph.width(),
            Mark::Gray { glyph, scale } => scaled(glyph.cell_width().into(), scale),
            Mark::Solid { w, .. } | Mark::Blank { w, .. } | Mark::Box { w, .. } => w,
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
            Mark::Blank { .. } => None,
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
            Mark::Blank { .. } => {}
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

/// The cells a panel reads by `read`, `w` × `h`: a multi-size gray font's
/// size's cells, `size` × 2 `size` when the set's font lacks it, and the
/// glyphs of a multi-size bitmap font's width or of a one-size read.
// ASSUME: a multi-size bitmap font's glyph draws at its own size, `w` × 2
// `w`, whatever height the control gives.
pub(crate) fn cell(set: &DwinSet, read: FontRead) -> (u16, u16) {
    match read {
        FontRead::MultiSizeGray { file, size } => set
            .multi_size_gray_font(file)
            .and_then(|font| font.size(size))
            .map_or((size.into(), 2 * u16::from(size)), |sized| {
                (sized.width().into(), sized.height().into())
            }),
        FontRead::MultiSizeBitmap { width } => (width.into(), 2 * u16::from(width)),
        FontRead::Bitmap { width, height, .. } => (width, height),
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

    use degus_set::font::{
        BitmapFont, Depth, GrayEncoding, GrayFont, MultiSizeBitmapFont, MultiSizeGrayFont,
    };
    use degus_set::{Device, Size};

    use super::*;

    /// Font 0 with one glyph, 'I' at width 4, a column at x = 1, and font
    /// 3, 8 × 2: code 1 a dot top right over a full row.
    fn set() -> DwinSet {
        let mut set = DwinSet::new(Device::new(Size::new(20, 20)));
        let mut font0 = MultiSizeBitmapFont::new();
        font0
            .set(4, b'I', BitmapGlyph::from_fn(4, 8, |x, _| x == 1))
            .unwrap();
        set.fonts.insert(0, font0.into());
        let mut cells = BitmapFont::new(8, 2, 2);
        cells
            .set(1, BitmapGlyph::from_rows(8, 2, &[0x01, 0xFF]).unwrap())
            .unwrap();
        set.fonts.insert(3, cells.into());
        set
    }

    fn sized(file: u16, width: u16, height: u16) -> FontRead {
        FontRead::Bitmap {
            file,
            width,
            height,
        }
    }

    #[test]
    fn reads_fonts_as_glyphs_of_the_control_s_size() {
        let set = set();
        let mark = Mark::read(&set, sized(3, 8, 2), 1);
        assert_matches!(mark, Mark::Glyph(_));
        assert_eq!(mark.ink(), Some((0, 8)));
        // Past the font's last code, another size, a font the set lacks,
        // and font 0, which holds every size.
        for (file, code, w, h) in [(3, 2, 8, 2), (3, 1, 8, 4), (4, 1, 8, 2), (0, 73, 4, 8)] {
            assert_matches!(
                Mark::read(&set, sized(file, w, h), code),
                Mark::Solid { .. },
                "font {file}, code {code}, {w}x{h}"
            );
        }
    }

    #[test]
    fn reads_a_multi_size_bitmap_font_by_width() {
        let set = set();
        let width = |width| FontRead::MultiSizeBitmap { width };
        let mark = Mark::read(&set, width(4), 'I'.into());
        assert_matches!(mark, Mark::Glyph(_));
        assert_eq!(mark.ink(), Some((1, 2)));
        // A blank glyph draws nothing.
        assert_eq!(Mark::read(&set, width(4), 'J'.into()).ink(), None);
        // A width font 0 lacks and a code past ASCII.
        for (code, w) in [('I' as u32, 3), ('中' as u32, 4)] {
            assert_matches!(Mark::read(&set, width(w), code), Mark::Solid { .. });
        }
    }

    #[test]
    fn reads_a_multi_size_gray_font_by_size() {
        let mut set = set();
        let mut sized = GrayFont::new(6, 10, GrayEncoding::Ascii, Depth::Four);
        let glyph = GrayGlyph::from_fn(4, 6, 10, |x, _| if x == 1 { 255 } else { 0 });
        sized
            .insert(u16::from(b'I'), GrayChar::Glyph(glyph))
            .unwrap();
        sized
            .insert(u16::from(b' '), GrayChar::Space { width: 6 })
            .unwrap();
        let mut font = MultiSizeGrayFont::new();
        font.insert(5, sized).unwrap();
        set.fonts.insert(23, font.into());
        let size = |size| FontRead::MultiSizeGray { file: 23, size };

        let mark = Mark::read(&set, size(5), 'I'.into());
        assert_matches!(mark, Mark::Gray { scale: 16, .. });
        assert_eq!((mark.width(), mark.ink()), (6, Some((0, 4))));
        // A space draws nothing in a cell, a code without an entry nothing
        // at all.
        assert_matches!(Mark::read(&set, size(5), ' '.into()), Mark::Blank { w: 6 });
        assert_matches!(Mark::read(&set, size(5), 'J'.into()), Mark::Blank { w: 0 });
        // A size the font lacks, and no font at all, as erased flash.
        assert_matches!(
            Mark::read(&set, size(7), 'I'.into()),
            Mark::Solid { w: 7, h: 14 }
        );
        let none = FontRead::MultiSizeGray { file: 0, size: 4 };
        assert_matches!(
            Mark::read(&set, none, 'I'.into()),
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
        Mark::read(&set, FontRead::MultiSizeBitmap { width: 4 }, 'I'.into())
            .draw(&mut fb, 2, 2, 0, all, white);
        assert_eq!(fb.get_pixel(3, 2), &white);
        assert_eq!(fb.get_pixel(2, 2), &black);
        // Drawn from its inked column on.
        let mut fb = RgbImage::new(20, 20);
        Mark::read(&set, FontRead::MultiSizeBitmap { width: 4 }, 'I'.into())
            .draw(&mut fb, 2, 2, 1, all, white);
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

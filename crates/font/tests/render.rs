#![cfg(feature = "render")]

#[path = "../../glyph/tests/support/ttf.rs"]
mod ttf;

use degus_font::glyph::Face;
use std::assert_matches;

use degus_font::{
    Bitmap, BitmapFont, BitmapOptions, Depth, Error, Font0, Font0Options, GrayChar, GrayEncoding,
    GrayFont, GrayGlyph, GrayOptions,
};
use ttf::{TestFont, glyph, rect};

/// A monospaced font whose em is as tall as its line and twice its
/// advance, so that it fits font 0's glyphs exactly at 2 px per pixel of
/// width.
fn face() -> Face {
    let font = TestFont {
        units_per_em: 1000,
        ascent: 800,
        descent: -200,
        monospace: true,
        glyphs: vec![
            glyph('0', 500, vec![rect(100, 0, 400, 700)]),
            glyph('g', 500, vec![rect(100, -200, 400, 500)]),
            glyph('|', 500, vec![rect(150, -200, 350, 800)]),
            glyph(' ', 500, vec![]),
            glyph('\u{1}', 500, vec![rect(0, 0, 500, 500)]),
            glyph('\u{3000}', 1000, vec![]),
        ],
    };
    Face::new(font.build()).unwrap()
}

fn unhinted() -> Font0Options {
    Font0Options {
        hinting: false,
        ..Font0Options::default()
    }
}

/// Columns `x0..x1` of rows `y0..y1` set, in a `width` × 2 `width` glyph.
fn block(width: u16, (x0, x1): (u16, u16), (y0, y1): (u16, u16)) -> Bitmap {
    Bitmap::from_fn(width, 2 * width, |x, y| {
        (x0..x1).contains(&x) && (y0..y1).contains(&y)
    })
}

#[test]
fn glyphs_are_scaled_to_fit_and_share_a_baseline() {
    let font = Font0::render(&face(), &unhinted()).unwrap();
    // Width 10: 20 px per em, so the line fills the 20 rows exactly and the
    // baseline is under row 15. A unit is 1/50 px.
    let zero = font.glyph(10, b'0').unwrap();
    assert_eq!(zero, &block(10, (2, 8), (2, 16)), "{zero:#?}");
    let g = font.glyph(10, b'g').unwrap();
    assert_eq!(g, &block(10, (2, 8), (6, 20)), "{g:#?}");
    let bar = font.glyph(10, b'|').unwrap();
    assert_eq!(bar, &block(10, (3, 7), (0, 20)), "{bar:#?}");
    // Width 4: 8 px per em, so '0' spans x 0.8 to 3.2 and y 0 to 5.6. Only
    // columns 1 and 2 are more than half covered, and its top row is 60 %.
    let zero = font.glyph(4, b'0').unwrap();
    assert_eq!(zero, &block(4, (1, 3), (0, 6)), "{zero:#?}");
}

#[test]
fn spaces_control_codes_and_missing_characters_stay_blank() {
    let font = Font0::render(&face(), &unhinted()).unwrap();
    for width in [4, 10, 64] {
        assert!(font.glyph(width, b' ').unwrap().is_blank());
        assert!(
            font.glyph(width, 1).unwrap().is_blank(),
            "control code 1 is drawn"
        );
        assert!(font.glyph(width, b'A').unwrap().is_blank());
        assert!(font.glyph(width, 127).unwrap().is_blank());
    }
}

#[test]
fn a_set_scale_overrides_the_fit() {
    let options = Font0Options {
        scale: Some(1.0),
        ..unhinted()
    };
    let font = Font0::render(&face(), &options).unwrap();
    // Width 10 at 10 px per em: the 10-row line sits in rows 5 to 14 and
    // the advance of 5 px is centred.
    let zero = font.glyph(10, b'0').unwrap();
    assert_eq!(zero, &block(10, (4, 7), (6, 13)), "{zero:#?}");
}

#[test]
fn the_threshold_decides_partly_covered_pixels() {
    // At 10 px per em, '|' spans x 1.5 to 3.5 of the 5 px advance, centred
    // in 10 columns: columns 4 and 6 are half covered.
    let render = |threshold| {
        let options = Font0Options {
            scale: Some(1.0),
            threshold,
            ..unhinted()
        };
        Font0::render(&face(), &options).unwrap()
    };
    let columns = |font: &Font0| {
        let bar = font.glyph(10, b'|').unwrap();
        (0..10).filter(|&x| bar.get(x, 10)).collect::<Vec<_>>()
    };
    assert_eq!(columns(&render(1)), [4, 5, 6]);
    assert_eq!(columns(&render(255)), [5]);
    assert_eq!(columns(&render(0)), [4, 5, 6], "0 counts as 1");
}

#[test]
fn hinted_fonts_draw_at_every_width() {
    let font = Font0::render(&face(), &Font0Options::default()).unwrap();
    for width in 4..=64 {
        let zero = font.glyph(width, b'0').unwrap();
        assert!(!zero.is_blank(), "width {width}");
        assert!(font.glyph(width, b' ').unwrap().is_blank());
    }
}

/// Columns `x0..x1` of rows `y0..y1` set, in a `width` × `height` glyph.
fn cell(width: u16, height: u16, (x0, x1): (u16, u16), (y0, y1): (u16, u16)) -> Bitmap {
    Bitmap::from_fn(width, height, |x, y| {
        (x0..x1).contains(&x) && (y0..y1).contains(&y)
    })
}

fn bitmap_options(width: u16, height: u16) -> BitmapOptions {
    BitmapOptions {
        hinting: false,
        ..BitmapOptions::new(width, height)
    }
}

#[test]
fn bitmap_fonts_draw_as_font_0_does_at_their_size() {
    let options = BitmapOptions {
        size: Some(20.0),
        ..bitmap_options(10, 20)
    };
    let font = BitmapFont::render(&face(), "0g|".chars(), &options).unwrap();
    let font0 = Font0::render(&face(), &unhinted()).unwrap();
    for ch in "0g|".chars() {
        assert_eq!(font.glyph(ch.into()), font0.glyph(10, ch as u8), "{ch:?}");
    }
    // Codes 0 to '|', the highest drawn; the others are blank.
    assert_eq!(font.len(), usize::from(b'|') + 1);
    assert!(font.glyph('A'.into()).unwrap().is_blank());
}

#[test]
fn bitmap_fonts_fit_glyphs_of_any_shape() {
    // 12 × 16: the 16-row line fits before the 0.5 em advance fills 12
    // columns, so 16 px per em, and the baseline is under row 12. '0' spans
    // x 1.6 to 6.4 of its 8 px advance, centred: 3.6 to 8.4.
    let font = BitmapFont::render(&face(), ['0'], &bitmap_options(12, 16)).unwrap();
    let zero = font.glyph('0'.into()).unwrap();
    assert_eq!(zero, &cell(12, 16, (4, 8), (2, 13)), "{zero:#?}");
}

#[test]
fn bitmap_fonts_take_codes_to_u_ffff_and_glyphs_with_pixels() {
    assert_matches!(
        BitmapFont::render(&face(), ['😀'], &bitmap_options(16, 16)),
        Err(Error::PastLastCode('😀'))
    );
    assert_matches!(
        BitmapFont::render(&face(), ['0'], &bitmap_options(16, 0)),
        Err(Error::EmptyGlyphs {
            width: 16,
            height: 0
        })
    );
    let empty = BitmapFont::render(&face(), [], &bitmap_options(16, 16)).unwrap();
    assert!(empty.is_empty());
}

/// Gray glyphs drawn unhinted at `size` pixels per em.
fn gray(chars: &str, size: f32) -> GrayFont {
    let options = GrayOptions {
        hinting: false,
        ..GrayOptions::new(size)
    };
    GrayFont::render(&face(), chars.chars(), &options).unwrap()
}

/// A glyph `width` wide, fully covered in columns `x0..x1` of rows
/// `y0..y1` of a `w` × `h` glyph.
fn gray_block(width: u8, (w, h): (u8, u8), (x0, x1): (u8, u8), (y0, y1): (u8, u8)) -> GrayGlyph {
    GrayGlyph::from_fn(width, w, h, |x, y| {
        if (x0..x1).contains(&x) && (y0..y1).contains(&y) {
            255
        } else {
            0
        }
    })
}

#[test]
fn gray_glyphs_are_moved_to_their_ink_and_share_a_baseline() {
    // At 20 px per em the line fills 20 rows, with the baseline under row
    // 15. '0' spans x 2 to 8 and '|' x 3 to 7, so the widest ink is 6.
    let font = gray("0g|", 20.0);
    assert_eq!((font.width(), font.height()), (6, 20));
    assert_eq!(font.encoding(), GrayEncoding::Unicode);
    assert_eq!(font.depth, Depth::Four);
    let size = (6, 20);
    assert_eq!(
        font.glyph(u16::from(b'0')),
        Some(&gray_block(6, size, (0, 6), (2, 16)))
    );
    assert_eq!(
        font.glyph(u16::from(b'g')),
        Some(&gray_block(6, size, (0, 6), (6, 20)))
    );
    assert_eq!(
        font.glyph(u16::from(b'|')),
        Some(&gray_block(4, size, (0, 4), (0, 20)))
    );
    // The space is as wide as the font's, the others as the glyphs. Control
    // characters other than these are left out.
    assert_eq!(font.get(0x20), Some(&GrayChar::Space { width: 10 }));
    assert_eq!(font.get(0x0D), Some(&GrayChar::CarriageReturn { width: 6 }));
    assert_eq!(font.get(0x0A), Some(&GrayChar::LineFeed { width: 6 }));
    assert_eq!(font.chars().count(), 6);
}

#[test]
fn gray_coverage_keeps_the_font_s_depth() {
    // At 15 px per em, '0' starts half way into a column.
    let four = gray("0", 15.0);
    let zero = four.glyph(u16::from(b'0')).unwrap();
    assert!([119, 136].contains(&zero.get(0, 5)), "{}", zero.get(0, 5));
    assert!(zero.coverage().iter().all(|c| c % 17 == 0));

    let options = GrayOptions {
        depth: Depth::Eight,
        hinting: false,
        ..GrayOptions::new(15.0)
    };
    let eight = GrayFont::render(&face(), "0".chars(), &options).unwrap();
    let edge = eight.glyph(u16::from(b'0')).unwrap().get(0, 5);
    assert!((126..=129).contains(&edge), "{edge}");
}

#[test]
fn gray_glyph_sizes_fit_or_follow_the_options() {
    // At 10 px per em, '0' is 3 columns wide: an even 4 for 4-bit glyphs.
    assert_eq!(gray("0", 10.0).width(), 4);
    let options = GrayOptions {
        depth: Depth::Eight,
        hinting: false,
        ..GrayOptions::new(10.0)
    };
    let eight = GrayFont::render(&face(), "0".chars(), &options).unwrap();
    assert_eq!(eight.width(), 3);

    // Taller glyphs centre the line: the baseline moves 2 rows down.
    let options = GrayOptions {
        height: Some(24),
        width: Some(10),
        hinting: false,
        ..GrayOptions::new(20.0)
    };
    let font = GrayFont::render(&face(), "0".chars(), &options).unwrap();
    assert_eq!((font.width(), font.height()), (10, 24));
    assert_eq!(
        font.glyph(u16::from(b'0')),
        Some(&gray_block(6, (10, 24), (0, 6), (4, 18)))
    );
}

#[test]
fn gray_glyphs_without_ink_keep_their_advance() {
    let font = gray("\u{3000}", 20.0);
    let glyph = font.glyph(0x3000).unwrap();
    assert!(glyph.is_blank());
    assert_eq!(glyph.width, 20);
    assert_eq!(font.width(), 2, "the narrowest glyphs, even");
}

#[test]
fn drawn_gray_fonts_read_back_as_written() {
    for depth in [Depth::Four, Depth::Eight] {
        let options = GrayOptions {
            depth,
            ..GrayOptions::new(15.0)
        };
        let font = GrayFont::render(&face(), "0g|".chars(), &options).unwrap();
        let read = GrayFont::from_bytes(&font.to_bytes(3).unwrap()).unwrap();
        assert_eq!(read, font, "{depth:?}");
    }
}

#[test]
fn gray_fonts_leave_out_what_the_font_lacks_and_take_codes_to_u_ffff() {
    // As bitmap fonts leave them blank.
    let font = gray("Z0A", 20.0);
    assert!(font.glyph(u16::from(b'0')).is_some());
    assert_eq!(font.get(u16::from(b'A')), None);
    assert_eq!(font.get(u16::from(b'Z')), None);

    let options = GrayOptions::new(20.0);
    assert_matches!(
        GrayFont::render(&face(), "0😀".chars(), &options),
        Err(Error::PastLastCode('😀'))
    );
    assert_matches!(
        GrayFont::render(&face(), "0".chars(), &GrayOptions::new(300.0)),
        Err(Error::GrayCell { height: 300, .. })
    );
}

#![cfg(feature = "render")]

#[path = "../../glyph/tests/support/ttf.rs"]
mod ttf;

use degus_font::glyph::Face;
use std::assert_matches;

use degus_font::{
    Depth, Error, GrayChar, GrayEncoding, GrayFont, GrayGlyph, GrayOptions, MultiSizeGrayFont,
    MultiSizeGrayOptions, Placement,
};
use ttf::{TestFont, glyph, rect};

/// A monospaced font whose em is as tall as its line and twice its advance,
/// so that it fills a multi-size gray font's cells exactly at 2 px per
/// pixel of width.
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
fn gray_glyphs_placed_by_advance_keep_their_place_in_it() {
    // At 20 px per em each advance is 10 px: '0' keeps its ink at x 2 to 8
    // and '|' at 3 to 7. 'j' starts 2 px before its pen position, so it
    // moves right to start in the first column.
    let font = TestFont {
        units_per_em: 1000,
        ascent: 800,
        descent: -200,
        monospace: false,
        glyphs: vec![
            glyph('0', 500, vec![rect(100, 0, 400, 700)]),
            glyph('|', 500, vec![rect(150, -200, 350, 800)]),
            glyph('j', 500, vec![rect(-100, -200, 300, 700)]),
        ],
    };
    let options = GrayOptions {
        hinting: false,
        placement: Placement::Advance,
        ..GrayOptions::new(20.0)
    };
    let face = Face::new(font.build()).unwrap();
    let font = GrayFont::render(&face, "0|j".chars(), &options).unwrap();
    let size = (10, 20);
    assert_eq!((font.width(), font.height()), size);
    assert_eq!(
        font.glyph(u16::from(b'0')),
        Some(&gray_block(10, size, (2, 8), (2, 16)))
    );
    assert_eq!(
        font.glyph(u16::from(b'|')),
        Some(&gray_block(10, size, (3, 7), (0, 20)))
    );
    assert_eq!(
        font.glyph(u16::from(b'j')),
        Some(&gray_block(10, size, (0, 8), (2, 20)))
    );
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

#[test]
fn ascii_gray_fonts_hold_the_unicode_glyphs_under_one_byte_codes() {
    let render = |chars: &str, encoding| {
        let options = GrayOptions {
            hinting: false,
            encoding,
            ..GrayOptions::new(20.0)
        };
        GrayFont::render(&face(), chars.chars(), &options)
    };
    let ascii = render("0g", GrayEncoding::Ascii).unwrap();
    let unicode = gray("0g", 20.0);
    assert_eq!(ascii.encoding(), GrayEncoding::Ascii);
    assert_eq!(
        (ascii.width(), ascii.height()),
        (unicode.width(), unicode.height())
    );
    assert!(ascii.chars().eq(unicode.chars()));

    assert_matches!(
        render("0\u{3000}", GrayEncoding::Ascii),
        Err(Error::PastLastAsciiCode('\u{3000}'))
    );
    assert_matches!(
        render("0", GrayEncoding::Gbk),
        Err(Error::GrayRenderEncoding(GrayEncoding::Gbk))
    );
}

/// A multi-size gray font drawn unhinted from `face` in `sizes`.
fn multi_size(face: &Face, sizes: &[u8]) -> MultiSizeGrayFont {
    let options = MultiSizeGrayOptions {
        hinting: false,
        ..MultiSizeGrayOptions::default()
    };
    MultiSizeGrayFont::render(face, sizes.iter().copied(), &options).unwrap()
}

#[test]
fn gray_fonts_0_have_cells_of_the_size_by_twice_the_size() {
    // Size 10: 10x20 cells. The 0.5 em advance fills 10 columns and the
    // line 20 rows at 20 px per em, the baseline under row 15. Each glyph
    // is the whole cell wide, its advance filling it.
    let font = multi_size(&face(), &[10]);
    let ten = font.size(10).unwrap();
    assert_eq!((ten.width(), ten.height()), (10, 20));
    assert_eq!(ten.encoding(), GrayEncoding::Ascii);
    assert_eq!(ten.depth, Depth::Four);
    let cell = (10, 20);
    assert_eq!(
        ten.glyph(u16::from(b'0')),
        Some(&gray_block(10, cell, (2, 8), (2, 16)))
    );
    assert_eq!(
        ten.glyph(u16::from(b'g')),
        Some(&gray_block(10, cell, (2, 8), (6, 20)))
    );
    assert_eq!(
        ten.glyph(u16::from(b'|')),
        Some(&gray_block(10, cell, (3, 7), (0, 20)))
    );
    // The space, carriage return and line feed a cell wide. Control
    // characters and what the face lacks are left out.
    assert_eq!(ten.get(0x20), Some(&GrayChar::Space { width: 10 }));
    assert_eq!(ten.get(0x0D), Some(&GrayChar::CarriageReturn { width: 10 }));
    assert_eq!(ten.get(0x0A), Some(&GrayChar::LineFeed { width: 10 }));
    assert_eq!(ten.get(0x01), None);
    assert_eq!(ten.get(u16::from(b'A')), None);
    assert_eq!(ten.chars().count(), 6);

    // Cells stay at most 255 high.
    let font = multi_size(&face(), &[4, 127, 128, 255]);
    let sizes: Vec<(u8, u8, u8)> = font
        .sizes()
        .map(|(size, f)| (size, f.width(), f.height()))
        .collect();
    assert_eq!(
        sizes,
        [(4, 4, 8), (127, 127, 254), (128, 128, 255), (255, 255, 255)]
    );
}

#[test]
fn multi_size_gray_glyphs_are_centred_in_their_cells() {
    // A proportional face with a 'W' a full em wide: the widest advance
    // fills 10 columns at 10 px per em, so the line takes the middle 10 of
    // the 20 rows, the baseline under row 12. '0', 5 px wide by its
    // advance, is centred: its ink, x 1 to 4 of its advance, lands in
    // columns 4 to 7.
    let font = TestFont {
        units_per_em: 1000,
        ascent: 800,
        descent: -200,
        monospace: false,
        glyphs: vec![
            glyph('0', 500, vec![rect(100, 0, 400, 700)]),
            glyph('W', 1000, vec![rect(0, 0, 1000, 700)]),
        ],
    };
    let face = Face::new(font.build()).unwrap();
    let font = multi_size(&face, &[10]);
    let ten = font.size(10).unwrap();
    assert_eq!((ten.width(), ten.height()), (10, 20));
    assert_eq!(
        ten.glyph(u16::from(b'0')),
        Some(&gray_block(10, (10, 20), (4, 7), (6, 13)))
    );
    assert_eq!(
        ten.glyph(u16::from(b'W')),
        Some(&gray_block(10, (10, 20), (0, 10), (6, 13)))
    );

    // Fitted to '0', the face is drawn at 20 px per em: '0' fills the cell
    // by its advance and the line its height, the baseline under row 15.
    // The 'W', 20 px wide by its advance, is cut off at both edges.
    let options = MultiSizeGrayOptions {
        hinting: false,
        fit: vec!['0'],
        ..MultiSizeGrayOptions::default()
    };
    let font = MultiSizeGrayFont::render(&face, [10], &options).unwrap();
    let ten = font.size(10).unwrap();
    assert_eq!(
        ten.glyph(u16::from(b'0')),
        Some(&gray_block(10, (10, 20), (2, 8), (2, 16)))
    );
    assert_eq!(
        ten.glyph(u16::from(b'W')),
        Some(&gray_block(10, (10, 20), (0, 10), (2, 16)))
    );
}

#[test]
fn proportional_multi_size_gray_glyphs_take_their_advance() {
    // Fitted to '0' at size 10, the face is drawn at 20 px per em: '0'
    // keeps the whole cell, '.' takes its 5 px advance, its ink at x 1 to 4
    // in it, and 'W', 20 px by its advance, takes the cell, cut off at both
    // edges.
    let font = TestFont {
        units_per_em: 1000,
        ascent: 800,
        descent: -200,
        monospace: false,
        glyphs: vec![
            glyph('0', 500, vec![rect(100, 0, 400, 700)]),
            glyph('.', 250, vec![rect(50, 0, 200, 150)]),
            glyph('W', 1000, vec![rect(0, 0, 1000, 700)]),
        ],
    };
    let face = Face::new(font.build()).unwrap();
    let options = MultiSizeGrayOptions {
        hinting: false,
        fit: vec!['0'],
        proportional: true,
    };
    let font = MultiSizeGrayFont::render(&face, [10], &options).unwrap();
    let ten = font.size(10).unwrap();
    let cell = (10, 20);
    assert_eq!((ten.width(), ten.height()), cell);
    assert_eq!(
        ten.glyph(u16::from(b'0')),
        Some(&gray_block(10, cell, (2, 8), (2, 16)))
    );
    assert_eq!(
        ten.glyph(u16::from(b'.')),
        Some(&gray_block(5, cell, (1, 4), (13, 16)))
    );
    assert_eq!(
        ten.glyph(u16::from(b'W')),
        Some(&gray_block(10, cell, (0, 10), (2, 16)))
    );
    // The space stays a cell wide, as panels draw it whatever its width.
    assert_eq!(ten.get(0x20), Some(&GrayChar::Space { width: 10 }));
}

#[test]
fn drawn_gray_fonts_0_read_back_as_written() {
    let font =
        MultiSizeGrayFont::render(&face(), [8, 11, 64], &MultiSizeGrayOptions::default()).unwrap();
    let read = MultiSizeGrayFont::from_bytes(&font.to_bytes(0).unwrap()).unwrap();
    assert_eq!(read, font);
    assert_matches!(
        MultiSizeGrayFont::render(&face(), [3], &MultiSizeGrayOptions::default()),
        Err(Error::MultiSizeGraySize(3))
    );
}

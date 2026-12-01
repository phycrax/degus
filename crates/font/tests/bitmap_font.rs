use std::assert_matches;

use degus_font::{BitmapFont, BitmapGlyph, Error};

/// A glyph that differs for every code: the code's bits along the top row
/// and a pixel down the left side.
fn pattern(width: u16, height: u16, code: u32) -> BitmapGlyph {
    BitmapGlyph::from_fn(width, height, |x, y| {
        (y == 0 && code >> x & 1 == 1) || (x == 0 && u32::from(y) == code % u32::from(height))
    })
}

fn patterned(width: u16, height: u16, len: usize) -> BitmapFont {
    let mut font = BitmapFont::new(width, height, len);
    for code in 0..len as u32 {
        font.set(code, pattern(width, height, code)).unwrap();
    }
    font
}

#[test]
fn glyphs_follow_each_other_from_code_0() {
    // 12 × 6: two bytes a row, 12 bytes a glyph.
    let font = patterned(12, 6, 70);
    assert_eq!(font.glyph_len(), 12);
    let bytes = font.to_bytes();
    assert_eq!(bytes.len(), 70 * 12);
    for code in [0, 1, 48, 69] {
        let at = code as usize * 12;
        assert_eq!(
            &bytes[at..at + 12],
            pattern(12, 6, code).as_bytes(),
            "{code}"
        );
    }
}

#[test]
fn files_read_back_as_written() {
    let font = patterned(16, 32, 128);
    let read = BitmapFont::from_bytes(16, 32, &font.to_bytes()).unwrap();
    assert_eq!(read, font);
    assert_eq!(read.len(), 128);
    assert_eq!(read.glyph(48), Some(&pattern(16, 32, 48)));
    assert_eq!(read.glyph(128), None);
    assert_eq!(
        format!("{read:?}"),
        "BitmapFont(16x32, 128 glyphs, 128 drawn)"
    );
    assert_eq!(read.glyphs().nth(5), Some((5, &pattern(16, 32, 5))));

    // An empty file is an empty font.
    let empty = BitmapFont::from_bytes(8, 16, &[]).unwrap();
    assert!(empty.is_empty());
}

#[test]
fn bits_past_a_glyph_s_width_are_ignored() {
    let font = BitmapFont::from_bytes(4, 2, &[0x9F, 0x00]).unwrap();
    assert_eq!(font.glyph(0).unwrap().as_bytes(), [0x90, 0x00]);
}

#[test]
fn bad_files_sizes_and_codes_are_errors() {
    assert_matches!(
        BitmapFont::from_bytes(16, 32, &[0; 65]),
        Err(Error::Length {
            width: 16,
            height: 32,
            len: 65
        })
    );
    assert_matches!(
        BitmapFont::from_bytes(0, 32, &[0; 64]),
        Err(Error::EmptyGlyphs {
            width: 0,
            height: 32
        })
    );
    let mut font = BitmapFont::new(8, 16, 128);
    assert_matches!(
        font.set(128, BitmapGlyph::new(8, 16)),
        Err(Error::Code {
            code: 128,
            len: 128
        })
    );
    assert_matches!(
        font.set(65, BitmapGlyph::new(8, 15)),
        Err(Error::GlyphSize {
            width: 8,
            height: 16,
            got_width: 8,
            got_height: 15
        })
    );
    let error = font.set(200, BitmapGlyph::new(8, 16)).unwrap_err();
    assert_eq!(
        error.to_string(),
        "the font has 128 glyphs, for codes 0 to 127, not 200"
    );
}

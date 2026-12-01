use std::assert_matches;

use degus_font::{Depth, Error, GlyphAlign, GrayChar, GrayEncoding, GrayFont, GrayGlyph};

/// Where the index puts the entry of `code`.
fn entry(bytes: &[u8], code: usize) -> &[u8] {
    &bytes[0x100 + 5 * code..][..5]
}

/// CRC-16/MODBUS, computed bit by bit.
fn modbus(bytes: &[u8]) -> u16 {
    let mut crc = 0xFFFF_u16;
    for &b in bytes {
        crc ^= u16::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                crc >> 1 ^ 0xA001
            } else {
                crc >> 1
            };
        }
    }
    crc
}

/// A 3x2 Unicode font with an 'A', a space, a carriage return and a line
/// feed, its coverage in whole 4-bit levels.
fn small() -> GrayFont {
    let mut font = GrayFont::new(3, 2, GrayEncoding::Unicode, Depth::Four);
    // Levels 1 to 6, left to right and top to bottom.
    let a = GrayGlyph::from_fn(2, 3, 2, |x, y| (1 + x + 3 * y) * 17);
    font.insert(0x41, GrayChar::Glyph(a)).unwrap();
    font.insert(0x20, GrayChar::Space { width: 1 }).unwrap();
    font.insert(0x0D, GrayChar::CarriageReturn { width: 3 })
        .unwrap();
    font.insert(0x0A, GrayChar::LineFeed { width: 3 }).unwrap();
    font
}

#[test]
fn files_have_fontbit4_s_header_index_and_glyphs() {
    let bytes = small().to_bytes(0).unwrap();
    // The index has an entry for every 16-bit code; the glyph follows.
    assert_eq!(bytes.len(), 0x50100 + 4);
    assert_eq!(&bytes[..6], b"DGUS_2");
    assert_eq!(
        u16::from_le_bytes([bytes[6], bytes[7]]),
        modbus(&bytes[8..])
    );
    assert_eq!(&bytes[8..12], &(bytes.len() as u32 - 8).to_be_bytes());
    assert_eq!(
        &bytes[12..0x17],
        &[1, 0, 1, 1, 4, 0x80, 0, 4, 3, 2, 1],
        "version, one glyph, Unicode, 4-bit, 3x2, left"
    );
    assert!(bytes[0x17..0x100].iter().all(|&b| b == 0));

    assert_eq!(entry(&bytes, 0x41), &[2, 0xF0, 0x05, 0x01, 0x00]);
    assert_eq!(entry(&bytes, 0x20), &[1, 0x30, 0, 0, 0]);
    assert_eq!(entry(&bytes, 0x0D), &[3, 0x10, 0, 0, 0]);
    assert_eq!(entry(&bytes, 0x0A), &[3, 0x20, 0, 0, 0]);
    assert_eq!(entry(&bytes, 0x42), &[0; 5]);
    // Rows of two bytes, the left pixel in the high nibble; the third
    // pixel's byte is padded with 0.
    assert_eq!(&bytes[0x50100..], &[0x12, 0x30, 0x45, 0x60]);
}

#[test]
fn files_read_back_as_written() {
    let font = small();
    let read = GrayFont::from_bytes(&font.to_bytes(0).unwrap()).unwrap();
    assert_eq!(read, font);
    assert_eq!(
        format!("{read:?}"),
        "GrayFont { 3x2, 4-bit, Unicode, 1 glyphs }"
    );

    // 8-bit glyphs keep every level; 4-bit ones keep the high nibble.
    let shades = GrayGlyph::from_fn(5, 5, 1, |x, _| [0, 1, 16, 200, 255][usize::from(x)]);
    let mut eight = GrayFont::new(5, 1, GrayEncoding::Unicode, Depth::Eight);
    eight.align = GlyphAlign::Right;
    eight
        .insert(0x4E2D, GrayChar::Glyph(shades.clone()))
        .unwrap();
    let bytes = eight.to_bytes(0).unwrap();
    assert_eq!((bytes[19], bytes[22]), (8, 2));
    assert_eq!(&bytes[0x50100..], &[0, 1, 16, 200, 255]);
    assert_eq!(GrayFont::from_bytes(&bytes).unwrap(), eight);

    eight.depth = Depth::Four;
    let four = GrayFont::from_bytes(&eight.to_bytes(0).unwrap()).unwrap();
    let levels: Vec<u8> = four.glyph(0x4E2D).unwrap().coverage().to_vec();
    assert_eq!(levels, [0, 0, 17, 204, 255]);
}

#[test]
fn ascii_fonts_index_256_codes() {
    let mut font = GrayFont::new(2, 2, GrayEncoding::Ascii, Depth::Four);
    font.insert(
        0xFF,
        GrayChar::Glyph(GrayGlyph::from_fn(1, 2, 2, |_, _| 255)),
    )
    .unwrap();
    assert_matches!(
        font.insert(0x100, GrayChar::Space { width: 1 }),
        Err(Error::GrayCode {
            code: 0x100,
            encoding: GrayEncoding::Ascii
        })
    );
    let bytes = font.to_bytes(0).unwrap();
    assert_eq!((bytes[15], bytes[16]), (0, 0));
    assert_eq!(entry(&bytes, 0xFF), &[1, 0xF0, 0, 0x06, 0]);
    assert_eq!(bytes.len(), 0x600 + 2);
    assert_eq!(GrayFont::from_bytes(&bytes).unwrap(), font);

    for (encoding, size, number) in [
        (GrayEncoding::Gb2312, 2, 1),
        (GrayEncoding::Gbk, 2, 2),
        (GrayEncoding::ShiftJis, 2, 3),
    ] {
        let bytes = GrayFont::new(2, 2, encoding, Depth::Four)
            .to_bytes(0)
            .unwrap();
        assert_eq!((bytes[15], bytes[16]), (size, number), "{encoding:?}");
        assert_eq!(bytes.len(), 0x50100);
        assert_eq!(GrayFont::from_bytes(&bytes).unwrap().encoding(), encoding);
    }
}

#[test]
fn reads_unicodegrayfont_s_header_too() {
    // UnicodeGrayFont leaves the CRC 0, gives the whole file's length and
    // counts three entries more.
    let font = small();
    let mut bytes = font.to_bytes(0).unwrap();
    bytes[6..8].copy_from_slice(&[0, 0]);
    let len = bytes.len() as u32;
    bytes[8..12].copy_from_slice(&len.to_be_bytes());
    bytes[13..15].copy_from_slice(&4u16.to_be_bytes());
    assert_eq!(GrayFont::from_bytes(&bytes).unwrap(), font);
}

#[test]
fn entries_at_the_end_of_the_file_have_no_glyph() {
    // fontbit4 points the codes from FFF0 on at the end of its glyphs.
    let font = small();
    let mut bytes = font.to_bytes(0).unwrap();
    let end = (bytes.len() as u32 | 0xF000_0000).to_be_bytes();
    let at = 0x100 + 5 * 0xFFF0;
    bytes[at] = 10;
    bytes[at + 1..at + 5].copy_from_slice(&end);
    let crc = modbus(&bytes[8..]).to_le_bytes();
    bytes[6..8].copy_from_slice(&crc);
    assert_eq!(GrayFont::from_bytes(&bytes).unwrap(), font);

    // Padded, the file ends where its length field says.
    bytes.resize(bytes.len().next_multiple_of(256 * 1024), 0xFF);
    assert_eq!(GrayFont::from_bytes(&bytes).unwrap(), font);
}

#[test]
fn glyphs_do_not_cross_16_mb_in_flash() {
    // File 62 starts 512 KB below 16 MB. Its glyphs start after the
    // 0x50100-byte header and index, leaving room for three 255x255 8-bit
    // glyphs before the boundary; the fourth moves to it.
    let mut font = GrayFont::new(255, 255, GrayEncoding::Unicode, Depth::Eight);
    for code in 0x41..0x45 {
        let glyph = GrayGlyph::from_fn(255, 255, 255, |x, y| x ^ y);
        font.insert(code, GrayChar::Glyph(glyph)).unwrap();
    }
    let bytes = font.to_bytes(62).unwrap();
    let address = |code| {
        let e = entry(&bytes, code);
        u32::from_be_bytes([e[1] & 0x0F, e[2], e[3], e[4]]) as usize
    };
    let glyph = 255 * 255;
    let boundary = 16 * 1024 * 1024 - 62 * 256 * 1024;
    assert_eq!(address(0x43), 0x50100 + 2 * glyph);
    assert_eq!(address(0x44), boundary);
    assert!(
        bytes[address(0x43) + glyph..boundary]
            .iter()
            .all(|&b| b == 0)
    );
    assert_eq!(GrayFont::from_bytes(&bytes).unwrap(), font);

    // At file 0 nothing moves.
    let bytes = font.to_bytes(0).unwrap();
    assert_eq!(bytes.len(), 0x50100 + 4 * glyph);
}

#[test]
fn glyphs_must_fit_the_cell() {
    let mut font = GrayFont::new(3, 2, GrayEncoding::Unicode, Depth::Four);
    assert_matches!(
        font.insert(0x41, GrayChar::Glyph(GrayGlyph::new(2, 2))),
        Err(Error::GrayGlyphSize {
            code: 0x41,
            width: 3,
            height: 2,
            got_width: 2,
            got_height: 2
        })
    );
    assert_eq!(font.get(0x41), None);
}

#[test]
fn rejects_what_is_not_a_gray_font() {
    let good = small().to_bytes(0).unwrap();
    let with = |at: usize, byte: u8| {
        let mut bytes = good.clone();
        bytes[at] = byte;
        let crc = modbus(&bytes[8..]).to_le_bytes();
        bytes[6..8].copy_from_slice(&crc);
        bytes
    };
    assert_matches!(GrayFont::from_bytes(b"DGUS_2"), Err(Error::NotGray));
    assert_matches!(GrayFont::from_bytes(&with(0, b'X')), Err(Error::NotGray));
    // WAE files share the magic, with version 3.
    assert_matches!(
        GrayFont::from_bytes(&with(12, 3)),
        Err(Error::GrayVersion(3))
    );
    assert_matches!(
        GrayFont::from_bytes(&with(16, 5)),
        Err(Error::GrayEncoding(5))
    );
    assert_matches!(GrayFont::from_bytes(&with(19, 2)), Err(Error::GrayDepth(2)));
    assert_matches!(GrayFont::from_bytes(&with(22, 0)), Err(Error::GrayAlign(0)));
    assert_matches!(
        GrayFont::from_bytes(&with(15, 2)),
        Err(Error::GrayDamaged(reason)) if reason.contains("code size")
    );
    assert_matches!(
        GrayFont::from_bytes(&with(0x100 + 5 * 0x41 + 1, 0x75)),
        Err(Error::GrayEntry {
            code: 0x41,
            kind: 7
        })
    );
    // The 'A' entry pointing past the end.
    assert_matches!(
        GrayFont::from_bytes(&with(0x100 + 5 * 0x41 + 4, 0x02)),
        Err(Error::GrayDamaged(reason)) if reason.contains("past its end")
    );
}

#[test]
fn reads_fonts_whatever_their_crc_length_and_count() {
    // Panels draw such fonts all the same.
    let good = small().to_bytes(0).unwrap();
    let read = |change: fn(&mut Vec<u8>)| {
        let mut bytes = good.clone();
        change(&mut bytes);
        GrayFont::from_bytes(&bytes).unwrap()
    };
    let expected = GrayFont::from_bytes(&good).unwrap();
    assert_eq!(read(|b| b[6] ^= 1), expected);
    assert_eq!(read(|b| b[6..8].fill(0)), expected);
    assert_eq!(read(|b| b[11] ^= 1), expected);
    assert_eq!(read(|b| b[13..15].fill(0)), expected);
}

#[test]
fn glyphs_print_their_shades() {
    let glyph = GrayGlyph::from_fn(2, 3, 2, |x, y| [0, 128, 255][usize::from(x + y) % 3]);
    assert_eq!(format!("{glyph:?}"), "GrayGlyph(3x2, width 2)");
    assert_eq!(
        format!("{glyph:#?}"),
        "GrayGlyph(3x2, width 2)\n| =@|\n|=@ |"
    );
    assert_eq!(glyph.get(1, 0), 128);
    assert_eq!(glyph.get(3, 0), 0, "outside the cell");
    assert!(!glyph.is_blank() && GrayGlyph::new(3, 2).is_blank());
}

#[test]
#[should_panic(expected = "outside a 3x2 cell")]
fn setting_a_pixel_outside_panics() {
    GrayGlyph::new(3, 2).set(0, 2, 1);
}

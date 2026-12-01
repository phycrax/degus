use std::assert_matches;

use degus_font::{Depth, Error, GrayChar, GrayEncoding, GrayFont, GrayGlyph, MultiSizeGrayFont};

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

/// The entry of `code` in the index of the size whose block starts at
/// `block`.
fn entry(bytes: &[u8], block: usize, code: usize) -> &[u8] {
    &bytes[block + 5 * code..][..5]
}

/// A multi-size gray font of two sizes. Size 8: 4x2 cells, a 3-wide 'A' of
/// levels 1 to 6, left to right and top to bottom, a space 4 wide, a
/// carriage return and a line feed. Size 16: 6x4 cells and a 2-wide 'B',
/// fully covered.
fn small() -> MultiSizeGrayFont {
    let mut eight = GrayFont::new(4, 2, GrayEncoding::Ascii, Depth::Four);
    let a = GrayGlyph::from_fn(3, 4, 2, |x, y| if x < 3 { (1 + x + 3 * y) * 17 } else { 0 });
    eight.insert(0x41, GrayChar::Glyph(a)).unwrap();
    eight.insert(0x20, GrayChar::Space { width: 4 }).unwrap();
    eight
        .insert(0x0D, GrayChar::CarriageReturn { width: 4 })
        .unwrap();
    eight.insert(0x0A, GrayChar::LineFeed { width: 4 }).unwrap();

    let mut sixteen = GrayFont::new(6, 4, GrayEncoding::Ascii, Depth::Four);
    let b = GrayGlyph::from_fn(2, 6, 4, |x, _| if x < 2 { 255 } else { 0 });
    sixteen.insert(0x42, GrayChar::Glyph(b)).unwrap();

    let mut font = MultiSizeGrayFont::new();
    font.insert(8, eight).unwrap();
    font.insert(16, sixteen).unwrap();
    font
}

/// `bytes` with `bytes[at]` set to `byte`, and the CRC made to match.
fn with(bytes: &[u8], at: usize, byte: u8) -> Vec<u8> {
    let mut bytes = bytes.to_vec();
    bytes[at] = byte;
    let crc = modbus(&bytes[8..]).to_le_bytes();
    bytes[6..8].copy_from_slice(&crc);
    bytes
}

#[test]
fn files_have_font0_16_s_header_size_table_and_blocks() {
    let bytes = small().to_bytes(0).unwrap();
    assert_eq!(&bytes[..6], b"DGUS_2");
    assert_eq!(
        u16::from_le_bytes([bytes[6], bytes[7]]),
        modbus(&bytes[8..])
    );
    assert_eq!(&bytes[8..12], &(bytes.len() as u32 - 8).to_be_bytes());
    assert_eq!(&bytes[12..15], &[2, 2, 0], "version, two sizes, 16 levels");
    assert!(bytes[15..0x40].iter().all(|&b| b == 0));

    // The size table: the entry of size s at s * 8, the block's address.
    assert_eq!(&bytes[0x40..0x48], &[0x5A, 4, 2, 1, 0, 0, 0x08, 0x00]);
    assert_eq!(&bytes[0x80..0x88], &[0x5A, 6, 4, 1, 0, 0, 0x0D, 0x04]);
    assert!(bytes[0x48..0x80].iter().all(|&b| b == 0));
    assert!(bytes[0x88..0x800].iter().all(|&b| b == 0));

    // Size 8's block: 256 entries, then the glyphs, at file addresses.
    assert_eq!(entry(&bytes, 0x800, 0x41), &[3, 0xF0, 0, 0x0D, 0x00]);
    assert_eq!(entry(&bytes, 0x800, 0x20), &[4, 0x30, 0, 0, 0]);
    assert_eq!(entry(&bytes, 0x800, 0x0D), &[4, 0x10, 0, 0, 0]);
    assert_eq!(entry(&bytes, 0x800, 0x0A), &[4, 0x20, 0, 0, 0]);
    assert_eq!(entry(&bytes, 0x800, 0x42), &[0; 5]);
    // 'A' as its 3 columns only, one run of pixels across the rows,
    // padded to an even length.
    assert_eq!(&bytes[0xD00..0xD04], &[0x12, 0x34, 0x56, 0x00]);

    // Size 16's block follows.
    assert_eq!(entry(&bytes, 0xD04, 0x42), &[2, 0xF0, 0, 0x12, 0x04]);
    assert_eq!(&bytes[0x1204..], &[0xFF; 4]);
}

#[test]
fn files_read_back_as_written() {
    let font = small();
    for file in [0, 23] {
        let read = MultiSizeGrayFont::from_bytes(&font.to_bytes(file).unwrap()).unwrap();
        assert_eq!(read, font, "file {file}");
    }
    assert_eq!(format!("{font:?}"), "MultiSizeGrayFont { sizes [8, 16] }");
    assert_eq!(font.size(8).unwrap().width(), 4);
    assert_eq!(font.size(12), None);
}

#[test]
fn sizes_are_4_bit_ascii_fonts() {
    let ascii = GrayFont::new(4, 8, GrayEncoding::Ascii, Depth::Four);
    let mut font = MultiSizeGrayFont::new();
    assert_matches!(
        font.insert(3, ascii.clone()),
        Err(Error::MultiSizeGraySize(3))
    );
    let unicode = GrayFont::new(4, 8, GrayEncoding::Unicode, Depth::Four);
    assert_matches!(
        font.insert(4, unicode),
        Err(Error::MultiSizeGraySizeFont { size: 4, reason }) if reason.contains("ASCII")
    );
    let eight = GrayFont::new(4, 8, GrayEncoding::Ascii, Depth::Eight);
    assert_matches!(
        font.insert(4, eight),
        Err(Error::MultiSizeGraySizeFont { size: 4, reason }) if reason.contains("4-bit")
    );
    assert_matches!(font.insert(255, ascii.clone()), Ok(None));
    assert_matches!(font.insert(255, ascii), Ok(Some(_)));
    assert!(font.remove(255).is_some());
    assert_eq!(font.sizes().count(), 0);
}

#[test]
fn gray_fonts_and_gray_fonts_0_are_told_apart_by_version() {
    let font0 = small().to_bytes(0).unwrap();
    assert_matches!(GrayFont::from_bytes(&font0), Err(Error::GrayVersion(2)));
    let gray = GrayFont::new(2, 2, GrayEncoding::Ascii, Depth::Four)
        .to_bytes(0)
        .unwrap();
    assert_matches!(
        MultiSizeGrayFont::from_bytes(&gray),
        Err(Error::MultiSizeGrayVersion(1))
    );
}

#[test]
fn rejects_damaged_files() {
    let good = small().to_bytes(0).unwrap();
    assert_matches!(
        MultiSizeGrayFont::from_bytes(b"DGUS_2"),
        Err(Error::NotGray)
    );
    assert_matches!(
        MultiSizeGrayFont::from_bytes(&with(&good, 0, b'X')),
        Err(Error::NotGray)
    );
    assert_matches!(
        MultiSizeGrayFont::from_bytes(&good[..0x7FF]),
        Err(Error::GrayDamaged(reason)) if reason.contains("header")
    );
    // 8-bit, which panels draw broken.
    assert_matches!(
        MultiSizeGrayFont::from_bytes(&with(&good, 14, 1)),
        Err(Error::MultiSizeGrayDepth(1))
    );
    assert_matches!(
        MultiSizeGrayFont::from_bytes(&with(&good, 13, 3)),
        Err(Error::GrayDamaged(reason)) if reason.contains("count of sizes")
    );
    // A size's entry not marked 5A, and one whose third byte isn't 1.
    for at in [0x40, 0x43] {
        assert_matches!(
            MultiSizeGrayFont::from_bytes(&with(&good, at, 7)),
            Err(Error::GrayDamaged(reason)) if reason.contains("table entry"),
            "{at:#X}"
        );
    }
    // Size 16's block, and its 'B', moved past the end.
    assert_matches!(
        MultiSizeGrayFont::from_bytes(&with(&good, 0x85, 0x01)),
        Err(Error::GrayDamaged(reason)) if reason.contains("index")
    );
    assert_matches!(
        MultiSizeGrayFont::from_bytes(&with(&good, 0xD04 + 5 * 0x42 + 3, 0x13)),
        Err(Error::GrayDamaged(reason)) if reason.contains("glyph")
    );
    assert_matches!(
        MultiSizeGrayFont::from_bytes(&with(&good, 0x800 + 5 * 0x41 + 1, 0x70)),
        Err(Error::GrayEntry {
            code: 0x41,
            kind: 7
        })
    );

    let mut bad_crc = good.clone();
    bad_crc[6] ^= 1;
    assert_matches!(
        MultiSizeGrayFont::from_bytes(&bad_crc),
        Err(Error::GrayDamaged(reason)) if reason.contains("CRC")
    );
    let bad_length = with(&good, 11, good[11] ^ 1);
    assert_matches!(
        MultiSizeGrayFont::from_bytes(&bad_length),
        Err(Error::GrayDamaged(reason)) if reason.contains("length")
    );
}

#[test]
fn reads_files_padded_past_their_length() {
    let font = small();
    let mut bytes = font.to_bytes(0).unwrap();
    bytes.resize(bytes.len().next_multiple_of(256 * 1024), 0xFF);
    assert_eq!(MultiSizeGrayFont::from_bytes(&bytes).unwrap(), font);
}

#[test]
fn sizes_share_blocks() {
    // Sizes 9 to 12 draw size 8's glyphs, as the one panels come with at
    // file 0 has its sizes 17 to 19 draw size 16's.
    let mut font = small();
    for size in 9..=12 {
        assert_eq!(font.share(size, 8).unwrap(), None);
    }
    assert_eq!(font.size(10), font.size(8));
    assert_eq!(font.shares(10), Some(8));
    assert_eq!(font.shares(8), None);
    assert_eq!(font.shares(16), None);
    assert_eq!(font.shares(13), None);
    assert_eq!(
        format!("{font:?}"),
        "MultiSizeGrayFont { sizes [8, 16], 4 sharing }"
    );

    // The file holds the block once, every sharing size's entry pointing
    // at it, and reads back shared.
    let bytes = font.to_bytes(0).unwrap();
    assert_eq!(bytes.len(), small().to_bytes(0).unwrap().len());
    assert_eq!(bytes[13], 6, "six sizes");
    for size in 9..=12_usize {
        let at = size * 8;
        assert_eq!(&bytes[at..at + 8], &bytes[0x40..0x48], "size {size}");
    }
    let read = MultiSizeGrayFont::from_bytes(&bytes).unwrap();
    assert_eq!(read, font);
    assert_eq!(read.shares(12), Some(8));
    assert_eq!(read.to_bytes(0).unwrap(), bytes);

    // Sizes that hold the same glyphs without sharing share in the file.
    let mut copied = small();
    copied.insert(9, small().size(8).unwrap().clone()).unwrap();
    assert_eq!(copied.to_bytes(0).unwrap().len(), bytes.len());

    // Taking a size out leaves its glyphs with the sizes sharing them.
    assert_eq!(font.remove(8), small().size(8).cloned());
    assert_eq!(font.size(9), small().size(8));
    assert_eq!(font.shares(10), Some(9));

    assert_matches!(font.share(13, 8), Err(Error::MultiSizeGrayLacks(8)));
    assert_matches!(font.share(3, 16), Err(Error::MultiSizeGraySize(3)));
}

#[test]
fn filling_gives_every_size_the_nearest_smaller_one() {
    let mut font = small();
    font.fill_sizes();
    assert_eq!(font.sizes().count(), 252);
    for size in [4, 7, 8, 9, 15] {
        assert_eq!(font.size(size), small().size(8), "size {size}");
    }
    for size in [16, 17, 100, 255] {
        assert_eq!(font.size(size), small().size(16), "size {size}");
    }
    assert_eq!(font.shares(4), None);
    assert_eq!(font.shares(8), Some(4));
    assert_eq!(font.shares(17), Some(16));
    // The header holds every entry anyway: no bigger a file.
    let bytes = font.to_bytes(0).unwrap();
    assert_eq!(bytes.len(), small().to_bytes(0).unwrap().len());
    assert_eq!(MultiSizeGrayFont::from_bytes(&bytes).unwrap(), font);

    let mut empty = MultiSizeGrayFont::new();
    empty.fill_sizes();
    assert_eq!(empty, MultiSizeGrayFont::new());
}

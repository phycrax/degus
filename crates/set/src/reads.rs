//! What a panel reads a control's characters from: which file, and how.
//! The check and the simulator both go by it.
//!
//! A control names a file number and the size of its characters. Whether
//! the panel reads that file by size, by width or as glyphs of one size
//! depends on the control and on what the file is: a gray font 0 is read
//! by size wherever it is, and only the file a control reads decides. This
//! was worked out on a panel whose kernel reports DGUS 112 and OS 16.

use degus_controls::{Encoding, TextVar};

use crate::set::{DwinSet, Font};

/// How a panel reads a font for some of a control's characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontRead {
    /// Size `size` of the gray font 0 at `file`.
    GrayFont0 { file: u16, size: u8 },
    /// Width `width` of the bitmap font 0 at file 0: glyphs of `width` ×
    /// 2 `width`.
    BitmapFont0 { width: u8 },
    /// Glyphs of `width` × `height` from code 0, from whatever `file`
    /// holds: the glyph of code *c* at *c* × the glyph's length.
    Bitmap { file: u16, width: u16, height: u16 },
}

impl DwinSet {
    /// How a panel reads the font of a number: a data variable's or a data
    /// input's, `font` at `size`.
    ///
    /// A gray font 0 at `font` by size. Otherwise, font 0 as a bitmap font
    /// 0, by width, and any other font as glyphs of `size` × 2 `size`. A
    /// set without a font 0 leaves the display's own, which panels come
    /// with as a gray font 0.
    pub fn number_font(&self, font: u8, size: u8) -> FontRead {
        let file = u16::from(font);
        if self.reads_by_size(file) {
            FontRead::GrayFont0 { file, size }
        } else if file == 0 {
            FontRead::BitmapFont0 { width: size }
        } else {
            FontRead::Bitmap {
                file,
                width: size.into(),
                height: 2 * u16::from(size),
            }
        }
    }

    /// How a panel reads the font of a text display's one-byte codes, and
    /// of the UTF-16 units of Unicode text. The two-byte characters of
    /// the two-byte encodings are read from `font` by the encoding's index.
    ///
    /// - One-byte text: from `ascii_font` by size when it is a gray font 0,
    ///   at half the font height; otherwise from `font` as glyphs of
    ///   `font_width` × `font_height`.
    /// - The ASCII of two-byte text: from `ascii_font` as numbers read their
    ///   font, at half the font width, but as glyphs of half the font width
    ///   × `font_height` when it is neither font 0 nor a gray font 0.
    /// - Unicode text: from `font` as glyphs of `font_width` ×
    ///   `font_height`, by UTF-16 unit.
    // ASSUME: two-byte text reads a gray font 0 at half the font width. A
    // panel drew it so with square fonts, where half the height is the
    // same.
    pub fn text_font(&self, text: &TextVar) -> FontRead {
        let (width, height) = (text.font_width, text.font_height);
        let ascii = u16::from(text.ascii_font);
        let sized = |file: u8, width: u8| FontRead::Bitmap {
            file: file.into(),
            width: width.into(),
            height: height.into(),
        };
        match text.encoding {
            Encoding::Ascii if self.reads_by_size(ascii) => FontRead::GrayFont0 {
                file: ascii,
                size: height / 2,
            },
            Encoding::Ascii | Encoding::Unicode => sized(text.font, width),
            _ if self.reads_by_size(ascii) || ascii == 0 => {
                self.number_font(text.ascii_font, width / 2)
            }
            _ => sized(text.ascii_font, width / 2),
        }
    }

    /// Whether a panel reads file `file` by size: when it is a gray font 0,
    /// or the display's own font 0.
    fn reads_by_size(&self, file: u16) -> bool {
        match self.fonts.get(&file) {
            Some(Font::Gray0(_)) => true,
            Some(_) => false,
            None => file == 0,
        }
    }
}

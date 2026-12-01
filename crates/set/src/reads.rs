//! What a panel reads a control's characters from: which file, and how.
//! The check and the simulator both go by it.
//!
//! A control names a file number and the size of its characters. Whether
//! the panel reads that file by size, by width or as glyphs of one size
//! depends on the control and on what the file is: a multi-size gray font
//! is read by size wherever it is, and only the file a control reads
//! decides. This was worked out on a panel whose kernel reports DGUS 112
//! and OS 16.

use degus_controls::{Encoding, TextVar};

use crate::set::{DwinSet, Font};

/// How a panel reads a font for some of a control's characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontRead {
    /// Size `size` of the multi-size gray font at `file`.
    MultiSizeGray { file: u16, size: u8 },
    /// Width `width` of the multi-size bitmap font at file 0: glyphs of
    /// `width` × 2 `width`, read so whatever file 0 holds.
    MultiSizeBitmap { width: u8 },
    /// Glyphs of `width` × `height` from code 0, from whatever `file`
    /// holds: the glyph of code *c* at *c* × the glyph's length.
    Bitmap { file: u16, width: u16, height: u16 },
}

impl DwinSet {
    /// How a panel reads the font of a number: a data variable's or a data
    /// input's, `font` at `size`.
    ///
    /// A multi-size gray font at `font` by size. Otherwise, font 0 as a
    /// multi-size bitmap font, by width, and any other font as glyphs of
    /// `size` × 2 `size`. A set without a font 0 leaves the display's own,
    /// which panels come with as a multi-size gray font.
    pub fn number_font(&self, font: u8, size: u8) -> FontRead {
        let file = u16::from(font);
        if self.reads_by_size(file) {
            FontRead::MultiSizeGray { file, size }
        } else if file == 0 {
            FontRead::MultiSizeBitmap { width: size }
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
    /// Both kinds of text read their ASCII at half the font height:
    ///
    /// - One-byte text: from `ascii_font` by size when it is a multi-size
    ///   gray font; otherwise from `font` as glyphs of `font_width` ×
    ///   `font_height`.
    /// - The ASCII of two-byte text: from `ascii_font` by size when it is a
    ///   multi-size gray font; otherwise from file 0 as a multi-size bitmap
    ///   font, by width, whatever `ascii_font` names and whatever file 0
    ///   holds.
    /// - Unicode text: from `font` as glyphs of `font_width` ×
    ///   `font_height`, by UTF-16 unit.
    pub fn text_font(&self, text: &TextVar) -> FontRead {
        let ascii = u16::from(text.ascii_font);
        let size = text.font_height / 2;
        let glyphs = FontRead::Bitmap {
            file: text.font.into(),
            width: text.font_width.into(),
            height: text.font_height.into(),
        };
        match text.encoding {
            Encoding::Unicode => glyphs,
            _ if self.reads_by_size(ascii) => FontRead::MultiSizeGray { file: ascii, size },
            Encoding::Ascii => glyphs,
            _ => FontRead::MultiSizeBitmap { width: size },
        }
    }

    /// Whether a panel reads file `file` by size: when it is a multi-size
    /// gray font, or the display's own font 0.
    fn reads_by_size(&self, file: u16) -> bool {
        match self.fonts.get(&file) {
            Some(Font::MultiSizeGray(_)) => true,
            Some(_) => false,
            None => file == 0,
        }
    }
}

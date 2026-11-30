use crate::font0::FONT0_LEN;

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Errors produced while building, writing or reading font files.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("a {width}x{height} bitmap takes {expected} bytes of rows, not {len}")]
    Rows {
        width: u16,
        height: u16,
        expected: usize,
        len: usize,
    },
    #[error("font 0 is {FONT0_LEN} bytes long, not {0}")]
    Font0Length(usize),
    #[error("font 0 has widths 4 to 64, not {0}")]
    Font0Width(u8),
    #[error("font 0 has codes 0 to 127, not {0}")]
    Font0Code(u8),
    #[error("the font's glyphs are {width}x{height}, not {got_width}x{got_height}")]
    GlyphSize {
        width: u16,
        height: u16,
        got_width: u16,
        got_height: u16,
    },
    #[error("the font has {len} glyphs, for codes 0 to {}, not {code}", len.saturating_sub(1))]
    Code { code: u32, len: usize },
    #[error("a font's glyphs can't be {width}x{height}")]
    EmptyGlyphs { width: u16, height: u16 },
    #[error("{len} bytes are not whole {width}x{height} glyphs")]
    Length { width: u16, height: u16, len: usize },
    #[error("{0:?} is past U+FFFF, the last code a text control reads")]
    PastLastCode(char),
    #[cfg(feature = "render")]
    #[error("{width}x{height} glyphs: {source}")]
    Render {
        width: u16,
        height: u16,
        #[source]
        source: degus_glyph::Error,
    },
}

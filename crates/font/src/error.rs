use crate::bitmap::MultiSizeBitmapFont;
use crate::gray::GrayEncoding;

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
    #[error(
        "a multi-size bitmap font is {expected} bytes long, not {0}",
        expected = MultiSizeBitmapFont::LEN
    )]
    MultiSizeBitmapLength(usize),
    #[error("a multi-size bitmap font has widths 4 to 64, not {0}")]
    MultiSizeBitmapWidth(u8),
    #[error("a multi-size bitmap font has codes 0 to 127, not {0}")]
    MultiSizeBitmapCode(u8),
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
    #[error("{0:?} is past U+FFFF, the last code a gray font holds")]
    PastLastCode(char),
    #[error("{0:?} is past U+00FF, the last code an ASCII gray font holds")]
    PastLastAsciiCode(char),
    #[error("not a gray font: it does not start with DGUS_2")]
    NotGray,
    #[error("gray font version {0} is not supported, only 1")]
    GrayVersion(u8),
    #[error("damaged gray font: {0}")]
    GrayDamaged(&'static str),
    #[error("gray font encoding {0} is not known")]
    GrayEncoding(u8),
    #[error("gray fonts have 4 or 8 bits per pixel, not {0}")]
    GrayDepth(u8),
    #[error("gray font alignment {0} is not known")]
    GrayAlign(u8),
    #[error("gray font entry {code:#06X} is of kind {kind:X}, which is not known")]
    GrayEntry { code: u16, kind: u8 },
    #[error("a gray font in {encoding:?} has no code {code:#06X}")]
    GrayCode { code: u16, encoding: GrayEncoding },
    #[error(
        "gray font code {code:#06X}: its glyph is {got_width}x{got_height}, not the font's {width}x{height}"
    )]
    GrayGlyphSize {
        code: u16,
        width: u8,
        height: u8,
        got_width: u8,
        got_height: u8,
    },
    #[error("the gray font is too large: over 65535 glyphs or 256 MB")]
    GrayTooLarge,
    #[error("multi-size gray font version {0} is not supported, only 2")]
    MultiSizeGrayVersion(u8),
    #[error(
        "multi-size gray font depth {0} is not supported: panels draw them in 16 levels, depth 0"
    )]
    MultiSizeGrayDepth(u8),
    #[error("a multi-size gray font has sizes 4 to 255, not {0}")]
    MultiSizeGraySize(u8),
    #[error("multi-size gray font size {size}: {reason}")]
    MultiSizeGraySizeFont { size: u8, reason: &'static str },
    #[error("the multi-size gray font has no size {0} whose glyphs to share")]
    MultiSizeGrayLacks(u8),
    #[cfg(feature = "render")]
    #[error("gray glyphs: {0}")]
    GrayRender(#[source] degus_glyph::Error),
    #[cfg(feature = "render")]
    #[error("a gray font's glyphs are at most 255x255 and not empty, not {width}x{height}")]
    GrayCell { width: u32, height: u32 },
    #[cfg(feature = "render")]
    #[error("degus draws gray fonts in Unicode or ASCII, not {0:?}")]
    GrayRenderEncoding(GrayEncoding),
    #[cfg(feature = "render")]
    #[error("{width}x{height} bitmap glyphs: {source}")]
    BitmapRender {
        width: u16,
        height: u16,
        #[source]
        source: degus_glyph::Error,
    },
}

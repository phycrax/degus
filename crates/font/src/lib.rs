//! Builds and reads the font files of DWIN T5L displays.
//!
//! There are four kinds, in two families, each in two shapes:
//!
//! | | One size | Many sizes, read by size |
//! |---|---|---|
//! | Gray: `DGUS_2` header and index, 16 levels | [`GrayFont`] | [`GrayFont0`] |
//! | Bitmap: 1 bit per pixel, no header | [`BitmapFont`] | [`BitmapFont0`] |
//!
//! A control names a file number; how a panel reads that file depends on
//! the control and on whether the file is a gray font 0:
//!
//! - [`GrayFont0`]: ASCII in sizes 4 to 255, at any file number. Data
//!   variables, data inputs, one-byte text (through its ASCII font) and the
//!   ASCII of two-byte text read it by size. This is the font for numbers
//!   and ASCII text, and [`GrayFont0::render`] draws one that panels lay out
//!   exactly. Panels come with one at file 0, whose sizes share 17 blocks of
//!   glyphs, which [`GrayFont0::fill_sizes`] does for any gray font 0.
//! - [`GrayFont`]: one size, in ASCII, GB2312, GBK, SJIS or Unicode. Only
//!   gray texts (display control 0x16, "DGUSII Text") read it, and scale
//!   it, and only 4-bit with its glyphs aligned left. This is the font for
//!   everything past ASCII.
//! - [`BitmapFont0`] and [`BitmapFont`]: what DWIN's older tools write.
//!   Panels read them where they read the gray ones, in jagged 1-bit pixels,
//!   and read them garbled wherever a control asks for another glyph size
//!   than the file has. They are here to read and write sets made with
//!   DWIN's tools; degus doesn't draw them.
//!
//! Every font has `to_bytes` to write its file and `from_bytes` to read one.
//!
//! With the `render` feature, on by default, [`GrayFont0::render`] and
//! [`GrayFont::render`] draw the gray fonts from a TrueType or OpenType font
//! through [`glyph`], the `degus-glyph` crate.
//!
//! ```no_run
//! # #[cfg(feature = "render")] {
//! use degus_font::glyph::Face;
//! use degus_font::{GrayFont, GrayFont0, GrayFont0Options, GrayOptions};
//!
//! let face = Face::new(std::fs::read("fonts/mono.ttf")?)?;
//!
//! // Numbers and ASCII text in sizes 16, 24 and 32, for file 0.
//! let font0 = GrayFont0::render(&face, [16, 24, 32], &GrayFont0Options::default())?;
//! std::fs::write("0_gray.bin", font0.to_bytes(0)?)?;
//!
//! // The characters a gray text shows, at 20 px per em.
//! let gray = GrayFont::render(&face, "Temperature 0123456789°C".chars(), &GrayOptions::new(20.0))?;
//! std::fs::write("24_gray.bin", gray.to_bytes(24)?)?; // for file number 24
//! # }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod bitmap;
mod bitmap_font;
mod bitmap_font0;
mod error;
mod gray;
mod gray_font0;
#[cfg(feature = "render")]
mod render;

pub use bitmap::Bitmap;
pub use bitmap_font::BitmapFont;
pub use bitmap_font0::{BITMAP_FONT0_CODES, BITMAP_FONT0_LEN, BITMAP_FONT0_WIDTHS, BitmapFont0};
pub use error::{Error, Result};
pub use gray::{
    Depth, GRAY_MAGIC, GRAY_VERSION, GlyphAlign, GrayChar, GrayEncoding, GrayFont, GrayGlyph,
};
pub use gray_font0::{GRAY_FONT0_SIZES, GRAY_FONT0_VERSION, GrayFont0};
#[cfg(feature = "render")]
pub use render::{GrayFont0Options, GrayOptions};

/// The `degus-glyph` crate, whose [`Face`](glyph::Face) the fonts are drawn
/// from.
#[cfg(feature = "render")]
pub use degus_glyph as glyph;

//! Builds and reads the font files of DWIN T5L displays.
//!
//! There are four kinds, in two families, each in two shapes:
//!
//! | | One size | Many sizes, read by size |
//! |---|---|---|
//! | Gray: `DGUS_2` header and index, 16 levels | [`GrayFont`] | [`MultiSizeGrayFont`] |
//! | Bitmap: 1 bit per pixel, no header | [`BitmapFont`] | [`MultiSizeBitmapFont`] |
//!
//! DWIN's tools make the multi-size kinds as "font 0", the file panels read
//! by default, but only the bitmap one has to be there.
//!
//! A control names a file number; how a panel reads that file depends on
//! the control and on whether the file is a multi-size gray font:
//!
//! - [`MultiSizeGrayFont`]: ASCII in sizes 4 to 255, at any file number.
//!   Data variables, data inputs, one-byte text (through its ASCII font)
//!   and the ASCII of two-byte text read it by size. This is the font for
//!   numbers and ASCII text, and [`MultiSizeGrayFont::render`] draws one
//!   that panels lay out exactly. Panels come with one at file 0, whose
//!   sizes share 17 blocks of glyphs, which
//!   [`MultiSizeGrayFont::fill_sizes`] does for any multi-size gray font.
//! - [`GrayFont`]: one size, in ASCII, GB2312, GBK, SJIS or Unicode. Only
//!   gray texts (display control 0x16, "DGUSII Text") read it, and scale
//!   it, and only 4-bit with its glyphs aligned left. This is the font for
//!   everything past ASCII.
//! - [`MultiSizeBitmapFont`] and [`BitmapFont`]: what DWIN's older tools
//!   write. Panels read them where they read the gray ones, in jagged 1-bit
//!   pixels, and read them garbled wherever a control asks for another
//!   glyph size than the file has. A multi-size bitmap font is read by
//!   width only at file 0. A bitmap font is for what no gray font serves:
//!   Unicode text displays, or a panel too old for gray texts.
//!
//! Every font has `to_bytes` to write its file and `from_bytes` to read one.
//!
//! With the `render` feature, on by default, each kind has a `render` that
//! draws it from a TrueType or OpenType font through [`glyph`], the
//! `degus-glyph` crate: [`MultiSizeGrayFont::render`],
//! [`GrayFont::render`], [`MultiSizeBitmapFont::render`] and
//! [`BitmapFont::render`].
//!
//! ```no_run
//! # #[cfg(feature = "render")] {
//! use degus_font::glyph::Face;
//! use degus_font::{GrayFont, GrayOptions, MultiSizeGrayFont, MultiSizeGrayOptions};
//!
//! let face = Face::new(std::fs::read("fonts/mono.ttf")?)?;
//!
//! // Numbers and ASCII text in sizes 16, 24 and 32, for file 0.
//! let options = MultiSizeGrayOptions::default();
//! let font0 = MultiSizeGrayFont::render(&face, [16, 24, 32], &options)?;
//! std::fs::write("0_gray_sizes.bin", font0.to_bytes(0)?)?;
//!
//! // The characters a gray text shows, at 20 px per em.
//! let gray = GrayFont::render(&face, "Temperature 0123456789°C".chars(), &GrayOptions::new(20.0))?;
//! std::fs::write("24_gray.bin", gray.to_bytes(24)?)?; // for file number 24
//! # }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod bitmap;
mod error;
mod gray;

pub use bitmap::*;
pub use error::{Error, Result};
pub use gray::*;

/// The `degus-glyph` crate, whose [`Face`](glyph::Face) the fonts are drawn
/// from.
#[cfg(feature = "render")]
pub use degus_glyph as glyph;

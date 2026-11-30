//! Builds and reads the font files of DWIN T5L displays.
//!
//! Bitmap fonts, 1 bit per pixel, no header:
//!
//! - [`BitmapFont`]: glyphs of one size, for codes 0 on. Displays read
//!   every font this way, at the glyph size of the control: data variables
//!   at *w* × 2*w*, text at its font width × height.
//! - [`Font0`]: the ASCII font in every size from 4 × 8 to 64 × 128, a
//!   [`BitmapFont`] of each width one after the other. Displays come with
//!   one at file 0, and read it by width: data variables and the ASCII of
//!   two-byte text using font 0 take the glyphs of their width. DWIN's
//!   tools name the file `0_DWIN_ASC.HZK`.
//!
//! Each holds its glyphs as [`Bitmap`]s.
//!
//! Gray fonts, `DGUS_2`:
//!
//! - [`GrayFont`]: glyphs with 16 or 256 levels of coverage behind a header
//!   and an index that gives each glyph's width. Only gray texts (display
//!   control 0x16, "DGUSII Text") read them, and draw them with smooth
//!   edges.
//!
//! Every font has `to_bytes` to write its file and `from_bytes` to read one.
//!
//! With the `render` feature, on by default, [`BitmapFont::render`],
//! [`Font0::render`] and [`GrayFont::render`] draw them from a TrueType or
//! OpenType font through [`glyph`], the `degus-glyph` crate.
//!
//! ```no_run
//! # #[cfg(feature = "render")] {
//! use degus_font::glyph::Face;
//! use degus_font::{BitmapFont, BitmapOptions, Font0, Font0Options, GrayFont, GrayOptions};
//!
//! let face = Face::new(std::fs::read("fonts/mono.ttf")?)?;
//! let font = Font0::render(&face, &Font0Options::default())?;
//! std::fs::write("0_DWIN_ASC.HZK", font.to_bytes())?;
//!
//! // Printable ASCII in 16 × 32 glyphs, for one-byte text of that size.
//! let text = BitmapFont::render(&face, ' '..='~', &BitmapOptions::new(16, 32))?;
//! std::fs::write("15_16x32.bin", text.to_bytes())?;
//!
//! // The characters a gray text shows, at 20 px per em.
//! let gray = GrayFont::render(&face, "Temperature 0123456789°C".chars(), &GrayOptions::new(20.0))?;
//! std::fs::write("24_gray.bin", gray.to_bytes(24)?)?; // for file number 24
//! # }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod bitmap;
mod bitmap_font;
mod error;
mod font0;
mod gray;
#[cfg(feature = "render")]
mod render;

pub use bitmap::Bitmap;
pub use bitmap_font::BitmapFont;
pub use error::{Error, Result};
pub use font0::{FONT0_CODES, FONT0_LEN, FONT0_WIDTHS, Font0};
pub use gray::{
    Depth, GRAY_MAGIC, GRAY_VERSION, GlyphAlign, GrayChar, GrayEncoding, GrayFont, GrayGlyph,
};
#[cfg(feature = "render")]
pub use render::{BitmapOptions, Font0Options, GrayOptions};

/// The `degus-glyph` crate, whose [`Face`](glyph::Face) the fonts are drawn
/// from.
#[cfg(feature = "render")]
pub use degus_glyph as glyph;

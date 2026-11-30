//! Builds and reads the bitmap font files of DWIN T5L displays: 1 bit per
//! pixel, no header.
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
//! Each holds its glyphs as [`Bitmap`]s, has `to_bytes` to write its file
//! and `from_bytes` to read one.
//!
//! With the `render` feature, on by default, [`BitmapFont::render`] and
//! [`Font0::render`] draw them from a TrueType or OpenType font through
//! [`glyph`], the `degus-glyph` crate.
//!
//! ```no_run
//! # #[cfg(feature = "render")] {
//! use degus_font::glyph::Face;
//! use degus_font::{BitmapFont, BitmapOptions, Font0, Font0Options};
//!
//! let face = Face::new(std::fs::read("fonts/mono.ttf")?)?;
//! let font = Font0::render(&face, &Font0Options::default())?;
//! std::fs::write("0_DWIN_ASC.HZK", font.to_bytes())?;
//!
//! // Printable ASCII in 16 × 32 glyphs, for one-byte text of that size.
//! let text = BitmapFont::render(&face, ' '..='~', &BitmapOptions::new(16, 32))?;
//! std::fs::write("15_16x32.bin", text.to_bytes())?;
//! # }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

mod bitmap;
mod bitmap_font;
mod error;
mod font0;
#[cfg(feature = "render")]
mod render;

pub use bitmap::Bitmap;
pub use bitmap_font::BitmapFont;
pub use error::{Error, Result};
pub use font0::{FONT0_CODES, FONT0_LEN, FONT0_WIDTHS, Font0};
#[cfg(feature = "render")]
pub use render::{BitmapOptions, Font0Options};

/// The `degus-glyph` crate, whose [`Face`](glyph::Face) the fonts are drawn
/// from.
#[cfg(feature = "render")]
pub use degus_glyph as glyph;

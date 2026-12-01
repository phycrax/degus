//! Gray fonts (`DGUS_2`): a header, an index, and glyphs with 16 levels
//! of coverage.

mod file;
mod font;
mod glyph;
mod multi_size;
#[cfg(feature = "render")]
mod render;

pub use font::{GRAY_MAGIC, GRAY_VERSION, GlyphAlign, GrayChar, GrayEncoding, GrayFont};
pub use glyph::{Depth, GrayGlyph};
pub use multi_size::{GRAY_FONT0_SIZES, GRAY_FONT0_VERSION, GrayFont0};
#[cfg(feature = "render")]
pub use render::{GrayFont0Options, GrayOptions};

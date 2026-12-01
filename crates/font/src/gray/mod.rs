//! Gray fonts (`DGUS_2`): a header, an index, and glyphs with 16 levels
//! of coverage.

mod file;
mod font;
mod glyph;
mod multi_size;
#[cfg(feature = "render")]
mod render;

pub use font::{GlyphAlign, GrayChar, GrayEncoding, GrayFont};
pub use glyph::{Depth, GrayGlyph};
pub use multi_size::MultiSizeGrayFont;
#[cfg(feature = "render")]
pub use render::{GrayOptions, MultiSizeGrayOptions, Placement};

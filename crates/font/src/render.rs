use std::ops::RangeInclusive;

use degus_glyph::{Face, Hinting};

use crate::bitmap::Bitmap;
use crate::bitmap_font::BitmapFont;
use crate::error::{Error, Result};
use crate::font0::{FONT0_WIDTHS, Font0};

/// The last code a bitmap font holds a glyph for: Unicode text reads its
/// font by UTF-16 unit.
const LAST_CODE: u32 = 0xFFFF;

/// How [`BitmapFont::render`] draws a bitmap font.
#[derive(Debug, Clone, PartialEq)]
pub struct BitmapOptions {
    /// The glyph width, in pixels: the size the controls read the font at.
    pub width: u16,
    /// The glyph height, in pixels.
    pub height: u16,
    /// The em size, in pixels. `None` fits the font to the glyphs: the
    /// widest advance of the characters drawn fills the width, or the
    /// font's line fills the height, whichever comes first.
    pub size: Option<f32>,
    /// Hints the outlines for 1-bit pixels. Without hinting, stems come out
    /// one or two pixels wide by chance at small sizes.
    pub hinting: bool,
    /// The coverage, 1 to 255, from which a pixel is set. 0 counts as 1.
    pub threshold: u8,
}

impl BitmapOptions {
    /// Glyphs of `width` × `height`, the font fitted to them, hinted, and
    /// pixels set from half coverage.
    pub fn new(width: u16, height: u16) -> Self {
        Self {
            width,
            height,
            size: None,
            hinting: true,
            threshold: 128,
        }
    }
}

/// How [`Font0::render`] draws font 0.
#[derive(Debug, Clone, PartialEq)]
pub struct Font0Options {
    /// The em size, in pixels per pixel of glyph width. `None` fits the
    /// font to the glyphs: the widest advance of the printable characters
    /// fills the width, or the font's line fills the height, whichever
    /// comes first.
    pub scale: Option<f32>,
    /// Hints the outlines for 1-bit pixels. Without hinting, stems come out
    /// one or two pixels wide by chance at small sizes.
    pub hinting: bool,
    /// The coverage, 1 to 255, from which a pixel is set. 0 counts as 1.
    pub threshold: u8,
}

impl Default for Font0Options {
    fn default() -> Self {
        Self {
            scale: None,
            hinting: true,
            threshold: 128,
        }
    }
}

/// The characters font 0 draws: printable ASCII, `!` to `~`.
const PRINTABLE: RangeInclusive<u8> = 0x21..=0x7E;

impl BitmapFont {
    /// Draws `chars` from a TrueType or OpenType font, each into the glyph
    /// of its code. The font holds codes 0 to the highest drawn; the codes
    /// between stay blank, as do characters the font lacks.
    ///
    /// The characters share a baseline that puts the font's line in the
    /// middle of the glyph's height, and each is centred in the glyph's
    /// width by its advance. Ink outside the glyph is cut off.
    ///
    /// Fails on an empty glyph size and on a character past U+FFFF, which
    /// no text control reads.
    pub fn render(
        face: &Face,
        chars: impl IntoIterator<Item = char>,
        options: &BitmapOptions,
    ) -> Result<Self> {
        let (width, height) = (options.width, options.height);
        if width == 0 || height == 0 {
            return Err(Error::EmptyGlyphs { width, height });
        }
        let mut chars: Vec<char> = chars.into_iter().collect();
        chars.sort_unstable();
        chars.dedup();
        if let Some(&ch) = chars.last()
            && u32::from(ch) > LAST_CODE
        {
            return Err(Error::PastLastCode(ch));
        }
        let len = chars.last().map_or(0, |&ch| u32::from(ch) as usize + 1);
        let mut font = BitmapFont::new(width, height, len);
        let size = options
            .size
            .unwrap_or_else(|| fit(face, &chars, width.into(), height.into()));
        draw(
            face,
            &mut font,
            &chars,
            size,
            options.hinting,
            options.threshold,
        )?;
        Ok(font)
    }
}

impl Font0 {
    /// Draws font 0 from a TrueType or OpenType font.
    ///
    /// Each printable character, `!` to `~`, is drawn at every width, as
    /// [`BitmapFont::render`] draws it, at one scale for every width. The
    /// space, the control codes and the characters the font lacks stay
    /// blank.
    ///
    /// The display gives every character of font 0 the same width, so a
    /// monospaced font suits it best: with a proportional one, narrow
    /// characters stand alone in wide cells.
    pub fn render(face: &Face, options: &Font0Options) -> Result<Self> {
        let printable: Vec<char> = PRINTABLE.map(char::from).collect();
        // Glyphs 1 wide and 2 high: the em per pixel of width.
        let scale = options
            .scale
            .unwrap_or_else(|| fit(face, &printable, 1.0, 2.0));
        let mut font = Font0::new();
        for width in FONT0_WIDTHS {
            let size = font.size_mut(width).expect("font 0 has its widths");
            let em = scale * f32::from(width);
            draw(
                face,
                size,
                &printable,
                em,
                options.hinting,
                options.threshold,
            )?;
        }
        Ok(font)
    }
}

/// Draws `chars` into `font`'s glyphs at `size` pixels per em. Each code
/// must be one of the font's.
fn draw(
    face: &Face,
    font: &mut BitmapFont,
    chars: &[char],
    size: f32,
    hinting: bool,
    threshold: u8,
) -> Result<()> {
    let (width, height) = (font.width(), font.height());
    let error = |source| Error::Render {
        width,
        height,
        source,
    };
    let hinting = if hinting {
        Hinting::Mono
    } else {
        Hinting::None
    };
    let threshold = threshold.max(1);
    let scaler = face.scaler(size, hinting).map_err(error)?;
    let (w, h) = (i32::from(width), i32::from(height));
    let line = face.metrics(size);
    let baseline = (h - line.height().round() as i32) / 2 + line.ascent.round() as i32;
    for &ch in chars {
        let Some(glyph) = scaler.render(ch).map_err(error)? else {
            continue;
        };
        // The glyph's coverage box, in the cell.
        let x0 = ((w as f32 - glyph.advance) / 2.0).round() as i32 + glyph.left;
        let y0 = baseline - glyph.top;
        let bitmap = Bitmap::from_fn(width, height, |x, y| {
            glyph.at(i32::from(x) - x0, i32::from(y) - y0) >= threshold
        });
        font.set(ch.into(), bitmap)
            .expect("the font has the char's code, at its glyph size");
    }
    Ok(())
}

/// The em size, in pixels, that fits `face` to glyphs of `width` ×
/// `height` for `chars`; see [`BitmapOptions::size`].
fn fit(face: &Face, chars: &[char], width: f32, height: f32) -> f32 {
    let advance = chars
        .iter()
        .filter_map(|&ch| face.advance(ch, 1.0))
        .fold(0.0, f32::max);
    let line = face.metrics(1.0).height();
    let by_width = if advance > 0.0 {
        width / advance
    } else {
        f32::INFINITY
    };
    let by_height = if line > 0.0 {
        height / line
    } else {
        f32::INFINITY
    };
    let size = by_width.min(by_height);
    if size.is_finite() { size } else { width }
}

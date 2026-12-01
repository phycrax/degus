use std::ops::RangeInclusive;

use degus_glyph::{Face, Hinting};

use super::font::BitmapFont;
use super::glyph::BitmapGlyph;
use super::multi_size::MultiSizeBitmapFont;
use crate::error::{Error, Result};

/// The last code a bitmap font draws: Unicode text reads its font by
/// UTF-16 unit.
const LAST_CODE: u32 = 0xFFFF;

/// What a multi-size bitmap font draws: printable ASCII, `!` to `~`.
const PRINTABLE: RangeInclusive<u8> = 0x21..=0x7E;

/// How [`BitmapFont::render`] draws a bitmap font.
#[derive(Debug, Clone, PartialEq)]
pub struct BitmapOptions {
    /// The glyph width, in pixels: the `font_width` of the text that reads
    /// the font, or the size of the numbers.
    pub width: u16,
    /// The glyph height, in pixels: the text's `font_height`, or twice the
    /// numbers' size.
    pub height: u16,
    /// The em size, in pixels. `None` fits the face to the glyphs: the
    /// widest advance of the characters drawn fills the width, or the
    /// face's line fills the height, whichever comes first.
    pub size: Option<f32>,
    /// Hints the outlines for 1-bit pixels. Without hinting, stems come out
    /// one or two pixels wide by chance at small sizes.
    pub hinting: bool,
    /// The coverage, 1 to 255, from which a pixel is set. 0 counts as 1.
    pub threshold: u8,
}

impl BitmapOptions {
    /// Glyphs of `width` × `height`, the face fitted to them, hinted, and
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

/// How [`MultiSizeBitmapFont::render`] draws a multi-size bitmap font.
#[derive(Debug, Clone, PartialEq)]
pub struct MultiSizeBitmapOptions {
    /// Hints the outlines for 1-bit pixels. Without hinting, stems come out
    /// one or two pixels wide by chance at small sizes.
    pub hinting: bool,
    /// The coverage, 1 to 255, from which a pixel is set. 0 counts as 1.
    pub threshold: u8,
}

impl Default for MultiSizeBitmapOptions {
    /// Hinted, and pixels set from half coverage.
    fn default() -> Self {
        Self {
            hinting: true,
            threshold: 128,
        }
    }
}

impl BitmapFont {
    /// Draws `chars` from a TrueType or OpenType font, each into the glyph
    /// of its Unicode code, as one-byte text (for ASCII) and Unicode text
    /// read it. The font holds codes 0 to the highest drawn; the codes
    /// between stay blank, as do the characters the face lacks and control
    /// characters.
    ///
    /// The characters share a baseline that puts the face's line in the
    /// middle of the glyph's height, and each is centred in the glyph's
    /// width by its advance: panels draw each glyph at the left of its cell.
    /// Ink outside the glyph is cut off.
    ///
    /// Two-byte text reads its font by the encoding's own index, which
    /// this doesn't draw.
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
        let mut chars: Vec<char> = chars.into_iter().filter(|c| !c.is_control()).collect();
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
            .unwrap_or_else(|| face.fit(&chars, width.into(), height.into()));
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

impl MultiSizeBitmapFont {
    /// Draws a multi-size bitmap font from a TrueType or OpenType font:
    /// printable ASCII, `!` to `~`, at every width from 4 to 64, each width
    /// *w* as [`BitmapFont::render`] draws glyphs of *w* × 2*w*, the face
    /// fitted to them. The space, the control codes and the characters the
    /// face lacks stay blank.
    ///
    /// Panels give every character the same width, so a monospaced face
    /// suits it best: in a proportional one, narrow characters stand alone
    /// in wide cells.
    pub fn render(face: &Face, options: &MultiSizeBitmapOptions) -> Result<Self> {
        let printable: Vec<char> = PRINTABLE.map(char::from).collect();
        let mut font = MultiSizeBitmapFont::new();
        for width in Self::WIDTHS {
            let size = font
                .size_mut(width)
                .expect("the font has every one of its widths");
            let em = face.fit(&printable, width.into(), (2 * u16::from(width)).into());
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
    let error = |source| Error::BitmapRender {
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
    let baseline = face.metrics(size).baseline(height.into());
    for &ch in chars {
        let Some(glyph) = scaler.render(ch).map_err(error)? else {
            continue;
        };
        // The glyph's coverage box, in the cell.
        let x0 = glyph.centred_left(width.into());
        let y0 = baseline - glyph.top;
        let bitmap = BitmapGlyph::from_fn(width, height, |x, y| {
            glyph.at(i32::from(x) - x0, i32::from(y) - y0) >= threshold
        });
        font.set(ch.into(), bitmap)
            .expect("the font has the character's code, at its glyph size");
    }
    Ok(())
}

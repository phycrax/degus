use std::ops::RangeInclusive;

use degus_glyph::{Face, Glyph, Hinting};

use crate::bitmap::Bitmap;
use crate::bitmap_font::BitmapFont;
use crate::error::{Error, Result};
use crate::font0::{FONT0_WIDTHS, Font0};
use crate::gray::{Depth, GrayChar, GrayEncoding, GrayFont, GrayGlyph};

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

/// How [`GrayFont::render`] draws a gray font.
#[derive(Debug, Clone, PartialEq)]
pub struct GrayOptions {
    /// The em size, in pixels.
    pub size: f32,
    /// The glyph height, in pixels. `None` takes the font's line at `size`,
    /// rounded up.
    pub height: Option<u8>,
    /// The glyph width, in pixels. `None` takes the widest ink of the
    /// characters drawn, rounded up to an even width for 4-bit glyphs, as
    /// DWIN's UnicodeGrayFont rounds it.
    pub width: Option<u8>,
    pub depth: Depth,
    /// Hints the outlines lightly, for gray pixels.
    pub hinting: bool,
}

impl GrayOptions {
    /// Glyphs of `size` pixels per em, 4-bit and hinted, in a glyph size
    /// fitted to them.
    pub fn new(size: f32) -> Self {
        Self {
            size,
            height: None,
            width: None,
            depth: Depth::Four,
            hinting: true,
        }
    }
}

/// A character drawn for a gray font, before the glyph size is known.
struct Drawn {
    code: u16,
    glyph: Glyph,
    /// The first and last columns of the glyph's coverage that keep ink at
    /// the font's depth, in rows that land in the glyph.
    ink: Option<(i32, i32)>,
}

impl GrayFont {
    /// Draws `chars` from a TrueType or OpenType font into a Unicode gray
    /// font, placed as DWIN's UnicodeGrayFont places them: each moved left
    /// until its ink starts in the glyph's first column, and as wide as its
    /// ink. A character without ink, such as U+3000, keeps its advance as
    /// its width. Characters the font lacks are left out.
    ///
    /// The characters share a baseline that puts the font's line in the
    /// middle of the glyph's height; ink outside the glyph is cut off. The
    /// space, carriage return and line feed get entries of their own, as
    /// in DWIN's tools: the space as wide as the font's space, the others as
    /// wide as the glyphs. Other control characters are left out.
    ///
    /// Fails on a character past U+FFFF, which a gray font's 16-bit codes
    /// cannot hold, and on a glyph size over 255 × 255.
    pub fn render(
        face: &Face,
        chars: impl IntoIterator<Item = char>,
        options: &GrayOptions,
    ) -> Result<Self> {
        let hinting = if options.hinting {
            Hinting::Smooth
        } else {
            Hinting::None
        };
        let scaler = face
            .scaler(options.size, hinting)
            .map_err(Error::GrayRender)?;
        let line = face.metrics(options.size);
        // Metrics come in fixed point: ignore excess below 1/64 px when
        // rounding the line up.
        let line_px = (line.height() - 1.0 / 64.0).ceil().max(0.0) as u32;
        let height = options.height.map_or(line_px, u32::from);
        let baseline =
            (height as i32 - line.height().round() as i32) / 2 + line.ascent.round() as i32;
        let depth = options.depth;

        let mut chars: Vec<char> = chars
            .into_iter()
            .filter(|&c| c != ' ' && !c.is_control())
            .collect();
        chars.sort_unstable();
        chars.dedup();
        if let Some(&ch) = chars.last()
            && u32::from(ch) > LAST_CODE
        {
            return Err(Error::PastLastCode(ch));
        }
        let mut drawn = Vec::with_capacity(chars.len());
        for ch in chars {
            let Some(glyph) = scaler.render(ch).map_err(Error::GrayRender)? else {
                continue;
            };
            let ink = ink(&glyph, baseline, height, depth);
            let code = u16::try_from(u32::from(ch)).expect("checked against LAST_CODE");
            drawn.push(Drawn { code, glyph, ink });
        }

        let width = match options.width {
            Some(width) => u32::from(width),
            None => {
                let widest = drawn
                    .iter()
                    .filter_map(|d| d.ink.map(|(first, last)| (last - first + 1) as u32))
                    .max()
                    .unwrap_or(1);
                match depth {
                    Depth::Four => widest.next_multiple_of(2),
                    Depth::Eight => widest,
                }
            }
        };
        let (Ok(w @ 1..), Ok(h @ 1..)) = (u8::try_from(width), u8::try_from(height)) else {
            return Err(Error::GrayCell { width, height });
        };

        let mut font = GrayFont::new(w, h, GrayEncoding::Unicode, depth);
        for Drawn { code, glyph, ink } in drawn {
            let gray = match ink {
                Some((first, last)) => {
                    let ink_width = ((last - first + 1) as u32).min(width) as u8;
                    let top = baseline - glyph.top;
                    GrayGlyph::from_fn(ink_width, w, h, |x, y| {
                        let coverage = glyph.at(i32::from(x) + first, i32::from(y) - top);
                        quantize(coverage, depth)
                    })
                }
                None => {
                    let mut blank = GrayGlyph::new(w, h);
                    blank.width = glyph.advance.round().clamp(0.0, 255.0) as u8;
                    blank
                }
            };
            font.insert(code, GrayChar::Glyph(gray))
                .expect("the glyph has the font's size, and a Unicode code");
        }
        let space = face
            .advance(' ', options.size)
            .map_or(w / 4, |advance| advance.round().clamp(0.0, 255.0) as u8);
        let specials = [
            (u16::from(b'\n'), GrayChar::LineFeed { width: w }),
            (u16::from(b'\r'), GrayChar::CarriageReturn { width: w }),
            (u16::from(b' '), GrayChar::Space { width: space }),
        ];
        for (code, char) in specials {
            font.insert(code, char).expect("a Unicode code");
        }
        Ok(font)
    }
}

/// The coverage a pixel keeps at `depth`: 4-bit glyphs keep the high
/// nibble, as DWIN's tools do.
fn quantize(coverage: u8, depth: Depth) -> u8 {
    match depth {
        Depth::Four => (coverage >> 4) * 17,
        Depth::Eight => coverage,
    }
}

/// The first and last columns of `glyph`'s coverage box that keep ink at
/// `depth`, among the rows that fall in a glyph `height` high whose
/// baseline is under row `baseline - 1`.
fn ink(glyph: &Glyph, baseline: i32, height: u32, depth: Depth) -> Option<(i32, i32)> {
    let top = baseline - glyph.top;
    let rows: Vec<i32> = (0..glyph.height as i32)
        .filter(|&y| (0..height as i32).contains(&(top + y)))
        .collect();
    let lit = |x: i32| rows.iter().any(|&y| quantize(glyph.at(x, y), depth) > 0);
    let columns = 0..glyph.width as i32;
    let first = columns.clone().find(|&x| lit(x))?;
    let last = columns.rev().find(|&x| lit(x))?;
    Some((first, last))
}

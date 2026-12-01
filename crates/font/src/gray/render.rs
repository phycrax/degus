use std::ops::RangeInclusive;

use degus_glyph::{Face, Glyph, Hinting};

use super::font::{GrayChar, GrayEncoding, GrayFont};
use super::glyph::{Depth, GrayGlyph};
use super::multi_size::MultiSizeGrayFont;
use crate::error::{Error, Result};

/// The last code a gray font holds: its codes are 16-bit.
const LAST_CODE: u32 = 0xFFFF;
/// The last code an ASCII gray font holds: its codes are bytes.
const LAST_ASCII_CODE: u32 = 0xFF;

/// What a multi-size gray font draws: printable ASCII, `!` to `~`.
const PRINTABLE: RangeInclusive<u8> = 0x21..=0x7E;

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
    /// [`GrayEncoding::Unicode`], or [`GrayEncoding::Ascii`] for one byte a
    /// character, each character's code its byte. degus draws no other.
    pub encoding: GrayEncoding,
    pub placement: Placement,
}

/// Where a gray font's glyphs sit in their width, which panels advance
/// text by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Placement {
    /// As DWIN's UnicodeGrayFont places them: each moved left until its ink
    /// starts in its first column, and as wide as its ink. Text then spaces
    /// characters by its `char_spacing` alone.
    #[default]
    Ink,
    /// Where the face places them in their advance, each as wide as its
    /// advance, rounded: text spaces characters as the face does, less its
    /// kerning, with a `char_spacing` of 0. Ink before the pen position
    /// moves right into the glyph, and ink past the advance widens it.
    Advance,
}

impl GrayOptions {
    /// Glyphs of `size` pixels per em, 4-bit and hinted, in a glyph size
    /// fitted to them, in Unicode.
    pub fn new(size: f32) -> Self {
        Self {
            size,
            height: None,
            width: None,
            depth: Depth::Four,
            hinting: true,
            encoding: GrayEncoding::Unicode,
            placement: Placement::Ink,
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
    /// Draws `chars` from a TrueType or OpenType font into a gray font in
    /// [`GrayOptions::encoding`], placed by [`GrayOptions::placement`]: as
    /// DWIN's UnicodeGrayFont places them by default, each moved left until
    /// its ink starts in the glyph's first column, and as wide as its ink.
    /// A character without ink, such as U+3000, keeps its advance as its
    /// width. Characters the font lacks are left out.
    ///
    /// The characters share a baseline that puts the font's line in the
    /// middle of the glyph's height; ink outside the glyph is cut off. The
    /// space, carriage return and line feed get entries of their own, as
    /// in DWIN's tools: the space as wide as the font's space, the others as
    /// wide as the glyphs. Other control characters are left out.
    ///
    /// Fails on a character past U+FFFF, which a gray font's 16-bit codes
    /// cannot hold, or past U+00FF in ASCII, on an encoding other than
    /// Unicode and ASCII, and on a glyph size over 255 × 255.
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
        let baseline = line.baseline(height as i32);
        let depth = options.depth;
        let encoding = options.encoding;
        let last_code = match encoding {
            GrayEncoding::Unicode => LAST_CODE,
            GrayEncoding::Ascii => LAST_ASCII_CODE,
            other => return Err(Error::GrayRenderEncoding(other)),
        };

        let mut chars: Vec<char> = chars
            .into_iter()
            .filter(|&c| c != ' ' && !c.is_control())
            .collect();
        chars.sort_unstable();
        chars.dedup();
        if let Some(&ch) = chars.last()
            && u32::from(ch) > last_code
        {
            return Err(match encoding {
                GrayEncoding::Ascii => Error::PastLastAsciiCode(ch),
                _ => Error::PastLastCode(ch),
            });
        }
        let mut drawn = Vec::with_capacity(chars.len());
        for ch in chars {
            let Some(glyph) = scaler.render(ch).map_err(Error::GrayRender)? else {
                continue;
            };
            let ink = ink(&glyph, baseline, height, depth);
            let code = u16::try_from(u32::from(ch)).expect("checked against the last code");
            drawn.push(Drawn { code, glyph, ink });
        }

        let width = match options.width {
            Some(width) => u32::from(width),
            None => {
                let widest = drawn
                    .iter()
                    .filter_map(|d| d.ink.map(|ink| place(&d.glyph, ink, options.placement).1))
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

        let mut font = GrayFont::new(w, h, encoding, depth);
        for Drawn { code, glyph, ink } in drawn {
            let gray = match ink {
                Some(ink) => {
                    let (left, glyph_width) = place(&glyph, ink, options.placement);
                    let top = baseline - glyph.top;
                    GrayGlyph::from_fn(glyph_width.min(width) as u8, w, h, |x, y| {
                        let coverage = glyph.at(i32::from(x) - left, i32::from(y) - top);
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
                .expect("the glyph has the font's size, and a code of its encoding");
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
            font.insert(code, char).expect("a code of every encoding");
        }
        Ok(font)
    }
}

/// How [`MultiSizeGrayFont::render`] draws a multi-size gray font.
#[derive(Debug, Clone, PartialEq)]
pub struct MultiSizeGrayOptions {
    /// Hints the outlines lightly, for gray pixels.
    pub hinting: bool,
    /// The characters whose widest advance the face is drawn to fit a cell
    /// with. Every printable ASCII character by default, so that none
    /// spills out of its cell. A proportional face fitted to its digits
    /// draws numbers larger, and cuts its wider characters, such as `W` and
    /// `m`, off at the cell's edges.
    pub fit: Vec<char>,
    /// Makes each character outside [`fit`](Self::fit) only as wide as its
    /// advance, for numbers with proportional spacing, which advance each
    /// glyph by its width: a point or a sign then takes its own width, while
    /// the fitted characters, such as the digits, keep the whole cell and
    /// stay tabular. Otherwise every glyph is the whole cell wide.
    pub proportional: bool,
}

impl Default for MultiSizeGrayOptions {
    /// Hinted, fitted to every printable ASCII character.
    fn default() -> Self {
        Self {
            hinting: true,
            fit: PRINTABLE.map(char::from).collect(),
            proportional: false,
        }
    }
}

impl MultiSizeGrayFont {
    /// Draws a multi-size gray font in each of `sizes` from a TrueType or
    /// OpenType font, laid out so that panels place every character
    /// exactly:
    ///
    /// - Size *s* has cells of *s* × 2*s*, at most 255 high. Panels count *s*
    ///   per character when they align numbers and text, and one-byte text
    ///   asks for size *s* with a font height of 2*s*.
    /// - Every glyph is the whole cell wide, its ink centred by its advance:
    ///   panels draw each glyph at the left of its cell. Proportional
    ///   spacing then draws as cells do. With
    ///   [`MultiSizeGrayOptions::proportional`], a character the face isn't
    ///   fitted with is only as wide as its advance, at most the cell, and
    ///   proportional spacing draws it so. Right-aligned numbers still end
    ///   at their field's end, but centred ones drift by what it saves.
    /// - The face is drawn as large as the widest advance of the characters
    ///   it is fitted with, [`MultiSizeGrayOptions::fit`], fits *s*, or its
    ///   line the cell's height, whichever comes first, the line in the
    ///   middle of the cell. Ink outside the cell is cut off.
    /// - The space, carriage return and line feed are a cell wide. Control
    ///   characters and the characters the face lacks are left out.
    ///
    /// Every character takes a whole cell, so a monospaced face suits it
    /// best: in a proportional one, narrow characters stand alone in wide
    /// cells. Numbers suit a proportional face fitted to its digits, which
    /// then take cells as tabular figures do.
    ///
    /// Fails on a size outside 4 to 255.
    pub fn render(
        face: &Face,
        sizes: impl IntoIterator<Item = u8>,
        options: &MultiSizeGrayOptions,
    ) -> Result<Self> {
        let hinting = if options.hinting {
            Hinting::Smooth
        } else {
            Hinting::None
        };
        let mut font = MultiSizeGrayFont::new();
        for size in sizes {
            if !Self::SIZES.contains(&size) {
                return Err(Error::MultiSizeGraySize(size));
            }
            let w = size;
            let h = u8::try_from(2 * u16::from(size)).unwrap_or(u8::MAX);
            let px = face.fit(&options.fit, w.into(), h.into());
            let scaler = face.scaler(px, hinting).map_err(Error::GrayRender)?;
            let baseline = face.metrics(px).baseline(h.into());

            let mut sized = GrayFont::new(w, h, GrayEncoding::Ascii, Depth::Four);
            for code in PRINTABLE {
                let ch = char::from(code);
                let Some(glyph) = scaler.render(ch).map_err(Error::GrayRender)? else {
                    continue;
                };
                let width = if options.proportional && !options.fit.contains(&ch) {
                    glyph.advance.round().clamp(1.0, f32::from(w)) as u8
                } else {
                    w
                };
                // The glyph's coverage box, in the cell.
                let x0 = glyph.centred_left(width.into());
                let y0 = baseline - glyph.top;
                let gray = GrayGlyph::from_fn(width, w, h, |x, y| {
                    let coverage = glyph.at(i32::from(x) - x0, i32::from(y) - y0);
                    quantize(coverage, Depth::Four)
                });
                sized
                    .insert(code.into(), GrayChar::Glyph(gray))
                    .expect("an ASCII code, and a glyph of the cell");
            }
            let specials = [
                (b' ', GrayChar::Space { width: w }),
                (b'\r', GrayChar::CarriageReturn { width: w }),
                (b'\n', GrayChar::LineFeed { width: w }),
            ];
            for (code, char) in specials {
                sized.insert(code.into(), char).expect("an ASCII code");
            }
            font.insert(size, sized)
                .expect("a size of a multi-size gray font, ASCII and 4-bit");
        }
        Ok(font)
    }
}

/// Where `glyph`, whose ink spans columns `first` to `last` of its
/// coverage box, sits in a gray glyph placed by `placement`: the column the
/// coverage box starts at, and the gray glyph's width.
fn place(glyph: &Glyph, (first, last): (i32, i32), placement: Placement) -> (i32, u32) {
    match placement {
        Placement::Ink => (-first, (last - first + 1) as u32),
        Placement::Advance => {
            let left = glyph.left.max(-first);
            let advance = glyph.advance.round().max(0.0) as u32;
            (left, advance.max((left + last + 1) as u32))
        }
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

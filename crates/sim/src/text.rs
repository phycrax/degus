//! Text displays and gray texts: the text in VPs, laid out in the text box
//! as DWIN's guide describes (§7.13, §7.18).

use degus_set::DwinSet;
use degus_set::controls::{Align, Encoding, GrayTextVar, TextAlign, TextVar, VerticalAlign};
use degus_set::font::{GrayChar, GrayEncoding};
use degus_set::icl::image::{Rgb, RgbImage};

use crate::draw::{Rect, fill, rgb565};
use crate::font::{Mark, scaled};
use crate::vp::VpSpace;

/// A character code as the text stores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Code {
    /// A one-byte code: ASCII, or a single-byte code of an encoding.
    One(u8),
    /// A two-byte code of GB2312, GBK, BIG5 or SJIS, or a UTF-16 unit.
    Two(u16),
}

impl Code {
    fn value(self) -> u16 {
        match self {
            Code::One(b) => b.into(),
            Code::Two(c) => c,
        }
    }
}

/// The text's bytes: at most `length`, ending before the end mark.
///
/// The guide's examples end text with `FF FF` after an odd number of bytes
/// as well as after an even one, so the marks are found byte by byte. In
/// UTF-16 they are whole units.
pub(crate) fn text_bytes(vp: &VpSpace, text: &TextVar) -> Vec<u8> {
    read_text(vp, text.vp, text.length, text.encoding == Encoding::Unicode)
}

/// The bytes of a text stored from `at`: at most `length`, ending before
/// the end mark, which in UTF-16 (`units`) is a whole unit.
// ASSUME: `00 00` ends text anywhere `FF FF` does.
fn read_text(vp: &VpSpace, at: u16, length: u16, units: bool) -> Vec<u8> {
    let mut bytes = vp.bytes(at, length.into());
    let is_mark = |pair: &[u8; 2]| matches!(pair, [0x00, 0x00] | [0xFF, 0xFF]);
    let end = if units {
        let (units, _) = bytes.as_chunks::<2>();
        units.iter().position(is_mark).map(|i| 2 * i)
    } else {
        bytes.array_windows().position(is_mark)
    };
    if let Some(end) = end {
        bytes.truncate(end);
    }
    bytes
}

/// The codes of `bytes` in `encoding`. A two-byte code cut short by the
/// end is dropped.
fn codes(bytes: &[u8], encoding: Encoding) -> Vec<Code> {
    let mut codes = Vec::with_capacity(bytes.len());
    match encoding {
        Encoding::Ascii => codes.extend(bytes.iter().map(|&b| Code::One(b))),
        Encoding::Unicode => {
            let (units, _) = bytes.as_chunks::<2>();
            codes.extend(
                units
                    .iter()
                    .map(|&unit| Code::Two(u16::from_be_bytes(unit))),
            );
        }
        Encoding::Gb2312 | Encoding::Gbk | Encoding::Big5 | Encoding::ShiftJis => {
            let mut rest = bytes;
            while let Some((&lead, tail)) = rest.split_first() {
                // SJIS's half-width katakana take one byte.
                let single = lead < 0x80
                    || (encoding == Encoding::ShiftJis && (0xA1..=0xDF).contains(&lead));
                if single {
                    codes.push(Code::One(lead));
                    rest = tail;
                } else if let Some((&trail, tail)) = tail.split_first() {
                    codes.push(Code::Two(u16::from_be_bytes([lead, trail])));
                    rest = tail;
                } else {
                    break;
                }
            }
        }
    }
    codes
}

/// What `code` draws as. In the one-byte encoding and Unicode, every code
/// takes `font` read as glyphs of `font_width` × `font_height`, font 0
/// included, which a panel confirmed for the one-byte encoding. In the
/// two-byte encodings, one-byte codes take `ascii_font` as data variables
/// take their font, at half the width (§7.13.1), which a panel confirmed
/// with font 0; two-byte codes are not simulated.
// ASSUME: Unicode text reads its font as one-byte text does, glyph by
// UTF-16 unit from 0.
fn mark<'a>(code: Code, text: &TextVar, set: &'a DwinSet) -> Mark<'a> {
    let (w, h) = (text.font_width, u16::from(text.font_height));
    match (text.encoding, code) {
        (Encoding::Ascii | Encoding::Unicode, _) => {
            Mark::sized(set, text.font, code.value().into(), w.into(), h)
        }
        (_, Code::One(b)) => Mark::number(set, text.ascii_font, b.into(), w / 2, h),
        (_, Code::Two(_)) => Mark::Box { w: w.into(), h },
    }
}

/// A character placed on a line.
struct Placed<'a> {
    /// What it draws, if anything: a gray font's space draws nothing.
    mark: Option<Mark<'a>>,
    /// The first column drawn.
    from: u16,
    /// Pixels the character itself takes.
    width: i32,
    /// Pixels to the next character.
    advance: i32,
}

/// What a code of the text is to the layout.
enum Item<'a> {
    Char(Placed<'a>),
    /// A line feed.
    Break,
}

/// The lines `items` make in a box `w` wide: broken at line feeds, and
/// before a character that would cross the box's right edge.
fn break_lines<'a>(items: impl IntoIterator<Item = Item<'a>>, w: i32) -> Vec<Vec<Placed<'a>>> {
    let mut lines: Vec<Vec<Placed>> = vec![Vec::new()];
    let mut x = 0;
    for item in items {
        let placed = match item {
            Item::Break => {
                lines.push(Vec::new());
                x = 0;
                continue;
            }
            Item::Char(placed) => placed,
        };
        let mut line = lines.last_mut().expect("there is always a line");
        if !line.is_empty() && x + placed.width > w {
            line = lines.push_mut(Vec::new());
            x = 0;
        }
        x += placed.advance;
        line.push(placed);
    }
    lines
}

/// The pixels a line takes: its characters' advances, but the last one's
/// width.
fn line_width(line: &[Placed]) -> i32 {
    match line.split_last() {
        Some((last, rest)) => rest.iter().map(|p| p.advance).sum::<i32>() + last.width,
        None => 0,
    }
}

/// Draws `lines` in `area` from row `y` on, each `line_h` high and
/// `line_spacing` apart, moved right by `align` of the free width. A line
/// that doesn't fit the box is not drawn, nor any after it.
#[allow(clippy::too_many_arguments)]
fn draw_lines(
    fb: &mut RgbImage,
    lines: &[Vec<Placed>],
    area: Rect,
    mut y: i32,
    line_h: i32,
    line_spacing: i32,
    color: Rgb<u8>,
    align: impl Fn(i32) -> i32,
) {
    for line in lines {
        if y + line_h > area.bottom() {
            break;
        }
        let mut x = area.x + align((area.w - line_width(line)).max(0));
        for placed in line {
            if let Some(mark) = placed.mark {
                mark.draw(fb, x, y, placed.from, area, color);
            }
            x += placed.advance;
        }
        y += line_h + line_spacing;
    }
}

/// Draws a text display from the VPs.
pub(crate) fn draw_text(fb: &mut RgbImage, vp: &VpSpace, text: &TextVar, set: &DwinSet) {
    let area = Rect::from_area(text.area);
    let line_h = i32::from(text.font_height);
    let items = codes(&text_bytes(vp, text), text.encoding)
        .into_iter()
        .filter_map(|code| match code.value() {
            0x0D => None,
            0x0A => Some(Item::Break),
            _ => {
                let mark = mark(code, text, set);
                let cell = i32::from(mark.width());
                // ASSUME: with fixed widths the spacing is not added, as
                // DWIN's editor previews it; with adjusted spacing a
                // character takes its inked columns, or its whole cell when
                // it draws nothing.
                let (from, width, spacing) = match (text.fixed_width, mark.ink()) {
                    (true, _) => (0, cell, 0),
                    (false, Some((start, end))) => (start, i32::from(end - start), 1),
                    (false, None) => (0, cell, 1),
                };
                Some(Item::Char(Placed {
                    mark: Some(mark),
                    from,
                    width,
                    advance: width + spacing * i32::from(text.char_spacing),
                }))
            }
        });
    let lines = break_lines(items, area.w);

    // Alignment applies to a single line only (§7.13.1).
    let single = lines.len() == 1;
    let mut y = area.y;
    if single && text.vertical_align == VerticalAlign::Center {
        y += (area.h - line_h).max(0) / 2;
    }
    // ASSUME: right to left draws like right alignment.
    let align = |free| match text.align {
        _ if !single => 0,
        TextAlign::Left => 0,
        TextAlign::Right | TextAlign::RightToLeft => free,
        TextAlign::Center => free / 2,
    };
    let color = rgb565(text.color);
    draw_lines(
        fb,
        &lines,
        area,
        y,
        line_h,
        text.line_spacing.into(),
        color,
        align,
    );
}

/// The text encoding a gray font's codes are in.
fn text_encoding(encoding: GrayEncoding) -> Encoding {
    match encoding {
        GrayEncoding::Ascii => Encoding::Ascii,
        GrayEncoding::Gb2312 => Encoding::Gb2312,
        GrayEncoding::Gbk => Encoding::Gbk,
        GrayEncoding::ShiftJis => Encoding::ShiftJis,
        GrayEncoding::Unicode => Encoding::Unicode,
    }
}

/// Draws a gray text from the VPs, with one of the set's gray fonts.
///
/// The text is in the font's encoding, as DWIN's editor writes a gray
/// text's first text: UTF-16 for a Unicode font. Each code takes the font's
/// entry for it: a glyph or a space, its width scaled, or a line break. A
/// glyph mixes the text colour into the page by its coverage.
// ASSUME: a code the font has no entry for draws nothing and takes no
// room; a carriage return entry draws nothing.
// ASSUME: the font's glyph alignment byte changes nothing.
// ASSUME: with fixed widths each character takes the font's glyph width
// and the spacing is not added, as text displays draw.
pub(crate) fn draw_gray_text(fb: &mut RgbImage, vp: &VpSpace, text: &GrayTextVar, set: &DwinSet) {
    let area = Rect::from_area(text.area);
    let color = rgb565(text.color);
    let font = set.gray_fonts.get(&text.font);
    let encoding = font.map_or(Encoding::Unicode, |font| text_encoding(font.encoding()));
    let bytes = read_text(vp, text.vp, text.length, encoding == Encoding::Unicode);
    let Some(font) = font else {
        // ASSUME: a gray text whose font is not one of the set's gray fonts
        // draws its box solid, as erased flash.
        if !bytes.is_empty() {
            fill(fb, area, color);
        }
        return;
    };

    let scale = text.scale;
    let cell = i32::from(scaled(font.width().into(), scale));
    let place = |mark, width: u8| {
        let (width, spacing) = if text.fixed_width {
            (cell, 0)
        } else {
            (
                i32::from(scaled(width.into(), scale)),
                i32::from(text.char_spacing),
            )
        };
        Item::Char(Placed {
            mark,
            from: 0,
            width,
            advance: width + spacing,
        })
    };
    let items =
        codes(&bytes, encoding)
            .into_iter()
            .filter_map(|code| match font.get(code.value())? {
                GrayChar::LineFeed { .. } => Some(Item::Break),
                GrayChar::CarriageReturn { .. } => None,
                GrayChar::Space { width } => Some(place(None, *width)),
                GrayChar::Glyph(glyph) => {
                    Some(place(Some(Mark::Gray { glyph, scale }), glyph.width))
                }
            });
    let lines = break_lines(items, area.w);

    // Alignment applies to a single line only (§7.18.1).
    let single = lines.len() == 1;
    let align = |free| match text.align {
        _ if !single => 0,
        Align::Left => 0,
        Align::Right => free,
        Align::Center => free / 2,
    };
    let line_h = i32::from(scaled(font.height().into(), scale));
    draw_lines(
        fb,
        &lines,
        area,
        area.y,
        line_h,
        text.line_spacing.into(),
        color,
        align,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(encoding: Encoding, length: u16) -> TextVar {
        TextVar {
            vp: 0x5000,
            length,
            encoding,
            ..TextVar::default()
        }
    }

    #[test]
    fn stops_at_the_end_marks_or_the_length() {
        let mut vp = VpSpace::new();
        vp.write_bytes(0x5000, b"North 12AB").unwrap();
        let mut ascii = text(Encoding::Ascii, 32);
        assert_eq!(text_bytes(&vp, &ascii), b"North 12AB");
        ascii.length = 5;
        assert_eq!(text_bytes(&vp, &ascii), b"North");
        // The guide's `45FF FFFF` after "ABCD": the mark starts mid-word.
        vp.write_bytes(0x5000, &[0x41, 0x42, 0x43, 0x44, 0x45, 0xFF, 0xFF, 0xFF])
            .unwrap();
        ascii.length = 32;
        assert_eq!(text_bytes(&vp, &ascii), b"ABCDE");
        // UTF-16 units end at a whole unit only.
        vp.write(0x5000, &[0x4100, 0x0042, 0x0000]).unwrap();
        assert_eq!(
            text_bytes(&vp, &text(Encoding::Unicode, 32)),
            [0x41, 0, 0, 0x42]
        );
    }

    #[test]
    fn splits_codes_by_encoding() {
        let bytes = [0x41, 0xD6, 0xD0, 0x42, 0xB1];
        assert_eq!(
            codes(&bytes, Encoding::Gbk),
            [Code::One(0x41), Code::Two(0xD6D0), Code::One(0x42)]
        );
        assert_eq!(
            codes(&[0xB1, 0x41, 0x83, 0x41], Encoding::ShiftJis),
            [Code::One(0xB1), Code::One(0x41), Code::Two(0x8341)]
        );
        assert_eq!(
            codes(&[0x00, 0x41, 0x4E, 0x2D], Encoding::Unicode),
            [Code::Two(0x41), Code::Two(0x4E2D)]
        );
        assert_eq!(codes(&[0xD6, 0xD0], Encoding::Ascii).len(), 2);
    }
}

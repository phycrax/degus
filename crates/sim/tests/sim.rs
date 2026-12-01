//! The simulator running a small panel built in code: buttons, a held
//! button, the press effect, data input on a popup keyboard, the UART,
//! system variables, drawing with font 0, a text font and a gray font, and
//! sound.

use std::time::Duration;

use degus_codec::{Address, Crc, MAX_FRAME, Request, Response};
use degus_set::config::{Audio, Config};
use degus_set::controls::{
    Align, Area, DataInput, DataVar, Display, Encoding, GrayTextVar, IconVar, KeyCode, Keyboard,
    Point, ProgressBar, Spacing, TextAlign, TextVar, Touch, TouchAction, rgb565,
};
use degus_set::font::{
    BitmapFont, BitmapGlyph, Depth, GlyphAlign, GrayChar, GrayEncoding, GrayFont, GrayGlyph,
    MultiSizeBitmapFont, MultiSizeGrayFont,
};
use degus_set::icl::image::{DynamicImage, Rgb, RgbImage};
use degus_set::icl::{Icl, IclBuilder, IclOptions, IconSource};
use degus_set::wae::{SampleFormat, Wae};
use degus_set::{Device, DwinSet, Size};
use degus_sim::{Event, Sim, Sound};
use hex_literal::hex;

const NAVY: Rgb<u8> = Rgb([0, 0, 128]);
const GREEN: Rgb<u8> = Rgb([0, 128, 0]);
const RED: Rgb<u8> = Rgb([200, 0, 0]);
const GRAY: Rgb<u8> = Rgb([128, 128, 128]);
const WHITE: Rgb<u8> = Rgb([255, 255, 255]);
const YELLOW: Rgb<u8> = Rgb([255, 255, 0]);

/// A multi-size bitmap font, for file 0, at widths 4 and 8: every printable
/// character is a line down its first column, so each character drawn shows
/// where its cell starts.
fn multi_size_bitmap_font() -> MultiSizeBitmapFont {
    let mut font = MultiSizeBitmapFont::new();
    for width in [4u8, 8] {
        for code in b'!'..=b'~' {
            let glyph = BitmapGlyph::from_fn(width.into(), 2 * u16::from(width), |x, _| x == 0);
            font.set(width, code, glyph).unwrap();
        }
    }
    font
}

/// The text box's font, file 5: one-byte, 8 × 16 cells, and like
/// [`multi_size_bitmap_font`] every printable character a line down its
/// first column.
fn text_font() -> BitmapFont {
    let mut font = BitmapFont::new(8, 16, 128);
    for code in b'!'..=b'~' {
        font.set(code.into(), BitmapGlyph::from_fn(8, 16, |x, _| x == 0))
            .unwrap();
    }
    font
}

fn icl(icons: &[(u16, RgbImage)]) -> Icl {
    let mut builder = IclBuilder::new(IclOptions::default());
    for (id, image) in icons {
        builder.insert(
            *id,
            IconSource::Image(DynamicImage::ImageRgb8(image.clone())),
        );
    }
    builder.build().unwrap()
}

fn solid(w: u32, h: u32, color: Rgb<u8>) -> RgbImage {
    RgbImage::from_pixel(w, h, color)
}

/// A 200 × 120 panel. Page 0 has:
///
/// - display: a lamp icon at (10, 10) showing VP 0x1000, a number at (10,
///   40) showing VP 0x1001 as `000.0` in font 0, a text box at (60, 40)
///   showing VP 0x2000 in font 5, a progress bar at (10, 100) showing VP
///   0x1003;
/// - touch: "on" (130, 10) writing 1 to 0x1000 with page 2 as its press
///   effect, "off" (165, 10) writing 0 without upload, "next" (130, 40)
///   writing 5 to 0x1002 after 0.5 s and going to page 1, and "setpoint"
///   (165, 40), a data input for 0x1010 on the keyboard of page 3.
///
/// Page 3 holds the keyboard's keys, 25 × 20 each: `1 2 . enter` on the
/// first row, `cancel 5` on the second.
fn panel() -> DwinSet {
    let mut set = DwinSet::new(Device::new(Size::new(200, 120)));
    set.config = Some(Config {
        background_icl: 32,
        music_wae: 60,
        ..Config::default()
    });
    set.icls.insert(
        32,
        icl(&[
            (0, solid(200, 120, NAVY)),
            (1, solid(200, 120, GREEN)),
            (2, solid(200, 120, RED)),
            (3, solid(200, 120, GRAY)),
        ]),
    );
    let mut cut_out = solid(20, 20, WHITE);
    for (x, y, pixel) in cut_out.enumerate_pixels_mut() {
        if (5..15).contains(&x) && (5..15).contains(&y) {
            *pixel = RED;
        }
    }
    set.icls.insert(
        40,
        icl(&[
            (0, solid(20, 20, RED)),
            (1, solid(20, 20, WHITE)),
            (2, cut_out),
        ]),
    );
    set.fonts.insert(0, multi_size_bitmap_font().into());
    set.fonts.insert(5, text_font().into());

    let home = set.controls.page_mut(0);
    home.display.push(
        IconVar {
            vp: 0x1000,
            position: Point::new(10, 10),
            val_max: 1,
            icon_max: 1,
            icon_lib: 40,
            show_background: true,
            ..IconVar::default()
        }
        .into(),
    );
    home.display.push(
        DataVar {
            vp: 0x1001,
            position: Point::new(10, 40),
            color: rgb565(0xFFFFFF),
            font_size: 8,
            integer_digits: 3,
            decimal_digits: 1,
            ..DataVar::default()
        }
        .into(),
    );
    home.display.push(
        TextVar {
            vp: 0x2000,
            area: Area::sized(60, 40, 60, 16),
            color: rgb565(0xFFFFFF),
            length: 8,
            font: 5,
            font_width: 8,
            font_height: 16,
            ..TextVar::default()
        }
        .into(),
    );
    home.display.push(
        ProgressBar {
            vp: 0x1003,
            area: Area::sized(10, 100, 100, 10),
            val_max: 100,
            bar_color: rgb565(0xFFFF00),
            rate_vp: Some(0x1004),
            ..ProgressBar::default()
        }
        .into(),
    );
    home.touch.push(Touch {
        pressed_page: Some(2),
        ..Touch::new(Area::sized(130, 10, 30, 20), KeyCode::new(0x1000, 1))
    });
    home.touch.push(Touch::new(
        Area::sized(165, 10, 30, 20),
        KeyCode {
            upload: false,
            ..KeyCode::new(0x1000, 0)
        },
    ));
    home.touch.push(Touch {
        next_page: Some(1),
        ..Touch::new(
            Area::sized(130, 40, 30, 20),
            KeyCode {
                hold_time: 5,
                ..KeyCode::new(0x1002, 5)
            },
        )
    });
    home.touch.push(Touch::new(
        Area::sized(165, 40, 30, 20),
        DataInput {
            vp: 0x1010,
            integer_digits: 3,
            decimal_digits: 1,
            position: Point::new(195, 64),
            color: rgb565(0xFFFFFF),
            font_size: 8,
            limits: Some(0..=1000),
            keyboard: Keyboard::Page {
                page: 3,
                area: Area::sized(0, 0, 100, 40),
                position: Point::new(0, 80),
            },
            ..DataInput::default()
        },
    ));

    let keyboard = set.controls.page_mut(3);
    let keys = [
        (0, 0, 0x31),
        (25, 0, 0x32),
        (50, 0, 0x2E),
        (75, 0, 0xF1),
        (0, 20, 0xF0),
        (25, 20, 0x35),
    ];
    for (x, y, code) in keys {
        keyboard.touch.push(Touch::new(
            Area::sized(x, y, 25, 20),
            TouchAction::Basic(code),
        ));
    }
    set
}

/// Whether `pixel` is `color`, give or take what JPEG does to it.
fn near(pixel: &Rgb<u8>, color: Rgb<u8>) -> bool {
    pixel
        .0
        .iter()
        .zip(color.0)
        .all(|(&a, b)| a.abs_diff(b) <= 20)
}

#[track_caller]
fn assert_near(fb: &RgbImage, x: u32, y: u32, color: Rgb<u8>) {
    let pixel = fb.get_pixel(x, y);
    assert!(near(pixel, color), "({x}, {y}) is {pixel:?}, not {color:?}");
}

/// The columns from `x` on, `len` of them, lit in `color` in row `y`.
fn lit_columns(fb: &RgbImage, x: u32, len: u32, y: u32, color: Rgb<u8>) -> Vec<u32> {
    (x..x + len)
        .filter(|&x| *fb.get_pixel(x, y) == color)
        .collect()
}

fn notes(sim: &mut Sim) -> Vec<String> {
    sim.take_events()
        .into_iter()
        .filter_map(|event| match event {
            Event::Note(note) => Some(note),
            _ => None,
        })
        .collect()
}

fn sounds(sim: &mut Sim) -> Vec<Sound> {
    sim.take_events()
        .into_iter()
        .filter_map(|event| match event {
            Event::Sound(sound) => Some(sound),
            _ => None,
        })
        .collect()
}

/// The frame the display sends for `words` from `vp`, without CRC.
fn data_frame(vp: u16, words: &[u16]) -> Vec<u8> {
    let data: Vec<u8> = words.iter().flat_map(|w| w.to_be_bytes()).collect();
    let mut buf = [0; MAX_FRAME];
    let response = Response::Data {
        addr: Address::Vp(vp),
        len: words.len() as u8,
        data: &data,
    };
    response.encode(&mut buf, Crc::off()).unwrap().to_vec()
}

fn tap(sim: &mut Sim, x: u16, y: u16) {
    sim.press(Point::new(x, y));
    sim.release();
}

#[test]
fn boots_on_page_0_and_draws_it() {
    let mut sim = Sim::new(panel());
    assert_eq!(sim.page(), 0);
    assert_eq!(sim.vp().read(0x007A, 2).unwrap(), [200, 120]);
    let fb = sim.render();
    assert_eq!(fb.dimensions(), (200, 120));
    assert_near(&fb, 195, 115, NAVY);
    // VP 0x1000 is 0: the red icon.
    assert_near(&fb, 15, 15, RED);
    assert_eq!(notes(&mut sim), Vec::<String>::new());
}

/// The examples of DWIN's T5L DGUSII Application Development Guide, §4.1.
#[test]
fn answers_frames_as_the_guide_shows() {
    let mut sim = Sim::new(panel());
    sim.feed(&hex!("5AA5 05 82 1000 3132"));
    assert_eq!(sim.take_tx(), hex!("5AA5 03 82 4F4B"));
    sim.feed(&hex!("5AA5 04 83 1000 01"));
    assert_eq!(sim.take_tx(), hex!("5AA5 06 83 1000 01 3132"));

    // With CRC on, split byte by byte.
    let mut set = panel();
    set.config.as_mut().unwrap().crc = true;
    let mut sim = Sim::new(set);
    let mut buf = [0; MAX_FRAME];
    let write = Request::Write {
        addr: Address::Vp(0x1001),
        data: &[0x00, 0x5A],
    };
    for byte in write.encode(&mut buf, Crc::on()).unwrap() {
        sim.feed(&[*byte]);
    }
    assert_eq!(sim.take_tx(), hex!("5AA5 05 82 4F4B A5EF"));
    // A read without CRC, then one with.
    sim.feed(&hex!("5AA5 04 83 1001 01"));
    let read = Request::Read {
        addr: Address::Vp(0x1001),
        len: 1,
    };
    sim.feed(read.encode(&mut buf, Crc::on()).unwrap());
    // Only the second is answered.
    assert_eq!(sim.take_tx(), hex!("5AA5 08 83 1001 01 005A 0E2C"));
    assert!(notes(&mut sim).iter().any(|n| n.contains("expects a CRC")));
}

#[test]
fn reports_what_it_does_not_answer() {
    let mut sim = Sim::new(panel());
    sim.feed(&hex!("00 11 22 5AA5 04 83 000F 01 33"));
    assert_eq!(sim.take_tx(), data_frame(0x000F, &[0x6322]));
    assert_eq!(
        notes(&mut sim),
        [
            "dropped 3 bytes outside a frame",
            "dropped 1 byte outside a frame"
        ]
    );
    // The guide's register read, and a read longer than a frame.
    sim.feed(&hex!("5AA5 04 81 00 0A 04"));
    sim.feed(&hex!("5AA5 04 83 1000 7E"));
    assert!(sim.take_tx().is_empty());
    let notes = notes(&mut sim);
    assert!(
        notes[0].starts_with("0x81 register read is not simulated"),
        "{notes:?}"
    );
    assert!(notes[1].contains("one frame holds 125"), "{notes:?}");
}

#[test]
fn buttons_write_upload_and_switch_pages() {
    let mut sim = Sim::new(panel());
    tap(&mut sim, 140, 20);
    assert_eq!(sim.vp().get(0x1000), 1);
    assert_eq!(sim.take_tx(), data_frame(0x1000, &[1]));
    tap(&mut sim, 170, 20); // upload off
    assert_eq!(sim.vp().get(0x1000), 0);
    assert!(sim.take_tx().is_empty());

    // Held for 0.5 s before it fires.
    sim.press(Point::new(140, 50));
    sim.advance(Duration::from_millis(400));
    assert_eq!(sim.vp().get(0x1002), 0);
    sim.advance(Duration::from_millis(100));
    assert_eq!(sim.vp().get(0x1002), 5);
    assert_eq!(sim.take_tx(), data_frame(0x1002, &[5]));
    assert_eq!(sim.page(), 0);
    sim.release();
    assert_eq!(sim.page(), 1);
    assert_eq!(sim.vp().get(0x0014), 1);
    assert!(sim.take_events().contains(&Event::Page(1)));
}

#[test]
fn shows_the_pressed_page_while_pressed() {
    let mut sim = Sim::new(panel());
    sim.press(Point::new(140, 20));
    let fb = sim.render();
    assert_near(&fb, 131, 11, RED);
    assert_near(&fb, 129, 11, NAVY);
    sim.release();
    let fb = sim.render();
    assert_near(&fb, 131, 11, NAVY);
    // The button wrote 1 on press: the white icon.
    assert_near(&fb, 15, 15, WHITE);
}

#[test]
fn the_first_touch_control_listed_wins() {
    let mut set = panel();
    set.controls.page_mut(0).touch.push(Touch::new(
        Area::sized(130, 10, 30, 20),
        KeyCode::new(0x1005, 9),
    ));
    let mut sim = Sim::new(set);
    tap(&mut sim, 140, 20);
    assert_eq!(sim.vp().get(0x1000), 1);
    assert_eq!(sim.vp().get(0x1005), 0);
}

#[test]
fn types_into_a_data_input_on_a_popup_keyboard() {
    let mut sim = Sim::new(panel());
    tap(&mut sim, 170, 50);
    assert_eq!(sim.input_text(), Some(""));
    // The keyboard's part of page 3 covers its place.
    assert_near(&sim.render(), 5, 85, GRAY);

    tap(&mut sim, 140, 20); // outside the keyboard: ignored while it is up
    assert_eq!(sim.vp().get(0x1000), 0);
    for (x, y) in [(10, 90), (35, 90), (60, 90), (35, 110)] {
        tap(&mut sim, x, y); // 1 2 . 5
    }
    assert_eq!(sim.input_text(), Some("12.5"));
    // The number is drawn right-aligned against the cursor at x = 195.
    let fb = sim.render();
    assert_eq!(lit_columns(&fb, 150, 50, 66, WHITE), [161, 169, 177, 185]);
    tap(&mut sim, 85, 90); // enter
    assert_eq!(sim.vp().get(0x1010), 125);
    assert_eq!(sim.take_tx(), data_frame(0x1010, &[125]));
    assert_eq!(sim.input_text(), None);
    assert_near(&sim.render(), 5, 85, NAVY);

    // Out of the limits: dropped like a cancel.
    tap(&mut sim, 170, 50);
    for (x, y) in [(35, 90), (35, 90), (35, 90), (35, 90), (60, 90), (35, 110)] {
        tap(&mut sim, x, y); // 2 2 2, a fourth digit does not fit, . 5
    }
    tap(&mut sim, 85, 90);
    assert_eq!(sim.vp().get(0x1010), 125);
    assert!(sim.take_tx().is_empty());
    assert!(notes(&mut sim).iter().any(|n| n.contains("\"222.5\"")));
    tap(&mut sim, 170, 50);
    tap(&mut sim, 10, 90);
    tap(&mut sim, 10, 110); // cancel
    assert_eq!(sim.vp().get(0x1010), 125);
    assert_eq!(sim.input_text(), None);
}

#[test]
fn runs_system_variables() {
    let mut sim = Sim::new(panel());
    // PIC_Set switches page, then clears its 5A.
    sim.write_vp(0x0084, &[0x5A01, 3]).unwrap();
    assert_eq!(sim.page(), 3);
    assert_eq!(sim.vp().get(0x0084), 0x0001);
    // A page without a background is ignored.
    sim.write_vp(0x0084, &[0x5A01, 9]).unwrap();
    assert_eq!(sim.page(), 3);
    assert!(notes(&mut sim).iter().any(|n| n.contains("no page 9")));

    sim.write_vp(0x0082, &[0x2000]).unwrap();
    assert_eq!(sim.brightness(), 0x20);
    sim.write_vp(0x0014, &[7]).unwrap();
    assert_eq!(sim.vp().get(0x0014), 3);
    assert!(
        notes(&mut sim)
            .iter()
            .any(|n| n.contains("0x0014 is read-only"))
    );

    // The RTC counts from where it was set.
    sim.set_rtc(1_569_928_333); // 2019-10-01 11:12:13
    sim.advance(Duration::from_secs(2));
    sim.feed(&hex!("5AA5 04 83 0010 04"));
    assert_eq!(
        sim.take_tx(),
        data_frame(0x0010, &[0x130A, 0x0102, 0x0B0C, 0x0F00])
    );

    // Reset: back to page 0 with VPs cleared.
    sim.write_vp(0x1000, &[1]).unwrap();
    sim.write_vp(0x0004, &[0x55AA, 0x5AA5]).unwrap();
    assert_eq!(sim.page(), 0);
    assert_eq!(sim.vp().get(0x1000), 0);
    assert_eq!(sim.brightness(), 100);
    assert!(sim.take_events().contains(&Event::Reset));
    assert!(sim.write_vp(0xFFFF, &[0, 1]).is_err());
}

#[test]
fn draws_numbers_text_and_bars() {
    let mut sim = Sim::new(panel());
    sim.write_vp(0x1001, &[235]).unwrap(); // 23.5
    sim.write_vp(0x1003, &[50]).unwrap(); // half
    sim.write_vp(0x2000, &[0x4142, 0x4344]).unwrap(); // ABCD
    let fb = sim.render();

    // Font 0 at width 8: one cell per character, from the position on.
    assert_eq!(lit_columns(&fb, 10, 50, 45, WHITE), [10, 18, 26, 34]);
    // Text in cells, by default: each character takes its 8-wide cell.
    assert_eq!(lit_columns(&fb, 60, 60, 45, WHITE), [60, 68, 76, 84]);
    // The bar fills the left half, and its rate VP says so.
    assert_near(&fb, 30, 105, YELLOW);
    assert_near(&fb, 90, 105, NAVY);
    assert_eq!(sim.vp().get(0x1004), 50);

    // Right-aligned in the field of `000.0`, and proportional text: each
    // character takes its inked column, plus the spacing.
    let mut set = panel();
    let page = set.controls.page_mut(0);
    if let Display::Data(data) = &mut page.display[1] {
        data.align = Align::Right;
    }
    if let Display::Text(text) = &mut page.display[2] {
        text.spacing = Spacing::Proportional;
        text.char_spacing = 3;
    }
    sim.reload(set);
    let fb = sim.render();
    assert_eq!(lit_columns(&fb, 10, 50, 45, WHITE), [18, 26, 34, 42]);
    assert_eq!(lit_columns(&fb, 60, 60, 45, WHITE), [60, 64, 68, 72]);
}

#[test]
fn draws_solid_blocks_for_fonts_it_does_not_have() {
    // A font the set lacks reads as erased flash, all bits set.
    let mut set = panel();
    if let Display::Text(text) = &mut set.controls.page_mut(0).display[2] {
        text.font = 6;
    }
    let mut sim = Sim::new(set);
    assert_eq!(
        notes(&mut sim),
        [
            "page 0, display control 2: the set has no font 6, so its characters draw as solid \
          blocks, as erased flash"
        ]
    );
    sim.write_vp(0x2000, &[0x4100]).unwrap(); // A
    let fb = sim.render();
    assert_eq!(
        lit_columns(&fb, 60, 20, 41, WHITE),
        (60..68).collect::<Vec<_>>()
    );
    assert_eq!(
        lit_columns(&fb, 60, 20, 55, WHITE),
        (60..68).collect::<Vec<_>>()
    );

    // So does font 0 when the set has none, which is said once.
    let mut set = panel();
    set.fonts.remove(&0);
    let mut sim = Sim::new(set);
    sim.write_vp(0x1001, &[235]).unwrap();
    sim.show_page(1);
    sim.show_page(0);
    let notes = notes(&mut sim);
    assert_eq!(notes.iter().filter(|n| n.contains("no font 0")).count(), 1);
    let fb = sim.render();
    assert_eq!(
        lit_columns(&fb, 10, 50, 45, WHITE),
        (10..42).collect::<Vec<_>>()
    );
}

/// A multi-size gray font of size 8 in cells `w` × 16: like
/// [`multi_size_bitmap_font`]'s, every printable character a line down its
/// first column.
fn multi_size_gray_font(w: u8) -> MultiSizeGrayFont {
    let mut sized = GrayFont::new(w, 16, GrayEncoding::Ascii, Depth::Four);
    for code in b'!'..=b'~' {
        let glyph = GrayGlyph::from_fn(w, w, 16, |x, _| if x == 0 { 255 } else { 0 });
        sized.insert(code.into(), GrayChar::Glyph(glyph)).unwrap();
    }
    let space = GrayChar::Space { width: w };
    sized.insert(u16::from(b' '), space).unwrap();
    let mut font = MultiSizeGrayFont::new();
    font.insert(8, sized).unwrap();
    font
}

#[test]
fn draws_gray_fonts_0_by_size_in_their_cells() {
    // Numbers read the multi-size gray font at file 0 by size, and so does
    // one-byte text, through its ascii_font, whatever its font.
    let mut set = panel();
    set.fonts.insert(0, multi_size_gray_font(8).into());
    let mut sim = Sim::new(set.clone());
    assert_eq!(notes(&mut sim), Vec::<String>::new());
    sim.write_vp(0x1001, &[235]).unwrap(); // 23.5
    sim.write_vp(0x2000, &[0x4142, 0x4344]).unwrap(); // ABCD
    let fb = sim.render();
    assert_eq!(lit_columns(&fb, 10, 50, 45, WHITE), [10, 18, 26, 34]);
    assert_eq!(lit_columns(&fb, 60, 60, 45, WHITE), [60, 68, 76, 84]);

    // Cells wider than the size: panels still lay the number out by its
    // size, in a field of 5 characters, 40 px. Right-aligned, it ends where
    // the field does; centred, it starts by its 4 characters.
    set.fonts.insert(0, multi_size_gray_font(12).into());
    for (align, columns) in [
        (Align::Right, [2, 14, 26, 38]),
        (Align::Center, [14, 26, 38, 50]),
    ] {
        if let Display::Data(data) = &mut set.controls.page_mut(0).display[1] {
            data.align = align;
        }
        sim.reload(set.clone());
        let fb = sim.render();
        assert_eq!(lit_columns(&fb, 0, 58, 45, WHITE), columns, "{align:?}");
    }

    // A size the font lacks draws garbage.
    if let Display::Data(data) = &mut set.controls.page_mut(0).display[1] {
        data.font_size = 4;
    }
    let mut sim = Sim::new(set);
    assert_eq!(
        notes(&mut sim),
        [
            "page 0, display control 1: font 0 has no size 4, so a panel draws garbage; its \
             characters draw as solid blocks"
        ]
    );
}

#[test]
fn text_in_font_0_draws_solid_blocks() {
    // One-byte text whose ascii_font is no multi-size gray font reads its
    // font as glyphs of one size, which a panel draws garbled from font 0.
    let mut set = panel();
    if let Display::Text(text) = &mut set.controls.page_mut(0).display[2] {
        text.font = 0;
    }
    let mut sim = Sim::new(set);
    assert_eq!(
        notes(&mut sim),
        [
            "page 0, display control 2: font 0 is 0_DWIN_ASC.HZK, which a panel reads here as \
             8x16 glyphs, garbled; they draw as solid blocks"
        ]
    );
    sim.write_vp(0x2000, &[0x3F00]).unwrap(); // ?
    let fb = sim.render();
    assert_eq!(
        lit_columns(&fb, 60, 10, 44, WHITE),
        (60..68).collect::<Vec<_>>()
    );
    assert_eq!(
        lit_columns(&fb, 60, 10, 52, WHITE),
        (60..68).collect::<Vec<_>>()
    );
}

#[test]
fn numbers_read_other_fonts_at_their_size() {
    // The number in font 5, the text box's 8 x 16 glyphs.
    let mut set = panel();
    if let Display::Data(data) = &mut set.controls.page_mut(0).display[1] {
        data.font = 5;
    }
    let mut sim = Sim::new(set.clone());
    assert_eq!(notes(&mut sim), Vec::<String>::new());
    sim.write_vp(0x1001, &[235]).unwrap(); // 23.5
    let fb = sim.render();
    assert_eq!(lit_columns(&fb, 10, 50, 45, WHITE), [10, 18, 26, 34]);

    // At font size 4, it reads 4 x 8 glyphs, which font 5 doesn't have.
    if let Display::Data(data) = &mut set.controls.page_mut(0).display[1] {
        data.font_size = 4;
    }
    let mut sim = Sim::new(set);
    assert_eq!(
        notes(&mut sim),
        [
            "page 0, display control 1: font 5's glyphs are 8x16, but it is read as 4x8 glyphs \
          here, so a panel draws them garbled; they draw as solid blocks"
        ]
    );
    sim.write_vp(0x1001, &[235]).unwrap();
    let fb = sim.render();
    assert_eq!(
        lit_columns(&fb, 10, 50, 41, WHITE),
        (10..26).collect::<Vec<_>>()
    );
}

#[test]
fn two_byte_text_reads_ascii_from_font_0_by_half_its_height() {
    // ASCII at half the height, 8, from font 0's 8 × 16 glyphs, each in its
    // cell, whatever its ascii_font names when that is no multi-size gray
    // font.
    for ascii_font in [0, 5] {
        let mut set = panel();
        if let Display::Text(text) = &mut set.controls.page_mut(0).display[2] {
            text.encoding = Encoding::Gbk;
            text.ascii_font = ascii_font;
            text.font = 0;
            text.font_width = 24;
        }
        let mut sim = Sim::new(set);
        assert_eq!(notes(&mut sim), Vec::<String>::new());
        sim.write_vp(0x2000, &[0x4142, 0x4344]).unwrap(); // ABCD
        let fb = sim.render();
        assert_eq!(lit_columns(&fb, 60, 60, 45, WHITE), [60, 68, 76, 84]);
    }
}

#[test]
fn gray_fonts_0_skip_the_codes_they_lack() {
    // Without 'B' and '3', text and numbers close up: a code without an
    // entry draws nothing and takes no room.
    let mut set = panel();
    let mut font0 = multi_size_gray_font(8);
    let mut sized = font0.remove(8).unwrap();
    sized.remove(u16::from(b'B'));
    sized.remove(u16::from(b'3'));
    font0.insert(8, sized).unwrap();
    set.fonts.insert(0, font0.into());
    let mut sim = Sim::new(set);
    sim.write_vp(0x1001, &[235]).unwrap(); // 23.5
    sim.write_vp(0x2000, &[0x4142, 0x4344]).unwrap(); // ABCD
    let fb = sim.render();
    assert_eq!(lit_columns(&fb, 10, 50, 45, WHITE), [10, 18, 26]);
    assert_eq!(lit_columns(&fb, 60, 60, 45, WHITE), [60, 68, 76]);
}

#[test]
fn aligned_text_leaves_out_the_character_spacing() {
    // Centred, AB counts 2 × 8 in the box 60 wide whatever its spacing, so
    // it starts 22 in. Right to left draws centred too.
    for align in [TextAlign::Center, TextAlign::RightToLeft] {
        let mut set = panel();
        if let Display::Text(text) = &mut set.controls.page_mut(0).display[2] {
            text.align = align;
            text.char_spacing = 4;
        }
        let mut sim = Sim::new(set);
        sim.write_vp(0x2000, &[0x4142]).unwrap(); // AB
        let fb = sim.render();
        assert_eq!(lit_columns(&fb, 60, 60, 45, WHITE), [82, 94], "{align:?}");
    }
}

#[test]
fn keys_out_the_background_of_transparent_icons() {
    let mut set = panel();
    if let Display::Icon(icon) = &mut set.controls.page_mut(0).display[0] {
        icon.show_background = false;
        icon.icon_min = 2;
        icon.icon_max = 2;
        icon.val_max = 0;
    }
    let fb = Sim::new(set).render();
    assert_near(&fb, 12, 12, NAVY);
    assert_near(&fb, 20, 20, RED);
}

#[test]
fn reports_controls_it_does_not_run() {
    let mut set = panel();
    let page = set.controls.page_mut(0);
    let mut record = [0; 32];
    record[..2].copy_from_slice(&[0x5A, 0x20]);
    page.display.push(Display::Unknown(record));
    page.touch.insert(
        0,
        Touch {
            next_page: Some(1),
            ..Touch::new(
                Area::sized(0, 60, 40, 20),
                TouchAction::Unknown(vec![0xFE, 0x02]),
            )
        },
    );
    let mut sim = Sim::new(set);
    assert_eq!(
        notes(&mut sim),
        [
            "page 0, touch control 0: type 0x02 is not simulated; only its page switch and \
             press effect work",
            "page 0, display control 4: type 0x20 is not simulated, so it draws nothing",
        ]
    );
    // Its page switch still works.
    tap(&mut sim, 10, 70);
    assert_eq!(sim.page(), 1);
}

#[test]
fn loads_file_22_when_the_configuration_says_so() {
    let mut image = vec![0; 0x2001 * 2];
    image[0x2000 * 2..].copy_from_slice(&[0x41, 0x42]);
    let mut set = panel();
    set.files.insert("22_Config.bin".into(), image);
    assert_eq!(Sim::new(set.clone()).vp().get(0x2000), 0);

    set.config.as_mut().unwrap().load_22 = true;
    let mut sim = Sim::new(set);
    assert_eq!(sim.vp().get(0x2000), 0x4142);
    // A reset loads it again.
    sim.write_vp(0x2000, &[0]).unwrap();
    sim.write_vp(0x0004, &[0x55AA, 0x5AA5]).unwrap();
    assert_eq!(sim.vp().get(0x2000), 0x4142);
}

#[test]
fn reload_keeps_the_page_and_the_vps() {
    let mut sim = Sim::new(panel());
    sim.write_vp(0x1001, &[235]).unwrap();
    sim.show_page(1);
    let mut set = panel();
    set.icls.insert(32, icl(&[(1, solid(200, 120, YELLOW))]));
    sim.reload(set);
    assert_eq!(sim.page(), 1);
    assert_eq!(sim.vp().get(0x1001), 235);
    assert_near(&sim.render(), 100, 100, YELLOW);
}

#[test]
fn plays_clips_in_music_mode_and_reports_the_status() {
    let mut set = panel();
    let config = set.config.as_mut().unwrap();
    config.audio = Audio::Music;
    let mut wae = Wae::new(SampleFormat::Pcm16);
    wae.clips.insert(0, vec![100; 16_000]); // 500 ms
    wae.clips.insert(1, vec![100; 8_000]); // 250 ms
    set.waes.insert(60, wae);
    let mut other = Wae::new(SampleFormat::Pcm16);
    other.clips.insert(0, vec![7; 3_200]);
    set.waes.insert(61, other);
    let mut sim = Sim::new(set);

    assert_eq!(sim.vp().get(0x00A1), 0x4000); // full volume, stopped
    sim.write_vp(0x00A0, &[0x0101]).unwrap(); // clip 1, play once
    let played = sounds(&mut sim);
    assert_eq!(played.len(), 1);
    assert_eq!(played[0].to_string(), "clip 1 of 60.wae at 100%");
    assert_eq!(sim.vp().get(0x00A0), 0x0100); // the display clears the count
    assert_eq!(sim.vp().get(0x00A1), 0x4002); // playing
    sim.advance(Duration::from_millis(200));
    assert_eq!(sim.vp().get(0x00A1), 0x4002);
    sim.advance(Duration::from_millis(100));
    assert_eq!(sim.vp().get(0x00A1), 0x4000); // stopped

    // 5A then WAE 61 in D2:D1; a volume over 0x40 plays at 100 %.
    sim.write_vp(0x00A0, &[0x0001, 0x7000, 0x5A00, 0x3D00])
        .unwrap();
    let Sound::Clip {
        wae,
        id,
        volume,
        samples,
    } = &sounds(&mut sim)[0]
    else {
        panic!("expected a clip");
    };
    assert_eq!((*wae, *id, *volume), (61, 0, 0x40));
    assert_eq!(samples.0[..], [7; 3_200]);

    // No clip 9 in 61.wae, which 0x00A2 still selects.
    sim.write_vp(0x00A0, &[0x0901]).unwrap();
    assert!(
        notes(&mut sim)
            .iter()
            .any(|n| n == "no clip 9 in 61.wae to play")
    );

    // Touch sounds play voice IDs, which are not simulated: said once.
    tap(&mut sim, 140, 20);
    tap(&mut sim, 140, 20);
    let notes = notes(&mut sim);
    assert_eq!(notes.iter().filter(|n| n.contains("voice IDs")).count(), 1);
}

#[test]
fn beeps_in_buzzer_mode() {
    let mut sim = Sim::new(panel());
    sim.write_vp(0x00A0, &[0x007D]).unwrap(); // 125 × 8 ms
    let beep = |sim: &mut Sim| match &sounds(sim)[..] {
        [Sound::Beep { length, .. }] => Some(*length),
        [] => None,
        other => panic!("{other:?}"),
    };
    assert_eq!(beep(&mut sim), Some(Duration::from_millis(1000)));
    assert_eq!(sim.vp().get(0x00A0), 0);
    tap(&mut sim, 140, 20); // a touch control: the factory 100 ms
    assert_eq!(beep(&mut sim), Some(Duration::from_millis(100)));
    tap(&mut sim, 100, 80); // bare screen: silent
    assert_eq!(beep(&mut sim), None);
    sim.write_vp(0x0080, &[0x5A00, 0x0010]).unwrap(); // touch sound off
    tap(&mut sim, 140, 20);
    assert_eq!(beep(&mut sim), None);
}

/// Gray font 7, Unicode, 4 × 4: 'A' 3 wide, a full column, a half covered
/// one and a full one; a space 2 wide; a carriage return and a line feed.
fn gray_font() -> GrayFont {
    let mut font = GrayFont::new(4, 4, GrayEncoding::Unicode, Depth::Four);
    let a = GrayGlyph::from_fn(3, 4, 4, |x, _| [255, 136, 255, 0][usize::from(x)]);
    font.insert(u16::from(b'A'), GrayChar::Glyph(a)).unwrap();
    font.insert(u16::from(b' '), GrayChar::Space { width: 2 })
        .unwrap();
    font.insert(0x0D, GrayChar::CarriageReturn { width: 4 })
        .unwrap();
    font.insert(0x0A, GrayChar::LineFeed { width: 4 }).unwrap();
    font
}

/// A white gray text in font 7 on page 0's navy, from 0x3000.
fn gray_text() -> GrayTextVar {
    GrayTextVar {
        vp: 0x3000,
        area: Area::sized(60, 64, 60, 20),
        color: rgb565(0xFFFFFF),
        length: 32,
        font: 7,
        char_spacing: 1,
        line_spacing: 2,
        ..GrayTextVar::default()
    }
}

/// The panel with gray font 7 and `text` as page 0's display control 4.
fn gray_panel(text: GrayTextVar) -> DwinSet {
    let mut set = panel();
    set.fonts.insert(7, gray_font().into());
    set.controls.page_mut(0).display.push(text.into());
    set
}

#[test]
fn draws_gray_text_mixed_into_the_page() {
    let mut sim = Sim::new(gray_panel(gray_text()));
    assert_eq!(notes(&mut sim), Vec::<String>::new());
    // "A A", a carriage return and a line feed, and "A", in UTF-16.
    sim.write_vp(0x3000, &[0x0041, 0x0020, 0x0041, 0x000D, 0x000A, 0x0041])
        .unwrap();
    let fb = sim.render();
    // 'A' takes its 3 columns and the spacing: the half covered column
    // mixes white into navy half way.
    assert_near(&fb, 60, 64, WHITE);
    assert_near(&fb, 61, 64, Rgb([136, 136, 196]));
    assert_near(&fb, 62, 67, WHITE);
    assert_near(&fb, 63, 64, NAVY);
    assert_near(&fb, 60, 68, NAVY);
    // The space takes 2 columns and the spacing, so the second 'A' starts
    // at 60 + 4 + 3.
    assert_near(&fb, 66, 64, NAVY);
    assert_near(&fb, 67, 64, WHITE);
    // The line feed starts a line 4 rows and 2 apart; the carriage return
    // draws nothing.
    assert_near(&fb, 60, 69, NAVY);
    assert_near(&fb, 60, 70, WHITE);
    assert_near(&fb, 64, 70, NAVY);
}

#[test]
fn scales_and_aligns_gray_text() {
    let text = GrayTextVar {
        scale: 32,
        align: Align::Right,
        ..gray_text()
    };
    let mut sim = Sim::new(gray_panel(text));
    sim.write_vp(0x3000, &[0x0041]).unwrap();
    let fb = sim.render();
    // Twice the size, 6 wide and 8 high, right in the box 60 wide.
    assert_eq!(lit_columns(&fb, 100, 20, 64, WHITE), [114, 115, 118, 119]);
    assert_eq!(lit_columns(&fb, 100, 20, 71, WHITE), [114, 115, 118, 119]);
    assert_near(&fb, 114, 72, NAVY);
}

#[test]
fn gray_text_feeds_and_returns_like_a_typewriter() {
    let mut sim = Sim::new(gray_panel(gray_text()));
    // A, a line feed, A: down a line, in the same column, after the first
    // A's 3 columns and the spacing.
    sim.write_vp(0x3000, &[0x0041, 0x000A, 0x0041]).unwrap();
    let fb = sim.render();
    assert_near(&fb, 60, 70, NAVY);
    assert_near(&fb, 64, 70, WHITE);
    // Two spaces, a carriage return, A: back to the start of the line.
    sim.write_vp(0x3000, &[0x0020, 0x0020, 0x000D, 0x0041])
        .unwrap();
    let fb = sim.render();
    assert_near(&fb, 60, 64, WHITE);

    // Without a line feed entry, the code draws nothing and takes no room.
    let mut font = gray_font();
    font.remove(0x0A);
    let mut set = gray_panel(gray_text());
    set.fonts.insert(7, font.into());
    let mut sim = Sim::new(set);
    sim.write_vp(0x3000, &[0x0041, 0x000A, 0x0041]).unwrap();
    let fb = sim.render();
    assert_near(&fb, 64, 64, WHITE);
    assert_near(&fb, 64, 70, NAVY);
}

#[test]
fn gray_text_draws_nothing_with_right_aligned_or_8_bit_fonts() {
    let mut right = gray_font();
    right.align = GlyphAlign::Right;
    let mut eight = GrayFont::new(4, 4, GrayEncoding::Unicode, Depth::Eight);
    let a = GrayGlyph::from_fn(3, 4, 4, |_, _| 255);
    eight.insert(u16::from(b'A'), GrayChar::Glyph(a)).unwrap();
    for font in [right, eight] {
        let mut set = gray_panel(gray_text());
        set.fonts.insert(7, font.into());
        let mut sim = Sim::new(set);
        assert_eq!(
            notes(&mut sim),
            [
                "page 0, display control 4: font 7 is 8-bit or aligns its glyphs right, with \
                 which a panel draws nothing, so its text draws nothing"
            ]
        );
        sim.write_vp(0x3000, &[0x0041]).unwrap();
        let fb = sim.render();
        assert_near(&fb, 60, 64, NAVY);
    }
}

#[test]
fn gray_text_without_a_gray_font_draws_its_box_solid() {
    // Font 5 is the set's bitmap font.
    let mut sim = Sim::new(gray_panel(GrayTextVar {
        font: 5,
        ..gray_text()
    }));
    assert_eq!(
        notes(&mut sim),
        [
            "page 0, display control 4: font 5 is not one of the set's gray fonts, so its text \
             draws its box solid, as erased flash"
        ]
    );
    // Without text, nothing.
    assert_near(&sim.render(), 60, 64, NAVY);
    sim.write_vp(0x3000, &[0x0041]).unwrap();
    let fb = sim.render();
    assert_eq!(
        lit_columns(&fb, 50, 80, 83, WHITE),
        (60..120).collect::<Vec<_>>()
    );
}

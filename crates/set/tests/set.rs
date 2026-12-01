use std::assert_matches;
use std::ops::RangeInclusive;
use std::path::PathBuf;

use degus_set::config::{Config, Lcd, NandSize};
use degus_set::controls::{
    Align, Area, DataInput, DataType, DataVar, Encoding, GrayTextVar, IconVar, KeyCode, KeyTarget,
    Keyboard, Point, ProgressBar, TextAlign, TextVar, Touch, TouchAction, key,
};
use degus_set::font::{
    BitmapFont, BitmapGlyph, Depth, GlyphAlign, GrayChar, GrayEncoding, GrayFont, GrayGlyph,
    MultiSizeBitmapFont, MultiSizeGrayFont,
};
use degus_set::icl::image::{DynamicImage, Rgb, RgbImage};
use degus_set::icl::{Chip, Icl, IclBuilder, IclOptions, IconSource};
use degus_set::wae::{SampleFormat, Wae};
use degus_set::{Device, DwinSet, Error, File, Font, Size};

const SCREEN: Size = Size::new(800, 480);

/// An ICL with a `w` × `h` icon for each `(id, w, h)`.
fn icl(icons: &[(u16, u32, u32)]) -> Icl {
    let mut builder = IclBuilder::new(IclOptions::default());
    for &(id, w, h) in icons {
        let image = RgbImage::from_pixel(w, h, Rgb([40, 80, 120]));
        builder.insert(id, IconSource::Image(DynamicImage::ImageRgb8(image)));
    }
    builder.build().unwrap()
}

/// A multi-size bitmap font with a pixel in every glyph, so that every
/// character is drawn.
fn multi_size_bitmap_font() -> MultiSizeBitmapFont {
    let mut font = MultiSizeBitmapFont::new();
    for width in 4..=64 {
        for code in 0..=127 {
            let mut glyph = BitmapGlyph::new(width.into(), 2 * u16::from(width));
            glyph.set(0, 0, true);
            font.set(width, code, glyph).unwrap();
        }
    }
    font
}

fn wae(ids: &[u16]) -> Wae {
    let mut wae = Wae::new(SampleFormat::Pcm16);
    for &id in ids {
        wae.clips.insert(id, vec![0, 100, -100, 0]);
    }
    wae
}

/// A set without problems: a home page with a button, a page-switch
/// button and an icon, and a settings page with a data input and its keys.
fn panel() -> DwinSet {
    let mut set = DwinSet::new(Device::new(SCREEN));
    set.config = Some(Config {
        music_wae: 48,
        ..Config::default()
    });
    set.icls.insert(32, icl(&[(0, 800, 480), (1, 800, 480)]));
    set.icls.insert(40, icl(&[(0, 64, 64), (1, 64, 64)]));
    set.waes.insert(48, wae(&[0]));
    set.fonts.insert(0, multi_size_bitmap_font().into());

    let home = set.controls.page_mut(0);
    home.touch.push(Touch::new(
        Area::sized(300, 200, 120, 60),
        KeyCode::new(0x1000, 1),
    ));
    home.touch.push(Touch {
        next_page: Some(1),
        ..Touch::new(Area::sized(680, 20, 100, 60), TouchAction::Basic(key::NONE))
    });
    home.display.push(
        IconVar {
            vp: 0x1000,
            position: Point::new(100, 200),
            icon_lib: 40,
            val_max: 1,
            icon_max: 1,
            ..IconVar::default()
        }
        .into(),
    );

    let settings = set.controls.page_mut(1);
    settings.touch.push(Touch::new(
        Area::sized(300, 120, 200, 60),
        DataInput {
            vp: 0x1002,
            position: Point::new(480, 130),
            ..DataInput::default()
        },
    ));
    for (i, code) in (0u16..).zip([key::digit(1), key::digit(2), key::ENTER]) {
        settings.touch.push(Touch::new(
            Area::sized(i * 100, 400, 100, 80),
            TouchAction::Basic(code),
        ));
    }
    set
}

/// The check's diagnostics as lines.
fn check(set: &DwinSet) -> Vec<String> {
    set.check().iter().map(ToString::to_string).collect()
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_sound_set_has_no_diagnostics() {
    assert_eq!(check(&panel()), Vec::<String>::new());
}

#[test]
fn writes_the_folder_in_flash_order() {
    let dir = temp_dir("writes_the_folder_in_flash_order");
    let stale = dir.join("DWIN_SET").join("99_stale.bin");
    std::fs::create_dir_all(stale.parent().unwrap()).unwrap();
    std::fs::write(&stale, b"left over").unwrap();

    let set = panel();
    let written = set.write(&dir).unwrap();
    assert!(written.warnings.is_empty());
    let names: Vec<_> = written.files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "0_DWIN_ASC.HZK",
            "13TouchFile.bin",
            "14ShowFile.bin",
            "32.icl",
            "40.icl",
            "48.wae",
            "T5LCFG.CFG"
        ]
    );
    assert_eq!(written.files, set.to_files().unwrap());

    let mut on_disk: Vec<_> = std::fs::read_dir(dir.join("DWIN_SET"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    on_disk.sort();
    let mut expected: Vec<_> = names.iter().map(|name| name.to_string()).collect();
    expected.sort();
    assert_eq!(on_disk, expected, "the stale file is gone");
    for file in &written.files {
        let bytes = std::fs::read(dir.join("DWIN_SET").join(&file.name)).unwrap();
        assert_eq!(bytes, file.bytes, "{}", file.name);
    }
    let icl = &written.files[3];
    assert_eq!(icl.bytes, set.icls[&32].to_bytes(32).unwrap());
    assert_eq!(icl.number(), Some(32));
}

#[test]
fn write_refuses_a_set_with_errors() {
    let dir = temp_dir("write_refuses_a_set_with_errors");
    let mut set = panel();
    set.controls.page_mut(0).touch.push(Touch::new(
        Area::sized(750, 0, 100, 50),
        KeyCode::new(0x1001, 1),
    ));
    let error = set.write(&dir).unwrap_err();
    assert_matches!(&error, Error::Check(diagnostics) if diagnostics.len() == 1);
    assert_eq!(
        error.to_string(),
        "the set has 1 error\n\
         error: page 0, touch control 2: area (750, 0) 100x50 extends past the 800x480 screen"
    );
    // So that `main` returning the error prints it readably.
    assert_eq!(format!("{error:?}"), error.to_string());
    assert!(!dir.join("DWIN_SET").exists());
}

#[test]
fn reports_controls_off_the_screen() {
    let mut set = panel();
    set.fonts.insert(12, BitmapFont::new(8, 8, 128).into());
    let home = set.controls.page_mut(0);
    home.touch.push(Touch::new(
        Area::new(10, 10, 10, 50),
        KeyCode::new(0x1001, 1),
    ));
    home.touch.push(Touch::new(
        Area::sized(0, 0, 100, 100),
        DataInput {
            position: Point::new(800, 10),
            limits: Some(RangeInclusive::new(10, -10)),
            keyboard: Keyboard::Page {
                page: 1,
                area: Area::sized(0, 380, 300, 100),
                position: Point::new(600, 200),
            },
            ..DataInput::default()
        },
    ));
    home.display.push(
        TextVar {
            area: Area::sized(700, 400, 200, 40),
            font: 12,
            ..TextVar::default()
        }
        .into(),
    );
    home.display.push(
        ProgressBar {
            area: Area::sized(0, 0, 100, 10),
            val_max: 0,
            ..ProgressBar::default()
        }
        .into(),
    );
    home.display.push(
        DataVar {
            position: Point::new(0, 480),
            ..DataVar::default()
        }
        .into(),
    );
    assert_eq!(
        check(&set),
        [
            "error: page 0, touch control 2: area is empty",
            "error: page 0, touch control 3: limits 10 to -10 are the wrong way round",
            "error: page 0, touch control 3: position (800, 10) is outside the 800x480 screen",
            "error: page 0, touch control 3: the keyboard drawn at (600, 200) extends past \
             the 800x480 screen",
            "error: page 0, display control 1: area (700, 400) 200x40 extends past the \
             800x480 screen",
            "error: page 0, display control 2: val_min 0 is not below val_max 0",
            "error: page 0, display control 3: position (0, 480) is outside the 800x480 screen",
        ]
    );
}

#[test]
fn reports_what_controls_name_that_the_set_lacks() {
    let mut set = panel();
    let home = set.controls.page_mut(0);
    home.touch.push(Touch {
        next_page: Some(7),
        pressed_page: Some(5000),
        ..Touch::new(Area::sized(0, 0, 10, 10), KeyCode::new(0x1001, 1))
    });
    home.touch
        .push(Touch::new(Area::sized(0, 0, 10, 10), DataInput::default()));
    home.display.push(
        IconVar {
            icon_lib: 41,
            ..IconVar::default()
        }
        .into(),
    );
    home.display.push(
        IconVar {
            icon_lib: 40,
            val_max: 5,
            icon_max: 5,
            ..IconVar::default()
        }
        .into(),
    );
    home.display.push(
        IconVar {
            val_max: 3,
            icon_max: 2,
            ..IconVar::default()
        }
        .into(),
    );
    set.controls.page_mut(2).touch.push(Touch::new(
        Area::sized(0, 0, 10, 10),
        DataInput {
            keyboard: Keyboard::Page {
                page: 0,
                area: Area::sized(0, 0, 10, 10),
                position: Point::new(0, 0),
            },
            ..DataInput::default()
        },
    ));
    assert_eq!(
        check(&set),
        [
            "warning: page 2: has no background image in 32.icl",
            "warning: page 0, touch control 2: next_page 7 has no background image in 32.icl",
            "error: page 0, touch control 2: pressed_page 5000 is not below 4092",
            "warning: page 0, touch control 3: its keyboard is on its own page, which has no \
             keyboard keys",
            "error: page 0, display control 1: icon_lib 41 is not in the set",
            "error: page 0, display control 2: 40.icl has no icon 2, 3, 4, 5",
            "warning: page 0, display control 3: values 0..=3 and icons 0..=2 differ in \
             length; the display shows icon_min + (value - val_min)",
            "error: page 0, display control 3: 32.icl (the background ICL) has no icon 2",
            "warning: page 2, touch control 0: keyboard page 0 has no keyboard keys",
        ]
    );
}

#[test]
fn reports_values_the_files_cannot_hold() {
    let mut set = panel();
    set.controls.page_mut(1).touch[0] = Touch::new(
        Area::sized(0, 0, 10, 10),
        KeyCode {
            target: KeyTarget::Bit(16),
            ..KeyCode::new(0x1001, 1)
        },
    );
    set.config.as_mut().unwrap().brightness = 101;
    assert_eq!(
        check(&set),
        [
            "error: T5LCFG.CFG: brightness is 101, not in 0-100",
            "error: page 1, touch control 0: target bit 16 is not in 0-15",
        ]
    );
    assert_matches!(set.to_files(), Err(Error::Config(_)));

    let mut set = panel();
    set.controls.page_mut(0).display.push(
        DataVar {
            unit: "°C".into(),
            ..DataVar::default()
        }
        .into(),
    );
    assert_eq!(
        check(&set),
        ["error: page 0, display control 1: unit \"°C\" must be ASCII and at most 11 bytes"]
    );
    assert_matches!(set.to_files(), Err(Error::Controls(_)));
}

#[test]
fn reports_file_names_and_flash_overlaps() {
    let mut set = panel();
    set.files.insert("13touchfile.BIN".into(), vec![1]);
    set.files.insert("fonts/1.hzk".into(), vec![1]);
    set.files.insert("T5LCFG_800480.CFG".into(), vec![1]);
    assert_eq!(
        check(&set),
        [
            "error: T5LCFG_800480.CFG: the display would read it as well as the T5LCFG.CFG \
             the set writes",
            "error: 13touchfile.BIN: is the same file as 13TouchFile.bin to the display",
            "error: fonts/1.hzk: is not a file name for DWIN_SET: files go in DWIN_SET \
             itself, not in folders",
            // Both are file 13.
            "error: 13touchfile.BIN: overlaps 13TouchFile.bin in flash: a file takes 256 KB \
             per file number, so a large file runs into the next numbers",
        ]
    );

    let mut set = panel();
    set.files.insert("50_big.bin".into(), vec![0; 300 * 1024]);
    set.files.insert("51_next.bin".into(), vec![0; 10]);
    assert_eq!(
        check(&set),
        [
            "error: 51_next.bin: overlaps 50_big.bin in flash: a file takes 256 KB per file \
          number, so a large file runs into the next numbers"
        ]
    );
    assert_matches!(
        set.to_files(),
        Err(Error::FlashOverlap { first, second }) if first == "50_big.bin" && second == "51_next.bin"
    );

    let mut set = panel();
    set.files.insert("a:b".into(), vec![1]);
    assert_matches!(set.to_files(), Err(Error::FileName { name, .. }) if name == "a:b");
}

#[test]
fn checks_files_against_the_end_of_flash() {
    // Without a flash size, no file is past its end.
    let mut set = panel();
    set.files.insert("200_far.bin".into(), vec![1]);
    assert_eq!(check(&set), Vec::<String>::new());
    set.to_files().unwrap();

    // 16 MB holds file numbers 0 to 63, so the last may fill 63.
    let mut set = panel();
    set.device.flash_mb = Some(16);
    set.files.insert("63_last.bin".into(), vec![0; 256 * 1024]);
    assert_eq!(check(&set), Vec::<String>::new());
    set.to_files().unwrap();

    set.files
        .insert("63_last.bin".into(), vec![0; 256 * 1024 + 1]);
    set.files.insert("70_far.bin".into(), vec![1]);
    assert_eq!(
        check(&set),
        [
            "error: 63_last.bin: ends in file number 64, past the device's 16 MB flash, which \
             ends in file number 63",
            "error: 70_far.bin: ends in file number 70, past the device's 16 MB flash, which \
             ends in file number 63",
        ]
    );
    let error = set.to_files().unwrap_err();
    assert!(
        matches!(&error, Error::PastFlash { name, flash_mb: 16 } if name == "63_last.bin"),
        "{error}"
    );
    assert_eq!(
        error.to_string(),
        "63_last.bin ends past the device's 16 MB flash: a file takes 256 KB per file number, \
         from its own number on"
    );
}

#[test]
fn lib_files_take_4_kb_per_id_in_the_nor_database() {
    // Not in the flash, where font 0 takes files 0 to 11.
    let mut set = panel();
    set.files.insert("1_records.lib".into(), vec![0; 4096]);
    set.files.insert("2_more.LIB".into(), vec![0; 10]);
    assert_eq!(check(&set), Vec::<String>::new());
    set.to_files().unwrap();

    let mut set = panel();
    set.files.insert("5_big.lib".into(), vec![0; 4097]);
    set.files.insert("6_next.lib".into(), vec![0; 10]);
    assert_eq!(
        check(&set),
        [
            "error: 6_next.lib: overlaps 5_big.lib in the NOR database: a LIB file takes 4 KB \
             per ID, so a large one runs into the next IDs"
        ]
    );
    assert_matches!(
        set.to_files(),
        Err(Error::DatabaseOverlap { first, second })
            if first == "5_big.lib" && second == "6_next.lib"
    );

    // The database holds IDs 0 to 79, whatever the device's flash.
    let mut set = panel();
    set.device.flash_mb = Some(64);
    set.files.insert("79_last.lib".into(), vec![0; 4096]);
    assert_eq!(check(&set), Vec::<String>::new());
    set.files.insert("79_last.lib".into(), vec![0; 4097]);
    set.files.insert("90_far.lib".into(), vec![1]);
    assert_eq!(
        check(&set),
        [
            "error: 79_last.lib: ends in LIB ID 80, past the NOR database, which ends in ID 79",
            "error: 90_far.lib: ends in LIB ID 90, past the NOR database, which ends in ID 79",
        ]
    );
    assert_matches!(
        set.to_files(),
        Err(Error::PastDatabase { name }) if name == "79_last.lib"
    );
}

#[test]
fn a_lib_file_is_not_the_file_of_its_number() {
    let mut set = panel();
    set.config.as_mut().unwrap().load_22 = true;
    set.files.insert("22.lib".into(), vec![1]);
    assert_eq!(
        check(&set),
        [
            "warning: T5LCFG.CFG: load_22 is on, but the set has no file 22; the display loads \
             the file 22 it holds"
        ]
    );
    set.files.insert("22_init.bin".into(), vec![1]);
    assert_eq!(check(&set), Vec::<String>::new());
}

#[test]
fn reports_what_the_configuration_names_that_the_set_lacks() {
    let mut set = panel();
    set.config = Some(Config {
        background_icl: 33,
        music_wae: 49,
        load_22: true,
        picture_replace_icl: Some(50),
        sd_folder: Some("PANEL".into()),
        lcd: Some(Lcd {
            pclk_phs: 0,
            pclk_div: 6,
            h_w: 0,
            h_s: 0,
            h_d: 1024,
            h_e: 0,
            v_w: 0,
            v_s: 0,
            v_d: 600,
            v_e: 0,
            tcon_sel: 0,
        }),
        ..Config::default()
    });
    assert_eq!(
        check(&set),
        [
            "error: T5LCFG.CFG: background_icl 33 is not in the set",
            "warning: T5LCFG.CFG: music_wae 49 is not in the set; the display plays music \
             from the file 49 it holds",
            "warning: T5LCFG.CFG: picture_replace_icl 50 is not in the set; the display \
             uses the file 50 it holds",
            "warning: T5LCFG.CFG: load_22 is on, but the set has no file 22; the display \
             loads the file 22 it holds",
            "warning: T5LCFG.CFG: the LCD is 1024x600, so pages at 0° are 1024x600, not the \
             800x480 of the device",
            "warning: T5LCFG.CFG: sd_folder stores \"PANEL\" in the display's flash: later SD \
             downloads must come from a folder named PANEL, not DWIN_SET",
        ]
    );
}

#[test]
fn checks_icons_against_the_chip_and_the_screen() {
    let mut set = panel();
    set.icls.insert(32, icl(&[(0, 800, 480), (1, 400, 240)]));
    assert_eq!(
        check(&set),
        [
            "warning: 32.icl, icon 1: is 400x240, but the background of page 1 fills the \
          800x480 screen"
        ]
    );

    let mut set = panel();
    set.device.chip = Chip::Custom(8);
    let diagnostics = check(&set);
    assert_eq!(diagnostics.len(), 4, "{diagnostics:#?}");
    assert!(
        diagnostics[0].starts_with("error: 32.icl, icon 0: is a ")
            && diagnostics[0]
                .ends_with("-byte JPEG, over the 0 bytes the device's chip takes per icon"),
        "{}",
        diagnostics[0]
    );
}

#[test]
fn empty_libraries_cannot_be_written() {
    let mut set = panel();
    set.icls.insert(41, Icl::new());
    set.waes.insert(49, Wae::new(SampleFormat::Pcm16));
    assert_eq!(
        check(&set),
        ["error: 41.icl: has no icons", "error: 49.wae: has no clips"]
    );
    assert_matches!(set.to_files(), Err(Error::Icl { file: 41, .. }));
}

#[test]
fn reads_what_it_writes() {
    let dir = temp_dir("reads_what_it_writes");
    let set = panel();
    set.write(&dir).unwrap();
    std::fs::create_dir(dir.join("DWIN_SET").join("backup")).unwrap();
    assert_eq!(DwinSet::read(&dir, set.device).unwrap(), set);
}

#[test]
fn reads_files_as_the_display_does() {
    let set = panel();
    let mut files = set.to_files().unwrap();
    for file in &mut files {
        file.name = match file.name.as_str() {
            "13TouchFile.bin" => "13触控配置文件.bin".into(),
            "32.icl" => "32_backgrounds.ICL".into(),
            "T5LCFG.CFG" => "T5LCFG_800480.CFG".into(),
            "0_DWIN_ASC.HZK" => "00_ascii.DZK".into(),
            _ => continue,
        };
    }
    files.push(File::new("22_Config.bin", vec![1, 2]));
    files.push(File::new("300.icl", vec![3]));
    let read = DwinSet::from_files(files, set.device).unwrap();
    assert_eq!(read.config, set.config);
    assert_eq!(read.controls, set.controls);
    assert_eq!(read.icls, set.icls);
    assert_eq!(read.fonts, set.fonts);
    // ICL numbers are bytes, so 300.icl stays a plain file.
    assert_eq!(
        read.files.keys().collect::<Vec<_>>(),
        ["22_Config.bin", "300.icl"]
    );

    // Without file 13, the pages have no touch controls.
    let files = set
        .to_files()
        .unwrap()
        .into_iter()
        .filter(|file| file.name != "13TouchFile.bin");
    let read = DwinSet::from_files(files, set.device).unwrap();
    assert!(read.controls.iter().all(|(_, page)| page.touch.is_empty()));
    assert_eq!(read.controls.get(0).unwrap().display.len(), 1);
}

#[test]
fn reads_font_0_by_its_number_and_length() {
    let device = Device::new(SCREEN);
    let font = multi_size_bitmap_font();
    let read = DwinSet::from_files([File::new("0.bin", font.to_bytes())], device).unwrap();
    assert_eq!(read.multi_size_bitmap_font(), Some(&font));
    assert!(read.files.is_empty());
    // Written back under DWIN's name, first: it is file 0.
    assert_eq!(read.to_files().unwrap()[0].name, "0_DWIN_ASC.HZK");

    // Font 0 has no header, so a file 0 of another length stays as it is,
    // and the check says why.
    let short = DwinSet::from_files([File::new("0_DWIN_ASC.HZK", vec![0; 1000])], device).unwrap();
    assert!(short.fonts.is_empty());
    assert_eq!(short.files["0_DWIN_ASC.HZK"], vec![0; 1000]);
    assert_eq!(
        check(&short),
        [format!(
            "warning: 0_DWIN_ASC.HZK: the display reads file 0 as font 0, but this is 1000 \
             bytes, not the {} of a multi-size bitmap font",
            MultiSizeBitmapFont::LEN
        )]
    );

    // Other files numbered 0 are not fonts.
    let logo = DwinSet::from_files([File::new("0_logo.png", vec![1])], device).unwrap();
    assert!(logo.fonts.is_empty());
    assert_eq!(check(&logo), Vec::<String>::new());

    let two = [
        File::new("0_DWIN_ASC.HZK", font.to_bytes()),
        File::new("0.bin", vec![1]),
    ];
    assert_matches!(
        DwinSet::from_files(two, device),
        Err(Error::Duplicate { .. })
    );
}

#[test]
fn checks_how_controls_read_font_0() {
    let mut set = panel();
    let text = |encoding, ascii_font, font, font_width| TextVar {
        area: Area::sized(10, 300, 200, 40),
        encoding,
        ascii_font,
        font,
        font_width,
        font_height: font_width,
        ..TextVar::default()
    };
    let home = set.controls.page_mut(0);
    home.display.push(
        DataVar {
            position: Point::new(10, 10),
            font_size: 3,
            ..DataVar::default()
        }
        .into(),
    );
    // One-byte and Unicode text read font 0 as glyphs of one size.
    home.display.push(text(Encoding::Ascii, 0, 0, 16).into());
    home.display.push(text(Encoding::Unicode, 0, 0, 16).into());
    // GB2312 draws ASCII from font 0 by width, at half the height: 65 here,
    // 12 next.
    home.display.push(text(Encoding::Gb2312, 0, 5, 130).into());
    home.display.push(text(Encoding::Gb2312, 0, 5, 24).into());
    home.display.push(text(Encoding::Gbk, 0, 0, 16).into());
    if let TouchAction::DataInput(input) = &mut set.controls.page_mut(1).touch[0].action {
        input.font_size = 70;
    }

    assert_eq!(
        check(&set),
        [
            "error: page 0, display control 1: the multi-size bitmap font has widths 4 to 64, not \
             font_size 3",
            "error: page 0, display control 2: 8-bit text reads font 0 as glyphs of one size, \
             but font 0 holds many sizes, so its characters would come out garbled: give it a \
             font of 16x16, or make its ascii_font a multi-size gray font",
            "error: page 0, display control 3: Unicode text reads font 0 as glyphs of one size, \
             but font 0 holds many sizes, so its characters would come out garbled: give it a \
             font of 16x16",
            "error: page 0, display control 4: the multi-size bitmap font has widths 4 to 64, not \
             half its font_height, 65",
            "warning: page 0, display control 6: font is 0, but font 0 holds only ASCII: it \
             has no GBK characters",
            "error: page 1, touch control 0: the multi-size bitmap font has widths 4 to 64, not \
             font_size 70",
        ]
    );
}

#[test]
fn checks_controls_against_their_bitmap_fonts() {
    let mut set = panel();
    // Font 15: 16 x 32 digits but '7'. Font 16: 8 x 16, blank.
    let mut digits = BitmapFont::new(16, 32, 128);
    for code in b"012345689".iter().copied() {
        let mut glyph = BitmapGlyph::new(16, 32);
        glyph.set(0, 0, true);
        digits.set(code.into(), glyph).unwrap();
    }
    set.fonts.insert(15, digits.into());
    set.fonts.insert(16, BitmapFont::new(8, 16, 128).into());
    let number = |font, font_size| DataVar {
        position: Point::new(10, 10),
        data_type: DataType::U16,
        font,
        font_size,
        ..DataVar::default()
    };
    let text = |encoding, ascii_font, font, font_width, font_height| TextVar {
        area: Area::sized(10, 300, 200, 40),
        encoding,
        ascii_font,
        font,
        font_width,
        font_height,
        ..TextVar::default()
    };
    let home = set.controls.page_mut(0);
    // Data variables read a font at font_size x 2 font_size.
    home.display.push(number(15, 16).into());
    home.display.push(number(15, 8).into());
    home.display.push(number(2, 8).into());
    home.display.push(number(40, 8).into());
    home.display.push(number(48, 8).into());
    // One-byte text reads it at font_width x font_height. Two-byte text
    // reads its ASCII from the multi-size bitmap font at file 0 instead,
    // whatever its ascii_font.
    home.display
        .push(text(Encoding::Ascii, 0, 15, 16, 32).into());
    home.display
        .push(text(Encoding::Ascii, 0, 16, 16, 32).into());
    home.display.push(text(Encoding::Gbk, 16, 5, 16, 16).into());
    home.display.push(text(Encoding::Gbk, 15, 5, 16, 16).into());

    assert_eq!(
        check(&set),
        [
            "warning: page 0, display control 1: font 15 draws nothing for '7'",
            "error: page 0, display control 2: font 15's glyphs are 16x32, but it is read as \
             8x16 glyphs here, so its characters would come out garbled",
            "warning: page 0, display control 3: font 2 is not in the set: the display reads \
             whatever its flash holds at file 2",
            "error: page 0, display control 4: font 40 is the ICL 40.icl, not a font",
            "error: page 0, display control 5: font 48 is the WAE 48.wae, not a font",
            "error: page 0, display control 7: font 16's glyphs are 8x16, but it is read as \
             16x32 glyphs here, so its characters would come out garbled",
        ]
    );

    // A font at file 0, font 0's, and one without glyphs.
    let mut set = panel();
    set.fonts.insert(0, BitmapFont::new(8, 16, 128).into());
    set.fonts.insert(20, BitmapFont::new(8, 16, 0).into());
    let diagnostics = check(&set);
    assert!(
        diagnostics.contains(
            &"error: font 0: file 0 is font 0's, which numbers and text read by size or \
              width: give the font another number"
                .to_owned()
        ),
        "{diagnostics:#?}"
    );
    assert!(
        diagnostics.contains(&"error: font 20: has no glyphs".to_owned()),
        "{diagnostics:#?}"
    );
}

#[test]
fn reads_bitmap_fonts_by_their_names() {
    let device = Device::new(SCREEN);
    let mut font = BitmapFont::new(16, 32, 128);
    let mut glyph = BitmapGlyph::new(16, 32);
    glyph.set(3, 4, true);
    font.set(b'0'.into(), glyph).unwrap();
    let mut set = DwinSet::new(device);
    set.fonts.insert(15, font.clone().into());

    // Written under a name that gives the glyph size, and read back by it.
    let files = set.to_files().unwrap();
    let file = files
        .iter()
        .find(|file| file.name == "15_16x32.bin")
        .unwrap();
    assert_eq!(file.bytes, font.to_bytes());
    let read = DwinSet::from_files(files, device).unwrap();
    assert_eq!(read.fonts, set.fonts);
    assert!(read.files.is_empty());

    // Any font file's ending, in any case.
    let read = DwinSet::from_files([File::new("15_16X32.HZK", font.to_bytes())], device).unwrap();
    assert_eq!(read.bitmap_font(15), Some(&font));

    // Not whole glyphs, and two fonts of one number.
    assert_matches!(
        DwinSet::from_files([File::new("15_16x32.bin", vec![0; 65])], device),
        Err(Error::Font { name, .. }) if name == "15_16x32.bin"
    );
    let two = [
        File::new("15_16x32.bin", vec![0; 64]),
        File::new("15_8x16.bin", vec![0; 16]),
    ];
    assert_matches!(
        DwinSet::from_files(two, device),
        Err(Error::Duplicate { .. })
    );

    // Other names stay plain files.
    let read = DwinSet::from_files([File::new("15_font.bin", vec![0; 64])], device).unwrap();
    assert!(read.fonts.is_empty());
    assert_eq!(read.files.len(), 1);
}

#[test]
fn checks_that_the_set_s_font_0_draws_what_numbers_need() {
    let mut set = panel();
    let Some(Font::MultiSizeBitmap(font)) = set.fonts.get_mut(&0) else {
        panic!("the panel has a multi-size bitmap font");
    };
    for code in *b"7-g" {
        font.set(12, code, BitmapGlyph::new(12, 24)).unwrap();
    }
    font.set(16, b'*', BitmapGlyph::new(16, 32)).unwrap();
    let number = |data_type, decimal_digits, unit: &str, font_size| DataVar {
        position: Point::new(10, 10),
        data_type,
        decimal_digits,
        unit: unit.into(),
        font_size,
        ..DataVar::default()
    };
    let home = set.controls.page_mut(0);
    home.display.push(number(DataType::U16, 0, "kg", 12).into());
    home.display.push(number(DataType::I16, 1, "", 12).into());
    home.display.push(number(DataType::I16, 1, "kg", 13).into());
    if let TouchAction::DataInput(input) = &mut set.controls.page_mut(1).touch[0].action {
        input.masked = true;
    }

    assert_eq!(
        check(&set),
        [
            "warning: page 0, display control 1: the set's font 0 draws nothing for '7', \
             'g' at width 12",
            "warning: page 0, display control 2: the set's font 0 draws nothing for '-', \
             '7' at width 12",
            "warning: page 1, touch control 0: the set's font 0 draws nothing for '*' at \
             width 16",
        ]
    );

    // The font 0 a display comes with has every character.
    set.fonts.remove(&0);
    assert_eq!(check(&set), Vec::<String>::new());
}

#[test]
fn font_0_takes_files_0_to_11() {
    let mut set = panel();
    set.files.insert("11_data.bin".into(), vec![1]);
    set.files.insert("12_data.bin".into(), vec![1]);
    let diagnostics = check(&set);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:#?}");
    assert!(
        diagnostics[0].starts_with("error: 11_data.bin: overlaps 0_DWIN_ASC.HZK in flash"),
        "{diagnostics:#?}"
    );
    assert_matches!(
        set.to_files(),
        Err(Error::FlashOverlap { first, second })
            if first == "0_DWIN_ASC.HZK" && second == "11_data.bin"
    );
}

#[test]
fn rejects_files_that_do_not_read() {
    let device = Device::new(SCREEN);
    let duplicate = DwinSet::from_files(
        [File::new("32.icl", vec![]), File::new("32_x.ICL", vec![])],
        device,
    );
    assert_matches!(
        duplicate,
        Err(Error::Duplicate { first, second }) if first == "32.icl" && second == "32_x.ICL"
    );
    let configs = [
        File::new("T5LCFG.CFG", vec![]),
        File::new("t5lcfg2.cfg", vec![]),
    ];
    assert_matches!(
        DwinSet::from_files(configs, device),
        Err(Error::Duplicate { .. })
    );
    assert_matches!(
        DwinSet::from_files([File::new("40.icl", b"DGUS_2".to_vec())], device),
        Err(Error::Icl { file: 40, .. })
    );
    assert_matches!(
        DwinSet::from_files([File::new("T5LCFG.CFG", vec![0; 4])], device),
        Err(Error::Config(_))
    );
    assert_matches!(
        DwinSet::read(temp_dir("rejects_files_that_do_not_read"), device),
        Err(Error::Io { .. })
    );
}

/// A 4x4 Unicode gray font with a '0'.
fn gray_font() -> GrayFont {
    let mut font = GrayFont::new(4, 4, GrayEncoding::Unicode, Depth::Four);
    let zero = GrayGlyph::from_fn(3, 4, 4, |x, y| if x < 3 && y > 0 { 255 } else { 0 });
    font.insert(u16::from(b'0'), GrayChar::Glyph(zero)).unwrap();
    font.insert(u16::from(b' '), GrayChar::Space { width: 2 })
        .unwrap();
    font
}

fn gray_text(font: u16) -> GrayTextVar {
    GrayTextVar {
        vp: 0x2000,
        area: Area::sized(10, 400, 300, 40),
        font,
        ..GrayTextVar::default()
    }
}

#[test]
fn reads_and_writes_gray_fonts() {
    let mut set = panel();
    set.fonts.insert(24, gray_font().into());
    set.controls.page_mut(0).display.push(gray_text(24).into());
    assert_eq!(check(&set), Vec::<String>::new());

    let files = set.to_files().unwrap();
    let gray = files.iter().find(|f| f.name == "24_gray.bin").unwrap();
    assert_eq!(gray.bytes, gray_font().to_bytes(24).unwrap());
    let read = DwinSet::from_files(files, set.device).unwrap();
    assert_eq!(read, set);

    // DWIN's tools name gray fonts as they please, even as a bitmap font's
    // name: the header says what the file is.
    let device = Device::new(SCREEN);
    for name in ["30_myfont.BIN", "30_16x16.bin"] {
        let named = File::new(name, gray_font().to_bytes(30).unwrap());
        let read = DwinSet::from_files([named], device).unwrap();
        assert_eq!(read.fonts.keys().collect::<Vec<_>>(), [&30], "{name}");
        assert_matches!(read.fonts[&30], Font::Gray(_), "{name}");
        assert_eq!(read.to_files().unwrap()[2].name, "30_gray.bin");
    }

    // A WAE shares the magic, with version 3, and an unnumbered file is no
    // font: both stay as they are.
    let mut wae_like = gray_font().to_bytes(30).unwrap();
    wae_like[12] = 3;
    let others = [
        File::new("31_sounds.bin", wae_like),
        File::new("gray.bin", gray_font().to_bytes(0).unwrap()),
    ];
    let read = DwinSet::from_files(others, device).unwrap();
    assert!(read.fonts.is_empty());
    assert_eq!(read.files.len(), 2);
}

#[test]
fn rejects_gray_fonts_that_do_not_read() {
    let device = Device::new(SCREEN);
    let font = gray_font().to_bytes(24).unwrap();
    let two = [
        File::new("24_a.bin", font.clone()),
        File::new("24_b.dzk", font.clone()),
    ];
    assert_matches!(
        DwinSet::from_files(two, device),
        Err(Error::Duplicate { first, second }) if first == "24_a.bin" && second == "24_b.dzk"
    );
    let mut damaged = font;
    damaged[19] = 2;
    assert_matches!(
        DwinSet::from_files([File::new("24_a.bin", damaged)], device),
        Err(Error::GrayFont { name, .. }) if name == "24_a.bin"
    );
}

/// A multi-size gray font of sizes 8 and 16, in `s` x 2 `s` cells, with a
/// pixel in every printable character's glyph, so that every one is drawn.
fn multi_size_gray_font() -> MultiSizeGrayFont {
    let mut font = MultiSizeGrayFont::new();
    for size in [8, 16] {
        let mut sized = GrayFont::new(size, 2 * size, GrayEncoding::Ascii, Depth::Four);
        for code in b'!'..=b'~' {
            let dot = |x, y| if (x, y) == (0, 0) { 255 } else { 0 };
            let glyph = GrayGlyph::from_fn(size, size, 2 * size, dot);
            sized.insert(code.into(), GrayChar::Glyph(glyph)).unwrap();
        }
        let space = GrayChar::Space { width: size };
        sized.insert(u16::from(b' '), space).unwrap();
        font.insert(size, sized).unwrap();
    }
    font
}

#[test]
fn reads_and_writes_gray_fonts_0_at_any_number() {
    let mut set = panel();
    set.fonts.insert(0, multi_size_gray_font().into());
    set.fonts.insert(23, multi_size_gray_font().into());

    let files = set.to_files().unwrap();
    for (file, name) in [(0, "0_gray_sizes.bin"), (23, "23_gray_sizes.bin")] {
        let found = files.iter().find(|f| f.name == name).unwrap();
        assert_eq!(found.bytes, multi_size_gray_font().to_bytes(file).unwrap());
    }
    let read = DwinSet::from_files(files, set.device).unwrap();
    assert_eq!(read, set);

    // Font0_16 saves it under any name: the header says what it is.
    let device = Device::new(SCREEN);
    let named = File::new("0_numbers.BIN", multi_size_gray_font().to_bytes(0).unwrap());
    let read = DwinSet::from_files([named], device).unwrap();
    assert_eq!(read.multi_size_gray_font(0), Some(&multi_size_gray_font()));
    assert!(read.files.is_empty());

    // A multi-size bitmap font and a gray one are both file 0.
    let two = [
        File::new("0_DWIN_ASC.HZK", multi_size_bitmap_font().to_bytes()),
        File::new(
            "0_gray_sizes.bin",
            multi_size_gray_font().to_bytes(0).unwrap(),
        ),
    ];
    assert_matches!(
        DwinSet::from_files(two, device),
        Err(Error::Duplicate { .. })
    );

    // A damaged one, and an 8-bit one, which panels draw broken.
    let good = multi_size_gray_font().to_bytes(0).unwrap();
    let mut damaged = good.clone();
    damaged[0x900] ^= 1;
    let mut eight_bit = good;
    eight_bit[14] = 1;
    for bytes in [damaged, eight_bit] {
        assert_matches!(
            DwinSet::from_files([File::new("0_gray_sizes.bin", bytes)], device),
            Err(Error::GrayFont { name, .. }) if name == "0_gray_sizes.bin"
        );
    }
}

#[test]
fn checks_controls_against_gray_fonts_0() {
    let mut set = panel();
    // Font 0: sizes 8, without '7', and 16. Font 23: size 16 in cells
    // wider than 16, as Font0_16.exe makes them.
    let mut font0 = multi_size_gray_font();
    let mut eight = font0.remove(8).unwrap();
    eight.remove(u16::from(b'7'));
    font0.insert(8, eight).unwrap();
    set.fonts.insert(0, font0.into());
    let mut wide = MultiSizeGrayFont::new();
    let mut cells = GrayFont::new(22, 32, GrayEncoding::Ascii, Depth::Four);
    for digit in b'0'..=b'9' {
        let glyph = GrayGlyph::from_fn(22, 22, 32, |x, y| if x == y { 255 } else { 0 });
        cells.insert(digit.into(), GrayChar::Glyph(glyph)).unwrap();
    }
    wide.insert(16, cells).unwrap();
    set.fonts.insert(23, wide.into());

    let number = |font, font_size, align| DataVar {
        position: Point::new(10, 10),
        data_type: DataType::U16,
        font,
        font_size,
        align,
        ..DataVar::default()
    };
    let text = |encoding, ascii_font, font, (font_width, font_height), box_h| TextVar {
        area: Area::sized(10, 300, 200, box_h),
        encoding,
        ascii_font,
        font,
        font_width,
        font_height,
        ..TextVar::default()
    };
    let home = set.controls.page_mut(0);
    // 1-3: numbers read it by font size, at any file number.
    home.display.push(number(0, 16, Align::Right).into());
    home.display.push(number(0, 8, Align::Left).into());
    home.display.push(number(0, 12, Align::Left).into());
    // 4-7: one-byte text reads its ascii_font by half its font height,
    // whatever its font, and draws no line taller than its box.
    home.display
        .push(text(Encoding::Ascii, 0, 5, (16, 32), 40).into());
    home.display
        .push(text(Encoding::Ascii, 0, 5, (12, 24), 40).into());
    home.display
        .push(text(Encoding::Ascii, 0, 5, (8, 16), 10).into());
    home.display.push(
        TextVar {
            align: TextAlign::Center,
            ..text(Encoding::Ascii, 0, 5, (20, 32), 40)
        }
        .into(),
    );
    // 8-9: Unicode text reads its font as glyphs of one size; two-byte
    // text its ASCII by half its font height.
    home.display
        .push(text(Encoding::Unicode, 0, 23, (16, 16), 40).into());
    home.display
        .push(text(Encoding::Gbk, 0, 5, (24, 24), 40).into());
    // 10-11: cells wider than the size, and a gray text.
    home.display.push(number(23, 16, Align::Right).into());
    home.display.push(gray_text(0).into());
    // 12: two-byte text whose ascii_font is no multi-size gray font reads
    // file 0 as a multi-size bitmap font, whatever file 0 holds.
    home.display
        .push(text(Encoding::Gbk, 5, 5, (24, 24), 40).into());

    assert_eq!(
        check(&set),
        [
            "warning: page 0, display control 2: font 0 draws nothing for '7' at size 8",
            "error: page 0, display control 3: font 0 is a multi-size gray font of sizes 8, 16, \
             not font_size 12, so a panel draws garbage",
            "error: page 0, display control 5: font 0 is a multi-size gray font of sizes 8, 16, \
             not half its font_height, 12, so a panel draws garbage",
            "error: page 0, display control 6: its characters are 16 high, taller than its \
             10-high box, so panels draw none of it",
            "warning: page 0, display control 7: panels align it by its font size, 20x32, but \
             font 0's size 16 cells are 16x32, so it lands off",
            "error: page 0, display control 8: font 23 is the multi-size gray font \
             23_gray_sizes.bin, which panels read by size only as the font of numbers or as a \
             text's ascii_font, but it is read as 16x16 glyphs here, so its characters would come \
             out garbled",
            "error: page 0, display control 9: font 0 is a multi-size gray font of sizes 8, 16, \
             not half its font_height, 12, so a panel draws garbage",
            "warning: page 0, display control 10: font 23's size 16 cells are 22 wide, but \
             panels align a number by its font_size, 16 a character, so it lands off",
            "error: page 0, display control 11: font 0 is 0_gray_sizes.bin, not a gray font, so \
             the text draws nothing",
            "error: page 0, display control 12: GBK text reads its ASCII from ascii_font 5 only \
             when that is a multi-size gray font, and otherwise from file 0 as a multi-size bitmap \
             font, but file 0 is 0_gray_sizes.bin, so its ASCII comes out garbled: make ascii_font \
             a multi-size gray font",
        ]
    );
}

#[test]
fn checks_the_fonts_of_gray_texts() {
    let mut set = panel();
    set.fonts.insert(24, gray_font().into());
    set.fonts.insert(30, BitmapFont::new(8, 16, 128).into());
    set.files.insert("26_dwin_gray.bin".into(), vec![0; 10]);
    // Panels draw nothing with an 8-bit gray font, or one whose glyphs
    // align right.
    set.fonts.insert(
        33,
        GrayFont::new(8, 8, GrayEncoding::Unicode, Depth::Eight).into(),
    );
    let mut right = gray_font();
    right.align = GlyphAlign::Right;
    set.fonts.insert(34, right.into());
    let home = set.controls.page_mut(0);
    home.display.push(gray_text(0).into());
    home.display.push(gray_text(40).into());
    home.display.push(gray_text(30).into());
    home.display.push(gray_text(26).into());
    home.display.push(gray_text(28).into());
    home.display.push(
        GrayTextVar {
            scale: 2,
            ..gray_text(24)
        }
        .into(),
    );
    // Only gray texts read gray fonts.
    home.display.push(
        DataVar {
            position: Point::new(10, 10),
            font: 24,
            ..DataVar::default()
        }
        .into(),
    );
    home.display.push(
        TextVar {
            area: Area::sized(10, 300, 200, 40),
            encoding: Encoding::Gbk,
            font: 24,
            font_width: 16,
            font_height: 16,
            ..TextVar::default()
        }
        .into(),
    );
    home.display.push(gray_text(33).into());
    home.display.push(gray_text(34).into());

    let diagnostics = check(&set);
    let expected = [
        "error: page 0, display control 1: font 0 is 0_DWIN_ASC.HZK, not a gray font, so the \
         text draws nothing",
        "error: page 0, display control 2: font 40 is the ICL 40.icl, not a gray font",
        "error: page 0, display control 3: font 30 is 30_8x16.bin, not a gray font, so the \
         text draws nothing",
        "warning: page 0, display control 4: font 26 is 26_dwin_gray.bin, which is not a gray \
         font degus can read",
        "warning: page 0, display control 5: font 28 is not in the set: the display reads \
         whatever its flash holds at file 28",
        "warning: page 0, display control 6: scale 2 is below 4, a quarter of the font's size, \
         the smallest DWIN's guide gives",
        "error: page 0, display control 7: font 24 is the gray font 24_gray.bin, which only gray \
         texts read",
        "error: page 0, display control 8: font 24 is the gray font 24_gray.bin, but text \
         displays read their GBK characters as bitmap glyphs, so they come out garbled or not \
         at all",
        "error: page 0, display control 9: font 33 is 8-bit, which panels draw nothing with: \
         make it 4-bit",
        "error: page 0, display control 10: font 34's glyph alignment is right, with which \
         panels draw nothing",
    ];
    for line in expected {
        assert!(
            diagnostics.contains(&line.to_owned()),
            "{line}\n{diagnostics:#?}"
        );
    }

    let mut too_large = panel();
    too_large.controls.page_mut(0).display.push(
        GrayTextVar {
            scale: 200,
            ..gray_text(0)
        }
        .into(),
    );
    let diagnostics = check(&too_large);
    let line = "error: page 0, display control 1: scale 200 is over the 127 a gray text holds";
    assert!(diagnostics.contains(&line.to_owned()), "{diagnostics:#?}");
}

#[test]
fn gray_fonts_take_their_flash() {
    // Even an empty gray font's index takes two file numbers, and file 0
    // is font 0's.
    let mut set = panel();
    set.fonts.insert(24, gray_font().into());
    set.files.insert("25_data.bin".into(), vec![1]);
    let diagnostics = check(&set);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:#?}");
    assert!(
        diagnostics[0].starts_with("error: 25_data.bin: overlaps 24_gray.bin in flash"),
        "{diagnostics:#?}"
    );

    let mut at_zero = panel();
    at_zero.fonts.insert(0, gray_font().into());
    let line = "error: font 0: file 0 is font 0's, which numbers and text read by size or width: \
                give the font another number";
    assert!(
        check(&at_zero).contains(&line.to_owned()),
        "{:#?}",
        check(&at_zero)
    );
}

#[test]
fn checks_sizes_that_share_glyphs() {
    // A filled font 0 draws every size: size 12 draws size 8's glyphs, in
    // cells 8 wide, so a right-aligned number lands off, but draws.
    let mut set = panel();
    let mut font0 = multi_size_gray_font();
    font0.fill_sizes();
    set.fonts.insert(0, font0.into());
    let number = |align| DataVar {
        position: Point::new(10, 10),
        data_type: DataType::U16,
        font_size: 12,
        align,
        ..DataVar::default()
    };
    let home = set.controls.page_mut(0);
    home.display.push(number(Align::Left).into());
    home.display.push(number(Align::Right).into());
    assert_eq!(
        check(&set),
        [
            "warning: page 0, display control 2: font 0's size 12 draws size 8's glyphs, 8 wide, \
             but panels align a number by its font_size, 12 a character, so it lands off"
        ]
    );
    // It writes no bigger than the sizes it holds.
    let files = set.to_files().unwrap();
    let font0 = files.iter().find(|f| f.name == "0_gray_sizes.bin").unwrap();
    assert_eq!(
        font0.bytes.len(),
        multi_size_gray_font().to_bytes(0).unwrap().len()
    );
}

/// CRC-32 as zlib computes it, bit by bit.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                crc >> 1 ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

#[test]
fn the_download_check_pads_files_and_lists_them() {
    let mut set = panel();
    set.files.insert("T5L51.bin".into(), vec![2; 1000]);
    set.files.insert("60_records.lib".into(), vec![3; 5000]);
    set.files.insert("22_Config.bin".into(), vec![1, 2, 3]);
    set.files.insert("notes.txt".into(), vec![4]);
    let plain = set.to_files().unwrap();
    set.download_check = true;
    let files = set.to_files().unwrap();

    let names: Vec<_> = files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "0_DWIN_ASC.HZK",
            "13TouchFile.bin",
            "14ShowFile.bin",
            "22_Config.bin",
            "32.icl",
            "40.icl",
            "48.wae",
            "60_records.lib",
            "T5L.crc",
            "T5L51.bin",
            "T5LCFG.CFG",
            "notes.txt",
        ]
    );
    let file = |name: &str| &files.iter().find(|f| f.name == name).unwrap().bytes;
    let unit = |name: &str| match name {
        "T5L51.bin" => Some(64 * 1024),
        "60_records.lib" => Some(4 * 1024),
        "T5LCFG.CFG" | "notes.txt" => None,
        _ => Some(256 * 1024),
    };
    for before in &plain {
        let after = file(&before.name);
        match unit(&before.name) {
            Some(unit) => {
                assert_eq!(after.len(), before.bytes.len().div_ceil(unit) * unit);
                assert_eq!(after[..before.bytes.len()], before.bytes);
                assert!(after[before.bytes.len()..].iter().all(|&b| b == 0xFF));
            }
            None => assert_eq!(*after, before.bytes, "{}", before.name),
        }
    }

    let check = file("T5L.crc");
    assert_eq!(check.len(), 512);
    assert_eq!(check[..4], *b"CRC\x10");
    assert_eq!(check[0x0F], 0x5A, "the code is checked");
    assert_eq!(check[0x10..0x12], [60, 2]);
    assert!(check[0x12..0x50].iter().all(|&b| b == 0));
    let slots = |name: &str| file(name).len() / (256 * 1024);
    let entries = [0, 13, 14, 22, 32, 40, 48].map(|id| {
        let name = names
            .iter()
            .find(|n| n.starts_with(&format!("{id}")))
            .unwrap();
        [id as u8, slots(name) as u8]
    });
    assert_eq!(entries[0], [0, 12], "font 0 takes files 0 to 11");
    assert_eq!(check[0x50..0x5E], *entries.as_flattened());
    assert!(check[0x5E..].iter().all(|&b| b == 0));

    // Code, LIB files, then the flash by file number.
    let mut checked = file("T5L51.bin").clone();
    checked.extend(file("60_records.lib"));
    for name in &names[..7] {
        checked.extend(file(name));
    }
    assert_eq!(check[4..8], crc32(&checked).to_be_bytes());
}

#[test]
fn the_download_check_lists_dwin_s_sample_as_dwin_does() {
    // DWIN's how-to for the check: its set and the entries of its T5L.crc.
    let mut set = DwinSet::new(Device::new(SCREEN));
    set.download_check = true;
    for (name, kb) in [
        ("0_8-16Light.bin", 105),
        ("12_HZK.BIN", 173),
        ("22_Config.bin", 129),
        ("27_8-16Bold.bin", 100),
        ("28.icl", 625),
        ("32.icl", 2923),
        ("55.icl", 1382),
        ("63.icl", 158),
        ("T5L51.bin", 56),
    ] {
        set.files.insert(name.into(), vec![0; kb * 1024 - 100]);
    }
    let files = set.to_files().unwrap();
    let check = &files.iter().find(|f| f.name == "T5L.crc").unwrap().bytes;
    let mut sample = [0; 0x150];
    sample[..4].copy_from_slice(b"CRC\x10");
    sample[0x0F] = 0x5A;
    sample[0x50..0x64].copy_from_slice(&[
        0x00, 0x01, 0x0C, 0x01, 0x0D, 0x01, 0x0E, 0x01, 0x16, 0x01, 0x1B, 0x01, 0x1C, 0x03, 0x20,
        0x0C, 0x37, 0x06, 0x3F, 0x01,
    ]);
    // The CRC is the set's own.
    sample[4..8].copy_from_slice(&check[4..8]);
    assert_eq!(check[..0x150], sample);
}

#[test]
fn the_download_check_refuses_what_it_cannot_list() {
    let checked = |files: &[&str], config: Option<Config>| {
        let mut set = DwinSet::new(Device::new(SCREEN));
        set.config = config;
        set.download_check = true;
        for name in files {
            set.files.insert((*name).into(), vec![1]);
        }
        set.to_files()
    };
    assert_matches!(
        checked(&["T5L51.bin", "DWINOS_KONG.bin"], None),
        Err(Error::DownloadCheck { name, .. }) if name == "T5L51.bin"
    );
    assert_matches!(
        checked(&["300_data.bin"], None),
        Err(Error::DownloadCheck { name, .. }) if name == "300_data.bin"
    );
    let nand = Config {
        nand_flash: Some(NandSize::Gbit1),
        ..Config::default()
    };
    assert_matches!(
        checked(&["192_video.bin"], Some(nand.clone())),
        Err(Error::DownloadCheck { name, .. }) if name == "192_video.bin"
    );
    assert!(checked(&["191_video.bin"], Some(nand)).is_ok());
    assert!(checked(&["192_video.bin"], None).is_ok(), "NOR flash");
    assert_matches!(
        checked(&["T5.CRC"], None),
        Err(Error::Duplicate { first, second }) if first == "T5.CRC" && second == "T5L.crc"
    );
}

#[test]
fn reports_a_download_check_the_set_does_not_write() {
    let mut set = panel();
    set.files.insert("T5.CRC".into(), vec![0; 512]);
    let diagnostics = check(&set);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:#?}");
    assert!(
        diagnostics[0].starts_with("error: T5.CRC: the display checks the download against it"),
        "{diagnostics:#?}"
    );
    set.download_check = true;
    let diagnostics = check(&set);
    assert_eq!(diagnostics.len(), 1, "{diagnostics:#?}");
    assert!(
        diagnostics[0].contains("as well as the T5L.crc the set writes"),
        "{diagnostics:#?}"
    );
}

#[test]
fn reads_back_a_set_with_a_download_check() {
    let dir = temp_dir("reads_back_a_set_with_a_download_check");
    let mut set = panel();
    set.download_check = true;
    set.fonts.insert(20, gray_font().into());
    set.fonts.insert(30, multi_size_gray_font().into());
    // Blank glyphs last, which aren't padding.
    let mut bitmap = BitmapFont::new(8, 16, 64);
    let mut glyph = BitmapGlyph::new(8, 16);
    glyph.set(0, 0, true);
    bitmap.set(1, glyph).unwrap();
    set.fonts.insert(50, bitmap.into());

    let written = set.write(&dir).unwrap();
    assert!(written.files.iter().any(|f| f.name == "T5L.crc"));
    assert_eq!(DwinSet::read(&dir, set.device).unwrap(), set);
}

#[test]
fn a_bitmap_font_s_last_glyphs_of_all_ink_read_as_padding() {
    let mut font = BitmapFont::new(8, 8, 2);
    let mut ink = BitmapGlyph::new(8, 8);
    for y in 0..8 {
        for x in 0..8 {
            ink.set(x, y, true);
        }
    }
    font.set(1, ink).unwrap();
    let mut set = DwinSet::new(Device::new(SCREEN));
    set.fonts.insert(50, font.into());

    // Without the check, the file is as written.
    let read = DwinSet::from_files(set.to_files().unwrap(), set.device).unwrap();
    assert_eq!(read.bitmap_font(50).unwrap().len(), 2);
    set.download_check = true;
    let read = DwinSet::from_files(set.to_files().unwrap(), set.device).unwrap();
    assert_eq!(read.bitmap_font(50).unwrap().len(), 1);
}

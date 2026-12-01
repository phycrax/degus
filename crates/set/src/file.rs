//! The names of the files in a `DWIN_SET` folder: those a set writes,
//! and what each name is to the display.

use crate::set::SLOT_SIZE;

/// The configuration file a set writes. The display reads any
/// `T5LCFG*.CFG` as its configuration.
pub const CONFIG_FILE: &str = "T5LCFG.CFG";
/// The touch control file a set writes, named as DWIN's tools name it.
/// The display reads file 13 ending in `.bin` as its touch controls.
pub const TOUCH_FILE: &str = "13TouchFile.bin";
/// The display control file a set writes, named as DWIN's tools name
/// it. The display reads file 14 ending in `.bin` as its display controls.
pub const DISPLAY_FILE: &str = "14ShowFile.bin";
/// The name a set writes a multi-size bitmap font under, as DWIN's tools
/// name it. The display stores file 0 at the start of its flash, where
/// font 0 lives.
pub const FONT0_FILE: &str = "0_DWIN_ASC.HZK";
/// The download check file a set writes when
/// [`DwinSet::download_check`](crate::DwinSet::download_check) is on. The
/// display reads any `T5*.CRC` as its download check.
pub const CHECK_FILE: &str = "T5L.crc";

/// The endings of font files, which the display takes for any font ID.
const FONT_ENDINGS: [&str; 3] = [".hzk", ".dzk", ".bin"];

const TOUCH_NUMBER: u16 = 13;
const DISPLAY_NUMBER: u16 = 14;

/// What a file of the folder is to the display.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Role {
    Config,
    /// The download check, `T5*.CRC`.
    Check,
    Touch,
    Display,
    /// File 0 ending as a font file does. A multi-size bitmap font has no
    /// header, so whether it is one is up to its length.
    Font0,
    /// A bitmap font of this file number, named as a set writes one:
    /// `<n>_<W>x<H>` and a font file's ending. The file has no header, so
    /// the name gives its glyph size.
    Font(u8),
    Icl(u8),
    Wae(u8),
    Other,
}

impl Role {
    /// The role of the file named `name`, ignoring case.
    pub(crate) fn of(name: &str) -> Self {
        let lower = name.to_ascii_lowercase();
        let number = number(name);
        let library = number.and_then(|number| u8::try_from(number).ok());
        if is_config_file(name) {
            Role::Config
        } else if is_check_file(name) {
            Role::Check
        } else if let (Some(number), true) = (library, lower.ends_with(".icl")) {
            Role::Icl(number)
        } else if let (Some(number), true) = (library, lower.ends_with(".wae")) {
            Role::Wae(number)
        } else if lower.ends_with(".bin") && number == Some(TOUCH_NUMBER) {
            Role::Touch
        } else if lower.ends_with(".bin") && number == Some(DISPLAY_NUMBER) {
            Role::Display
        } else if number == Some(0) && has_font_ending(name) {
            Role::Font0
        } else if let (Some(number), Some(_)) = (library, font_size(name)) {
            Role::Font(number)
        } else {
            Role::Other
        }
    }
}

/// Whether `name` ends as a font file does, ignoring case.
pub(crate) fn has_font_ending(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    FONT_ENDINGS.iter().any(|end| lower.ends_with(end))
}

/// The name a set writes the gray font of file number `file` under.
pub(crate) fn gray_font_name(file: u16) -> String {
    format!("{file}_gray.bin")
}

/// The name a set writes the multi-size gray font of file number `file`
/// under.
pub(crate) fn multi_size_gray_font_name(file: u16) -> String {
    format!("{file}_gray_sizes.bin")
}

/// The name a set writes a multi-size bitmap font of file number `file`
/// under: [`FONT0_FILE`] for file 0.
pub(crate) fn multi_size_bitmap_font_name(file: u16) -> String {
    format!("{file}_DWIN_ASC.HZK")
}

/// The display reads any `T5LCFG*.CFG` as its configuration.
pub(crate) fn is_config_file(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    name.starts_with("T5LCFG") && name.ends_with(".CFG")
}

/// Whether the file named `name` is a LIB file, ignoring case: the
/// display stores a numbered one in the NOR database of its chip, by ID,
/// not in the flash.
pub(crate) fn is_lib(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".lib")
}

/// The display reads any `T5*.CRC` as its download check.
pub(crate) fn is_check_file(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    name.starts_with("T5") && name.ends_with(".CRC")
}

/// The name a set writes the ICL of file number `file` under.
pub(crate) fn icl_name(file: u8) -> String {
    format!("{file}.icl")
}

/// The name a set writes the WAE of file number `file` under.
pub(crate) fn wae_name(file: u8) -> String {
    format!("{file}.wae")
}

/// The name a set writes the bitmap font of file number `file` under,
/// with its glyph size, which the file doesn't hold.
pub(crate) fn font_name(file: u16, width: u16, height: u16) -> String {
    format!("{file}_{width}x{height}.bin")
}

/// The glyph size a bitmap font's name gives, as [`font_name`] writes it:
/// the file number, `_<W>x<H>`, and a font file's ending, ignoring case.
pub(crate) fn font_size(name: &str) -> Option<(u16, u16)> {
    let lower = name.to_ascii_lowercase();
    let stem = FONT_ENDINGS
        .iter()
        .find_map(|end| lower.strip_suffix(end))?;
    let size = stem
        .trim_start_matches(|c: char| c.is_ascii_digit())
        .strip_prefix('_')?;
    let (width, height) = size.split_once('x')?;
    let parse = |digits: &str| {
        let all_digits = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
        all_digits.then(|| digits.parse().ok()).flatten()
    };
    Some((parse(width)?, parse(height)?))
}

/// A file of a `DWIN_SET` folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub name: String,
    pub bytes: Vec<u8>,
}

impl File {
    pub fn new(name: impl Into<String>, bytes: impl Into<Vec<u8>>) -> Self {
        Self {
            name: name.into(),
            bytes: bytes.into(),
        }
    }

    /// The file number: the leading decimal digits of the name, as the
    /// display reads them. `22_Config.bin` is file 22, which the display
    /// stores at 22 × 256 KB in flash.
    ///
    /// `None` when the name does not start with a digit, as `T5LCFG.CFG`
    /// does not, or the number is over 65535.
    pub fn number(&self) -> Option<u16> {
        number(&self.name)
    }

    /// How many file numbers the file takes in flash, from
    /// [`File::number`] on.
    pub fn slots(&self) -> usize {
        self.bytes.len().div_ceil(SLOT_SIZE as usize).max(1)
    }
}

/// The file number of the file named `name`; see [`File::number`].
pub(crate) fn number(name: &str) -> Option<u16> {
    let mut number: u32 = 0;
    let mut any = false;
    for digit in name.bytes().take_while(u8::is_ascii_digit) {
        number = number * 10 + u32::from(digit - b'0');
        if number > u32::from(u16::MAX) {
            return None;
        }
        any = true;
    }
    any.then_some(number as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_the_leading_digits() {
        assert_eq!(number("0021_com_calib.png"), Some(21));
        assert_eq!(number("7.jpg"), Some(7));
        assert_eq!(number("13TouchFile.bin"), Some(13));
        assert_eq!(number("65535x.png"), Some(65535));
        assert_eq!(number("0000000000012.png"), Some(12));
    }

    #[test]
    fn font_names_give_the_glyph_size() {
        assert_eq!(font_name(15, 16, 32), "15_16x32.bin");
        assert_eq!(multi_size_bitmap_font_name(0), FONT0_FILE);
        assert_eq!(font_size("15_16x32.bin"), Some((16, 32)));
        assert_eq!(font_size("9_8X16.HZK"), Some((8, 16)));
        assert_eq!(Role::of("15_16x32.bin"), Role::Font(15));
        // Not a font's size, or not a font.
        for name in [
            "15_16x.bin",
            "15_x32.bin",
            "15_16x32a.bin",
            "15_16x32.png",
            "15.bin",
        ] {
            assert_eq!(font_size(name), None, "{name}");
        }
        // File 0 is font 0's, and fonts are numbered by a byte.
        assert_eq!(Role::of("0_16x32.bin"), Role::Font0);
        assert_eq!(Role::of("300_16x32.bin"), Role::Other);
    }

    #[test]
    fn names_without_a_number_have_none() {
        assert_eq!(number("T5LCFG.CFG"), None);
        assert_eq!(number("_1.png"), None);
        assert_eq!(number("65536.png"), None);
        assert_eq!(number(""), None);
    }

    #[test]
    fn slots_round_up() {
        assert_eq!(File::new("1.bin", vec![]).slots(), 1);
        assert_eq!(File::new("1.bin", vec![0; 256 * 1024]).slots(), 1);
        assert_eq!(File::new("1.bin", vec![0; 256 * 1024 + 1]).slots(), 2);
    }
}

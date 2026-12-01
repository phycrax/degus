//! The download check: a `T5*.CRC` file has the display compute a CRC32
//! over the flash it downloaded into and show whether it matches.
//!
//! The display checks whole units of flash, such as a font's 256 KB slots,
//! not just a file's bytes. The rest of a file's last unit holds whatever
//! the flash held before, so each checked file is padded with `0xFF` to
//! whole units: the display then writes every byte it checks.

use crc::{CRC_32_ISO_HDLC, Crc};
use degus_config::Config;

use crate::error::{Error, Result};
use crate::file::{CHECK_FILE, File, is_check_file, number};
use crate::set::SLOT_SIZE;

/// The byte files are padded with, as erased flash reads.
pub(crate) const PADDING: u8 = 0xFF;

const CRC32: Crc<u32> = Crc::<u32>::new(&CRC_32_ISO_HDLC);
const MAGIC: [u8; 4] = *b"CRC\x10";
const LEN: usize = 512;
/// `0x5A` there checks the code.
const CODE_FLAG_AT: usize = 0x0F;
const CODE_FLAG: u8 = 0x5A;
/// Two-byte entries, a first ID and a count of units.
const LIBS_AT: usize = 0x10;
const MAX_LIBS: usize = 32;
const SLOTS_AT: usize = 0x50;
const MAX_SLOT_ENTRIES: usize = 128;

/// The OS CPU's 8051 code.
const CODE_UNIT: usize = 64 * 1024;
/// DWIN OS code.
const DWIN_OS_UNIT: usize = 32 * 1024;
/// A file of the NOR database.
const LIB_UNIT: usize = 4 * 1024;
/// File numbers from here on are in an added SPI NAND flash, whose units
/// are 8 MB.
const FIRST_NAND: u16 = 192;

/// The endings of the files the display stores by file number in 256 KB
/// slots, as DWIN's tools check them.
const SLOT_ENDINGS: [&str; 6] = [".bin", ".hzk", ".dzk", ".icl", ".wae", ".uic"];

/// What the display checks a file as, in the order it checks them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Area {
    /// Code, in units of this many bytes.
    Code(usize),
    /// A file of the NOR database, from this ID on, in 4 KB units.
    Lib(u16),
    /// A file of the flash, from this file number on, in 256 KB slots.
    Slot(u16),
}

impl Area {
    /// What the display checks the file named `name` as, ignoring case;
    /// `None` when it doesn't check it.
    fn of(name: &str) -> Option<Self> {
        let lower = name.to_ascii_lowercase();
        let bin = lower.ends_with(".bin");
        if bin && (lower == "t5l51.bin" || lower.contains("t5l_os")) {
            Some(Area::Code(CODE_UNIT))
        } else if bin && lower.contains("dwinos_") {
            Some(Area::Code(DWIN_OS_UNIT))
        } else if lower.ends_with(".lib") {
            number(name).map(Area::Lib)
        } else if SLOT_ENDINGS.iter().any(|end| lower.ends_with(end)) {
            number(name).map(Area::Slot)
        } else {
            None
        }
    }

    fn unit(self) -> usize {
        match self {
            Area::Code(unit) => unit,
            Area::Lib(_) => LIB_UNIT,
            Area::Slot(_) => SLOT_SIZE as usize,
        }
    }
}

/// Pads the files the display checks with `0xFF` to whole units, and adds
/// [`CHECK_FILE`] listing them, with their CRC32. `config` is the set's.
pub(crate) fn add(files: &mut Vec<File>, config: Option<&Config>) -> Result<()> {
    if let Some(file) = files.iter().find(|file| is_check_file(&file.name)) {
        return Err(Error::Duplicate {
            first: file.name.clone(),
            second: CHECK_FILE.to_owned(),
        });
    }
    let nand = config.is_some_and(|config| config.nand_flash.is_some());
    let mut checked: Vec<(Area, usize)> = files
        .iter()
        .enumerate()
        .filter_map(|(index, file)| Some((Area::of(&file.name)?, index)))
        .collect();
    checked.sort();

    let mut check = vec![0; LEN];
    check[..MAGIC.len()].copy_from_slice(&MAGIC);
    let (mut code, mut libs, mut slots) = (false, 0, 0);
    let mut digest = CRC32.digest();
    for (area, index) in checked {
        let file = &mut files[index];
        let fail = |reason| Error::DownloadCheck {
            name: file.name.clone(),
            reason,
        };
        let units = file.bytes.len().div_ceil(area.unit()).max(1);
        let count = u8::try_from(units).map_err(|_| fail("it counts up to 255 units a file"))?;
        match area {
            Area::Code(_) => {
                if code {
                    return Err(fail("it checks one code file, and the set has another"));
                }
                code = true;
                check[CODE_FLAG_AT] = CODE_FLAG;
            }
            Area::Lib(id) => {
                let id = u8::try_from(id).map_err(|_| fail("it lists IDs up to 255"))?;
                if libs == MAX_LIBS {
                    return Err(fail("it lists up to 32 LIB files"));
                }
                check[LIBS_AT + 2 * libs..][..2].copy_from_slice(&[id, count]);
                libs += 1;
            }
            Area::Slot(id) => {
                if nand && id >= FIRST_NAND {
                    return Err(fail(
                        "files from 192 on are in the SPI NAND flash the configuration adds, \
                         which the set doesn't check",
                    ));
                }
                let id = u8::try_from(id).map_err(|_| fail("it lists IDs up to 255"))?;
                if slots == MAX_SLOT_ENTRIES {
                    return Err(fail("it lists up to 128 files"));
                }
                check[SLOTS_AT + 2 * slots..][..2].copy_from_slice(&[id, count]);
                slots += 1;
            }
        }
        file.bytes.resize(units * area.unit(), PADDING);
        digest.update(&file.bytes);
    }
    check[4..8].copy_from_slice(&digest.finalize().to_be_bytes());
    files.push(File::new(CHECK_FILE, check));
    Ok(())
}

/// `bytes` without the padding of a checked file whose records are `unit`
/// bytes long: the `0xFF` past its last record that isn't all `0xFF`.
pub(crate) fn strip_padding(bytes: &[u8], unit: usize) -> &[u8] {
    if unit == 0 {
        return bytes;
    }
    let content = bytes
        .iter()
        .rposition(|&byte| byte != PADDING)
        .map_or(0, |last| last + 1);
    &bytes[..content.next_multiple_of(unit).min(bytes.len())]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_checked_by_name() {
        assert_eq!(Area::of("T5L51.bin"), Some(Area::Code(CODE_UNIT)));
        assert_eq!(
            Area::of("T5L_OS_V22_RX8130 RTC_20250618.BIN"),
            Some(Area::Code(CODE_UNIT))
        );
        assert_eq!(Area::of("DWINOS_KONG.bin"), Some(Area::Code(DWIN_OS_UNIT)));
        assert_eq!(Area::of("3_records.LIB"), Some(Area::Lib(3)));
        assert_eq!(Area::of("13TouchFile.bin"), Some(Area::Slot(13)));
        assert_eq!(Area::of("0_DWIN_ASC.HZK"), Some(Area::Slot(0)));
        assert_eq!(Area::of("32.icl"), Some(Area::Slot(32)));
        for name in [
            "T5LCFG.CFG",
            "T5L.crc",
            "T5L_UI_V47.BIN",
            "home.icl",
            "5.png",
            "7.gtf",
        ] {
            assert_eq!(Area::of(name), None, "{name}");
        }
    }

    #[test]
    fn padding_ends_at_the_last_record_that_is_not_all_ff() {
        assert_eq!(strip_padding(&[1, 2, 0xFF, 0xFF, 0xFF, 0xFF], 2), [1, 2]);
        assert_eq!(strip_padding(&[1, 0xFF, 0xFF, 0xFF, 0xFF], 2), [1, 0xFF]);
        assert_eq!(strip_padding(&[0xFF; 4], 2), [0u8; 0]);
        assert_eq!(strip_padding(&[1, 2, 3], 2), [1, 2, 3]);
        assert_eq!(strip_padding(&[1, 0xFF], 0), [1, 0xFF]);
    }
}

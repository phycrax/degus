use std::fmt;
use std::path::PathBuf;

use crate::check::Diagnostic;

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Errors produced while writing or reading a set.
///
/// `Debug` prints the same as `Display`, so that a `main` returning this
/// error shows a readable message.
#[derive(thiserror::Error)]
pub enum Error {
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    /// [`DwinSet::check`](crate::DwinSet::check) found errors. Holds every
    /// diagnostic, warnings included, and prints them all.
    #[error("{}", check_message(.0))]
    Check(Vec<Diagnostic>),
    #[error("{name}: {0}", name = crate::CONFIG_FILE)]
    Config(#[from] degus_config::Error),
    #[error(transparent)]
    Controls(#[from] degus_controls::Error),
    #[error("{file}.icl: {source}")]
    Icl {
        file: u8,
        #[source]
        source: degus_icl::Error,
    },
    #[error("{file}.wae: {source}")]
    Wae {
        file: u8,
        #[source]
        source: degus_wae::Error,
    },
    /// A bitmap font file that doesn't read: not whole glyphs of the size
    /// its name gives.
    #[error("{name}: {source}")]
    Font {
        name: String,
        #[source]
        source: degus_font::Error,
    },
    /// A gray font file that doesn't read, though it starts as one does.
    #[error("{name}: {source}")]
    GrayFont {
        name: String,
        #[source]
        source: degus_font::Error,
    },
    #[error("{name:?} is not a file name for DWIN_SET: {reason}")]
    FileName { name: String, reason: &'static str },
    #[error("{first} and {second} are the same file to the display")]
    Duplicate { first: String, second: String },
    #[error(
        "{first} and {second} overlap in flash: a file takes 256 KB per file number, so a \
         large file runs into the next numbers"
    )]
    FlashOverlap { first: String, second: String },
    /// A file ends past the device's [`flash_mb`](crate::Device::flash_mb)
    /// megabytes of flash.
    #[error(
        "{name} ends past the device's {flash_mb} MB flash: a file takes 256 KB per file \
         number, from its own number on"
    )]
    PastFlash { name: String, flash_mb: u16 },
    /// Two LIB files overlap in the NOR database of the display's chip,
    /// where it stores them by ID instead of in the flash.
    #[error(
        "{first} and {second} overlap in the NOR database: a LIB file takes 4 KB per ID, so a \
         large one runs into the next IDs"
    )]
    DatabaseOverlap { first: String, second: String },
    /// A LIB file ends past the NOR database, which holds IDs 0 to 79.
    #[error(
        "{name} ends past the NOR database, which holds LIB IDs 0 to 79: a LIB file takes 4 KB \
         per ID, from its own ID on"
    )]
    PastDatabase { name: String },
    /// A file that [`CHECK_FILE`](crate::CHECK_FILE) cannot list, with
    /// [`DwinSet::download_check`](crate::DwinSet::download_check) on.
    #[error("{name} cannot be in the download check: {reason}")]
    DownloadCheck { name: String, reason: &'static str },
}

impl fmt::Debug for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// `the set has 2 errors`, then each diagnostic on a line of its own.
fn check_message(diagnostics: &[Diagnostic]) -> String {
    let errors = diagnostics.iter().filter(|d| d.is_error()).count();
    let plural = if errors == 1 { "" } else { "s" };
    let mut message = format!("the set has {errors} error{plural}");
    for diagnostic in diagnostics {
        message.push('\n');
        message.push_str(&diagnostic.to_string());
    }
    message
}

pub(crate) fn io_error(path: impl Into<PathBuf>) -> impl FnOnce(std::io::Error) -> Error {
    let path = path.into();
    move |source| Error::Io { path, source }
}

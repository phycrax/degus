use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use degus_config::Config;
use degus_controls::Controls;
use degus_font::{BitmapFont, GrayFont, MultiSizeBitmapFont, MultiSizeGrayFont};
use degus_icl::{Chip, Icl};
use degus_wae::Wae;

use crate::check::Diagnostic;
use crate::download_check;
use crate::error::{Error, Result, io_error};
use crate::file::{
    CONFIG_FILE, DISPLAY_FILE, File, Role, TOUCH_FILE, font_name, font_size, gray_font_name,
    has_font_ending, icl_name, is_lib, multi_size_bitmap_font_name, multi_size_gray_font_name,
    number, wae_name,
};

/// The folder the display downloads from the root of its SD card.
pub const FOLDER: &str = "DWIN_SET";

/// Flash bytes per file number: the display stores file N at N × 256 KB.
pub const SLOT_SIZE: u32 = 256 * 1024;

/// Bytes per LIB ID: the display stores `N.lib` at N × 4 KB in the NOR
/// database of its chip, apart from the flash that holds the numbered
/// files.
pub(crate) const LIB_SIZE: u32 = 4 * 1024;

/// The NOR database holds LIB IDs 0 to 79.
const LIB_IDS: u64 = 80;

/// Bytes per megabyte, the unit of [`Device::flash_mb`].
const MB: u64 = 1024 * 1024;

/// A size in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Size {
    pub w: u16,
    pub h: u16,
}

impl Size {
    pub const fn new(w: u16, h: u16) -> Self {
        Self { w, h }
    }
}

/// `800x480`.
impl fmt::Display for Size {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}x{}", self.w, self.h)
    }
}

/// The display a set is made for, which its files do not record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Device {
    /// The size pages are drawn at: the panel's size, with width and
    /// height swapped when the display is rotated by 90° or 270°.
    pub screen: Size,
    /// Sets the largest icon an ICL may hold.
    pub chip: Chip,
    /// The megabytes of flash the display stores files in, which every
    /// numbered file must end within: file N takes the flash from
    /// N × [`SLOT_SIZE`] on. The size depends on the model, so `None`
    /// leaves the end unchecked.
    pub flash_mb: Option<u16>,
}

impl Device {
    /// A display with a T5L2 chip and flash of unknown size.
    pub const fn new(screen: Size) -> Self {
        Self {
            screen,
            chip: Chip::T5L2,
            flash_mb: None,
        }
    }
}

/// A font of a set, of one of the four kinds a panel reads. Which kind a
/// file is decides how a panel reads it: a gray font by its header, a
/// bitmap font by the size the control asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum Font {
    /// ASCII in sizes 4 to 255, for numbers and ASCII text. Written as
    /// `<n>_gray_sizes.bin`.
    MultiSizeGray(MultiSizeGrayFont),
    /// One size, for gray texts. Written as `<n>_gray.bin`.
    Gray(GrayFont),
    /// Glyphs of one size, with no header. Written as `<n>_<W>x<H>.bin`,
    /// the name giving the size.
    Bitmap(BitmapFont),
    /// ASCII in widths 4 to 64, with no header, which panels read by width
    /// only at file 0. Written as `<n>_DWIN_ASC.HZK`, as DWIN's tools name
    /// it.
    MultiSizeBitmap(MultiSizeBitmapFont),
}

impl Font {
    /// The name a set writes the font of file number `file` under.
    pub fn file_name(&self, file: u16) -> String {
        match self {
            Font::MultiSizeGray(_) => multi_size_gray_font_name(file),
            Font::Gray(_) => gray_font_name(file),
            Font::Bitmap(font) => font_name(file, font.width(), font.height()),
            Font::MultiSizeBitmap(_) => multi_size_bitmap_font_name(file),
        }
    }

    /// The font's file, for file number `file`, which sets where a gray
    /// font's glyphs fall in flash.
    pub fn to_bytes(&self, file: u16) -> Result<Vec<u8>> {
        let gray_error = |source| Error::GrayFont {
            name: self.file_name(file),
            source,
        };
        Ok(match self {
            Font::MultiSizeGray(font) => font.to_bytes(file).map_err(gray_error)?,
            Font::Gray(font) => font.to_bytes(file).map_err(gray_error)?,
            Font::Bitmap(font) => font.to_bytes(),
            Font::MultiSizeBitmap(font) => font.to_bytes(),
        })
    }
}

impl From<MultiSizeGrayFont> for Font {
    fn from(font: MultiSizeGrayFont) -> Self {
        Font::MultiSizeGray(font)
    }
}

impl From<GrayFont> for Font {
    fn from(font: GrayFont) -> Self {
        Font::Gray(font)
    }
}

impl From<BitmapFont> for Font {
    fn from(font: BitmapFont) -> Self {
        Font::Bitmap(font)
    }
}

impl From<MultiSizeBitmapFont> for Font {
    fn from(font: MultiSizeBitmapFont) -> Self {
        Font::MultiSizeBitmap(font)
    }
}

/// Everything in a `DWIN_SET` folder, and the display it is for.
#[derive(Debug, Clone, PartialEq)]
pub struct DwinSet {
    pub device: Device,
    /// `T5LCFG.CFG`. Without it, the display keeps the configuration it
    /// has.
    pub config: Option<Config>,
    /// Files 13 and 14: the touch and display controls of every page.
    pub controls: Controls,
    /// Fonts by file number. Without a font 0, the display keeps the font
    /// 0 it has: the one it came with, unless a download replaced it.
    pub fonts: BTreeMap<u16, Font>,
    /// Icon libraries by file number, written as `<n>.icl`.
    pub icls: BTreeMap<u8, Icl>,
    /// Audio libraries by file number, written as `<n>.wae`.
    pub waes: BTreeMap<u8, Wae>,
    /// Any other files, such as the other fonts, by name. They are written
    /// as they are.
    pub files: BTreeMap<String, Vec<u8>>,
    /// Has the display check what it downloaded: the set writes
    /// [`CHECK_FILE`](crate::CHECK_FILE), and the display shows on its
    /// download screen whether its flash matches. Needs a display kernel of
    /// V4.1 or later.
    ///
    /// The display checks whole units of flash, 256 KB for a numbered file,
    /// so the set pads each file it checks with `0xFF` to whole units: the
    /// check then doesn't depend on what the flash held before.
    pub download_check: bool,
}

/// What [`DwinSet::write`] wrote.
#[derive(Debug, Clone)]
pub struct Written {
    /// The files, in the order [`DwinSet::to_files`] gives.
    pub files: Vec<File>,
    /// The check's warnings.
    pub warnings: Vec<Diagnostic>,
}

impl DwinSet {
    /// An empty set for `device`.
    pub fn new(device: Device) -> Self {
        Self {
            device,
            config: None,
            controls: Controls::new(),
            fonts: BTreeMap::new(),
            icls: BTreeMap::new(),
            waes: BTreeMap::new(),
            files: BTreeMap::new(),
            download_check: false,
        }
    }

    /// The multi-size gray font of file number `file`, when that is the
    /// set's font there.
    pub fn multi_size_gray_font(&self, file: u16) -> Option<&MultiSizeGrayFont> {
        match self.fonts.get(&file) {
            Some(Font::MultiSizeGray(font)) => Some(font),
            _ => None,
        }
    }

    /// The gray font of file number `file`, when that is the set's font
    /// there.
    pub fn gray_font(&self, file: u16) -> Option<&GrayFont> {
        match self.fonts.get(&file) {
            Some(Font::Gray(font)) => Some(font),
            _ => None,
        }
    }

    /// The bitmap font of file number `file`, when that is the set's font
    /// there.
    pub fn bitmap_font(&self, file: u16) -> Option<&BitmapFont> {
        match self.fonts.get(&file) {
            Some(Font::Bitmap(font)) => Some(font),
            _ => None,
        }
    }

    /// The multi-size bitmap font at file 0, when that is the set's font
    /// there.
    pub fn multi_size_bitmap_font(&self) -> Option<&MultiSizeBitmapFont> {
        match self.fonts.get(&0) {
            Some(Font::MultiSizeBitmap(font)) => Some(font),
            _ => None,
        }
    }

    /// Reads the `DWIN_SET` folder in `dir`; see [`DwinSet::from_files`].
    /// Folders inside it are skipped, as the display skips them.
    pub fn read(dir: impl AsRef<Path>, device: Device) -> Result<Self> {
        let folder = dir.as_ref().join(FOLDER);
        let mut files = Vec::new();
        for entry in std::fs::read_dir(&folder).map_err(io_error(&folder))? {
            let entry = entry.map_err(io_error(&folder))?;
            let path = entry.path();
            if !entry.file_type().map_err(io_error(&path))?.is_file() {
                continue;
            }
            let name = entry
                .file_name()
                .into_string()
                .map_err(|name| Error::FileName {
                    name: name.to_string_lossy().into_owned(),
                    reason: "it is not UTF-8",
                })?;
            let bytes = std::fs::read(&path).map_err(io_error(&path))?;
            files.push(File::new(name, bytes));
        }
        Self::from_files(files, device)
    }

    /// The set that `files` make, as the display reads them:
    ///
    /// - `T5LCFG*.CFG` is the configuration;
    /// - `T5*.CRC` turns on [`DwinSet::download_check`], whose file the set
    ///   writes anew. The files it checks were padded with `0xFF`, which is
    ///   dropped where a file shows its end: ICLs, WAEs and gray fonts end
    ///   at their length fields, a multi-size bitmap font at its length, and
    ///   a bitmap font at its last glyph that isn't all `0xFF`, so a font
    ///   whose last glyphs are all ink loses them. Other files keep their
    ///   padding;
    /// - files 13 and 14 ending in `.bin` are the controls;
    /// - files ending in `.icl` and `.wae` are the libraries of their file
    ///   numbers, which are written back as `<n>.icl` and `<n>.wae`;
    /// - a numbered file with a font file's ending, `.bin`, `.hzk` or
    ///   `.dzk`, that starts as a gray font does, `DGUS_2`, is the font of
    ///   its number, whatever the rest of its name: a multi-size gray font
    ///   with version 2, a gray font with version 1;
    /// - otherwise, file 0 with a font file's ending is a multi-size bitmap
    ///   font when it is
    ///   [`MultiSizeBitmapFont::LEN`](degus_font::MultiSizeBitmapFont::LEN)
    ///   bytes long. It has no header, so a file 0 of another length goes
    ///   in [`DwinSet::files`], and [`DwinSet::check`] warns about it;
    /// - a numbered file named `<n>_<W>x<H>` with a font file's ending is
    ///   the bitmap font of its number, with glyphs of W × H;
    /// - the other files go in [`DwinSet::files`].
    ///
    /// Fonts are written back under the names [`Font`] gives.
    ///
    /// Names are matched ignoring case. Fails on two files with the same
    /// role, and on a file that does not read.
    pub fn from_files(files: impl IntoIterator<Item = File>, device: Device) -> Result<Self> {
        let mut files: Vec<(Role, File)> = files
            .into_iter()
            .map(|file| (Role::of(&file.name), file))
            .collect();
        files.sort_by(|(_, a), (_, b)| a.name.cmp(&b.name));
        // The name of the file with each role.
        let mut roles: BTreeMap<Role, &str> = BTreeMap::new();
        for (role, file) in &files {
            if *role != Role::Other
                && let Some(first) = roles.insert(*role, &file.name)
            {
                return Err(Error::Duplicate {
                    first: first.to_owned(),
                    second: file.name.clone(),
                });
            }
        }

        let mut set = DwinSet::new(device);
        let (mut touch, mut display) = (None, None);
        // The name of the font of each file number.
        let mut font_names: BTreeMap<u16, String> = BTreeMap::new();
        // The download check's files were padded to whole units of flash.
        let padded = roles.contains_key(&Role::Check);
        for (role, file) in files {
            if let Some(font) = read_font(role, &file, padded)? {
                let number = file.number().expect("fonts are numbered");
                if let Some(first) = font_names.insert(number, file.name.clone()) {
                    return Err(Error::Duplicate {
                        first,
                        second: file.name,
                    });
                }
                set.fonts.insert(number, font);
                continue;
            }
            match role {
                Role::Config => set.config = Some(Config::from_bytes(&file.bytes)?),
                Role::Check => set.download_check = true,
                Role::Touch => touch = Some(file.bytes),
                Role::Display => display = Some(file.bytes),
                Role::Icl(number) => {
                    let icl = Icl::from_bytes(&file.bytes).map_err(|source| Error::Icl {
                        file: number,
                        source,
                    })?;
                    set.icls.insert(number, icl);
                }
                Role::Wae(number) => {
                    let wae = Wae::from_bytes(&file.bytes).map_err(|source| Error::Wae {
                        file: number,
                        source,
                    })?;
                    set.waes.insert(number, wae);
                }
                Role::Font0 | Role::Font(_) | Role::Other => {
                    set.files.insert(file.name, file.bytes);
                }
            }
        }
        if touch.is_some() || display.is_some() {
            let empty = Controls::new().to_bytes()?;
            let touch = touch.unwrap_or(empty.touch);
            let display = display.unwrap_or(empty.display);
            set.controls = Controls::from_bytes(&touch, &display)?;
        }
        Ok(set)
    }

    /// Encodes every file: the numbered ones by number, then the others by
    /// name. With [`DwinSet::download_check`] on, the files the display
    /// checks are padded, and [`CHECK_FILE`](crate::CHECK_FILE) is added.
    ///
    /// Fails on a part that cannot be encoded, a bad or repeated file name,
    /// files that overlap in flash or in the NOR database, a file past the
    /// end of the device's [flash](Device::flash_mb) or of the database, and
    /// a file the download check cannot list. Unlike [`DwinSet::write`], it does not run [`DwinSet::check`].
    pub fn to_files(&self) -> Result<Vec<File>> {
        let mut files = Vec::new();
        if let Some(config) = &self.config {
            files.push(File::new(CONFIG_FILE, config.to_bytes()?));
        }
        let controls = self.controls.to_bytes()?;
        files.push(File::new(TOUCH_FILE, controls.touch));
        files.push(File::new(DISPLAY_FILE, controls.display));
        for (&file, font) in &self.fonts {
            files.push(File::new(font.file_name(file), font.to_bytes(file)?));
        }
        for (&file, icl) in &self.icls {
            let bytes = icl
                .to_bytes(file)
                .map_err(|source| Error::Icl { file, source })?;
            files.push(File::new(icl_name(file), bytes));
        }
        for (&file, wae) in &self.waes {
            let bytes = wae
                .to_bytes()
                .map_err(|source| Error::Wae { file, source })?;
            files.push(File::new(wae_name(file), bytes));
        }
        for (name, bytes) in &self.files {
            files.push(File::new(name.clone(), bytes.clone()));
        }
        if self.download_check {
            download_check::add(&mut files, self.config.as_ref())?;
        }
        let entries = files.iter().map(|file| (&*file.name, file.bytes.len()));
        let problems = layout_problems(entries, self.device.flash_mb);
        if let Some((name, problem)) = problems.into_iter().next() {
            return Err(match problem {
                LayoutProblem::Name(reason) => Error::FileName { name, reason },
                LayoutProblem::SameName(first) => Error::Duplicate {
                    first,
                    second: name,
                },
                LayoutProblem::Overlap(first) => Error::FlashOverlap {
                    first,
                    second: name,
                },
                LayoutProblem::PastFlash { flash_mb, .. } => Error::PastFlash { name, flash_mb },
                LayoutProblem::DatabaseOverlap(first) => Error::DatabaseOverlap {
                    first,
                    second: name,
                },
                LayoutProblem::PastDatabase { .. } => Error::PastDatabase { name },
            });
        }
        sort(&mut files);
        Ok(files)
    }

    /// Checks the set and, if [`DwinSet::check`] finds no errors, writes
    /// its files to `dir/DWIN_SET`, replacing that folder.
    ///
    /// Nothing of an earlier write is kept: a file left in the folder would
    /// still reach the display.
    pub fn write(&self, dir: impl AsRef<Path>) -> Result<Written> {
        let diagnostics = self.check();
        if diagnostics.iter().any(Diagnostic::is_error) {
            return Err(Error::Check(diagnostics));
        }
        let files = self.to_files()?;
        let folder = dir.as_ref().join(FOLDER);
        if folder.exists() {
            std::fs::remove_dir_all(&folder).map_err(io_error(&folder))?;
        }
        std::fs::create_dir_all(&folder).map_err(io_error(&folder))?;
        for file in &files {
            let path = folder.join(&file.name);
            std::fs::write(&path, &file.bytes).map_err(io_error(&path))?;
        }
        Ok(Written {
            files,
            warnings: diagnostics,
        })
    }
}

/// The font `file`, whose role is `role`, holds; see
/// [`DwinSet::from_files`]. `None` when it isn't a font. `padded` when the
/// set has a download check, whose files were padded with `0xFF`.
fn read_font(role: Role, file: &File, padded: bool) -> Result<Option<Font>> {
    let gray_error = |source| Error::GrayFont {
        name: file.name.clone(),
        source,
    };
    Ok(match role {
        Role::Font0 | Role::Font(_) | Role::Other if is_gray(file, MultiSizeGrayFont::VERSION) => {
            Some(Font::MultiSizeGray(
                MultiSizeGrayFont::from_bytes(&file.bytes).map_err(gray_error)?,
            ))
        }
        Role::Font0 | Role::Font(_) | Role::Other if is_gray(file, GrayFont::VERSION) => Some(
            Font::Gray(GrayFont::from_bytes(&file.bytes).map_err(gray_error)?),
        ),
        Role::Font0 if is_multi_size_bitmap(&file.bytes, padded) => Some(Font::MultiSizeBitmap(
            MultiSizeBitmapFont::from_bytes(&file.bytes[..MultiSizeBitmapFont::LEN])
                .expect("a multi-size bitmap font's length reads"),
        )),
        Role::Font(_) => {
            let (width, height) = font_size(&file.name).expect("a font's name has its size");
            let mut bytes = &file.bytes[..];
            if padded {
                let glyph_len = BitmapFont::new(width, height, 0).glyph_len();
                bytes = download_check::strip_padding(bytes, glyph_len);
            }
            let font =
                BitmapFont::from_bytes(width, height, bytes).map_err(|source| Error::Font {
                    name: file.name.clone(),
                    source,
                })?;
            Some(Font::Bitmap(font))
        }
        _ => None,
    })
}

/// Whether `bytes`, the bytes of file 0, are a multi-size bitmap font: of
/// its length, which a `padded` file passes with `0xFF`.
fn is_multi_size_bitmap(bytes: &[u8], padded: bool) -> bool {
    match bytes.get(MultiSizeBitmapFont::LEN..) {
        Some([]) => true,
        Some(rest) => padded && rest.iter().all(|&byte| byte == download_check::PADDING),
        None => false,
    }
}

/// Whether `file` is a gray font of `version`: numbered, ending as font
/// files do, and starting as gray fonts do. WAE files share the magic,
/// with another version.
pub(crate) fn is_gray(file: &File, version: u8) -> bool {
    file.number().is_some()
        && has_font_ending(&file.name)
        && file.bytes.starts_with(&GrayFont::MAGIC)
        && file.bytes.get(12) == Some(&version)
}

/// Numbered files by number, then the others by name.
fn sort(files: &mut [File]) {
    files.sort_by(|a, b| {
        let key = |file: &File| (file.number().is_none(), file.number(), file.name.clone());
        key(a).cmp(&key(b))
    });
}

/// Why a file cannot go in the folder as it is.
pub(crate) enum LayoutProblem {
    /// The name is not one an SD card holds.
    Name(&'static str),
    /// An earlier file has the same name, ignoring case as the SD card
    /// does.
    SameName(String),
    /// The file starts in the flash this earlier file takes.
    Overlap(String),
    /// The file ends past the end of the device's `flash_mb` megabytes, in
    /// file number `last`.
    PastFlash { flash_mb: u16, last: u64 },
    /// The LIB file starts in the NOR database this earlier one takes.
    DatabaseOverlap(String),
    /// The LIB file ends past the NOR database, in ID `last`.
    PastDatabase { last: u64 },
}

/// Where the display stores a numbered file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Space {
    /// The flash, 256 KB per file number.
    Flash,
    /// The NOR database of the chip, 4 KB per LIB ID.
    Database,
}

/// The problems of each file, given by name and length, in the order the
/// files come. `flash_mb` is the device's, see [`Device::flash_mb`].
pub(crate) fn layout_problems<'a>(
    files: impl IntoIterator<Item = (&'a str, usize)>,
    flash_mb: Option<u16>,
) -> Vec<(String, LayoutProblem)> {
    let files: Vec<_> = files.into_iter().collect();
    let mut problems = Vec::new();
    let mut names = BTreeMap::new();
    for &(name, _) in &files {
        if let Some(reason) = bad_name(name) {
            problems.push((name.to_owned(), LayoutProblem::Name(reason)));
        }
        if let Some(first) = names.insert(name.to_ascii_lowercase(), name) {
            problems.push((name.to_owned(), LayoutProblem::SameName(first.to_owned())));
        }
    }

    // Each numbered file's flash, or a LIB file's database, by start, files
    // with the same start in the order they came; the file reaching
    // furthest so far in a space is the one a later start runs into.
    let mut ranges: Vec<(Space, u64, u64, &str)> = files
        .iter()
        .filter_map(|&(name, len)| {
            let (space, unit) = if is_lib(name) {
                (Space::Database, LIB_SIZE)
            } else {
                (Space::Flash, SLOT_SIZE)
            };
            let start = u64::from(number(name)?) * u64::from(unit);
            Some((space, start, start + (len as u64).max(1), name))
        })
        .collect();
    ranges.sort_by_key(|&(space, start, _, _)| (space, start));
    let mut furthest: Option<(Space, u64, &str)> = None;
    for (space, start, end, name) in ranges {
        if let Some((before, reach, first)) = furthest
            && before == space
            && start < reach
        {
            let first = first.to_owned();
            let problem = match space {
                Space::Flash => LayoutProblem::Overlap(first),
                Space::Database => LayoutProblem::DatabaseOverlap(first),
            };
            problems.push((name.to_owned(), problem));
        }
        if furthest.is_none_or(|(before, reach, _)| before != space || end > reach) {
            furthest = Some((space, end, name));
        }
        match space {
            Space::Flash => {
                if let Some(flash_mb) = flash_mb
                    && end > u64::from(flash_mb) * MB
                {
                    let last = (end - 1) / u64::from(SLOT_SIZE);
                    problems.push((name.to_owned(), LayoutProblem::PastFlash { flash_mb, last }));
                }
            }
            Space::Database => {
                if end > LIB_IDS * u64::from(LIB_SIZE) {
                    let last = (end - 1) / u64::from(LIB_SIZE);
                    problems.push((name.to_owned(), LayoutProblem::PastDatabase { last }));
                }
            }
        }
    }
    problems
}

/// The last LIB ID of the NOR database.
pub(crate) const LAST_LIB_ID: u64 = LIB_IDS - 1;

/// The last file number in `flash_mb` megabytes of flash.
pub(crate) fn last_number(flash_mb: u16) -> u64 {
    (u64::from(flash_mb) * MB / u64::from(SLOT_SIZE)).saturating_sub(1)
}

/// Why `name` cannot be a file name on the SD card, if it cannot.
fn bad_name(name: &str) -> Option<&'static str> {
    if name.is_empty() || name == "." || name == ".." {
        Some("it names no file")
    } else if name.contains(['/', '\\']) {
        Some("files go in DWIN_SET itself, not in folders")
    } else if name
        .chars()
        .any(|c| c.is_control() || matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|'))
    {
        Some("an SD card cannot hold it")
    } else {
        None
    }
}

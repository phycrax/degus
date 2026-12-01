use num_enum::{IntoPrimitive, TryFromPrimitive};

use crate::error::{Error, Result};
use crate::geom::{Area, Point, get_u16, put_u16};

/// Every display record is 32 bytes.
pub(crate) const RECORD_LEN: usize = 32;
type Record = [u8; RECORD_LEN];

/// First byte of a record; 0x5F marks variables shown in a popup menu.
const MARK: u8 = 0x5A;
const POPUP_MARK: u8 = 0x5F;
const NO_SP: u16 = 0xFFFF;

/// Type byte and description length (in words) of each supported control.
const ICON: u8 = 0x00;
const ICON_LEN: u16 = 0x0A;
const DATA: u8 = 0x10;
const DATA_LEN: u16 = 0x0D;
const TEXT: u8 = 0x11;
const TEXT_LEN: u16 = 0x0D;
const GRAY_TEXT: u8 = 0x16;
const GRAY_TEXT_LEN: u16 = 0x0D;
const PROGRESS: u8 = 0x23;
const PROGRESS_LEN: u16 = 0x0D;

/// Progress bar flags in byte 26.
const SHOW_RATE: u8 = 0x80;
const NO_FILL: u8 = 0x02;
const NO_BORDER: u8 = 0x01;

/// Bytes available for a data variable's unit string.
const UNIT_MAX: usize = 11;

/// The largest scale of a gray text, which takes 7 bits.
pub const MAX_SCALE: u8 = 0x7F;

/// A display control. Only the controls used so far are supported.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Display {
    /// "Variable icon" (`5A 00`): shows the icon matching a VP value.
    Icon(IconVar),
    /// "Data variable" (`5A 10`): shows a VP as a number.
    Data(DataVar),
    /// "Text display" (`5A 11`): shows a text stored in VPs.
    Text(TextVar),
    /// "DGUSII Text" (`5A 16`): shows a text stored in VPs with a gray
    /// font, which smooths its edges.
    GrayText(GrayTextVar),
    /// "Progress bar" (`5A 23`): fills a box in proportion to a VP.
    Progress(ProgressBar),
    /// A record read from a file that the types above do not model: a
    /// control of another type, or one whose settings they cannot hold. It
    /// is written back as it is.
    Unknown([u8; RECORD_LEN]),
}

impl From<IconVar> for Display {
    fn from(icon: IconVar) -> Self {
        Self::Icon(icon)
    }
}

impl From<DataVar> for Display {
    fn from(data: DataVar) -> Self {
        Self::Data(data)
    }
}

impl From<TextVar> for Display {
    fn from(text: TextVar) -> Self {
        Self::Text(text)
    }
}

impl From<GrayTextVar> for Display {
    fn from(text: GrayTextVar) -> Self {
        Self::GrayText(text)
    }
}

impl From<ProgressBar> for Display {
    fn from(bar: ProgressBar) -> Self {
        Self::Progress(bar)
    }
}

/// A variable icon: VP values `val_min..=val_max` select icons
/// `icon_min..=icon_max` from an ICL library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconVar {
    pub vp: u16,
    /// Description pointer: a VP the firmware mirrors this record to, so it
    /// can be changed at runtime.
    pub sp: Option<u16>,
    /// Show the variable in a popup menu.
    pub popup_menu: bool,
    pub position: Point,
    pub val_min: u16,
    pub val_max: u16,
    pub icon_min: u16,
    pub icon_max: u16,
    /// ICL file ID holding the icons.
    pub icon_lib: u8,
    /// Draw the icon's background instead of keying it out.
    pub show_background: bool,
    pub layer_mode: LayerMode,
    /// Icon brightness, 0-255 (the editor's percentage × 255 / 100).
    pub icon_brightness: u8,
    /// Background brightness, 0-255.
    pub background_brightness: u8,
    /// Background filter strength ("Filter Set").
    pub filter: u8,
}

impl Default for IconVar {
    fn default() -> Self {
        Self {
            vp: 0,
            sp: None,
            popup_menu: false,
            position: Point::default(),
            val_min: 0,
            val_max: 0,
            icon_min: 0,
            icon_max: 0,
            icon_lib: 0,
            show_background: false,
            layer_mode: LayerMode::default(),
            icon_brightness: 0,
            background_brightness: 0,
            filter: 0x3F,
        }
    }
}

/// How an icon is layered over the page ("Background transparent Mode").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, IntoPrimitive, TryFromPrimitive)]
#[repr(u8)]
pub enum LayerMode {
    #[default]
    Overlay = 0,
    OverlayMode1 = 2,
    OverlayMode2 = 3,
}

/// A data variable: a VP shown as a decimal number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataVar {
    pub vp: u16,
    /// Description pointer; see [`IconVar::sp`].
    pub sp: Option<u16>,
    pub popup_menu: bool,
    pub position: Point,
    /// RGB565 text colour.
    pub color: u16,
    /// Font library ID.
    pub font: u8,
    /// Character width in pixels.
    pub font_size: u8,
    pub align: Align,
    /// The editor's "auto adjust character spacing" sets
    /// [`Spacing::Proportional`].
    pub spacing: Spacing,
    /// Draw leading zeros ("Display Invalid Zero").
    pub leading_zeros: bool,
    pub integer_digits: u8,
    pub decimal_digits: u8,
    pub data_type: DataType,
    /// Unit drawn after the number, ASCII, at most 11 bytes.
    pub unit: String,
}

impl Default for DataVar {
    fn default() -> Self {
        Self {
            vp: 0,
            sp: None,
            popup_menu: false,
            position: Point::default(),
            color: 0,
            font: 0,
            font_size: 8,
            align: Align::default(),
            spacing: Spacing::Cells,
            leading_zeros: false,
            integer_digits: 2,
            decimal_digits: 0,
            data_type: DataType::default(),
            unit: String::new(),
        }
    }
}

/// Alignment of a data variable around its position, or of a gray text in
/// its box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, IntoPrimitive, TryFromPrimitive)]
#[repr(u8)]
pub enum Align {
    #[default]
    Left = 0,
    Right = 1,
    Center = 2,
}

/// How characters follow one another along a line.
///
/// Data variables, text displays and gray texts each keep this in bit 7
/// of a byte, but a text display's bit means the opposite of a gray
/// text's: a panel draws a text display in cells when it is clear and a
/// gray text in cells when it is set. DWIN's guide describes the text
/// display's bit the wrong way round (§7.13.1); its editor's checkbox has it
/// right. `char_spacing` adds to the advance either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spacing {
    /// Each character takes a whole cell of the font, its glyph at the
    /// cell's left.
    Cells,
    /// Each character takes its glyph's own width.
    Proportional,
}

/// How a data variable reads its VP.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, IntoPrimitive, TryFromPrimitive)]
#[repr(u8)]
pub enum DataType {
    /// Signed 16-bit.
    #[default]
    I16 = 0,
    /// Signed 32-bit, two VPs.
    I32 = 1,
    /// The VP's high byte, unsigned.
    HighByte = 2,
    /// The VP's low byte, unsigned.
    LowByte = 3,
    /// Signed 64-bit, four VPs.
    I64 = 4,
    U16 = 5,
    U32 = 6,
    F32 = 7,
    F64 = 8,
}

/// A text display: text stored from `vp` on, drawn inside `area`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextVar {
    pub vp: u16,
    /// Description pointer; see [`IconVar::sp`].
    pub sp: Option<u16>,
    pub popup_menu: bool,
    /// The text box.
    pub area: Area,
    /// RGB565 text colour.
    pub color: u16,
    /// Maximum text length in bytes.
    pub length: u16,
    pub encoding: Encoding,
    /// The font of ASCII characters, in one-byte and two-byte text alike,
    /// read by size at half `font_height`, when it is a multi-size gray
    /// font. Otherwise one-byte text reads them from `font`, and two-byte
    /// text from file 0 as a multi-size bitmap font, whatever this names.
    pub ascii_font: u8,
    /// The font of everything else, read as glyphs of `font_width` ×
    /// `font_height`.
    pub font: u8,
    pub font_width: u8,
    pub font_height: u8,
    pub align: TextAlign,
    pub vertical_align: VerticalAlign,
    /// The editor's "adjust character spacing" sets
    /// [`Spacing::Proportional`].
    pub spacing: Spacing,
    pub char_spacing: u8,
    pub line_spacing: u8,
}

impl Default for TextVar {
    fn default() -> Self {
        Self {
            vp: 0,
            sp: None,
            popup_menu: false,
            area: Area::default(),
            color: 0,
            length: 2,
            encoding: Encoding::default(),
            ascii_font: 0,
            font: 0,
            font_width: 8,
            font_height: 8,
            align: TextAlign::default(),
            vertical_align: VerticalAlign::default(),
            spacing: Spacing::Cells,
            char_spacing: 0,
            line_spacing: 0,
        }
    }
}

/// A gray text ("DGUSII Text", DWIN's guide §7.18): text stored from `vp`
/// on, drawn inside `area` with the gray font of file `font`. The font's
/// glyphs carry 16 or 256 levels of coverage, so their edges blend into
/// the page. The font says which encoding the text is in. The display needs
/// kernel V45 or later.
///
/// The default is a new editor control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrayTextVar {
    pub vp: u16,
    /// Description pointer; see [`IconVar::sp`].
    pub sp: Option<u16>,
    pub popup_menu: bool,
    /// The text box.
    pub area: Area,
    /// RGB565 text colour.
    pub color: u16,
    /// Maximum text length in bytes.
    pub length: u16,
    /// File number of the gray font.
    pub font: u16,
    /// The size the glyphs are drawn at, in sixteenths of the font's: 16
    /// draws them as they are. At most [`MAX_SCALE`]. The editor shows it
    /// as a percentage, `scale × 100 / 16`.
    pub scale: u8,
    pub spacing: Spacing,
    pub char_spacing: u8,
    pub line_spacing: u8,
    /// Right and centred alignment work for a single line only.
    pub align: Align,
}

impl Default for GrayTextVar {
    fn default() -> Self {
        Self {
            vp: 0,
            sp: None,
            popup_menu: false,
            area: Area::default(),
            color: 0,
            length: 2,
            font: 0,
            scale: 16,
            spacing: Spacing::Proportional,
            char_spacing: 0,
            line_spacing: 0,
            align: Align::default(),
        }
    }
}

/// Character encoding of a text display.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, IntoPrimitive, TryFromPrimitive)]
#[repr(u8)]
pub enum Encoding {
    /// One byte per character.
    #[default]
    Ascii = 0,
    Gb2312 = 1,
    Gbk = 2,
    Big5 = 3,
    ShiftJis = 4,
    /// UTF-16, big-endian.
    Unicode = 5,
}

/// Horizontal alignment of a text display.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, IntoPrimitive, TryFromPrimitive)]
#[repr(u8)]
pub enum TextAlign {
    #[default]
    Left = 0,
    Right = 1,
    Center = 2,
    RightToLeft = 3,
}

/// Vertical alignment of a text display.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, IntoPrimitive, TryFromPrimitive)]
#[repr(u8)]
pub enum VerticalAlign {
    #[default]
    Top = 0,
    Center = 1,
}

/// A progress bar: fills `area` in proportion to the VP value between
/// `val_min` and `val_max`. The default is a new editor control, which has
/// neither border nor background.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProgressBar {
    pub vp: u16,
    /// Description pointer; see [`IconVar::sp`].
    pub sp: Option<u16>,
    /// The bar's box.
    pub area: Area,
    /// Value shown as an empty bar.
    pub val_min: i16,
    /// Value shown as a full bar.
    pub val_max: i16,
    pub data_type: BarDataType,
    /// Which way the bar grows.
    pub direction: BarDirection,
    /// RGB565 colour of the filled part.
    pub bar_color: u16,
    /// RGB565 border colour.
    pub border_color: u16,
    /// RGB565 colour of the empty part.
    pub background_color: u16,
    /// Draw a border in `border_color`.
    pub show_border: bool,
    /// Fill the empty part with `background_color`.
    pub fill_background: bool,
    /// The editor's "rate addr": sets the "show rate" flag with this VP.
    pub rate_vp: Option<u16>,
}

/// How a progress bar reads its VP.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, IntoPrimitive, TryFromPrimitive)]
#[repr(u8)]
pub enum BarDataType {
    /// Signed 16-bit.
    #[default]
    I16 = 0,
    /// The VP's high byte, unsigned.
    HighByte = 1,
    /// The VP's low byte, unsigned.
    LowByte = 2,
}

/// The direction a progress bar grows in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, IntoPrimitive, TryFromPrimitive)]
#[repr(u8)]
pub enum BarDirection {
    #[default]
    Right = 0,
    Left = 1,
    Up = 2,
    Down = 3,
}

impl Display {
    /// The record of display control `index` of `page`.
    pub(crate) fn encode(&self, page: u16, index: usize) -> Result<Record> {
        Ok(match self {
            Display::Icon(icon) => {
                let mut r = header(ICON, ICON_LEN, icon.sp, icon.popup_menu);
                put_u16(&mut r, 6, icon.vp);
                icon.position.write(&mut r, 8);
                put_u16(&mut r, 12, icon.val_min);
                put_u16(&mut r, 14, icon.val_max);
                put_u16(&mut r, 16, icon.icon_min);
                put_u16(&mut r, 18, icon.icon_max);
                r[20] = icon.icon_lib;
                r[21] = icon.show_background.into();
                r[22] = icon.layer_mode.into();
                r[23] = icon.icon_brightness;
                r[24] = icon.background_brightness;
                r[25] = icon.filter;
                r
            }
            Display::Data(data) => {
                let unit = data.unit.as_bytes();
                if unit.len() > UNIT_MAX || !data.unit.is_ascii() {
                    return Err(Error::Unit {
                        page,
                        index,
                        unit: data.unit.clone(),
                    });
                }
                let mut r = header(DATA, DATA_LEN, data.sp, data.popup_menu);
                put_u16(&mut r, 6, data.vp);
                data.position.write(&mut r, 8);
                put_u16(&mut r, 12, data.color);
                r[14] = data.font;
                r[15] = data.font_size;
                r[16] = u8::from(data.spacing == Spacing::Proportional) << 7
                    | u8::from(data.leading_zeros) << 6
                    | u8::from(data.align);
                r[17] = data.integer_digits;
                r[18] = data.decimal_digits;
                r[19] = data.data_type.into();
                r[20] = unit.len() as u8;
                r[21..21 + unit.len()].copy_from_slice(unit);
                r
            }
            Display::Text(text) => {
                let mut r = header(TEXT, TEXT_LEN, text.sp, text.popup_menu);
                put_u16(&mut r, 6, text.vp);
                text.area.top_left.write(&mut r, 8);
                put_u16(&mut r, 12, text.color);
                text.area.write(&mut r, 14);
                put_u16(&mut r, 22, text.length);
                r[24] = text.ascii_font;
                r[25] = text.font;
                r[26] = text.font_width;
                r[27] = text.font_height;
                r[28] = u8::from(text.spacing == Spacing::Proportional) << 7
                    | u8::from(text.align) << 5
                    | u8::from(text.vertical_align) << 4
                    | u8::from(text.encoding);
                r[29] = text.char_spacing;
                r[30] = text.line_spacing;
                r
            }
            Display::GrayText(text) => {
                if text.scale > MAX_SCALE {
                    return Err(Error::Scale {
                        page,
                        index,
                        scale: text.scale,
                    });
                }
                let mut r = header(GRAY_TEXT, GRAY_TEXT_LEN, text.sp, text.popup_menu);
                put_u16(&mut r, 6, text.vp);
                text.area.top_left.write(&mut r, 8);
                put_u16(&mut r, 12, text.color);
                text.area.write(&mut r, 16);
                put_u16(&mut r, 24, text.length);
                put_u16(&mut r, 26, text.font);
                r[28] = u8::from(text.spacing == Spacing::Cells) << 7 | text.scale;
                r[29] = text.char_spacing;
                r[30] = text.line_spacing;
                r[31] = text.align.into();
                r
            }
            Display::Progress(bar) => {
                let mut r = header(PROGRESS, PROGRESS_LEN, bar.sp, false);
                put_u16(&mut r, 6, bar.vp);
                bar.area.write(&mut r, 8);
                put_u16(&mut r, 16, bar.border_color);
                put_u16(&mut r, 18, bar.bar_color);
                put_u16(&mut r, 20, bar.background_color);
                put_u16(&mut r, 22, bar.val_max.cast_unsigned());
                put_u16(&mut r, 24, bar.val_min.cast_unsigned());
                r[26] = if bar.rate_vp.is_some() { SHOW_RATE } else { 0 }
                    | if bar.fill_background { 0 } else { NO_FILL }
                    | if bar.show_border { 0 } else { NO_BORDER };
                r[27] = bar.direction.into();
                r[28] = bar.data_type.into();
                put_u16(&mut r, 30, bar.rate_vp.unwrap_or(0));
                r
            }
            Display::Unknown(record) => *record,
        })
    }

    /// The control a record holds; [`Display::Unknown`] unless one of the
    /// other types holds every setting.
    pub(crate) fn decode(r: &Record) -> Self {
        Self::decode_known(r).unwrap_or(Display::Unknown(*r))
    }

    fn decode_known(r: &Record) -> Option<Self> {
        let popup_menu = match r[0] {
            MARK => false,
            POPUP_MARK => true,
            _ => return None,
        };
        let sp = Some(get_u16(r, 2)).filter(|&sp| sp != NO_SP);
        let vp = get_u16(r, 6);
        Some(match (r[1], get_u16(r, 4)) {
            (ICON, ICON_LEN) => Display::Icon(IconVar {
                vp,
                sp,
                popup_menu,
                position: Point::read(r, 8),
                val_min: get_u16(r, 12),
                val_max: get_u16(r, 14),
                icon_min: get_u16(r, 16),
                icon_max: get_u16(r, 18),
                icon_lib: r[20],
                show_background: flag(r[21])?,
                layer_mode: LayerMode::try_from(r[22]).ok()?,
                icon_brightness: r[23],
                background_brightness: r[24],
                filter: r[25],
            }),
            (DATA, DATA_LEN) => {
                let unit_len = usize::from(r[20]);
                if unit_len > UNIT_MAX {
                    return None;
                }
                let unit = &r[21..21 + unit_len];
                Display::Data(DataVar {
                    vp,
                    sp,
                    popup_menu,
                    position: Point::read(r, 8),
                    color: get_u16(r, 12),
                    font: r[14],
                    font_size: r[15],
                    align: Align::try_from(r[16] & 0x3F).ok()?,
                    spacing: spacing(r[16], Spacing::Proportional),
                    leading_zeros: r[16] & 0x40 != 0,
                    integer_digits: r[17],
                    decimal_digits: r[18],
                    data_type: DataType::try_from(r[19]).ok()?,
                    unit: String::from_utf8(unit.to_vec())
                        .ok()
                        .filter(|u| u.is_ascii())?,
                })
            }
            (TEXT, TEXT_LEN) => Display::Text(TextVar {
                vp,
                sp,
                popup_menu,
                area: Area::read(r, 14),
                color: get_u16(r, 12),
                length: get_u16(r, 22),
                encoding: Encoding::try_from(r[28] & 0x0F).ok()?,
                ascii_font: r[24],
                font: r[25],
                font_width: r[26],
                font_height: r[27],
                align: TextAlign::try_from(r[28] >> 5 & 0x03).ok()?,
                vertical_align: VerticalAlign::try_from(r[28] >> 4 & 0x01).ok()?,
                spacing: spacing(r[28], Spacing::Proportional),
                char_spacing: r[29],
                line_spacing: r[30],
            }),
            (GRAY_TEXT, GRAY_TEXT_LEN) => {
                let area = Area::read(r, 16);
                // The position is the box's top left corner, and bytes 14
                // and 15 are unused.
                if Point::read(r, 8) != area.top_left || r[14..16] != [0, 0] {
                    return None;
                }
                Display::GrayText(GrayTextVar {
                    vp,
                    sp,
                    popup_menu,
                    area,
                    color: get_u16(r, 12),
                    length: get_u16(r, 24),
                    font: get_u16(r, 26),
                    scale: r[28] & MAX_SCALE,
                    spacing: spacing(r[28], Spacing::Cells),
                    char_spacing: r[29],
                    line_spacing: r[30],
                    align: Align::try_from(r[31]).ok()?,
                })
            }
            (PROGRESS, PROGRESS_LEN) if !popup_menu => {
                let flags = r[26];
                if flags & !(SHOW_RATE | NO_FILL | NO_BORDER) != 0 {
                    return None;
                }
                Display::Progress(ProgressBar {
                    vp,
                    sp,
                    area: Area::read(r, 8),
                    val_min: get_u16(r, 24).cast_signed(),
                    val_max: get_u16(r, 22).cast_signed(),
                    data_type: BarDataType::try_from(r[28]).ok()?,
                    direction: BarDirection::try_from(r[27]).ok()?,
                    bar_color: get_u16(r, 18),
                    border_color: get_u16(r, 16),
                    background_color: get_u16(r, 20),
                    show_border: flags & NO_BORDER == 0,
                    fill_background: flags & NO_FILL == 0,
                    rate_vp: (flags & SHOW_RATE != 0).then(|| get_u16(r, 30)),
                })
            }
            _ => return None,
        })
    }
}

/// A byte that is 0 or 1.
fn flag(byte: u8) -> Option<bool> {
    match byte {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// The spacing in bit 7 of `byte`, `set` when the bit is set.
fn spacing(byte: u8, set: Spacing) -> Spacing {
    match (byte & 0x80 != 0, set) {
        (true, set) => set,
        (false, Spacing::Cells) => Spacing::Proportional,
        (false, Spacing::Proportional) => Spacing::Cells,
    }
}

fn header(kind: u8, len: u16, sp: Option<u16>, popup_menu: bool) -> Record {
    let mut r = [0; RECORD_LEN];
    r[0] = if popup_menu { POPUP_MARK } else { MARK };
    r[1] = kind;
    put_u16(&mut r, 2, sp.unwrap_or(NO_SP));
    put_u16(&mut r, 4, len);
    r
}

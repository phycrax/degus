# degus

Build DWIN T5L display panels from Rust.

Are you tired of using DisGUSting UI editor tools?

- Booting Windows to move a button three pixels to the left?
- Drawing every control by hand, then fixing its coordinates in a property
  panel?
- Dealing with binary files, not even being able to review?
- Nothing to stop an icon library from running into your sound library in
  flash?
- Repeatedly clicking the same settings and waiting for that damn ICL generation?

There has to be a better way. Why spend ATP when you can spend electricity?
Your agent already writes the firmware. Now, with degus, it builds the panel too.

degus replaces the clicking with code. Your panel is a small Rust program
beside its images and sounds: it describes the pages, their controls and
the libraries, and degus writes the `DWIN_SET` folder the display downloads.
The compiler and degus's check catch mistakes before the display does, and
every change shows up in a diff.

## How a project fits together

A typical product has three crates:

- **`ui`**, shared by the other two: page IDs, VP addresses, icon IDs and
  the types behind them. It needs no degus crate, at most `serde` for the
  types the firmware sends, so it builds for the firmware too.
- **The panel**, a program depending on `ui` and `degus-set`. It builds
  the icon and audio libraries from images and sounds, places the controls
  on the pages, checks the result and writes `DWIN_SET`.
- **The firmware**, depending on `ui` and `degus-driver`, which talks to
  the display over its UART.

Because both sides take their VPs from `ui`, the panel and the firmware
cannot disagree about them.

## Install

degus is not on crates.io yet:

```sh
cargo add degus-set --git https://github.com/phycrax/degus
```

The panel program runs with `cargo run`. Copy the `DWIN_SET` folder it
writes to an SD card and download it to the display.

## What degus does

- A `DwinSet` holds everything in `DWIN_SET`: the configuration, the touch
  and display controls of every page, the icon and audio libraries, the
  fonts by file number, of all four kinds, and any other files.
- `DwinSet::check` reports problems by location: controls off the screen,
  icons and libraries a control names but the set lacks, pages without
  a background, icons too large for the chip, files that run into each
  other in flash, font sizes that controls ask for but their font lacks,
  fonts a control reads at another glyph size than theirs, characters too
  tall for their text box, fonts whose cells make aligned numbers and text
  land off, digits a font doesn't draw, gray texts whose font is not a gray
  font, and more. It goes by what a panel reads each control's characters
  from, which `DwinSet::number_font` and `DwinSet::text_font` also say.
- `DwinSet::write` checks the set, refuses it on errors and writes the
  folder.
- With `DwinSet::download_check` on, it also writes `T5L.crc`: the display
  then checks its flash against a CRC32 after the SD download and shows
  `OK` or `NG`, from kernel V4.1 on. The files it checks are padded with
  `0xFF` to whole units of flash, as DWIN's tools pad them, so the result
  doesn't depend on what the flash held before.
- `DwinSet::read` reads a folder back, including one made by DWIN's tools.

The formats it writes, and reads back:

- ICL image libraries, from PNG, BMP, JPEG and GIF;
- WAE audio libraries, from WAV, MP3, FLAC and Ogg Vorbis;
- Touch (13) and Display (14) control files, with these controls for now:
  return key code, basic touch, data input, variable icon, data variable,
  text display, DGUSII text and progress bar. Other controls in files made
  by DWIN's tools are kept as they are;
- panel configuration, `T5LCFG.CFG`;
- fonts of all four kinds, [below](#fonts). degus draws the two gray kinds
  from a TrueType or OpenType font.

Other DGUS controls and the two-byte fonts (GB2312, GBK) are TODO, tokens
are welcome.

## Fonts

A panel has four kinds of font, in two families. A control names a font by
its file number, and how the panel reads that file depends on the control
and on the kind of font it finds there. All of this was worked out on a
panel whose kernel reports DGUS 112 and OS 16; another kernel may differ.
DWIN's tools make both multi-size kinds as "font 0" (`Font0_16.exe`,
`DW_0Font.exe`), the file panels read by default, but only the bitmap one
has to be there.

| | Multi-size gray font | Gray font | Multi-size bitmap font | Bitmap font |
|---|---|---|---|---|
| In degus | `MultiSizeGrayFont` | `GrayFont` | `MultiSizeBitmapFont` | `BitmapFont` |
| File | `DGUS_2` version 2 | `DGUS_2` version 1 | no header | no header |
| Pixels | 16 levels | 16 levels (256 draw nothing) | 1 bit | 1 bit |
| Characters | printable ASCII | ASCII, GB2312, GBK, Shift JIS or Unicode | codes 0 to 127 | from code 0, in any encoding |
| Sizes | any of 4 to 255, sharing glyphs or not | one, which DGUSII text scales | every width from 4 to 64 | one |
| File number | any | any | 0 only | any |
| Read by | numbers and ASCII text | DGUSII text only | numbers, and the ASCII of two-byte text | numbers and text, at one size; never as an ASCII font |
| degus | draws, reads and writes | draws Unicode and ASCII fonts, reads and writes | draws, reads and writes | draws them by Unicode code, reads and writes |
| DWIN's tool | `Font0_16.exe` | `fontbit4.exe`, UnicodeGrayFont | `DW_0Font.exe`, `fontLibrary.exe` | `fontLibrary.exe` |

What each control reads from each kind, numbers being data variables and
data inputs:

| Control | Multi-size gray font | Gray font | Multi-size bitmap font | Bitmap font |
|---|---|---|---|---|
| Numbers: `font`, `font_size` *s* | size *s* | garbage | width *s* | glyphs of *s* × 2*s* |
| Text, one byte | through `ascii_font`, size `font_height` / 2 | garbage or nothing | garbled | through `font`, glyphs of `font_width` × `font_height` |
| Text, two bytes: the ASCII, through `ascii_font` | size `font_height` / 2 | file 0 read instead | at file 0, width `font_height` / 2 | file 0 read instead |
| Text, two bytes: the rest, through `font` | n/a | garbage or nothing | n/a | glyphs of `font_width` × `font_height`, by the encoding's index |
| Text, Unicode: `font` | garbage | garbage | garbage | glyphs of `font_width` × `font_height`, by UTF-16 unit |
| DGUSII text: `font`, `scale` | nothing | its size × `scale` / 16 | nothing | nothing |

- Text draws its ASCII from a multi-size gray font only when its
  `ascii_font` is one, at half its font height. Otherwise one-byte text
  reads `font` as glyphs of one size, and two-byte text (GB2312, GBK,
  BIG5, Shift JIS) reads file 0 as a multi-size bitmap font, whatever its
  `ascii_font` names and whatever file 0 holds. `ascii_font` is 0 by
  default, so with a multi-size gray font at file 0, text draws its ASCII
  from it whatever its `font`.
- Sizes of a multi-size gray font can share glyphs: the file holds them
  once. The one panels come with at file 0 names every size from 4 to 255
  so, in 17 blocks of glyphs; degus reads it and writes it back byte for
  byte. `MultiSizeGrayFont::fill_sizes` does the same with the sizes a
  font has, at no cost in flash: a size drawn with another's glyphs lands
  a little off, but no size draws garbage.
- A size a multi-size gray font lacks draws garbage, and so does a bitmap
  font read at another size than its own. `DwinSet::check` reports both.
- A code a gray font has no entry for draws nothing and takes no room. A
  multi-size gray font's space takes a whole cell whatever its entry says.
  In DGUSII text, a line feed moves down a line in the same column and a
  carriage return back to the start of the line, if the font has entries
  for them.
- Panels ignore a gray font's CRC, length and glyph count, and draw
  nothing with a gray font whose glyph alignment byte is 2 (right).

What they take in flash, a file number being 256 KB:

| Kind | Bytes | For example |
|---|---|---|
| Multi-size gray font, as degus draws it | 2,048, then 1,280 + 94 × *s*² for each size *s* | size 16: 25 KB; size 32: 95 KB; size 64: 377 KB; sizes 16, 24, 32 and 48: 389 KB, 2 file numbers; every size from 4 to 64: 8.1 MB, 33 file numbers |
| Gray font, Unicode | 320 KB of index, then ⌈*W*/2⌉ × *H* for each glyph at 16 levels | 100 characters at 24 × 24: 348 KB; the 7,445 characters of GB2312 at 24 × 24: 2.4 MB |
| Multi-size bitmap font | 3,082,752, always: 2.9 MB, file numbers 0 to 11 | width 16 takes 8 KB of it; width 32, 32 KB; width 64, 128 KB |
| Bitmap font | *H* × ⌈*W*/8⌉ for each code | ASCII at 16 × 32: 8 KB; at 16 × 16, GB2312: 276 KB; GBK: 748 KB; Unicode: 2.0 MB |

A glyph at 16 levels takes four times the bytes of a 1-bit one, but a
multi-size gray font holds only the sizes a set uses: numbers in four
sizes take 389 KB, where a multi-size bitmap font always takes 2.9 MB.

| Kind | Good | Bad |
|---|---|---|
| Multi-size gray font | Smooth edges, in the controls most sets use: data variables, data inputs and text. Holds only the sizes a set uses. Works at any file number, so a set can have several, such as a bold one for headings. In cells of *s* × 2*s*, as degus draws them, aligned numbers and text land exactly. | ASCII only. Every size is drawn on its own, and a size it lacks draws garbage, unless it shares another size's glyphs and lands a little off. Panels draw it at 16 levels: an 8-bit one comes out broken. `Font0_16.exe` makes cells wider than *s*, which push right-aligned numbers left and make centred text drift. |
| Gray font | Smooth edges, and any character of the Basic Multilingual Plane: CJK, symbols, accents. Laid out by the glyphs' own widths, so alignment is always exact. `scale` draws it larger or smaller. | Only DGUSII text reads it, which needs kernel V45 or later, and only 4-bit, aligned left. A two-byte or Unicode index takes 320 KB before the first glyph. |
| Multi-size bitmap font | Every width from 4 to 64 in one file, in the fewest bytes a glyph. | Jagged. Always 2.9 MB, at file 0 only, and stops at width 64. One-byte text reads it garbled. |
| Bitmap font | GB2312, GBK and Unicode text without DGUSII text. | Jagged. One size a file: a control that asks for another size reads garbage. Never the ASCII of two-byte text. degus draws them by Unicode code, for one-byte and Unicode text, not by the index two-byte text reads. |

For a new set: a multi-size gray font in the sizes the pages read, at
file 0 so controls find it by default, for numbers and ASCII text; gray
fonts and DGUSII text for anything past ASCII. A bitmap font is only for
what no gray font serves: Unicode text displays, or a panel too old for
DGUSII text.

## Simulating the display

`degus-sim` runs a `DwinSet`, one built in Rust or one read from a
`DWIN_SET` folder, without a display. It takes the host's UART bytes,
touches and time, and gives back the display's answers and uploads, the
sounds it plays and the screen it draws, so tests can press buttons and
check VPs and pixels. It draws icons from the set's ICLs, and characters
from the set's fonts as a panel reads them: a multi-size gray font by
size, a multi-size bitmap font by width, anything else as glyphs of the
control's size, laid out in the font's cells as a panel lays them out.
Where a panel would draw garbage, such as a size a multi-size gray font
lacks, text in a multi-size bitmap font or a font of another glyph size,
it draws solid blocks, as erased flash would. DGUSII text draws with the set's gray fonts, their coverage mixing
the text colour into the page.
Where DWIN's guide leaves the display's behaviour open,
`crates/sim/ASSUMPTIONS.md` lists what the simulator picks.

The `degus` command opens it in a window:

```sh
cargo install degus-cli --git https://github.com/phycrax/degus
degus sim path/to/DWIN_SET --tcp 127.0.0.1:5000
```

Clicks are touches. The window shows the pages, VP watches, the VP
memory, and a log of the frames between host and display, and plays the
display's sounds. Its reload button reads the folder again, keeping the
page and the VPs. Firmware connects as the host over `--tcp` or
`--serial`, and `--size` gives the screen size when the set doesn't.

`degus-sim-gui` puts the display itself into any eframe app, such as
firmware built for the PC that shows its display beside its own controls.
It looks and acts like a panel on the desk:

- `SimThread` runs the simulator on a thread of its own, as a panel runs
  on its own chip, so that it answers the host in time however busy the
  window is.
- The host talks to it over its `Uart`, which reads and writes like a
  serial port.
- `Screen` shows it, dimmed by the backlight, and turns the pointer into
  touches. It never takes the keyboard focus, so the app's keys stay the
  app's.
- `Speaker` plays its sounds.

Tools that look inside, as `degus sim` does, read the simulator with
`SimThread::lock`, change it with `update`, and watch the UART and the
display's events with `monitor`. The crate re-exports `eframe` and
`egui`, so that the app builds with the same ones.
`crates/sim-gui/examples/embed.rs` shows a set built in code beside a
panel of the app's own.

## Talking to the display

`degus-driver` is the firmware's side of the UART link, for async firmware
with `embassy-sync` and `embedded-io-async`. It is `no_std`.

- `Display::write` writes a value to a VP and waits for the display's
  acknowledgement; `Display::read` reads a value back. Values are encoded
  with serde: numbers big-endian, `bool` and unit enum variants as a word,
  and a struct as its fields over the VPs that follow.
- A `Runner` reads the UART, matches each answer to the request waiting
  for it, and hands the display's uploads, such as a VP a touch control
  changed, to a router.
- A request can be cancelled, as by a timeout, and the driver is ready for
  the next one. The display may still answer it late; the driver's
  documentation says which request then takes the answer.

`examples/fan` drives a panel from a PC's serial port. Underneath,
`degus-codec` encodes the frames and, with serde, the values in them; it
works on its own, without the driver.

## With coding agents

degus is made so agents can build the panel along with the firmware. To
point an agent at your panel, add something like this to your firmware
repository's `AGENTS.md` or `CLAUDE.md`:

```markdown
## Display panel

`panel/` builds the DWIN T5L display's `DWIN_SET` folder with the degus
library; `cargo run -p panel` checks it and writes the folder. The panel
and the firmware share data only through VPs, which both take from the
`ui` crate. Keep page IDs, VPs and icon IDs there, never as literals in
either side.
```

## Crates

The panel depends on `degus-set` alone, which re-exports the format crates
as `degus_set::icl`, `degus_set::wae`, `degus_set::controls`,
`degus_set::config` and `degus_set::font`. The firmware depends on
`degus-driver`.

| Crate | |
|-------|---|
| `degus-set` | The `DWIN_SET` folder: check, write and read it. |
| `degus-sim` | Simulates a display running a `DWIN_SET`. |
| `degus-sim-gui` | A simulated display in an eframe app: UART, touch screen and speaker. |
| `degus-cli` | The `degus` command: `degus sim` runs a `DWIN_SET` in a window. |
| `degus-icl` | ICL image libraries. |
| `degus-wae` | WAE audio libraries. |
| `degus-controls` | Touch (13) and display (14) control files. |
| `degus-config` | `T5LCFG.CFG`. |
| `degus-font` | Gray and bitmap fonts, of one size and multi-size: drawn, read and written. |
| `degus-glyph` | Draws TrueType and OpenType glyphs for the fonts. |
| `degus-driver` | The firmware's side of the UART link, async. `no_std`. |
| `degus-codec` | UART frames, for either end of the link, and the VP values in them, with serde. `no_std`. |

degus is an independent project, not affiliated with DWIN Technology.

## License

degus is licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <http://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <http://opensource.org/licenses/MIT>)

at your option.

## Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.

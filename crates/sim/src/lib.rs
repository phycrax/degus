//! Simulates a DWIN T5L display running a [`DwinSet`]: the VP space and
//! its system variables, pages, touch controls, data input, the UART, sound,
//! and the screen drawn from the display controls.
//!
//! [`Sim`] runs any set: one built in Rust, or one read with
//! [`DwinSet::read`] from a `DWIN_SET` folder, including one made by DWIN's
//! tools. It draws what the set holds: the icons as the JPEGs the display
//! stores, and characters from the set's fonts as a panel reads them, which
//! [`DwinSet::number_font`] and [`DwinSet::text_font`] say: a multi-size
//! gray font by size, a multi-size bitmap font by width, anything else as
//! glyphs of the control's size, each character in its font's cell, laid
//! out as a panel lays it out. Where a panel would read anything else, such
//! as a size a multi-size gray font lacks, one-byte text in a multi-size
//! bitmap font, a font the set lacks or one of another glyph size, it draws
//! whatever its flash holds there; the simulator draws solid blocks, as
//! erased flash would. Two-byte characters of text displays draw as
//! outlined boxes. Gray texts draw with the set's gray fonts, their glyphs'
//! coverage mixing the text colour into the page; one whose font is not a
//! gray font of the set draws its box solid. That, and controls the
//! simulator does not run, are reported once, when their page is shown.
//!
//! The simulator does no I/O and keeps no clock: whoever runs it feeds it
//! the host's bytes, touches and time, and takes the bytes, events and
//! pixels it gives back.
//!
//! ```no_run
//! use std::time::Duration;
//!
//! use degus_set::controls::Point;
//! use degus_set::{Device, DwinSet, Size};
//! use degus_sim::{Event, Sim};
//!
//! let set = DwinSet::read("target", Device::new(Size::new(800, 480)))?;
//! let mut sim = Sim::new(set);
//!
//! // The display's end of the UART: frames in, answers and uploads out.
//! sim.feed(&[0x5A, 0xA5, 0x05, 0x82, 0x10, 0x00, 0x00, 0x01]);
//! let to_host = sim.take_tx();
//!
//! // A finger, and time passing.
//! sim.press(Point::new(310, 210));
//! sim.advance(Duration::from_millis(100));
//! sim.release();
//!
//! for event in sim.take_events() {
//!     match event {
//!         Event::Sound(sound) => println!("play {sound}"),
//!         Event::Note(note) => println!("{note}"),
//!         _ => {}
//!     }
//! }
//! sim.render().save("home.png")?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! Where DWIN's guide leaves the display's behaviour open, the code says
//! `ASSUME:` and `ASSUMPTIONS.md` lists it, to check on a device.
//!
//! [`DwinSet`]: degus_set::DwinSet
//! [`DwinSet::read`]: degus_set::DwinSet::read
//! [`DwinSet::number_font`]: degus_set::DwinSet::number_font
//! [`DwinSet::text_font`]: degus_set::DwinSet::text_font

mod audio;
mod draw;
mod font;
mod icons;
mod input;
mod number;
mod render;
mod sim;
pub mod system;
mod text;
mod touch;
mod uart;
mod vp;

pub use audio::{CLIP_RATE, FULL_VOLUME, Samples, Sound, buzzer_tone};
/// The `image` crate, whose [`RgbImage`](image::RgbImage) [`Sim::render`]
/// draws into.
pub use degus_set::icl::image;
pub use sim::{Event, Sim};
pub use vp::{OutOfRange, USER_START, VP_WORDS, VpSpace};

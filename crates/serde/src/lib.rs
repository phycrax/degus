//! Decodes the values DWIN T5L displays hold in their VPs, with [`serde`].
//!
//! VP space is a run of 16-bit words, big-endian: VP `0x1000` is one word,
//! and a 32-bit value at `0x1000` takes `0x1000` and `0x1001`. A value
//! decodes from the bytes it takes from its VP on, and a struct from its
//! fields one after the other. Encoding is `degus-codec`'s, whose
//! `FrameBuilder::push` lays a value out the same way, straight into a frame.
//!
//! - [`from_bytes`] decodes one value that takes all the bytes given.
//! - [`Deserializer`] takes several values off the front of some bytes,
//!   one after the other.
//!
//! The bytes are those of a frame's data, without the frame:
//!
//! ```
//! use degus_codec::{Crc, Frame, Response};
//!
//! // The display's answer to a read of `PIC_Now` (`0x0014`): page 7.
//! let answer = [0x5A, 0xA5, 0x06, 0x83, 0x00, 0x14, 0x01, 0x00, 0x07];
//! let (frame, _rest) = Frame::take_from_bytes(&answer)?;
//! let Response::Data { data, .. } = Response::decode(frame.content(Crc::off())?)? else {
//!     unreachable!();
//! };
//! let page: u16 = degus_serde::from_bytes(data)?;
//! assert_eq!(page, 7);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # How values decode
//!
//! - Integers and floats: their big-endian bytes. A `u8` or `i8` is half a
//!   word, so two make one VP, the first its high byte.
//! - `bool`: a word, 0 or 1. Other words fail with [`DecodeError::BadBool`].
//! - Structs, tuples, tuple structs and arrays: their fields in order,
//!   with nothing between them. Newtypes: what they hold. `()` and unit
//!   structs: nothing.
//! - Enums: unit variants only, as their index in a word, the first variant
//!   0. An index with no variant fails with [`DecodeError::Invalid`]. For
//!   other values, such as key codes, decode through a `u16`, as
//!   `serde_repr` does.
//! - Strings, `char`s, byte slices and sequences have no length or end mark,
//!   so they fail with [`DecodeError::Unsupported`]. Decode an array
//!   instead. serde's arrays go up to 32 elements.
//!
//! `Option`s, maps and enum variants with data have no layout and fail with
//! [`DecodeError::Unsupported`].

#![no_std]

mod de;
mod error;

pub use de::Deserializer;
pub use error::DecodeError;
use serde::Deserialize;

/// Decodes a `T` that takes all of `bytes`.
///
/// # Errors
///
/// [`DecodeError::TrailingBytes`] if the value ends before `bytes` do, and
/// the other [`DecodeError`]s as [`Deserializer::take`].
pub fn from_bytes<'de, T: Deserialize<'de>>(bytes: &'de [u8]) -> Result<T, DecodeError> {
    let mut deserializer = Deserializer::new(bytes);
    let value = deserializer.take()?;
    if deserializer.rest().is_empty() {
        Ok(value)
    } else {
        Err(DecodeError::TrailingBytes)
    }
}

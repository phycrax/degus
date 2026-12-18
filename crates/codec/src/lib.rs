#![doc = include_str!("../README.md")]
#![no_std]
#![warn(missing_docs)]

mod accumulator;
mod checksum;
mod de;
mod error;
mod frame;
mod message;
mod ser;

pub use accumulator::{Accumulator, Feed};
pub use checksum::{Checksum, Crc};
pub use error::{DecodeError, EncodeError};
pub use frame::{Content, Frame, FrameBuilder};
pub use message::{Address, Data, Request, Response, Space};

/// Header bytes.
pub(crate) const HEADER: [u8; 2] = [0x5A, 0xA5];

/// The number of bytes before a frame's content: the header and the length
/// byte.
pub(crate) const OVERHEAD: usize = 3;

/// The largest value of a frame's length byte. TODO Not tested.
pub(crate) const MAX_LEN: usize = u8::MAX as usize;

/// The length of the longest frame.
pub const MAX_FRAME: usize = OVERHEAD + MAX_LEN;

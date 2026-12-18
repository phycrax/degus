//! TODO

use core::ops::Deref;

use crate::{Checksum, DecodeError, EncodeError, HEADER, MAX_LEN, OVERHEAD};

pub(crate) const CRC_LEN: usize = 2;

/// The shortest content: a command and two bytes, an acknowledgement such as
/// `82 4F 4B`.
const MIN_CONTENT: usize = 3;

/// The smallest length byte a frame can have.
pub(crate) const fn min_len(crc: bool) -> usize {
    MIN_CONTENT + if crc { CRC_LEN } else { 0 }
}

/// A whole frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Frame<'a>(&'a [u8]);

impl<'a> Frame<'a> {
    /// Takes the frame from an input, checking its header and length
    /// byte. Returns the frame and the remaining input.
    ///
    /// # Errors
    ///
    /// - [`DecodeError::BadHeader`] if `input` does not start with the header.
    /// - [`DecodeError::BadLength`] if the length byte is too small for any frame.
    /// - [`DecodeError::Truncated`] if `input` ends before the expected frame length.
    pub fn take_from_bytes(input: &'a [u8]) -> Result<(Self, &'a [u8]), DecodeError> {
        let after = input.strip_prefix(&HEADER).ok_or(DecodeError::BadHeader)?;
        let &len = after.first().ok_or(DecodeError::Truncated)?;
        let len = usize::from(len);
        if len < MIN_CONTENT {
            return Err(DecodeError::BadLength);
        }
        let (frame, rest) = input.split_at_checked(OVERHEAD + len).ok_or(DecodeError::Truncated)?;
        Ok((Self(frame), rest))
    }

    /// Returns the frame's content.
    ///
    /// Pass [`Crc::on()`](crate::Crc::on) or [`Crc::off()`](crate::Crc::off) to match the display
    /// configuration.
    ///
    /// # Errors
    ///
    /// - [`DecodeError::BadLength`] if the frame is too short to carry CRC.
    /// - [`DecodeError::BadCrc`] if the CRC does not match the content.
    pub fn content<K: Checksum>(self, crc: Option<K>) -> Result<Content<'a>, DecodeError> {
        Content::new(&self.0[OVERHEAD..], crc)
    }
}

impl Deref for Frame<'_> {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        self.0
    }
}

/// A frame's content
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Content<'a>(pub(crate) &'a [u8]);

impl<'a> Content<'a> {
    /// Takes the content from `counted`, content bytes of a frame,
    /// checking and stripping the CRC if there is one.
    ///
    /// # Errors
    ///
    /// - [`DecodeError::BadLength`] if `counted` is too short for any frame.
    /// - [`DecodeError::BadCrc`] if the CRC does not match the content.
    pub(crate) fn new<K: Checksum>(content: &'a [u8], crc: Option<K>) -> Result<Self, DecodeError> {
        if content.len() < min_len(crc.is_some()) {
            return Err(DecodeError::BadLength);
        }
        let Some(mut crc) = crc else {
            return Ok(Self(content));
        };
        let (content, trailer) = content.split_last_chunk().ok_or(DecodeError::BadLength)?;
        if u16::from_le_bytes(*trailer) == crc.compute(content) {
            Ok(Self(content))
        } else {
            Err(DecodeError::BadCrc)
        }
    }
}

impl Deref for Content<'_> {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        self.0
    }
}

/// Builds a frame in place, so the data can be written straight into the
/// buffer.
///
/// [`Request::write`](crate::Request::write) and [`Response::data`](crate::Response::data)
/// return one with the command and address already written. Append the data with
/// [`push_bytes`](Self::push_bytes), or with `push` to encode a value with the
/// `serde` feature, then [`build`](Self::build) returns the frame.
///
/// ```
/// use degus_codec::{Address, Crc, Request};
///
/// let mut buf = [0u8; 64];
/// let frame = Request::write(&mut buf, Address::Vp(0x1000))?
///     .push_bytes(&[0x31, 0x32])?
///     .push_bytes(&[0x33, 0x34])?
///     .build(Crc::off())?;
/// assert_eq!(*frame, [0x5A, 0xA5, 0x07, 0x82, 0x10, 0x00, 0x31, 0x32, 0x33, 0x34]);
/// # Ok::<(), degus_codec::EncodeError>(())
/// ```
#[derive(Debug)]
#[must_use = "the builder makes no frame until `build` is called"]
pub struct FrameBuilder<'b> {
    buf: &'b mut [u8],
    /// Where the content written so far ends in `buf`.
    end: usize,
}

impl<'b> FrameBuilder<'b> {
    /// Starts the frame in a `buf`, allocates the room for the header and the
    /// length byte.
    ///
    /// # Errors
    ///
    /// [`EncodeError::BufferFull`] if `buf` cannot hold the header and the
    /// length byte.
    pub(crate) fn new(buf: &'b mut [u8]) -> Result<Self, EncodeError> {
        if buf.len() < OVERHEAD {
            return Err(EncodeError::BufferFull);
        }
        Ok(Self { buf, end: OVERHEAD })
    }

    /// Appends `bytes` to the frame.
    ///
    /// # Errors
    ///
    /// - [`EncodeError::FrameTooLong`] if the frame would be longer than the
    ///   length byte can count.
    /// - [`EncodeError::BufferFull`] if the buffer cannot hold it.
    pub fn push_bytes(mut self, bytes: &[u8]) -> Result<Self, EncodeError> {
        self.extend(bytes)?;
        Ok(self)
    }

    /// Appends `value`, encoded as it is laid out in VP space.
    ///
    /// VP space is a run of 16-bit words, big-endian: a `u32` written to VP
    /// `0x1000` takes `0x1000` and `0x1001`. A value encodes as the bytes it
    /// takes from its VP on, so a struct written to one VP fills the VPs
    /// after it, one field after the other.
    ///
    /// ```
    /// use degus_codec::{Address, Crc, Request};
    /// use serde::Serialize;
    ///
    /// /// `PIC_Set` (`0x0084`): `5A 01`, then the page to show.
    /// #[derive(Serialize)]
    /// struct PicSet {
    ///     enable: u8,
    ///     mode: u8,
    ///     page: u16,
    /// }
    ///
    /// let mut buf = [0u8; 64];
    /// let frame = Request::write(&mut buf, Address::Vp(0x0084))?
    ///     .push(&PicSet { enable: 0x5A, mode: 0x01, page: 1 })?
    ///     .build(Crc::off())?;
    /// assert_eq!(*frame, [0x5A, 0xA5, 0x07, 0x82, 0x00, 0x84, 0x5A, 0x01, 0x00, 0x01]);
    /// # Ok::<(), degus_codec::EncodeError>(())
    /// ```
    ///
    /// # How values encode
    ///
    /// - Integers and floats: their big-endian bytes. A `u8` or `i8` is half a
    ///   word, so two of them fill one VP, the first in its high byte. A value
    ///   that encodes to an odd number of bytes ends halfway through a VP.
    /// - `bool`: a word, 0 for `false` and 1 for `true`.
    /// - Structs, tuples, tuple structs and arrays: their fields in order, with
    ///   nothing between them. Newtypes: what they hold. `()` and unit structs:
    ///   nothing.
    /// - Enums: unit variants only, as a word that holds the variant's index.
    ///   **The index is the variant's position in the declaration, not its
    ///   discriminant**: `enum Mode { Off = 3, On = 7 }` encodes `On` as 1. To
    ///   encode the discriminants instead, such as for key codes, derive
    ///   `Serialize` with [`serde_repr`](https://docs.rs/serde_repr) on a
    ///   `#[repr(u16)]` enum, so that each value takes a whole word.
    /// - Strings and `char`s: their UTF-8 bytes. Byte slices: their bytes.
    ///   Neither carries a length or an end marker.
    /// - Sequences, such as slices: their elements, without a count.
    ///
    /// `Option`s, maps, enum variants that hold data, and fields skipped at run
    /// time with `#[serde(skip_serializing_if)]` have no layout in VP space.
    ///
    /// # Errors
    ///
    /// - [`EncodeError::FrameTooLong`] or [`EncodeError::BufferFull`], as for
    ///   [`push_bytes`](Self::push_bytes).
    /// - [`EncodeError::Unsupported`] if the value has a part that has no
    ///   layout in VP space.
    /// - [`EncodeError::BadEnum`] if an enum variant's index does not fit in a
    ///   word.
    /// - [`EncodeError::Custom`] if the value's `Serialize` implementation
    ///   returns an error.
    #[cfg(feature = "serde")]
    #[cfg_attr(docsrs, doc(cfg(feature = "serde")))]
    pub fn push<T: serde::Serialize + ?Sized>(self, value: &T) -> Result<Self, EncodeError> {
        let mut serializer = crate::ser::Serializer { output: self };
        value.serialize(&mut serializer)?;
        Ok(serializer.output)
    }

    /// Appends `bytes` to the content, as [`push_bytes`](Self::push_bytes)
    /// does.
    ///
    /// Not inlined, so that the code `push` generates for each type of value
    /// calls this one copy.
    #[inline(never)]
    pub(crate) fn extend(&mut self, bytes: &[u8]) -> Result<(), EncodeError> {
        // `new` and `extend` keep `end` within both bounds.
        if bytes.len() > MAX_LEN - (self.end - OVERHEAD) {
            return Err(EncodeError::FrameTooLong);
        }
        if bytes.len() > self.buf.len() - self.end {
            return Err(EncodeError::BufferFull);
        }
        let end = self.end + bytes.len();
        self.buf[self.end..end].copy_from_slice(bytes);
        self.end = end;
        Ok(())
    }

    /// Appends the CRC if `crc` is `Some`, fills in the header and
    /// the length byte, and returns the frame.
    ///
    /// Pass [`Crc::on()`](crate::Crc::on) or [`Crc::off()`](crate::Crc::off) to match the display
    /// configuration.
    ///
    /// # Errors
    ///
    /// - [`EncodeError::FrameTooShort`] if the frame content is shorter than 3 bytes.
    /// - [`EncodeError::FrameTooLong`] if the CRC would make the frame
    ///   longer than the length byte can count.
    /// - [`EncodeError::BufferFull`] if the buffer cannot hold the CRC.
    pub fn build<K: Checksum>(self, mut crc: Option<K>) -> Result<Frame<'b>, EncodeError> {
        let Self { buf, mut end } = self;
        if end - OVERHEAD < MIN_CONTENT {
            return Err(EncodeError::FrameTooShort);
        }
        if let Some(crc) = crc.as_mut() {
            if end - OVERHEAD + CRC_LEN > MAX_LEN {
                return Err(EncodeError::FrameTooLong);
            }
            if end + CRC_LEN > buf.len() {
                return Err(EncodeError::BufferFull);
            }
            let sum = crc.compute(&buf[OVERHEAD..end]);
            buf[end..end + CRC_LEN].copy_from_slice(&sum.to_le_bytes());
            end += CRC_LEN;
        }
        buf[..2].copy_from_slice(&HEADER);
        #[expect(
            clippy::cast_possible_truncation,
            reason = "`push_bytes` and the check above keep the content and the CRC trailer within the length byte"
        )]
        {
            buf[2] = (end - OVERHEAD) as u8;
        }
        Ok(Frame(&buf[..end]))
    }
}

//! Commands and answers.

use core::ops::Deref;

use crate::{Checksum, Content, DecodeError, EncodeError, Frame, FrameBuilder};

const REGISTER: u8 = 0x80;
const VP: u8 = 0x82;
const CURVE: u8 = 0x84;
const DWORD: u8 = 0x86;

/// One of the display's address spaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Space {
    /// The registers, written with `0x80` and read with `0x81`.
    Register,
    /// The variable space, by word (VP), written with `0x82` and read with
    /// `0x83`.
    Vp,
    /// The curve buffer, written with `0x84`.
    Curve,
    /// The variable space, by double word, written with `0x86` and read with
    /// `0x87`.
    Dword,
}

impl Space {
    const fn write_command(self) -> u8 {
        match self {
            Space::Register => REGISTER,
            Space::Vp => VP,
            Space::Curve => CURVE,
            Space::Dword => DWORD,
        }
    }

    const fn read_command(self) -> Option<u8> {
        match self {
            Space::Curve => None,
            space => Some(space.write_command() + 1),
        }
    }

    const fn from_write_command(command: u8) -> Option<Self> {
        match command {
            REGISTER => Some(Space::Register),
            VP => Some(Space::Vp),
            CURVE => Some(Space::Curve),
            DWORD => Some(Space::Dword),
            _ => None,
        }
    }
}

/// Where a read or write takes place, in one of the [address spaces](Space).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Address {
    /// A register on a register page.
    Register {
        /// The register page.
        page: u8,
        /// The register on the page.
        reg: u8,
    },
    /// A VP: a word of the variable space.
    Vp(u16),
    /// The curve buffer channels to write to.
    Curve(u8),
    /// A double word of the variable space.
    Dword(u32),
}

impl Address {
    /// Returns the address space.
    pub const fn space(self) -> Space {
        match self {
            Address::Register { .. } => Space::Register,
            Address::Vp(_) => Space::Vp,
            Address::Curve(_) => Space::Curve,
            Address::Dword(_) => Space::Dword,
        }
    }

    fn take(command: u8, input: &[u8]) -> Result<(Self, &[u8]), DecodeError> {
        let space = Space::from_write_command(command & !1).ok_or(DecodeError::UnknownCommand)?;
        if command & 1 == 1 && space.read_command().is_none() {
            return Err(DecodeError::UnknownCommand);
        }
        let truncated = DecodeError::Truncated;
        Ok(match space {
            Space::Register => {
                let (&[page, reg], rest) = input.split_first_chunk().ok_or(truncated)?;
                (Address::Register { page, reg }, rest)
            }
            Space::Vp => {
                let (vp, rest) = input.split_first_chunk().ok_or(truncated)?;
                (Address::Vp(u16::from_be_bytes(*vp)), rest)
            }
            Space::Curve => {
                let (&channels, rest) = input.split_first().ok_or(truncated)?;
                (Address::Curve(channels), rest)
            }
            Space::Dword => {
                let (addr, rest) = input.split_first_chunk().ok_or(truncated)?;
                (Address::Dword(u32::from_be_bytes(*addr)), rest)
            }
        })
    }

    fn begin(self, command: u8, buf: &mut [u8]) -> Result<FrameBuilder<'_>, EncodeError> {
        let writer = FrameBuilder::new(buf)?.push_bytes(&[command])?;
        match self {
            Address::Register { page, reg } => writer.push_bytes(&[page, reg]),
            Address::Vp(vp) => writer.push_bytes(&vp.to_be_bytes()),
            Address::Curve(channels) => writer.push_bytes(&[channels]),
            Address::Dword(addr) => writer.push_bytes(&addr.to_be_bytes()),
        }
    }
}

/// A request from the host to the display.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Request<'a> {
    /// A write of `data` to `addr`.
    Write {
        /// Where the data goes.
        addr: Address,
        /// The data to write.
        data: Data<'a>,
    },
    /// A read of `len` units from `addr`.
    Read {
        /// Where to read from.
        addr: Address,
        /// How many units to read.
        len: u8,
    },
}

impl<'a> Request<'a> {
    /// Begins a write to `addr` at the start of `buf`, and returns a
    /// [`FrameBuilder`].
    ///
    /// # Errors
    ///
    /// [`EncodeError::BufferFull`] if `buf` is too short for the command and
    /// address.
    pub fn write(buf: &mut [u8], addr: Address) -> Result<FrameBuilder<'_>, EncodeError> {
        addr.begin(addr.space().write_command(), buf)
    }

    /// Builds a read of `len` units from `addr` at the start of `buf`, and
    /// returns its frame.
    ///
    /// Pass [`Crc::on()`](crate::Crc::on) or [`Crc::off()`](crate::Crc::off)
    /// to match the display configuration.
    ///
    /// # Errors
    ///
    /// - [`EncodeError::WriteOnly`] for the curve buffer.
    /// - [`EncodeError::BufferFull`] if `buf` is too short for the frame.
    pub fn read<K: Checksum>(buf: &mut [u8], addr: Address, len: u8, crc: Option<K>) -> Result<Frame<'_>, EncodeError> {
        let command = addr.space().read_command().ok_or(EncodeError::WriteOnly)?;
        addr.begin(command, buf)?.push_bytes(&[len])?.build(crc)
    }

    /// Reads the request in `content`.
    ///
    /// Requests go from the host to the display, so this is for code that
    /// takes the display's place, such as a simulator. The host builds
    /// requests with [`write`](Self::write) and [`read`](Self::read) instead,
    /// and reads the answers with [`Response::decode`].
    ///
    /// # Errors
    ///
    /// - [`DecodeError::UnknownCommand`] if the command byte is unknown.
    /// - [`DecodeError::Truncated`] if the content ends early.
    pub fn decode(content: Content<'a>) -> Result<Self, DecodeError> {
        let (&command, rest) = content.0.split_first().ok_or(DecodeError::Truncated)?;
        let (addr, rest) = Address::take(command, rest)?;
        if command & 1 == 1 {
            let (&len, _) = rest.split_first().ok_or(DecodeError::Truncated)?;
            Ok(Request::Read { addr, len })
        } else {
            Ok(Request::Write { addr, data: Data(rest) })
        }
    }
}

/// An response from the display to the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Response<'a> {
    /// The response to a write. It names the address space written, but not
    /// the address.
    Ack(Space),
    /// The response to a read. With auto-upload on, the display also sends one
    /// unasked when a touch control changes a VP.
    Data {
        /// The address the data starts at.
        addr: Address,
        /// The length of data, counted as units.
        len: u8,
        /// The data.
        data: Data<'a>,
    },
}

impl<'a> Response<'a> {
    /// Builds the acknowledgement of a write to `space` at the start of
    /// `buf`, and returns its frame.
    ///
    /// Pass [`Crc::on()`](crate::Crc::on) or [`Crc::off()`](crate::Crc::off)
    /// to match the display configuration.
    ///
    /// # Errors
    ///
    /// [`EncodeError::BufferFull`] if `buf` is too short for the frame.
    pub fn ack<K: Checksum>(buf: &mut [u8], space: Space, crc: Option<K>) -> Result<Frame<'_>, EncodeError> {
        FrameBuilder::new(buf)?
            .push_bytes(&[space.write_command(), b'O', b'K'])?
            .build(crc)
    }

    /// Begins the response to a read of `len` units from `addr` at the start of
    /// `buf`, and returns a [`FrameBuilder`] to append the data with.
    ///
    /// # Errors
    ///
    /// - [`EncodeError::WriteOnly`] for the curve buffer.
    /// - [`EncodeError::BufferFull`] if `buf` is too short for the command,
    ///   address and length.
    pub fn data(buf: &mut [u8], addr: Address, len: u8) -> Result<FrameBuilder<'_>, EncodeError> {
        let command = addr.space().read_command().ok_or(EncodeError::WriteOnly)?;
        addr.begin(command, buf)?.push_bytes(&[len])
    }

    /// Reads the response in `content`.
    ///
    /// Responses go from the display to the host, so this is for the host: it
    /// reads the answers to the host's requests and, with auto-upload on, the
    /// [`Data`](Self::Data) the display sends unasked. Code that takes the
    /// display's place builds responses with [`ack`](Self::ack) and
    /// [`data`](Self::data) instead.
    ///
    /// # Errors
    ///
    /// - [`DecodeError::UnknownCommand`] if the command byte is not a write or
    ///   read command.
    /// - [`DecodeError::BadAck`] if an acknowledgement does not say `OK`.
    /// - [`DecodeError::Truncated`] if the content ends before the address or
    ///   the length.
    pub fn decode(content: Content<'a>) -> Result<Self, DecodeError> {
        let (&command, rest) = content.0.split_first().ok_or(DecodeError::Truncated)?;
        if let Some(space) = Space::from_write_command(command) {
            let (ack, _) = rest.split_first_chunk::<2>().ok_or(DecodeError::Truncated)?;
            return if ack == b"OK" {
                Ok(Response::Ack(space))
            } else {
                Err(DecodeError::BadAck)
            };
        }
        let (addr, rest) = Address::take(command, rest)?;
        let (&len, data) = rest.split_first().ok_or(DecodeError::Truncated)?;
        Ok(Response::Data {
            addr,
            len,
            data: Data(data),
        })
    }
}

/// The data of a write or of a response, as far as it has not been taken
/// yet.
///
/// It derefs to the bytes not taken yet. [`take_bytes`](Self::take_bytes)
/// takes bytes off its front, and `take`, with the `serde` feature, values.
///
/// ```
/// use degus_codec::{Crc, Data, Frame, Response};
///
/// // The display's answer to a read of `0x1000`: two words.
/// let answer = [0x5A, 0xA5, 0x08, 0x83, 0x10, 0x00, 0x02, 0x00, 0x07, 0x12, 0x34];
/// let (frame, _rest) = Frame::take_from_bytes(&answer)?;
/// let Response::Data { mut data, .. } = Response::decode(frame.content(Crc::off())?)? else {
///     unreachable!();
/// };
/// assert_eq!(data.take_bytes(2)?, [0x00, 0x07]);
/// assert_eq!(*data, [0x12, 0x34]);
/// # Ok::<(), degus_codec::DecodeError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Data<'a>(&'a [u8]);

impl<'a> Data<'a> {
    /// Wraps `bytes`, such as a copy of a response's data, so that they can be
    /// taken as a request's or response's data are.
    #[must_use]
    pub const fn new(bytes: &'a [u8]) -> Self {
        Self(bytes)
    }

    /// Takes the next `n` bytes.
    ///
    /// # Errors
    ///
    /// [`DecodeError::Truncated`] if fewer than `n` bytes are left. Nothing
    /// is taken then.
    pub fn take_bytes(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        let (bytes, rest) = self.0.split_at_checked(n).ok_or(DecodeError::Truncated)?;
        self.0 = rest;
        Ok(bytes)
    }

    /// Takes the next value, laid out as
    /// [`FrameBuilder::push`](crate::FrameBuilder::push) lays it out.
    ///
    /// ```
    /// use degus_codec::Data;
    /// use serde::Deserialize;
    ///
    /// /// `RTC` (`0x0010`), up to the seconds.
    /// #[derive(Deserialize, Debug, PartialEq)]
    /// struct Rtc {
    ///     year: u8,
    ///     month: u8,
    ///     day: u8,
    ///     weekday: u8,
    ///     hour: u8,
    ///     minute: u8,
    ///     second: u8,
    /// }
    ///
    /// // The data of the guide's answer to a read of the RTC.
    /// let mut data = Data::new(&[0x13, 0x0A, 0x01, 0x00, 0x0B, 0x0C, 0x0D, 0x00]);
    /// let rtc: Rtc = data.take()?;
    /// assert_eq!((rtc.year, rtc.month, rtc.day), (0x13, 0x0A, 0x01));
    /// // The RTC's last byte is unused.
    /// assert_eq!(*data, [0x00]);
    /// # Ok::<(), degus_codec::DecodeError>(())
    /// ```
    ///
    /// # Errors
    ///
    /// Nothing is taken if it fails, with:
    ///
    /// - [`DecodeError::Truncated`] if the data ends before the value does.
    /// - [`DecodeError::BadBool`] if a `bool`'s word is neither 0 nor 1.
    /// - [`DecodeError::Unsupported`] if `T` has a part that has no layout in
    ///   VP space, such as an `Option`, a string or a sequence.
    /// - [`DecodeError::Invalid`] if `T`'s `Deserialize` implementation
    ///   rejects the data, such as an enum given an index it has no variant
    ///   for.
    #[cfg(feature = "serde")]
    #[cfg_attr(docsrs, doc(cfg(feature = "serde")))]
    pub fn take<T: serde::Deserialize<'a>>(&mut self) -> Result<T, DecodeError> {
        let mut deserializer = crate::de::Deserializer { input: self.0 };
        let value = T::deserialize(&mut deserializer)?;
        self.0 = deserializer.input;
        Ok(value)
    }
}

impl Deref for Data<'_> {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        self.0
    }
}

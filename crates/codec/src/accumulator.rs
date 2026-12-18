use crate::frame::min_len;
use crate::{Checksum, Content, Crc, DecodeError, HEADER};

/// Collects frames from a stream of bytes that arrives in chunks
/// and returns each frame's [`Content`].
///
/// Pass each chunk to [`feed`](Self::feed) until it returns
/// [`Feed::Consumed`]. A frame can be split across any number of chunks.
/// Frames longer than the buffer are dropped with [`DecodeError::TooLarge`].
///
/// ```
/// use degus_codec::{Accumulator, Address, Crc, Feed, Request};
///
/// let mut acc = Accumulator::new([0u8; 64], Crc::off());
/// // A write and a read frame, split into chunks.
/// let chunks: [&[u8]; 3] = [
///     &[0x5A, 0xA5, 0x05, 0x82, 0x10],
///     &[0x00, 0x31, 0x32, 0x5A, 0xA5, 0x04],
///     &[0x83, 0x00, 0x0F, 0x01],
/// ];
/// let mut requests = Vec::new();
/// for chunk in chunks {
///     let mut input = chunk;
///     loop {
///         input = match acc.feed(input) {
///             Feed::Consumed => break,
///             Feed::Content(content, rest) => {
///                 requests.push(format!("{:?}", Request::decode(content)?));
///                 rest
///             }
///             Feed::Error(_noise, rest) => rest,
///         };
///     }
/// }
/// assert_eq!(requests, [
///     "Write { addr: Vp(4096), data: Data([49, 50]) }",
///     "Read { addr: Vp(15), len: 1 }",
/// ]);
/// # Ok::<(), degus_codec::DecodeError>(())
/// ```
#[derive(Debug)]
pub struct Accumulator<B, K: Checksum = Crc> {
    buf: B,
    /// Bytes of content in `buf`.
    idx: usize,
    crc: Option<K>,
    state: State,
}

/// How far an [`Accumulator`] is into a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// Waiting for `5A`.
    Idle,
    /// Has `5A`, waiting for `A5`.
    Header,
    /// Has the header, waiting for the length byte.
    Length,
    /// Has this many bytes of content and CRC still to come.
    Content(u8),
}

/// The result of [`Accumulator::feed`].
#[derive(Debug, PartialEq, Eq)]
pub enum Feed<'f, 'a> {
    /// All of the input was taken, and no frame is complete yet.
    Consumed,
    /// A frame is complete. Holds its content and the remaining input after it.
    Content(Content<'f>, &'a [u8]),
    /// The frame being collected failed a check and is dropped.
    /// Holds the error and the remaining input.
    Error(DecodeError, &'a [u8]),
}

impl<B: AsRef<[u8]> + AsMut<[u8]>, K: Checksum> Accumulator<B, K> {
    /// Creates an accumulator that collects frames into `buf`.
    ///
    /// `buf` can be owned, such as a `[u8; N]` or a `Vec<u8>`, or borrowed, such as a `&mut [u8]`.
    /// Pass [`Crc::on()`] or [`Crc::off()`] to match the display configuration.
    pub const fn new(buf: B, crc: Option<K>) -> Self {
        Self {
            buf,
            idx: 0,
            crc,
            state: State::Idle,
        }
    }

    /// Takes bytes from `input` until it completes a frame, finds an error or
    /// runs out of input.
    pub fn feed<'a>(&mut self, mut input: &'a [u8]) -> Feed<'_, 'a> {
        while let Some((&byte, rest)) = input.split_first() {
            input = rest;
            match self.feed_byte(byte) {
                Ok(false) => {}
                Ok(true) => {
                    return match Content::new(&self.buf.as_ref()[..self.idx], self.crc.as_mut()) {
                        Ok(content) => Feed::Content(content, rest),
                        Err(error) => Feed::Error(error, rest),
                    };
                }
                Err(error) => return Feed::Error(error, rest),
            }
        }
        Feed::Consumed
    }

    /// Takes one byte. Returns whether a frame is complete.
    fn feed_byte(&mut self, byte: u8) -> Result<bool, DecodeError> {
        match self.state {
            State::Idle if byte == HEADER[0] => self.state = State::Header,
            State::Idle => return Err(DecodeError::BadHeader),
            State::Header if byte == HEADER[1] => self.state = State::Length,
            // The `5A` before was noise, this one may start the header.
            State::Header if byte == HEADER[0] => return Err(DecodeError::BadHeader),
            State::Header => {
                self.state = State::Idle;
                return Err(DecodeError::BadHeader);
            }
            State::Length => {
                self.state = State::Idle;
                if usize::from(byte) < min_len(self.crc.is_some()) {
                    return Err(DecodeError::BadLength);
                }
                if usize::from(byte) > self.buf.as_ref().len() {
                    return Err(DecodeError::TooLarge);
                }
                self.idx = 0;
                self.state = State::Content(byte);
            }
            State::Content(left) => {
                // The length byte was checked against the buffer.
                self.buf.as_mut()[self.idx] = byte;
                self.idx += 1;
                if left > 1 {
                    self.state = State::Content(left - 1);
                } else {
                    self.state = State::Idle;
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

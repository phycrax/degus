//! What the display sends without being asked, and what the runner drops.

use degus_codec::Data;
use serde::Deserialize;

use crate::{Address, DecodeError, Space};

/// A frame of data that the display sent without being asked: with
/// auto-upload on, the new value of a VP that a touch control changed.
///
/// Tell uploads apart by [`addr`](Self::addr) and [`len`](Self::len), then
/// decode the data with [`take`](Self::take). The runner only routes uploads
/// whose data is as long as their length says.
#[derive(Clone, Debug)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Upload<'a> {
    addr: Address,
    len: u8,
    data: Data<'a>,
}

impl<'a> Upload<'a> {
    /// Creates an upload of `data` from `addr`, whose frame says it holds
    /// `len` units.
    ///
    /// The runner creates uploads itself; this is for testing a [`Router`].
    #[must_use]
    pub const fn new(addr: Address, len: u8, data: &'a [u8]) -> Self {
        Self {
            addr,
            len,
            data: Data::new(data),
        }
    }

    /// Returns the address the data starts at.
    #[must_use]
    pub const fn addr(&self) -> Address {
        self.addr
    }

    /// Returns how many units the frame says it holds: words for VPs, bytes
    /// for registers and double words for [`Address::Dword`].
    #[must_use]
    #[expect(clippy::len_without_is_empty, reason = "the frame's length byte")]
    pub const fn len(&self) -> u8 {
        self.len
    }

    /// Decodes a `T` from the front of the data not taken yet.
    ///
    /// If it fails, it takes nothing: [`rest`](Self::rest) returns the same
    /// data as before the call.
    ///
    /// # Errors
    ///
    /// [`RouteError::Decode`], holding the upload's address, if the data does
    /// not decode as a `T`.
    pub fn take<T: Deserialize<'a>>(&mut self) -> Result<T, RouteError> {
        self.data.take().map_err(|error| RouteError::Decode(self.addr, error))
    }

    /// Returns the data not taken yet.
    #[must_use]
    pub fn rest(&self) -> &[u8] {
        &self.data
    }
}

/// An error from [`Router::route`], which the runner passes on to
/// [`Router::fault`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum RouteError {
    /// No route takes an upload from this address with this many units.
    /// Routers return it themselves.
    #[error("no route for {1} units from {0:?}")]
    Unhandled(Address, u8),
    /// The upload from this address did not decode. [`Upload::take`]
    /// returns it.
    #[error("the upload from {0:?} failed to decode: {1}")]
    Decode(Address, DecodeError),
}

/// Handles what the [`Runner`](crate::Runner) receives that no request is
/// waiting for: uploads, and the faults the runner dropped.
///
/// A closure that takes an [`Upload`] and returns `Result<(), RouteError>`
/// is a router that ignores faults. Implement the trait on your own type to
/// hear of faults too, such as to log them.
///
/// The runner calls the router between reads, so it reads nothing more
/// until the router returns. Keep the router short: decode the upload and
/// pass it on to the task that acts on it, such as through an `embassy-sync`
/// channel.
pub trait Router {
    /// Handles one upload.
    ///
    /// # Errors
    ///
    /// Return [`RouteError::Unhandled`] for an upload this router has no use
    /// for, and the [`RouteError::Decode`] that [`Upload::take`] returns. The
    /// runner passes the error on to [`fault`](Self::fault), as
    /// [`Fault::Route`], and carries on.
    fn route(&mut self, upload: Upload<'_>) -> Result<(), RouteError>;

    /// Hears about a frame the runner dropped, or an upload this router
    /// returned an error for. The runner carries on either way.
    ///
    /// The default implementation does nothing.
    fn fault(&mut self, fault: Fault) {
        let _ = fault;
    }
}

impl<F: FnMut(Upload<'_>) -> Result<(), RouteError>> Router for F {
    fn route(&mut self, upload: Upload<'_>) -> Result<(), RouteError> {
        self(upload)
    }
}

/// A frame the [`Runner`](crate::Runner) dropped, or an upload the router
/// returned an error for, passed to [`Router::fault`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum Fault {
    /// Bytes that do not make a frame the runner can use, such as noise on
    /// the line (reported once per byte), a frame that fails its CRC check,
    /// or a frame longer than `RESP` in [`Resources`](crate::Resources). The
    /// error says which.
    #[error("dropped a bad frame: {0}")]
    Frame(DecodeError),
    /// An acknowledgement of a write to this address space that no write
    /// was waiting for, such as one that arrived after its write was
    /// cancelled.
    #[error("an ack from {0:?} that no write waits for")]
    UnmatchedAck(Space),
    /// The answer to the most recently cancelled read, of this many units
    /// from this address, which arrived after the read was cancelled.
    #[error("the late reply to a cancelled read of {1} units from {0:?}")]
    LateReply(Address, u8),
    /// An upload from this address whose data is not as long as its length,
    /// this many units, says.
    #[error("an upload from {0:?} not {1} units long")]
    BadLength(Address, u8),
    /// The router returned an error for an upload.
    #[error("{0}")]
    Route(RouteError),
}

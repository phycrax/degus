#![doc = include_str!("../README.md")]
#![no_std]
#![warn(missing_docs)]

mod route;

use degus_codec::{Accumulator, Content, Data, Feed, Request, Response};
pub use degus_codec::{Address, Crc, DecodeError, EncodeError, Space};
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::RawMutex;
use embassy_sync::signal::Signal;
use embedded_io_async::{Read as IoRead, Write as IoWrite};
pub use route::{Fault, RouteError, Router, Upload};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// An error from a [`Display`] request. `E` is the error type of the
/// transport's `Write` half.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum Error<E> {
    /// The [`Runner`] has stopped: [`Runner::run`] returned, or its future
    /// was dropped, so no answer can reach the request. A request made
    /// before the runner first runs waits for it instead.
    #[error("the runner has stopped")]
    NotRunning,
    /// The request failed to encode: it does not fit the request buffer or
    /// one frame, it reads the curve buffer, which can only be written, or
    /// its value has no layout in VP space.
    #[error("the request failed to encode: {0}")]
    Encode(EncodeError),
    /// The transport failed to write the request.
    #[error("the transport failed to write: {0:?}")]
    Io(E),
    /// The answer to a read from this address did not decode as the type
    /// asked for.
    #[error("the answer from {0:?} failed to decode: {1}")]
    Decode(Address, DecodeError),
}

/// The reason [`Runner::run`] returned: the transport failed. `E` is the
/// error type of the transport's `Read` half.
///
/// You can call [`Runner::run`] again to carry on reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[non_exhaustive]
pub enum RunError<E> {
    /// The transport's `read` returned 0 bytes, which means the input
    /// ended.
    #[error("the transport's input ended")]
    UnexpectedEof,
    /// The transport failed to read.
    #[error("the transport failed to read: {0:?}")]
    Io(E),
}

/// The display's settings that the driver needs to know, passed to [`new`].
#[derive(Debug, Clone, Copy)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Config {
    /// Whether frames carry a CRC-16/MODBUS trailer. This must match the
    /// display's configuration.
    pub crc: bool,
}

impl Config {
    /// Returns a configuration with [`crc`](Self::crc) on.
    #[must_use]
    pub const fn new() -> Self {
        Self { crc: true }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self::new()
    }
}

/// The answer a request waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expect {
    /// An acknowledgement from this space.
    Ack(Space),
    /// `len` units of data from `addr`.
    Read { addr: Address, len: u8 },
}

struct State {
    /// The request in flight and its sequence number.
    pending: Option<(Expect, u8)>,
    /// The last read cancelled while it waited, whose reply may still come.
    abandoned_read: Option<(Address, u8)>,
    /// The runner ran and returned, so nothing takes the answers until it
    /// runs again.
    stopped: bool,
}

struct Shared<M: RawMutex> {
    state: Mutex<M, State>,
    /// `(seq, len)` of the answer the runner put in the reply buffer, `len`
    /// 0 for an acknowledgement.
    replied: Signal<M, (u8, usize)>,
}

impl<M: RawMutex> Shared<M> {
    const fn new() -> Self {
        Self {
            state: Mutex::new(State {
                pending: None,
                abandoned_read: None,
                stopped: false,
            }),
            replied: Signal::new(),
        }
    }
}

/// Marks the runner stopped once it returns or is dropped.
struct RunGuard<'d, M: RawMutex> {
    shared: &'d Shared<M>,
}

impl<'d, M: RawMutex> RunGuard<'d, M> {
    fn new(shared: &'d Shared<M>) -> Self {
        shared.state.lock(|s| s.stopped = false);
        Self { shared }
    }
}

impl<M: RawMutex> Drop for RunGuard<'_, M> {
    fn drop(&mut self) {
        self.shared.state.lock(|s| s.stopped = true);
    }
}

/// Marks a request in flight while it lives. A read dropped before its
/// answer came is remembered, so the runner can drop the late reply.
struct PendingGuard<'d, M: RawMutex> {
    shared: &'d Shared<M>,
}

impl<'d, M: RawMutex> PendingGuard<'d, M> {
    fn new(shared: &'d Shared<M>, expect: Expect, seq: u8) -> Self {
        shared.state.lock(|s| s.pending = Some((expect, seq)));
        Self { shared }
    }
}

impl<M: RawMutex> Drop for PendingGuard<'_, M> {
    fn drop(&mut self) {
        self.shared.state.lock(|s| {
            if let Some((Expect::Read { addr, len }, _)) = s.pending.take() {
                s.abandoned_read = Some((addr, len));
            }
        });
    }
}

/// The buffers and shared state of a driver, passed to [`new`].
///
/// When the display or the runner is spawned as a task, which needs
/// `'static` borrows, keep the resources in a `static`, such as with
/// `static_cell::ConstStaticCell`. When both are polled in one function, a
/// local variable will do.
///
/// # Sizing the buffers
///
/// `REQ` bounds the frames the [`Display`] sends, from the header through
/// the CRC trailer. A request too long for it fails with [`Error::Encode`].
/// A write of `n` bytes to VPs takes `n + 6` bytes, and a read takes 7, plus
/// 2 for the CRC trailer if frames carry one.
/// [`MAX_FRAME`](degus_codec::MAX_FRAME), 258 bytes, holds any frame.
///
/// `RESP` bounds the frames the [`Runner`] receives, answers and uploads
/// alike, counted as the length byte counts them: from the command byte
/// through the CRC trailer. A frame too long for it is dropped with
/// [`Fault::Frame`], and a read waiting for it keeps waiting. An answer
/// carrying `n` bytes from VPs takes `n + 4` bytes, plus 2 for the CRC
/// trailer. 255 bytes hold any frame.
pub struct Resources<M: RawMutex, const REQ: usize, const RESP: usize> {
    req_buf: [u8; REQ],
    acc_buf: [u8; RESP],
    /// The data of a read's answer, part of a frame received, so it always
    /// fits.
    reply_buf: Mutex<M, [u8; RESP]>,
    shared: Shared<M>,
}

impl<M: RawMutex, const REQ: usize, const RESP: usize> Resources<M, REQ, RESP> {
    /// Creates the buffers for a driver.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            req_buf: [0; REQ],
            acc_buf: [0; RESP],
            reply_buf: Mutex::new([0; RESP]),
            shared: Shared::new(),
        }
    }
}

impl<M: RawMutex, const REQ: usize, const RESP: usize> Default for Resources<M, REQ, RESP> {
    fn default() -> Self {
        Self::new()
    }
}

/// Sends requests to the display and waits for its answers.
///
/// Its methods take `&mut self`, so one request is in flight at a time. To
/// make requests from several tasks, share the display behind an async
/// mutex, such as `embassy_sync::mutex::Mutex`.
///
/// Each request waits for the display's answer, which only arrives while the
/// [`Runner`] runs, and has no timeout of its own: see
/// [Timeouts and cancellation](crate#timeouts-and-cancellation).
pub struct Display<'d, M: RawMutex, TX: IoWrite> {
    tx: TX,
    buf: &'d mut [u8],
    reply_buf: &'d Mutex<M, [u8]>,
    shared: &'d Shared<M>,
    seq: u8,
    crc: Option<Crc>,
}

/// Reads the display's frames from the UART: answers for the [`Display`],
/// and everything else for a [`Router`].
///
/// Requests made with the [`Display`] only finish while
/// [`run`](Self::run) is being polled.
pub struct Runner<'d, M: RawMutex, RX: IoRead> {
    rx: RX,
    acc: Accumulator<&'d mut [u8]>,
    reply_buf: &'d Mutex<M, [u8]>,
    shared: &'d Shared<M>,
}

/// Starts a driver over `resources`, split into a [`Display`] that writes
/// requests to `tx` and a [`Runner`] that reads the display's frames from
/// `rx`.
///
/// `rx` and `tx` are the two halves of the UART connected to the display;
/// see [Setting up the display](crate#setting-up-the-display).
///
/// Calling `new` again on the same resources, once the previous display and
/// runner are gone, starts a new driver with none of the old one's state.
pub fn new<M, RX, TX, const REQ: usize, const RESP: usize>(
    resources: &mut Resources<M, REQ, RESP>,
    rx: RX,
    tx: TX,
    config: Config,
) -> (Display<'_, M, TX>, Runner<'_, M, RX>)
where
    M: RawMutex,
    RX: IoRead,
    TX: IoWrite,
{
    let crc = if config.crc { Crc::on() } else { Crc::off() };

    let Resources {
        req_buf,
        acc_buf,
        reply_buf,
        shared,
    } = resources;
    // Nothing from a previous driver over these resources carries over.
    *shared = Shared::new();
    let (reply_buf, shared) = (&*reply_buf, &*shared);

    let display = Display {
        tx,
        buf: &mut req_buf[..],
        reply_buf,
        shared,
        seq: 0,
        crc,
    };
    let runner = Runner {
        rx,
        acc: Accumulator::new(&mut acc_buf[..], crc),
        reply_buf,
        shared,
    };
    (display, runner)
}

impl<'d, M: RawMutex, TX: IoWrite> Display<'d, M, TX> {
    fn begin_request(&mut self) -> u8 {
        // The answer to a request cancelled after the runner took it.
        self.shared.replied.reset();
        self.seq = self.seq.wrapping_add(1);
        self.seq
    }

    /// Sends the first `len` bytes of the request buffer and waits for the
    /// answer to them. Returns the length of the answer's data in the reply
    /// buffer, 0 for an acknowledgement.
    ///
    /// Not generic, so every request shares one copy of it. Only encoding
    /// the request and decoding the answer depend on the value's type.
    async fn transfer(&mut self, expect: Expect, len: usize) -> Result<usize, Error<TX::Error>> {
        if self.shared.state.lock(|s| s.stopped) {
            return Err(Error::NotRunning);
        }

        let seq = self.begin_request();
        let _pending = PendingGuard::new(self.shared, expect, seq);
        if let Err(e) = self.tx.write_all(&self.buf[..len]).await {
            return Err(Error::Io(e));
        }

        loop {
            let (replied, len) = self.shared.replied.wait().await;
            // Or the answer to a request cancelled once the runner had taken
            // it? Ours is still to come.
            if replied == seq {
                return Ok(len);
            }
        }
    }

    /// Encodes a write of `value` to `addr` into the request buffer, without
    /// sending it.
    ///
    /// [`Staged::send`] sends the write, and can be called again to send it
    /// again. Use this instead of [`write`](Self::write) to retry a write
    /// without encoding it again.
    ///
    /// # Errors
    ///
    /// [`Error::Encode`] if the write is too long for the request buffer or
    /// for one frame, or `value` has no layout in VP space.
    pub fn stage_write<T: Serialize + ?Sized>(
        &mut self,
        addr: Address,
        value: &T,
    ) -> Result<Staged<'_, 'd, M, TX>, Error<TX::Error>> {
        let len = Request::write(self.buf, addr)
            .and_then(|frame| frame.push(value))
            .and_then(|frame| frame.build(self.crc))
            .map_err(Error::Encode)?
            .len();
        Ok(Staged {
            display: self,
            len,
            expect: Expect::Ack(addr.space()),
        })
    }

    /// Writes `value` from `addr` on and waits for the display to
    /// acknowledge it.
    ///
    /// `value` is laid out as it is in VP space, so a struct written to a VP
    /// fills the VPs from `addr` on, one field after the other; see
    /// [Values](degus_codec#values).
    ///
    /// # Errors
    ///
    /// - [`Error::NotRunning`] if the runner has stopped.
    /// - [`Error::Encode`] if the write is too long for the request buffer or
    ///   for one frame, or `value` has no layout in VP space.
    /// - [`Error::Io`] if the transport fails to write the request.
    ///
    /// # Cancel safety
    ///
    /// If the future is dropped while it waits for the acknowledgement, the
    /// next request can be made right away. A late acknowledgement is taken
    /// by the next write to the same address space; see
    /// [Timeouts and cancellation](crate#timeouts-and-cancellation).
    pub async fn write<T: Serialize + ?Sized>(&mut self, addr: Address, value: &T) -> Result<(), Error<TX::Error>> {
        self.stage_write(addr, value)?.send().await
    }

    /// Reads `len` units from `addr` on, waits for the display's answer, and
    /// decodes it as a `T`.
    ///
    /// A unit is a word for VPs, a byte for registers and a double word for
    /// [`Address::Dword`]. Ask for as many units as `T` takes, such as 1 for a
    /// `u16` at a VP and 2 for a `u32`: data left after the `T` is ignored.
    ///
    /// # Errors
    ///
    /// - [`Error::NotRunning`] if the runner has stopped.
    /// - [`Error::Encode`] for a read of the curve buffer, which can only be
    ///   written, or if the request buffer cannot hold the request.
    /// - [`Error::Io`] if the transport fails to write the request.
    /// - [`Error::Decode`] if the answer does not decode as a `T`, such as
    ///   when `T` is longer than `len` units.
    ///
    /// # Cancel safety
    ///
    /// If the future is dropped while it waits for the answer, the next
    /// request can be made right away. A late answer is taken by the next
    /// read of the same address and length; see
    /// [Timeouts and cancellation](crate#timeouts-and-cancellation).
    pub async fn read<T: DeserializeOwned>(&mut self, addr: Address, len: u8) -> Result<T, Error<TX::Error>> {
        let frame = Request::read(self.buf, addr, len, self.crc)
            .map_err(Error::Encode)?
            .len();
        let data = self.transfer(Expect::Read { addr, len }, frame).await?;
        // The runner fills the reply buffer only for a request in flight, and
        // only this display makes them.
        self.reply_buf
            .lock(|reply| Data::new(&reply[..data]).take())
            .map_err(|e| Error::Decode(addr, e))
    }
}

/// A write encoded into the request buffer by [`Display::stage_write`],
/// ready to send.
///
/// It borrows the display, so no other request can be made while it lives;
/// drop it, or call [`into_display`](Self::into_display), to make the next
/// one.
pub struct Staged<'a, 'd, M: RawMutex, TX: IoWrite> {
    display: &'a mut Display<'d, M, TX>,
    len: usize,
    expect: Expect,
}

impl<'a, 'd, M: RawMutex, TX: IoWrite> Staged<'a, 'd, M, TX> {
    /// Sends the write and waits for the display to acknowledge it.
    ///
    /// Each call sends the write again, so after a timeout cancels a send,
    /// calling `send` again retries the write without encoding it again.
    ///
    /// # Errors
    ///
    /// - [`Error::NotRunning`] if the runner has stopped.
    /// - [`Error::Io`] if the transport fails to write the request.
    ///
    /// # Cancel safety
    ///
    /// If the future is dropped while it waits for the acknowledgement, the
    /// write can be sent again right away. If the display acknowledges the
    /// cancelled send late, the next send takes that acknowledgement as its
    /// own, and its own acknowledgement reaches the router as
    /// [`Fault::UnmatchedAck`]; see
    /// [Timeouts and cancellation](crate#timeouts-and-cancellation).
    pub async fn send(&mut self) -> Result<(), Error<TX::Error>> {
        self.display.transfer(self.expect, self.len).await.map(|_| ())
    }

    /// Ends the staged write and returns the display it borrows.
    pub fn into_display(self) -> &'a mut Display<'d, M, TX> {
        self.display
    }
}

impl<M: RawMutex, RX: IoRead> Runner<'_, M, RX> {
    /// Reads the display's frames until the transport fails.
    ///
    /// Each answer goes to the [`Display`] request waiting for it. Uploads go
    /// to `router`'s [`route`](Router::route), and each frame the runner
    /// drops goes to its [`fault`](Router::fault); neither stops the runner.
    ///
    /// Each read from the transport goes into `buf`, so its length is the
    /// most one read can return; the frames themselves are collected in the
    /// [`Resources`]. `buf` must not be empty: `embedded-io-async` lets a
    /// read into an empty buffer return 0 bytes, which `run` takes as the end
    /// of the input.
    ///
    /// While `run` is not being polled, requests wait. Once it returns, or
    /// its future is dropped, new requests fail with [`Error::NotRunning`]
    /// until it is called again, but a request that was already waiting
    /// keeps waiting until it is cancelled.
    ///
    /// # Errors
    ///
    /// - [`RunError::UnexpectedEof`] if the transport's `read` returns 0
    ///   bytes.
    /// - [`RunError::Io`] if the transport's `read` fails.
    ///
    /// `run` only returns with one of these errors.
    ///
    /// # Cancel safety
    ///
    /// Dropping the future loses nothing the runner has read: a frame it was
    /// collecting is kept for the next call. Bytes can only be lost inside
    /// the transport's `read`, if it loses them when cancelled.
    pub async fn run<R: Router + ?Sized>(&mut self, buf: &mut [u8], router: &mut R) -> Result<!, RunError<RX::Error>> {
        let _guard = RunGuard::new(self.shared);
        loop {
            let n = self.rx.read(buf).await.map_err(RunError::Io)?;
            if n == 0 {
                return Err(RunError::UnexpectedEof);
            }

            let mut input = &buf[..n];
            loop {
                input = match self.acc.feed(input) {
                    Feed::Consumed => break,
                    Feed::Error(error, rest) => {
                        router.fault(Fault::Frame(error));
                        rest
                    }
                    Feed::Content(content, rest) => {
                        receive(self.shared, self.reply_buf, content, router);
                        rest
                    }
                };
            }
        }
    }
}

/// Hands one frame's content on: an answer to the request waiting for it,
/// the rest to `router`.
fn receive<M: RawMutex, R: Router + ?Sized>(
    shared: &Shared<M>,
    reply_buf: &Mutex<M, [u8]>,
    content: Content<'_>,
    router: &mut R,
) {
    let state = &shared.state;
    let (addr, len, data) = match Response::decode(content) {
        Err(error) => return router.fault(Fault::Frame(error)),
        Ok(Response::Ack(space)) => {
            let expect = Expect::Ack(space);
            return match state.lock(|s| s.pending.take_if(|(e, _)| *e == expect)) {
                Some((_, seq)) => shared.replied.signal((seq, 0)),
                None => router.fault(Fault::UnmatchedAck(space)),
            };
        }
        Ok(Response::Data { addr, len, data }) => (addr, len, data),
    };

    let expect = Expect::Read { addr, len };
    // Are we waiting for it? Then the read decodes it, and says if it is
    // not as long as asked.
    if let Some((_, seq)) = state.lock(|s| s.pending.take_if(|(e, _)| *e == expect)) {
        reply_buf.lock(|reply| reply[..data.len()].copy_from_slice(&data));
        shared.replied.signal((seq, data.len()));
    }
    // Or the late reply to a read nobody waits for any more?
    else if state
        .lock(|s| s.abandoned_read.take_if(|r| *r == (addr, len)))
        .is_some()
    {
        router.fault(Fault::LateReply(addr, len));
    }
    // Or an upload.
    else if data.len() != usize::from(len) * unit(addr) {
        router.fault(Fault::BadLength(addr, len));
    } else if let Err(error) = router.route(Upload::new(addr, len, &data)) {
        router.fault(Fault::Route(error));
    }
}

/// Bytes per unit of a frame's length from `addr`.
fn unit(addr: Address) -> usize {
    match addr {
        Address::Register { .. } | Address::Curve(_) => 1,
        Address::Vp(_) => 2,
        Address::Dword(_) => 4,
    }
}

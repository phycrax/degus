# degus-driver

[![CI](https://github.com/phycrax/degus/actions/workflows/ci.yml/badge.svg)](https://github.com/phycrax/degus/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/degus-driver)](https://crates.io/crates/degus-driver)
[![docs.rs](https://img.shields.io/docsrs/degus-driver)](https://docs.rs/degus-driver)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#license)
![MSRV](https://img.shields.io/badge/rustc-1.100+-blue)

Talks to DWIN T5L displays over their UART from async firmware: writes and reads the display's VPs, and receives the
frames the display sends without being asked.

The driver works over any UART whose halves implement `embedded_io_async::Read` and `embedded_io_async::Write`, without
`std` or an allocator. Values are encoded with serde, so a group of VPs can be written and read as one Rust struct; see
[how values are laid out](https://docs.rs/degus-codec/latest/degus_codec/#values).

For firmware that is not async, use [`degus-codec`](https://crates.io/crates/degus-codec) instead, which builds and
parses the frames. Both are part of [degus](https://github.com/phycrax/degus).

## Usage

```toml
[dependencies]
degus-driver = "0.1"
# The mutex the display and the runner share; see "Which mutex to use" below.
embassy-sync = "0.9"

# serde's default features include `std`, which embedded targets don't have, so turn them off.
# `derive` adds `#[derive(Serialize, Deserialize)]` for your own types.
serde = { version = "1.0", default-features = false, features = ["derive"] }
```

`degus_driver::new` splits the link into two halves, which share the buffers in a `Resources`:

- The `Display` makes requests. `Display::write` writes a value and waits for the display to acknowledge it, and
  `Display::read` reads a value back.
- The `Runner` reads the UART. It passes each answer to the request waiting for it, and everything else to a `Router`:
  *uploads*, which the display sends when a touch control changes a VP and auto-upload is on, and *faults*, which are
  frames the runner dropped.

**Requests only finish while the runner runs.** Poll `Runner::run` alongside the requests, as below, or spawn it as a
task of its own. A request made before the runner first runs waits for it.

```rust
use degus_driver::{Address, Config, Resources, RouteError, Upload};
use embassy_futures::select::select;
use embassy_sync::blocking_mutex::raw::NoopRawMutex;
use embedded_io_async::{Read, Write};

async fn talk(rx: impl Read, tx: impl Write) {
    let mut resources = Resources::<NoopRawMutex, 128, 128>::new();
    let (mut display, mut runner) = degus_driver::new(&mut resources, rx, tx, Config::new());

    // Handles the uploads: here, a speed at VP 0x1000, one word long.
    let mut router = |mut upload: Upload<'_>| match (upload.addr(), upload.len()) {
        (Address::Vp(0x1000), 1) => {
            let speed: u16 = upload.take()?;
            Ok(())
        }
        (addr, len) => Err(RouteError::Unhandled(addr, len)),
    };

    let app = async {
        // Switch to page 1 (PIC_Set, VP 0x0084), then read back the page shown (PIC_Now, VP 0x0014).
        display.write(Address::Vp(0x0084), &(0x5A01_u16, 1_u16)).await?;
        display.read::<u16>(Address::Vp(0x0014), 1).await
    };
    // The runner reads the UART while the requests wait for their answers.
    let mut rx_buf = [0; 16];
    select(runner.run(&mut rx_buf, &mut router), app).await;
}
```

## Setting up the display

The UART must use the display's settings, by default 115200 baud, 8 data bits, no parity and 1 stop bit. Set
`Config::crc` to match whether the display is configured to send a CRC trailer. The display only sends uploads if it is
configured with auto-upload on; without it, the router only hears of faults.

## Which mutex to use

The display and the runner share their state through an `embassy-sync` mutex, picked by the `M` parameter of
`Resources`. Use `NoopRawMutex` when both run on the same executor, which is the usual case, and
`CriticalSectionRawMutex` when they run on different executors, such as one in an interrupt.

## Timeouts and cancellation

The driver has no timeouts: a request waits for the display's answer for as long as it takes. If the display might not
answer, as when it is unplugged or restarting, wrap each request in a timeout such as `embassy_time::with_timeout`.

Dropping a request's future while it waits for the answer, as a timeout does, cancels the request and leaves the driver
ready for the next one. To retry a write without encoding it again, stage it with `Display::stage_write` and call
`Staged::send` for each attempt. A request dropped while its frame is still being written may leave part of the frame
on the line, depending on the transport.

The display may still answer a cancelled request. Its answers don't say which request they answer, only what was
written or read, so the runner matches each one to the waiting request by that alone:

- An acknowledgement names only the address space written. A late one is taken by the next write to the same space,
  which then returns without waiting for its own acknowledgement. Otherwise, the router hears of it as
  `Fault::UnmatchedAck`. So after a write is cancelled, a write to the same space can return `Ok` on an earlier write's
  acknowledgement, until an acknowledgement arrives that no write is waiting for.
- A read's answer names the address and length read. A late one is taken by the next read of the same address and
  length, which returns the cancelled read's data. Otherwise, the runner drops it with `Fault::LateReply`. Only the
  most recently cancelled read is remembered: a late answer to an earlier one reaches the router as an upload.

## Features

- `defmt`: implements `defmt::Format` for the errors, `Fault`, `Upload` and `Config`, and turns on the `defmt` feature
  of `degus-codec` and `embedded-io-async`.

## Minimum supported Rust version

The latest stable release.

## License

degus is licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](https://github.com/phycrax/degus/blob/main/LICENSE-APACHE) or
  <http://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](https://github.com/phycrax/degus/blob/main/LICENSE-MIT) or <http://opensource.org/licenses/MIT>)

at your option.

## Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.

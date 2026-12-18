# degus-codec

[![CI](https://github.com/phycrax/degus/actions/workflows/ci.yml/badge.svg)](https://github.com/phycrax/degus/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/degus-codec)](https://crates.io/crates/degus-codec)
[![docs.rs](https://img.shields.io/docsrs/degus-codec)](https://docs.rs/degus-codec)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](#license)
![MSRV](https://img.shields.io/badge/rustc-1.100+-blue)

Builds and parses the UART frames of DWIN T5L displays in DGUS II mode.

```text
5A A5   len   command address data   crc
header        '----- content -----'  (optional)
```

The length byte counts the content and the CRC trailer. Both ends of the link use the same types: the *host*, usually
the firmware, encodes `Request`s and decodes `Response`s, and the display, or a simulator standing in for it, decodes
`Request`s and encodes `Response`s.

For async firmware, use [`degus-driver`](https://crates.io/crates/degus-driver) instead, which sends requests and
matches the display's answers to them. Use `degus-codec` directly for anything else, such as non-async firmware or
a simulator. Both are part of [degus](https://github.com/phycrax/degus).

## Building frames

`Request::read` and `Response::ack` build a whole frame. `Request::write` and `Response::data` start one and return a
`FrameBuilder` to append the data, and `FrameBuilder::build` returns the frame.

With the `serde` feature, `FrameBuilder::push` encodes a value into the frame, as described in [Values](#values).

## Reading frames

If a whole frame is in a slice, use `Frame::take_from_bytes` to split it off, and `Frame::content` to get its content.
If a frame is being received in chunks, use `Accumulator` to collect content from the chunks as they arrive.
Either way, `Request::decode` and `Response::decode` can read the content.

The data of a `Request::Write` or a `Response::Data` is a `Data`, which derefs to the bytes not taken yet.
`Data::take_bytes` takes bytes off its front, and with the `serde` feature, `Data::take` takes values.

## Values

With the `serde` feature, `FrameBuilder::push` encodes a value into a frame and `Data::take` decodes one from a frame's
data, laid out as the value is in VP space: a run of 16-bit words, big-endian. A `u32` written to VP `0x1000` takes
`0x1000` and `0x1001`, and a struct written to one VP fills the VPs after it, one field after the other.

- Integers and floats: their big-endian bytes. A `u8` or `i8` is half a word, so two of them fill one VP, the first in
  its high byte. A value that encodes to an odd number of bytes ends halfway through a VP.
- `bool`: a word, 0 for `false` and 1 for `true`. Taking any other word fails with `DecodeError::BadBool`.
- Structs, tuples, tuple structs and arrays: their fields in order, with nothing between them. Newtypes: what they
  hold. `()` and unit structs: nothing.
- Enums: unit variants only, as a word that holds the variant's index. **The index is the variant's position in the
  declaration, not its discriminant**: `enum Mode { Off = 3, On = 7 }` encodes `On` as 1. To use the discriminants
  instead, such as for key codes, derive the traits with [`serde_repr`](https://docs.rs/serde_repr) on a `#[repr(u16)]`
  enum. Taking an index that has no variant fails with `DecodeError::Invalid`.
- Strings and `char`s: their UTF-8 bytes. Byte slices and other sequences: their elements. None of them carries a
  length or an end marker, so they only encode: taking one fails with `DecodeError::Unsupported`. Take an array
  instead; serde implements `Deserialize` for arrays of up to 32 elements.

`Option`s, maps, enum variants that hold data, and fields skipped at run time with `#[serde(skip_serializing_if)]` have
no layout in VP space: they fail with `EncodeError::Unsupported` and `DecodeError::Unsupported`.

## The CRC trailer

Frames carry a CRC-16/MODBUS trailer if display is configured to do so. Pass `Crc::on()` or `Crc::off()` to match, or
`Some` of your own `Checksum`, such as one that drives a CRC peripheral.

## Usage

```toml
[dependencies]
degus-codec = "0.1"
```

The host writes `0x3132` to VP `0x1000`, and the display acknowledges it.

```rust
use degus_codec::{Accumulator, Address, Crc, Data, Feed, Frame, Request, Response, Space};

// The host.
let mut buf = [0u8; 64];
let sent = Request::write(&mut buf, Address::Vp(0x1000))?.push_bytes(&[0x31, 0x32])?.build(Crc::on())?;
assert_eq!(*sent, [0x5A, 0xA5, 0x07, 0x82, 0x10, 0x00, 0x31, 0x32, 0xCC, 0x9B]);

// The display, with the whole frame in a slice.
let (frame, _rest) = Frame::take_from_bytes(&sent)?;
assert_eq!(
    Request::decode(frame.content(Crc::on())?)?,
    Request::Write { addr: Address::Vp(0x1000), data: Data::new(&[0x31, 0x32]) },
);
let mut buf = [0u8; 64];
let ack = Response::ack(&mut buf, Space::Vp, Crc::on())?;
assert_eq!(*ack, [0x5A, 0xA5, 0x05, 0x82, 0x4F, 0x4B, 0xA5, 0xEF]);

// The host again, reading the bytes its UART delivers.
let mut acc = Accumulator::new([0u8; 64], Crc::on());
let mut input: &[u8] = &ack;
loop {
    input = match acc.feed(input) {
        Feed::Consumed => break,
        Feed::Content(content, rest) => {
            assert_eq!(Response::decode(content)?, Response::Ack(Space::Vp));
            rest
        }
        // Noise, or a frame that failed a check: dropped.
        Feed::Error(_error, rest) => rest,
    };
}
Ok::<(), Box<dyn std::error::Error>>(())
```

## Features

- `defmt`: implements `defmt::Format` for frames, messages and errors.
- `serde`: adds `FrameBuilder::push` and `Data::take`, which encode values into frames and decode them from their data
  with serde, as described in [Values](#values).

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

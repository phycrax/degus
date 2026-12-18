# Changelog

All notable changes to `degus-codec` are listed here.

## Unreleased

- `Frame` is now a whole frame, header to CRC trailer, and derefs to its bytes. `Frame::take_from_bytes` no longer
  takes the CRC setting: it checks the header and the length byte, and `Frame::content` checks the CRC trailer.
- `Request::decode` and `Response::decode` take the new `Content`, which only `Frame::content` and an `Accumulator`
  make. `Frame::from_content` is gone.
- `Feed::Frame` is now `Feed::Content`.
- Frames are built with a function for each kind of message. `Request::read` and `Response::ack` return the
  `Frame`. `Request::write` and `Response::data` return a `FrameBuilder` to append the data with `push_bytes`, and
  `FrameBuilder::build` takes the CRC setting and returns the `Frame`. `Request::encode`, `Response::encode`,
  `Request::begin_write`, `Response::begin_data` and `FrameWriter` are gone.
- A frame that would carry less than 3 bytes of content, such as an empty curve buffer write, fails with the new
  `EncodeError::FrameTooShort`.
- The new `serde` feature adds `FrameBuilder::push`, which encodes a value into the frame as it is laid out in VP
  space. It takes over encoding from `degus-serde`, whose `to_slice` and `encoded_len` are gone. `EncodeError` gains
  `BadEnum`, `Unsupported` and `Custom` for it.

## 0.1.0 - 2026-12-16

Initial release.

- `Request` and `Response` build the UART frames of DWIN T5L displays in DGUS II mode, at either end of the
  link, and read them from a `Frame`. `FrameWriter` builds a frame in place, so the data can be written straight
  into it.
- `Accumulator` collects `Frame`s from a stream of bytes that arrives in chunks, and skips noise between frames.
  `Frame::take_from_bytes` takes one frame off the start of a slice.
- CRC-16/MODBUS trailers are computed in software by `Crc`, or by your own `Checksum`, such as one that drives a
  CRC peripheral.
- Optional `defmt` support.

# Changelog

All notable changes to `degus-codec` are listed here.

## Unreleased

- Initial release.
- Build frames with `Request`, `Response` and `FrameBuilder`, and read them with `Frame` and `Accumulator`.
- Encode values into frames and decode them from a frame's `Data` with serde.
- Optional `defmt` support.

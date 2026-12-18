/// An error from building a frame.
///
/// `BadEnum`, `Unsupported` and `Custom` come from encoding a value into the
/// frame, which only `FrameBuilder::push` does, with the `serde` feature.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum EncodeError {
    /// The buffer is too short for the frame.
    #[error("the buffer is too short for the frame")]
    BufferFull,
    /// The content and the CRC trailer are longer than the length byte can
    /// count, 255 bytes.
    #[error("the frame is longer than its length byte can count")]
    FrameTooLong,
    /// The content is shorter than 3 bytes, the shortest a frame can carry.
    #[error("the content is too short for a frame")]
    FrameTooShort,
    /// A read of the curve buffer, which can only be written.
    #[error("the curve buffer is write only")]
    WriteOnly,
    /// An enum variant's index is larger than a word can hold.
    #[error("the variant index is more than a word holds")]
    BadEnum,
    /// The value has a part that has no layout in VP space, such as an
    /// `Option`, a map or an enum variant that holds data.
    #[error("the value has no layout in VP space")]
    Unsupported,
    /// The value's `Serialize` implementation returned an error.
    #[error("the value failed to serialize")]
    Custom,
}

/// An error from reading a frame.
///
/// `BadBool`, `Unsupported` and `Invalid` come from decoding a value from a
/// frame's data, which only `Data::take` does, with the `serde` feature.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum DecodeError {
    /// The input does not start with the header.
    #[error("no frame header")]
    BadHeader,
    /// The length byte is too small for the shortest content.
    #[error("the length is too short for a frame")]
    BadLength,
    /// The length byte is larger than the [`Accumulator`](crate::Accumulator)'s
    /// buffer.
    #[error("the frame is longer than the buffer")]
    TooLarge,
    /// The CRC trailer does not match the content.
    #[error("the CRC does not match")]
    BadCrc,
    /// The command byte is not one the display uses.
    #[error("unknown command")]
    UnknownCommand,
    /// The content has a write command, as an acknowledgement does, but does
    /// not say `OK`.
    #[error("the acknowledgement is not OK")]
    BadAck,
    /// The input ends before the frame does, a frame's content before the
    /// request or response in it does, or its data before what is taken from
    /// it.
    #[error("the frame, its content or its data ends early")]
    Truncated,
    /// A `bool`'s word is neither 0 nor 1.
    #[error("a bool that is neither 0 nor 1")]
    BadBool,
    /// The type has a part that has no layout in VP space, such as an
    /// `Option`, a string or a sequence, which carries no length.
    #[error("the type has no layout in VP space")]
    Unsupported,
    /// The type's `Deserialize` implementation rejected the data, such as an
    /// enum given an index it has no variant for.
    #[error("the data is no valid value of the type")]
    Invalid,
}

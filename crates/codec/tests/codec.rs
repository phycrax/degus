//! The examples in DWIN's T5L DGUSII Application Development Guide (§4.1,
//! system variable `0x000C`), both ends of the link together, and the edges
//! of the frame.

use degus_codec::{
    Accumulator, Address, Checksum, Content, Crc, DecodeError, EncodeError, Feed, Frame, FrameBuilder, MAX_FRAME,
    Request, Response, Space,
};
use hex_literal::hex;

/// Builds a write of `data` to `addr` in `buf`.
fn build_write(buf: &mut [u8], addr: Address, data: &[u8], crc: Option<Crc>) -> Result<Vec<u8>, EncodeError> {
    Ok(Request::write(buf, addr)?.push_bytes(data)?.build(crc)?.to_vec())
}

/// Builds the answer to a read of `len` units from `addr`, carrying `data`,
/// in `buf`.
fn build_data(buf: &mut [u8], addr: Address, len: u8, data: &[u8], crc: Option<Crc>) -> Result<Vec<u8>, EncodeError> {
    Ok(Response::data(buf, addr, len)?.push_bytes(data)?.build(crc)?.to_vec())
}

fn encode_write(addr: Address, data: &[u8], crc: Option<Crc>) -> Vec<u8> {
    build_write(&mut [0u8; MAX_FRAME], addr, data, crc).unwrap()
}

fn encode_read(addr: Address, len: u8, crc: Option<Crc>) -> Vec<u8> {
    Request::read(&mut [0u8; MAX_FRAME], addr, len, crc).unwrap().to_vec()
}

fn encode_ack(space: Space, crc: Option<Crc>) -> Vec<u8> {
    Response::ack(&mut [0u8; MAX_FRAME], space, crc).unwrap().to_vec()
}

fn encode_data(addr: Address, len: u8, data: &[u8], crc: Option<Crc>) -> Vec<u8> {
    build_data(&mut [0u8; MAX_FRAME], addr, len, data, crc).unwrap()
}

/// The content of one whole frame, which must use up `bytes`.
fn content(bytes: &[u8], crc: Option<Crc>) -> Content<'_> {
    let (frame, rest) = Frame::take_from_bytes(bytes).unwrap();
    assert_eq!(rest, []);
    frame.content(crc).unwrap()
}

/// `content` in a frame without a CRC trailer, to decode content written out.
fn framed(content: &[u8]) -> Vec<u8> {
    let len = u8::try_from(content.len()).unwrap();
    [&[0x5A, 0xA5, len], content].concat()
}

/// Decodes one whole request, which must use up `bytes`.
fn request(bytes: &[u8], crc: Option<Crc>) -> Request<'_> {
    Request::decode(content(bytes, crc)).unwrap()
}

/// Decodes one whole response, which must use up `bytes`.
fn response(bytes: &[u8], crc: Option<Crc>) -> Response<'_> {
    Response::decode(content(bytes, crc)).unwrap()
}

/// Decodes one whole write, which must use up `bytes`, into its address and
/// data.
fn decode_write(bytes: &[u8], crc: Option<Crc>) -> (Address, Vec<u8>) {
    let Request::Write { addr, data } = request(bytes, crc) else {
        panic!("not a write");
    };
    (addr, data.to_vec())
}

/// Decodes one whole answer to a read, which must use up `bytes`, into its
/// address, length and data.
fn decode_data(bytes: &[u8], crc: Option<Crc>) -> (Address, u8, Vec<u8>) {
    let Response::Data { addr, len, data } = response(bytes, crc) else {
        panic!("not data");
    };
    (addr, len, data.to_vec())
}

/// Each guide example, as each end builds it and the other reads it.
#[test]
fn speaks_the_guides_examples() {
    let examples: [(Option<Crc>, [&[u8]; 5]); 2] = [
        (
            Crc::off(),
            [
                &hex!("5AA5 05 82 1000 3132"),
                &hex!("5AA5 04 83 000F 01"),
                &hex!("5AA5 03 82 4F4B"),
                &hex!("5AA5 06 83 000F 01 1410"),
                &hex!("5AA5 06 83 1001 01 005A"),
            ],
        ),
        (
            Crc::on(),
            [
                &hex!("5AA5 07 82 1000 3132 CC9B"),
                &hex!("5AA5 06 83 000F 01 ED90"),
                &hex!("5AA5 05 82 4F4B A5EF"),
                &hex!("5AA5 08 83 000F 01 1410 43F0"),
                &hex!("5AA5 08 83 1001 01 005A 0E2C"),
            ],
        ),
    ];
    for (crc, [write, read, ack, reply, upload]) in examples {
        // The host writes `3132` to VP `0x1000`.
        assert_eq!(encode_write(Address::Vp(0x1000), &hex!("3132"), crc), write);
        assert_eq!(decode_write(write, crc), (Address::Vp(0x1000), hex!("3132").to_vec()));
        // The host reads a word from VP `0x000F`.
        assert_eq!(encode_read(Address::Vp(0x000F), 1, crc), read);
        assert_eq!(
            request(read, crc),
            Request::Read {
                addr: Address::Vp(0x000F),
                len: 1,
            }
        );
        // The display acknowledges the write.
        assert_eq!(encode_ack(Space::Vp, crc), ack);
        assert_eq!(response(ack, crc), Response::Ack(Space::Vp));
        // The display answers the read with `1410`.
        assert_eq!(encode_data(Address::Vp(0x000F), 1, &hex!("1410"), crc), reply);
        assert_eq!(decode_data(reply, crc), (Address::Vp(0x000F), 1, hex!("1410").to_vec()));
        // The display uploads `005A` from VP `0x1001`.
        assert_eq!(encode_data(Address::Vp(0x1001), 1, &hex!("005A"), crc), upload);
        assert_eq!(
            decode_data(upload, crc),
            (Address::Vp(0x1001), 1, hex!("005A").to_vec())
        );
    }
}

/// Turning the CRC off over `0x000C`, then changing the baud rate as well,
/// both sent with the CRC on; then the version, read with it on.
#[test]
fn speaks_the_guides_uart2_examples() {
    let close = hex!("5AA5 07 82 000C 5A00 A6BD");
    let baud = hex!("5AA5 09 82 000C 5A00 001C BA18");
    assert_eq!(
        decode_write(&close, Crc::on()),
        (Address::Vp(0x000C), hex!("5A00").to_vec())
    );
    assert_eq!(
        decode_write(&baud, Crc::on()),
        (Address::Vp(0x000C), hex!("5A00 001C").to_vec())
    );
    assert_eq!(
        encode_data(Address::Vp(0x000F), 1, &hex!("6322"), Crc::on()),
        hex!("5AA5 08 83 000F 01 6322 E5D5")
    );
}

/// The guide's register read: 4 bytes of R10 to R13 on page 0.
#[test]
fn reads_registers() {
    let addr = Address::Register { page: 0x00, reg: 0x0A };
    assert_eq!(encode_read(addr, 4, Crc::off()), hex!("5AA5 04 81 00 0A 04"));
    assert_eq!(
        request(&hex!("5AA5 04 81 00 0A 04"), Crc::off()),
        Request::Read { addr, len: 4 }
    );
}

/// What one end builds, the other reads, in every address space.
#[test]
fn round_trips_every_space() {
    let addrs = [
        Address::Register { page: 0x08, reg: 0x10 },
        Address::Vp(0x1234),
        Address::Dword(0x0001_0203),
        Address::Curve(0x83),
    ];
    for crc in [Crc::off(), Crc::on()] {
        for addr in addrs {
            let write = encode_write(addr, &hex!("BEEF"), crc);
            assert_eq!(decode_write(&write, crc), (addr, hex!("BEEF").to_vec()));
            let ack = encode_ack(addr.space(), crc);
            assert_eq!(response(&ack, crc), Response::Ack(addr.space()));
        }

        // One unit of each readable space: a byte, a word, a double word.
        let units: [&[u8]; 3] = [&hex!("CA"), &hex!("CAFE"), &hex!("CAFEF00D")];
        for (addr, data) in addrs.into_iter().zip(units) {
            let read = encode_read(addr, 1, crc);
            assert_eq!(request(&read, crc), Request::Read { addr, len: 1 });
            let reply = encode_data(addr, 1, data, crc);
            assert_eq!(decode_data(&reply, crc), (addr, 1, data.to_vec()));
        }
    }
}

#[test]
fn acks_carry_the_write_command() {
    assert_eq!(encode_ack(Space::Register, Crc::off()), hex!("5AA5 03 80 4F4B"));
    assert_eq!(encode_ack(Space::Dword, Crc::off()), hex!("5AA5 03 86 4F4B"));
    assert_eq!(
        Response::decode(content(&framed(&hex!("82 4E4F")), Crc::off())),
        Err(DecodeError::BadAck)
    );
}

#[test]
fn the_curve_buffer_is_write_only() {
    assert_eq!(
        Request::read(&mut [0u8; MAX_FRAME], Address::Curve(0x01), 1, Crc::off()),
        Err(EncodeError::WriteOnly)
    );
    assert_eq!(
        Response::data(&mut [0u8; MAX_FRAME], Address::Curve(0x01), 1).unwrap_err(),
        EncodeError::WriteOnly
    );
    assert_eq!(
        Request::decode(content(&framed(&hex!("85 01 02")), Crc::off())),
        Err(DecodeError::UnknownCommand)
    );
    assert_eq!(
        Response::decode(content(&framed(&hex!("85 01 02 0001")), Crc::off())),
        Err(DecodeError::UnknownCommand)
    );
}

#[test]
fn rejects_what_is_no_frame() {
    // No such command.
    assert_eq!(
        Request::decode(content(&framed(&hex!("88 0000 01")), Crc::off())),
        Err(DecodeError::UnknownCommand)
    );
    assert_eq!(
        Response::decode(content(&framed(&hex!("7F 0000 01")), Crc::off())),
        Err(DecodeError::UnknownCommand)
    );
    // A read without its length, a write without all of its address.
    assert_eq!(
        Request::decode(content(&framed(&hex!("83 1000")), Crc::off())),
        Err(DecodeError::Truncated)
    );
    assert_eq!(
        Request::decode(content(&framed(&hex!("86 0001 02")), Crc::off())),
        Err(DecodeError::Truncated)
    );
}

#[test]
fn an_empty_write_decodes() {
    assert_eq!(
        decode_write(&framed(&hex!("82 1000")), Crc::off()),
        (Address::Vp(0x1000), vec![])
    );
}

#[test]
fn data_is_taken_from_the_front() {
    let frame = framed(&hex!("82 1000 0007 1234 56"));
    let Request::Write { mut data, .. } = request(&frame, Crc::off()) else {
        panic!("not a write");
    };
    assert_eq!(data.take_bytes(2), Ok(&hex!("0007")[..]));
    // Asking for more than is left takes nothing.
    assert_eq!(data.take_bytes(4), Err(DecodeError::Truncated));
    assert_eq!(*data, hex!("1234 56"));
    assert_eq!(data.take_bytes(3), Ok(&hex!("1234 56")[..]));
    assert!(data.is_empty());
    assert_eq!(data.take_bytes(0), Ok(&[][..]));
}

#[test]
fn bytes_after_a_reads_length_are_ignored() {
    assert_eq!(
        Request::decode(content(&framed(&hex!("83 1000 02 FFFF")), Crc::off())),
        Ok(Request::Read {
            addr: Address::Vp(0x1000),
            len: 2,
        })
    );
}

#[test]
fn take_from_bytes_takes_one_frame_and_returns_the_rest() {
    let (frame, rest) = Frame::take_from_bytes(&hex!("5AA5 05 82 4F4B A5EF 0102")).unwrap();
    // The CRC trailer counts towards the length byte.
    assert_eq!(*frame, hex!("5AA5 05 82 4F4B A5EF"));
    assert_eq!(rest, hex!("0102"));
    assert_eq!(
        Frame::take_from_bytes(&hex!("5AA5 0A 83 12")),
        Err(DecodeError::Truncated)
    );
    // Shorter than an acknowledgement, whether frames carry a CRC or not.
    assert_eq!(
        Frame::take_from_bytes(&hex!("5AA5 02 82 4F")),
        Err(DecodeError::BadLength)
    );
    assert_eq!(
        Frame::take_from_bytes(&hex!("A55A 03 82 4F4B")),
        Err(DecodeError::BadHeader)
    );
    assert_eq!(Frame::take_from_bytes(&hex!("5AA5")), Err(DecodeError::Truncated));
}

#[test]
fn content_checks_and_strips_the_crc_trailer() {
    let (frame, _) = Frame::take_from_bytes(&hex!("5AA5 05 82 4F4B A5EF")).unwrap();
    assert_eq!(*frame.content(Crc::on()).unwrap(), hex!("82 4F4B"));
    // Read without a CRC, the trailer is content.
    assert_eq!(*frame.content(Crc::off()).unwrap(), hex!("82 4F4B A5EF"));
    // A bit flipped in the CRC.
    let (frame, _) = Frame::take_from_bytes(&hex!("5AA5 06 83 000F 01 ED91")).unwrap();
    assert_eq!(frame.content(Crc::on()), Err(DecodeError::BadCrc));
    // Too short once the CRC is counted.
    let (frame, _) = Frame::take_from_bytes(&hex!("5AA5 04 83 000F 01")).unwrap();
    assert_eq!(frame.content(Crc::on()), Err(DecodeError::BadLength));
    assert_eq!(*frame.content(Crc::off()).unwrap(), hex!("83 000F 01"));
}

/// A VP write's command and address take 3 bytes, a reply's 4 with its
/// length: so 126 words fill a write without a CRC and 125 with, 125 fill a
/// reply without and 124 with.
#[test]
fn frames_stay_within_the_length_byte() {
    let words = [0xAB; 2 * 127];
    for (crc, fits) in [(Crc::off(), 126), (Crc::on(), 125)] {
        let frame = encode_write(Address::Vp(0x1000), &words[..2 * fits], crc);
        assert_eq!(frame.len(), MAX_FRAME);
        assert_eq!(frame[2], u8::MAX);
        let one_more = &words[..2 * (fits + 1)];
        assert_eq!(
            build_write(&mut [0u8; 400], Address::Vp(0x1000), one_more, crc),
            Err(EncodeError::FrameTooLong)
        );
    }
    for (crc, fits) in [(Crc::off(), 125), (Crc::on(), 124)] {
        // 4 + 2 * fits (+ 2) = 254, one byte short of the most.
        let len = u8::try_from(fits).unwrap();
        let frame = encode_data(Address::Vp(0x1000), len, &words[..2 * fits], crc);
        assert_eq!(frame.len(), MAX_FRAME - 1);
        let one_more = &words[..2 * (fits + 1)];
        assert_eq!(
            build_data(&mut [0u8; 400], Address::Vp(0x1000), len + 1, one_more, crc),
            Err(EncodeError::FrameTooLong)
        );
    }
}

/// Writing keeps no room for the CRC trailer, so `build` checks for it.
#[test]
fn build_checks_the_room_for_the_crc_trailer() {
    let mut buf = [0u8; MAX_FRAME];
    let full = Request::write(&mut buf, Address::Vp(0x1000))
        .unwrap()
        .push_bytes(&[0xAB; 255 - 3])
        .unwrap();
    // Content that fills the length byte leaves no room for the trailer.
    assert_eq!(full.build(Crc::on()), Err(EncodeError::FrameTooLong));

    fn fill(buf: &mut [u8]) -> FrameBuilder<'_> {
        Request::write(buf, Address::Vp(0x1000))
            .unwrap()
            .push_bytes(&hex!("3132 3334"))
            .unwrap()
    }
    // Nor does content that fills the buffer.
    assert_eq!(
        *fill(&mut [0u8; 10]).build(Crc::off()).unwrap(),
        hex!("5AA5 07 82 1000 3132 3334")
    );
    assert_eq!(fill(&mut [0u8; 10]).build(Crc::on()), Err(EncodeError::BufferFull));
}

#[test]
fn a_short_buffer_is_full() {
    // 6 bytes hold an ack without a CRC, not with one.
    assert_eq!(Response::ack(&mut [0u8; 6], Space::Vp, Crc::off()).unwrap().len(), 6);
    assert_eq!(
        Response::ack(&mut [0u8; 7], Space::Vp, Crc::on()),
        Err(EncodeError::BufferFull)
    );
    assert_eq!(Response::ack(&mut [0u8; 8], Space::Vp, Crc::on()).unwrap().len(), 8);
    // Too short for the header and length byte, then for the address.
    assert_eq!(
        Request::write(&mut [0u8; 2], Address::Vp(0x1000)).unwrap_err(),
        EncodeError::BufferFull
    );
    assert_eq!(
        Request::write(&mut [0u8; 5], Address::Vp(0x1000)).unwrap_err(),
        EncodeError::BufferFull
    );
    assert_eq!(
        Request::read(&mut [0u8; 6], Address::Vp(0x1000), 1, Crc::off()),
        Err(EncodeError::BufferFull)
    );
}

#[test]
fn appends_the_data_in_pushes() {
    let mut buf = [0u8; MAX_FRAME];
    let frame = Response::data(&mut buf, Address::Vp(0x000F), 2)
        .unwrap()
        .push_bytes(&hex!("1410"))
        .unwrap()
        .push_bytes(&[])
        .unwrap()
        .push_bytes(&hex!("6322"))
        .unwrap()
        .build(Crc::on())
        .unwrap();
    assert_eq!(
        decode_data(&frame, Crc::on()),
        (Address::Vp(0x000F), 2, hex!("1410 6322").to_vec())
    );
}

/// No frame carries less content than an acknowledgement.
#[test]
fn refuses_content_shorter_than_an_ack() {
    let mut buf = [0u8; MAX_FRAME];
    // An empty curve write: the command and the channels.
    for crc in [Crc::off(), Crc::on()] {
        assert_eq!(
            Request::write(&mut buf, Address::Curve(0x01)).unwrap().build(crc),
            Err(EncodeError::FrameTooShort)
        );
    }
    // An empty VP write is just long enough.
    assert_eq!(
        *Request::write(&mut buf, Address::Vp(0x1000))
            .unwrap()
            .build(Crc::off())
            .unwrap(),
        hex!("5AA5 03 82 1000")
    );
}

/// A checksum lent from elsewhere, as a CRC peripheral would be.
#[test]
fn takes_a_borrowed_checksum() {
    struct Counting(usize, Crc);
    impl Checksum for Counting {
        fn compute(&mut self, content: &[u8]) -> u16 {
            self.0 += 1;
            self.1.compute(content)
        }
    }

    let mut peripheral = Counting(0, Crc);
    let frame = Response::ack(&mut [0u8; 16], Space::Vp, Some(&mut peripheral))
        .unwrap()
        .to_vec();
    assert_eq!(frame, hex!("5AA5 05 82 4F4B A5EF"));
    Frame::take_from_bytes(&frame)
        .unwrap()
        .0
        .content(Some(&mut peripheral))
        .unwrap();
    assert_eq!(peripheral.0, 2);
}

/// Feeds `input` whole, collecting each frame's content or error.
fn feed_all<B: AsRef<[u8]> + AsMut<[u8]>>(
    acc: &mut Accumulator<B>,
    mut input: &[u8],
) -> Vec<Result<Vec<u8>, DecodeError>> {
    let mut out = Vec::new();
    loop {
        input = match acc.feed(input) {
            Feed::Consumed => return out,
            Feed::Content(content, rest) => {
                out.push(Ok(content.to_vec()));
                rest
            }
            Feed::Error(error, rest) => {
                out.push(Err(error));
                rest
            }
        };
    }
}

#[test]
fn accumulates_frames_split_anywhere() {
    let bytes = hex!("5AA5 07 82 1000 3132 CC9B 5AA5 06 83 000F 01 ED90");
    let mut acc = Accumulator::new([0u8; 255], Crc::on());
    let mut out = Vec::new();
    for byte in bytes {
        out.extend(feed_all(&mut acc, &[byte]));
    }
    assert_eq!(
        out,
        [Ok(hex!("82 1000 3132").to_vec()), Ok(hex!("83 000F 01").to_vec())]
    );
}

#[test]
fn drops_noise_byte_by_byte() {
    let mut acc = Accumulator::new([0u8; 255], Crc::off());
    let out = feed_all(&mut acc, &hex!("00 11 5AA5 04 83 000F 01 22"));
    assert_eq!(
        out,
        [
            Err(DecodeError::BadHeader),
            Err(DecodeError::BadHeader),
            Ok(hex!("83 000F 01").to_vec()),
            Err(DecodeError::BadHeader),
        ]
    );
}

/// A stray `5A` before a frame costs only itself.
#[test]
fn finds_a_header_after_a_stray_5a() {
    let mut acc = Accumulator::new([0u8; 255], Crc::off());
    let out = feed_all(&mut acc, &hex!("5A 5AA5 04 83 000F 01"));
    assert_eq!(out, [Err(DecodeError::BadHeader), Ok(hex!("83 000F 01").to_vec())]);
    // And `5A` then anything else is two bytes of noise.
    let out = feed_all(&mut acc, &hex!("5A 00"));
    assert_eq!(out, [Err(DecodeError::BadHeader)]);
}

#[test]
fn drops_a_bad_frame_and_finds_the_next() {
    let mut acc = Accumulator::new([0u8; 255], Crc::on());
    let out = feed_all(&mut acc, &hex!("5AA5 06 83 000F 01 ED91 5AA5 06 83 000F 01 ED90"));
    assert_eq!(out, [Err(DecodeError::BadCrc), Ok(hex!("83 000F 01").to_vec())]);

    // A length too short for a frame with a CRC: what follows is noise.
    let out = feed_all(&mut acc, &hex!("5AA5 04 83 000F 01"));
    assert_eq!(out[0], Err(DecodeError::BadLength));
    assert!(out[1..].iter().all(|r| *r == Err(DecodeError::BadHeader)));
}

#[test]
fn refuses_frames_longer_than_its_buffer() {
    let mut buf = [0u8; 4];
    let mut acc = Accumulator::new(&mut buf[..], Crc::off());
    assert_eq!(feed_all(&mut acc, &hex!("5AA5 05"))[..], [Err(DecodeError::TooLarge)]);
    // Content and CRC that fit are taken.
    assert_eq!(
        feed_all(&mut acc, &hex!("5AA5 04 83 000F 01")),
        [Ok(hex!("83 000F 01").to_vec())]
    );
}

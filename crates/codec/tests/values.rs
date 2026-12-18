//! How values encode with `FrameBuilder::push`, and the system variable
//! examples in DWIN's T5L DGUSII Application Development Guide (§5.1).

use std::collections::BTreeMap;
use std::fmt::Debug;

use degus_codec::{Address, Crc, EncodeError, MAX_FRAME, Request};
use hex_literal::hex;
use serde::{Serialize, Serializer};

/// What `value` encodes to: the data of a write to a VP, which follows the
/// header, the length byte, the command and the address.
fn encode<T: Serialize + ?Sized>(value: &T) -> Result<Vec<u8>, EncodeError> {
    let mut buf = [0; MAX_FRAME];
    let frame = Request::write(&mut buf, Address::Vp(0x1000))?
        .push(value)?
        .build(Crc::off())?;
    Ok(frame[6..].to_vec())
}

/// `value` encodes to `bytes`.
fn encodes<T: Serialize + Debug>(value: T, bytes: &[u8]) {
    assert_eq!(encode(&value).unwrap(), bytes, "{value:?}");
}

/// A write of `value` to `vp`.
fn write<T: Serialize>(vp: u16, value: &T, crc: Option<Crc>) -> Vec<u8> {
    let mut buf = [0; MAX_FRAME];
    let frame = Request::write(&mut buf, Address::Vp(vp))
        .unwrap()
        .push(value)
        .unwrap()
        .build(crc)
        .unwrap();
    frame.to_vec()
}

#[test]
fn numbers_are_big_endian() {
    encodes(0x1234_u16, &hex!("1234"));
    encodes(-2_i16, &hex!("FFFE"));
    encodes(0x1234_5678_u32, &hex!("12345678"));
    encodes(-100_000_i32, &hex!("FFFE7960"));
    encodes(0x0102_0304_0506_0708_u64, &hex!("0102030405060708"));
    encodes(-1_i64, &hex!("FFFFFFFFFFFFFFFF"));
    encodes(1.5_f32, &hex!("3FC00000"));
    encodes(-2.0_f64, &hex!("C000000000000000"));
    encodes(0x12_u8, &hex!("12"));
    encodes(-1_i8, &hex!("FF"));
}

#[derive(Debug, Serialize)]
struct MyData {
    a_msb: u8,
    a_lsb: u8,
    b: u16,
    c: u32,
}

/// dguscard's example: values written from `0x1000` on, each VP holding
/// its own address.
#[test]
fn values_fill_the_vps_one_after_the_other() {
    let data = MyData {
        a_msb: 0x10,
        a_lsb: 0x07,
        b: 0x1008,
        c: 0x1009_100A,
    };
    let values = (
        0x1000_u16,
        0x1001_1002_u32,
        0x1003_1004_1005_1006_u64,
        data,
        0x10_u8,
        0x0B_u8,
    );
    encodes(
        values,
        &hex!("1000 1001 1002 1003 1004 1005 1006 1007 1008 1009 100A 100B"),
    );
}

#[test]
fn bools_are_words() {
    encodes(true, &hex!("0001"));
    encodes(false, &hex!("0000"));
}

#[derive(Debug, Serialize)]
enum Speed {
    Off,
    Low,
    Medium,
    High,
}

#[test]
fn unit_variants_are_their_index() {
    encodes(Speed::Off, &hex!("0000"));
    encodes(Speed::Medium, &hex!("0002"));
    encodes(Speed::High, &hex!("0003"));
}

#[test]
fn variant_indexes_fit_a_word() {
    struct Far;
    impl Serialize for Far {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            serializer.serialize_unit_variant("Far", 0x1_0000, "Far")
        }
    }
    assert_eq!(encode(&Far), Err(EncodeError::BadEnum));
}

#[derive(Debug, Serialize)]
struct Page(u16);

#[derive(Debug, Serialize)]
struct Nothing;

#[test]
fn newtypes_are_what_they_hold_and_units_are_nothing() {
    encodes(Page(7), &hex!("0007"));
    encodes((), &[]);
    encodes(Nothing, &[]);
    encodes((Nothing, Page(1), ()), &hex!("0001"));
}

#[test]
fn arrays_and_sequences_are_their_elements() {
    encodes([0x1234_u16, 0x5678, 0x9ABC], &hex!("1234 5678 9ABC"));
    encodes([0xDE_u8, 0xAD, 0xBE, 0xEF], &hex!("DEADBEEF"));
    encodes([Page(1), Page(2)], &hex!("0001 0002"));
    encodes(&[1_u16, 2, 3][..], &hex!("0001 0002 0003"));
    encodes(vec![Speed::Low, Speed::High], &hex!("0001 0003"));
}

/// Formats itself, as a version string would.
#[derive(Debug)]
struct Version(u8, u8);

impl Serialize for Version {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&format_args!("V{}.{}", self.0, self.1))
    }
}

#[test]
fn texts_are_their_utf8_bytes() {
    encodes("Hi", b"Hi");
    encodes('é', &hex!("C3A9"));
    encodes(Version(6, 3), b"V6.3");
}

#[derive(Serialize)]
enum WithData {
    Newtype(u16),
    Tuple(u16, u16),
    Struct { a: u16 },
}

#[derive(Serialize)]
struct Skipping {
    #[serde(skip_serializing_if = "Option::is_none")]
    a: Option<u16>,
    b: u16,
}

#[test]
fn what_has_no_layout_fails() {
    assert_eq!(encode(&Some(1_u16)), Err(EncodeError::Unsupported));
    assert_eq!(encode(&None::<u16>), Err(EncodeError::Unsupported));
    assert_eq!(encode(&BTreeMap::from([(1_u16, 2_u16)])), Err(EncodeError::Unsupported));
    assert_eq!(encode(&WithData::Newtype(1)), Err(EncodeError::Unsupported));
    assert_eq!(encode(&WithData::Tuple(1, 2)), Err(EncodeError::Unsupported));
    assert_eq!(encode(&WithData::Struct { a: 1 }), Err(EncodeError::Unsupported));
    assert_eq!(encode(&Skipping { a: None, b: 1 }), Err(EncodeError::Unsupported));
}

/// A VP write without a CRC carries up to 252 bytes of data, 126 words.
#[test]
fn values_stop_at_the_length_byte_and_the_buffer() {
    assert_eq!(encode(&[0xABCD_u16; 126][..]).unwrap().len(), 252);
    assert_eq!(encode(&[0xABCD_u16; 127][..]), Err(EncodeError::FrameTooLong));

    /// Pushes `value` where the header, length byte, command and address
    /// take 6 bytes of the 9, leaving 3 for the value.
    fn short<T: Serialize + ?Sized>(value: &T) -> Result<(), EncodeError> {
        let mut buf = [0; 9];
        Request::write(&mut buf, Address::Vp(0x1000))?.push(value).map(drop)
    }
    assert_eq!(short(&0x1234_5678_u32), Err(EncodeError::BufferFull));
    // Text written in pieces, as `collect_str` writes it.
    assert_eq!(short(&Version(6, 3)), Err(EncodeError::BufferFull));
    assert_eq!(short(&(0x12_u8, 0x3456_u16)), Ok(()));
}

#[test]
fn values_follow_what_is_pushed_before_them() {
    let mut buf = [0; MAX_FRAME];
    let frame = Request::write(&mut buf, Address::Vp(0x1000))
        .unwrap()
        .push_bytes(&hex!("0001"))
        .unwrap()
        .push(&0x1234_5678_u32)
        .unwrap()
        .push_bytes(&hex!("0002"))
        .unwrap()
        .build(Crc::off())
        .unwrap();
    assert_eq!(*frame, hex!("5AA5 0B 82 1000 0001 12345678 0002"));
}

/// `PIC_Set` (`0x0084`): `5A`, the mode, then the page.
#[derive(Serialize)]
struct PicSet {
    enable: u8,
    mode: u8,
    page: Page,
}

/// `Music_Play_Set` (`0x00A0`), as the CFG file picks the WAE file.
#[derive(Serialize)]
struct MusicPlay {
    clip: u8,
    segments: u8,
    volume: u8,
    status: u8,
}

/// `RTC` (`0x0010`).
#[derive(Serialize)]
struct Rtc {
    year: u8,
    month: u8,
    day: u8,
    weekday: u8,
    hour: u8,
    minute: u8,
    second: u8,
    unused: u8,
}

/// `LED_Config` (`0x0082`): brightness on and in standby, then the time to
/// standby in 10 ms.
#[derive(Serialize)]
struct LedConfig {
    on: u8,
    standby: u8,
    standby_after: u16,
}

#[test]
fn speaks_the_guides_system_variable_examples() {
    let page_1 = PicSet {
        enable: 0x5A,
        mode: 0x01,
        page: Page(1),
    };
    assert_eq!(write(0x0084, &page_1, Crc::off()), hex!("5AA5 07 82 0084 5A01 0001"));

    let clip_3 = MusicPlay {
        clip: 3,
        segments: 1,
        volume: 0x40,
        status: 0,
    };
    assert_eq!(write(0x00A0, &clip_3, Crc::off()), hex!("5AA5 07 82 00A0 0301 4000"));

    let led = LedConfig {
        on: 0x64,
        standby: 0x32,
        standby_after: 1000,
    };
    assert_eq!(write(0x0082, &led, Crc::off()), hex!("5AA5 07 82 0082 6432 03E8"));

    // 2019-10-01 11:12:13, a Sunday by the guide.
    let rtc = Rtc {
        year: 0x13,
        month: 0x0A,
        day: 0x01,
        weekday: 0x00,
        hour: 0x0B,
        minute: 0x0C,
        second: 0x0D,
        unused: 0,
    };
    assert_eq!(
        write(0x0010, &rtc, Crc::off()),
        hex!("5AA5 0B 82 0010 130A 0100 0B0C 0D00")
    );

    // UART2 configuration (`0x000C`): turning the CRC off, sent with one.
    assert_eq!(
        write(0x000C, &(0x5A_u8, 0x00_u8), Crc::on()),
        hex!("5AA5 07 82 000C 5A00 A6BD")
    );
}

//! How values decode, and the system variable examples in DWIN's T5L DGUSII
//! Application Development Guide (§5.1), framed by degus-codec.

use std::collections::BTreeMap;
use std::fmt::Debug;

use degus_codec::{Crc, Frame, Response};
use degus_serde::{DecodeError, Deserializer, from_bytes};
use hex_literal::hex;
use serde::Deserialize;
use serde::de::DeserializeOwned;

/// `bytes` decode to `value`.
fn decodes<T: DeserializeOwned + PartialEq + Debug>(bytes: &[u8], value: T) {
    assert_eq!(from_bytes::<T>(bytes), Ok(value));
}

#[test]
fn numbers_are_big_endian() {
    decodes(&hex!("1234"), 0x1234_u16);
    decodes(&hex!("FFFE"), -2_i16);
    decodes(&hex!("12345678"), 0x1234_5678_u32);
    decodes(&hex!("FFFE7960"), -100_000_i32);
    decodes(&hex!("0102030405060708"), 0x0102_0304_0506_0708_u64);
    decodes(&hex!("FFFFFFFFFFFFFFFF"), -1_i64);
    decodes(&hex!("3FC00000"), 1.5_f32);
    decodes(&hex!("C000000000000000"), -2.0_f64);
    decodes(&hex!("12"), 0x12_u8);
    decodes(&hex!("FF"), -1_i8);
}

#[derive(Debug, PartialEq, Deserialize)]
struct MyData {
    a_msb: u8,
    a_lsb: u8,
    b: u16,
    c: u32,
}

/// dguscard's example: values read from `0x1000` on, each VP holding its
/// own address, taken in the order they were written.
#[test]
fn values_fill_the_vps_one_after_the_other() {
    let bytes = hex!("1000 1001 1002 1003 1004 1005 1006 1007 1008 1009 100A 100B");
    let mut vps = Deserializer::new(&bytes);
    assert_eq!(vps.take::<u16>(), Ok(0x1000));
    assert_eq!(vps.take::<u32>(), Ok(0x1001_1002));
    assert_eq!(vps.take::<u64>(), Ok(0x1003_1004_1005_1006));
    assert_eq!(
        vps.take::<MyData>(),
        Ok(MyData {
            a_msb: 0x10,
            a_lsb: 0x07,
            b: 0x1008,
            c: 0x1009_100A,
        })
    );
    assert_eq!(vps.take::<(u8, u8)>(), Ok((0x10, 0x0B)));
    assert_eq!(vps.rest(), []);
}

#[test]
fn bools_are_words() {
    decodes(&hex!("0001"), true);
    decodes(&hex!("0000"), false);
    assert_eq!(from_bytes::<bool>(&hex!("0100")), Err(DecodeError::BadBool));
    assert_eq!(from_bytes::<bool>(&hex!("0002")), Err(DecodeError::BadBool));
}

#[derive(Debug, PartialEq, Deserialize)]
enum Speed {
    Off,
    Low,
    Medium,
    High,
}

#[test]
fn unit_variants_are_their_index() {
    decodes(&hex!("0000"), Speed::Off);
    decodes(&hex!("0002"), Speed::Medium);
    decodes(&hex!("0003"), Speed::High);
    assert_eq!(from_bytes::<Speed>(&hex!("0004")), Err(DecodeError::Invalid));
}

#[derive(Debug, PartialEq, Deserialize)]
struct Page(u16);

#[derive(Debug, PartialEq, Deserialize)]
struct Nothing;

#[test]
fn newtypes_are_what_they_hold_and_units_are_nothing() {
    decodes(&hex!("0007"), Page(7));
    decodes(&[], ());
    decodes(&[], Nothing);
    decodes(&hex!("0001"), (Nothing, Page(1), ()));
}

#[test]
fn arrays_are_their_elements() {
    decodes(&hex!("1234 5678 9ABC"), [0x1234_u16, 0x5678, 0x9ABC]);
    decodes(&hex!("DEADBEEF"), [0xDE_u8, 0xAD, 0xBE, 0xEF]);
    decodes(&hex!("0001 0002"), [Page(1), Page(2)]);
}

#[test]
fn what_carries_no_length_does_not_decode() {
    assert_eq!(
        from_bytes::<Vec<u16>>(&hex!("0001 0002")),
        Err(DecodeError::Unsupported)
    );
    assert_eq!(from_bytes::<&str>(b"Hi"), Err(DecodeError::Unsupported));
}

#[derive(Debug, PartialEq, Deserialize)]
enum WithData {
    Newtype(u16),
    Tuple(u16, u16),
    Struct { a: u16 },
}

#[test]
fn what_has_no_layout_fails() {
    assert_eq!(from_bytes::<Option<u16>>(&hex!("0001")), Err(DecodeError::Unsupported));
    assert_eq!(
        from_bytes::<BTreeMap<u16, u16>>(&hex!("0001 0002")),
        Err(DecodeError::Unsupported)
    );
    for index in [hex!("0000 0001"), hex!("0001 0001"), hex!("0002 0001")] {
        assert_eq!(from_bytes::<WithData>(&index), Err(DecodeError::Unsupported));
    }
}

#[test]
fn from_bytes_takes_all_the_bytes() {
    assert_eq!(from_bytes::<u16>(&hex!("0001 0002")), Err(DecodeError::TrailingBytes));
    assert_eq!(from_bytes::<u32>(&hex!("0001")), Err(DecodeError::UnexpectedEnd));
    assert_eq!(from_bytes::<u16>(&[]), Err(DecodeError::UnexpectedEnd));
}

#[test]
fn a_failed_take_leaves_the_bytes_as_they_were() {
    let bytes = hex!("0001 0005");
    let mut vps = Deserializer::new(&bytes);
    assert_eq!(vps.take::<(u16, bool)>(), Err(DecodeError::BadBool));
    assert_eq!(vps.rest(), bytes);
    assert_eq!(vps.take::<(u16, u32)>(), Err(DecodeError::UnexpectedEnd));
    assert_eq!(vps.rest(), bytes);
    assert_eq!(vps.take::<u32>(), Ok(0x0001_0005));
}

/// Decodes the data of one whole response.
fn answer<T: DeserializeOwned>(bytes: &[u8], crc: Option<Crc>) -> T {
    let (frame, []) = Frame::take_from_bytes(bytes).unwrap() else {
        panic!("not one frame");
    };
    let Response::Data { data, .. } = Response::decode(frame.content(crc).unwrap()).unwrap() else {
        panic!("not a data frame");
    };
    from_bytes(data).unwrap()
}

/// `RTC` (`0x0010`).
#[derive(Debug, PartialEq, Deserialize)]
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

#[test]
fn speaks_the_guides_system_variable_examples() {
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
        answer::<Rtc>(&hex!("5AA5 0C 83 0010 04 130A 0100 0B0C 0D00"), Crc::off()),
        rtc
    );
    assert_eq!(answer::<Page>(&hex!("5AA5 06 83 0014 01 0007"), Crc::off()), Page(7));
}

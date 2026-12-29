use super::fingerprint::crc32;
use super::message_type::{decode_type, encode_type};
use super::*;
use crate::error::CodecError;

const TXN: [u8; 12] = [
    0xb7, 0xe7, 0xa7, 0x01, 0xbc, 0x34, 0xd6, 0x86, 0xfa, 0x87, 0xdf, 0xae,
];

fn request() -> StunMessage {
    StunMessage {
        class: Class::Request,
        method: method::BINDING,
        transaction_id: TXN,
        attributes: vec![],
    }
}

#[test]
fn crc32_check_value() {
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
}

#[test]
fn message_type_encoding() {
    assert_eq!(encode_type(Class::Request, method::BINDING), 0x0001);
    assert_eq!(encode_type(Class::SuccessResponse, method::BINDING), 0x0101);
    assert_eq!(
        decode_type(0x0101),
        (Class::SuccessResponse, method::BINDING)
    );
    // Allocate (0x003) error response = 0x0113
    assert_eq!(encode_type(Class::ErrorResponse, 0x003), 0x0113);
}

#[test]
fn xor_mapped_ipv4_matches_rfc5769() {
    // RFC 5769 §2.2: 192.0.2.1:32853
    let addr: SocketAddr = "192.0.2.1:32853".parse().unwrap();
    let v = encode_xor_address(addr, &TXN);
    assert_eq!(&v[..], &[0x00, 0x01, 0xa1, 0x47, 0xe1, 0x12, 0xa6, 0x43]);
    assert_eq!(decode_xor_address(&v, &TXN).unwrap(), addr);
}

#[test]
fn xor_mapped_ipv6_roundtrip() {
    let addr: SocketAddr = "[2001:db8:1234:5678:11:2233:4455:6677]:32853"
        .parse()
        .unwrap();
    let v = encode_xor_address(addr, &TXN);
    assert_eq!(v.len(), 20);
    assert_eq!(decode_xor_address(&v, &TXN).unwrap(), addr);
}

#[test]
fn binding_request_roundtrip() {
    let bytes = request().encode(false);
    assert_eq!(bytes.len(), HEADER_LEN);
    assert!(looks_like_stun(&bytes));
    assert_eq!(StunMessage::parse(&bytes).unwrap(), request());
}

#[test]
fn binding_success_roundtrip_with_fingerprint() {
    let addr: SocketAddr = "198.51.100.7:40000".parse().unwrap();
    let msg = StunMessage::binding_success(TXN, addr);
    let bytes = msg.encode(true);
    let parsed = StunMessage::parse(&bytes).unwrap();
    assert_eq!(parsed.class, Class::SuccessResponse);
    let a = parsed.attribute(attr::XOR_MAPPED_ADDRESS).unwrap();
    assert_eq!(decode_xor_address(&a.value, &TXN).unwrap(), addr);
    assert!(parsed.attribute(attr::FINGERPRINT).is_some());
}

#[test]
fn corrupted_fingerprint_is_rejected() {
    let addr: SocketAddr = "198.51.100.7:40000".parse().unwrap();
    let mut raw = StunMessage::binding_success(TXN, addr)
        .encode(true)
        .to_vec();
    raw[HEADER_LEN + 5] ^= 0xFF; // flip a payload byte
    assert_eq!(
        StunMessage::parse(&Bytes::from(raw)),
        Err(CodecError::BadFingerprint)
    );
}

#[test]
fn malformed_input_never_panics() {
    assert_eq!(
        StunMessage::parse(&Bytes::from_static(&[0u8; 5])),
        Err(CodecError::TooShort)
    );

    let mut raw = request().encode(false).to_vec();
    raw[4] ^= 1;
    assert_eq!(
        StunMessage::parse(&Bytes::from(raw)),
        Err(CodecError::BadMagicCookie)
    );

    let mut raw = request().encode(false).to_vec();
    raw[3] = 4; // claims 4 bytes of attributes that are not there
    assert_eq!(
        StunMessage::parse(&Bytes::from(raw)),
        Err(CodecError::BadLength)
    );

    // ChannelData-looking packet
    let mut raw = vec![0x40, 0x01, 0, 0];
    raw.extend_from_slice(&[0u8; 16]);
    assert_eq!(
        StunMessage::parse(&Bytes::from(raw)),
        Err(CodecError::BadHeader)
    );

    // attribute claims more bytes than available
    let mut raw = request().encode(false).to_vec();
    raw[3] = 4;
    raw.extend_from_slice(&[0x00, 0x20, 0x00, 0x40]);
    assert_eq!(
        StunMessage::parse(&Bytes::from(raw)),
        Err(CodecError::BadAttribute)
    );

    assert!(decode_xor_address(&[0, 1, 2], &TXN).is_err());
}

#[test]
fn attributes_after_message_integrity_are_ignored() {
    let mut raw = request().encode_with_integrity(b"key", false).to_vec();
    raw.extend_from_slice(&[0x00, 0x12, 0x00, 0x04, 1, 2, 3, 4]); // unsigned XOR-PEER-ADDRESS
    raw[3] += 8;
    let msg = StunMessage::parse(&Bytes::from(raw)).unwrap();
    assert_eq!(msg.attributes.len(), 1);
    assert!(msg.attribute(attr::MESSAGE_INTEGRITY).is_some());

    // FINGERPRINT legitimately follows MESSAGE-INTEGRITY.
    let signed = request().encode_with_integrity(b"key", true);
    let msg = StunMessage::parse(&signed).unwrap();
    assert!(msg.attribute(attr::FINGERPRINT).is_some());
}

#[test]
fn attribute_padding_is_handled() {
    let msg = StunMessage {
        class: Class::Request,
        method: method::BINDING,
        transaction_id: TXN,
        attributes: vec![Attribute {
            kind: 0x8022, // SOFTWARE
            value: Bytes::from_static(b"abcde"),
        }],
    };
    let bytes = msg.encode(false);
    assert_eq!(bytes.len(), HEADER_LEN + 4 + 8);
    assert_eq!(StunMessage::parse(&bytes).unwrap(), msg);
}

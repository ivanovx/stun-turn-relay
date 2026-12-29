//! Decides what a datagram is (RFC 5766 §11.5: first two bits `00` = STUN, `01` = ChannelData).
//! Pure, no I/O.

use crate::error::TurnError;
use crate::protocol::stun::{self, Class, StunMessage};
use crate::protocol::turn::{self, method};
use bytes::Bytes;
use std::net::SocketAddr;
use tracing::debug;

#[derive(Debug)]
pub(super) enum Datagram {
    /// Already answered: send this back to the source.
    Reply(Bytes),
    /// TURN request, with its raw bytes (needed for MESSAGE-INTEGRITY).
    Request(StunMessage, Bytes),
    SendIndication(StunMessage),
    /// The payload is a zero-copy slice of the datagram.
    ChannelData {
        channel: u16,
        payload: Bytes,
    },
    Drop,
}

pub(super) fn classify(data: Bytes, src: SocketAddr) -> Datagram {
    if turn::is_channel_data(&data) {
        return match turn::parse_channel_data(&data) {
            Ok((channel, payload)) => Datagram::ChannelData { channel, payload },
            Err(error) => {
                debug!(%src, %error, "dropping malformed ChannelData");
                Datagram::Drop
            }
        };
    }
    if !stun::looks_like_stun(&data) {
        debug!(%src, len = data.len(), "ignoring non-STUN datagram");
        return Datagram::Drop;
    }
    match StunMessage::parse(&data) {
        Ok(msg) => classify_stun(msg, data, src),
        Err(error) => {
            debug!(%src, %error, "dropping malformed STUN message");
            Datagram::Drop
        }
    }
}

fn classify_stun(msg: StunMessage, raw: Bytes, src: SocketAddr) -> Datagram {
    match (msg.class, msg.method) {
        (Class::Request, stun::method::BINDING) => {
            let unknown = turn::unknown_attributes(&msg);
            Datagram::Reply(if unknown.is_empty() {
                StunMessage::binding_success(msg.transaction_id, src).encode(true)
            } else {
                turn::unknown_attributes_response(&msg, &unknown)
            })
        }
        (
            Class::Request,
            method::ALLOCATE | method::REFRESH | method::CREATE_PERMISSION | method::CHANNEL_BIND,
        ) => Datagram::Request(msg, raw),
        (Class::Request, _) => Datagram::Reply(turn::error_response(
            msg.method,
            msg.transaction_id,
            TurnError::BadRequest,
        )),
        (Class::Indication, method::SEND) if turn::unknown_attributes(&msg).is_empty() => {
            Datagram::SendIndication(msg)
        }
        _ => {
            debug!(%src, class = ?msg.class, method = msg.method, "ignoring STUN message");
            Datagram::Drop
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::stun::{attr, decode_xor_address, method};
    use crate::protocol::turn::decode_error_code;

    const TXN: [u8; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

    fn msg(class: Class, method: u16) -> Bytes {
        StunMessage {
            class,
            method,
            transaction_id: TXN,
            attributes: vec![],
        }
        .encode(false)
    }

    fn src() -> SocketAddr {
        "203.0.113.5:54321".parse().unwrap()
    }

    #[test]
    fn binding_request_gets_reflexive_address() {
        let Datagram::Reply(resp) = classify(msg(Class::Request, method::BINDING), src()) else {
            panic!("expected reply");
        };
        let parsed = StunMessage::parse(&resp).unwrap();
        assert_eq!(parsed.class, Class::SuccessResponse);
        assert_eq!(parsed.transaction_id, TXN);
        let a = parsed.attribute(attr::XOR_MAPPED_ADDRESS).unwrap();
        assert_eq!(decode_xor_address(&a.value, &TXN).unwrap(), src());
        assert!(parsed.attribute(attr::FINGERPRINT).is_some());
    }

    #[test]
    fn garbage_and_binding_indication_are_dropped() {
        assert!(matches!(
            classify(Bytes::from_static(b"hello"), src()),
            Datagram::Drop
        ));
        assert!(matches!(
            classify(msg(Class::Indication, method::BINDING), src()),
            Datagram::Drop
        ));
    }

    #[test]
    fn turn_messages_are_routed() {
        for m in [
            turn::method::ALLOCATE,
            turn::method::REFRESH,
            turn::method::CREATE_PERMISSION,
            turn::method::CHANNEL_BIND,
        ] {
            assert!(matches!(
                classify(msg(Class::Request, m), src()),
                Datagram::Request(..)
            ));
        }
        assert!(matches!(
            classify(msg(Class::Indication, turn::method::SEND), src()),
            Datagram::SendIndication(..)
        ));
    }

    #[test]
    fn channel_data_is_demultiplexed() {
        let frame = turn::encode_channel_data(0x4005, b"rtp");
        match classify(frame, src()) {
            Datagram::ChannelData { channel, payload } => {
                assert_eq!(channel, 0x4005);
                assert_eq!(&payload[..], b"rtp");
            }
            other => panic!("unexpected: {other:?}"),
        }
        // Truncated frame is dropped.
        assert!(matches!(
            classify(Bytes::from_static(&[0x40, 0x00, 0x00, 0x20, 1]), src()),
            Datagram::Drop
        ));
    }

    #[test]
    fn unsupported_request_gets_400() {
        // 0x00A (Connect, RFC 6062) is not supported.
        let Datagram::Reply(resp) = classify(msg(Class::Request, 0x00A), src()) else {
            panic!("expected reply");
        };
        let parsed = StunMessage::parse(&resp).unwrap();
        assert_eq!(parsed.class, Class::ErrorResponse);
        let code = parsed.attribute(turn::attr::ERROR_CODE).unwrap();
        assert_eq!(decode_error_code(&code.value), Some(400));
    }
}

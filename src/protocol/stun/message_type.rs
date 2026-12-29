//! The 14-bit message type: class and method bits are interleaved (RFC 8489 §5).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Request,
    Indication,
    SuccessResponse,
    ErrorResponse,
}

pub(super) fn encode_type(class: Class, method: u16) -> u16 {
    let class_bits = match class {
        Class::Request => 0x0000,
        Class::Indication => 0x0010,
        Class::SuccessResponse => 0x0100,
        Class::ErrorResponse => 0x0110,
    };
    class_bits | (method & 0x000F) | ((method & 0x0070) << 1) | ((method & 0x0F80) << 2)
}

pub(super) fn decode_type(message_type: u16) -> (Class, u16) {
    let class = match message_type & 0x0110 {
        0x0000 => Class::Request,
        0x0010 => Class::Indication,
        0x0100 => Class::SuccessResponse,
        _ => Class::ErrorResponse,
    };
    let method =
        (message_type & 0x000F) | ((message_type & 0x00E0) >> 1) | ((message_type & 0x3E00) >> 2);
    (class, method)
}

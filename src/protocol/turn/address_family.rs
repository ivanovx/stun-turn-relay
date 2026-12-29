use super::attr;
use crate::error::TurnError;
use crate::protocol::stun::StunMessage;
use std::net::IpAddr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressFamily {
    Ipv4,
    Ipv6,
}

impl AddressFamily {
    pub fn of(ip: IpAddr) -> Self {
        match ip {
            IpAddr::V4(_) => AddressFamily::Ipv4,
            IpAddr::V6(_) => AddressFamily::Ipv6,
        }
    }

    /// REQUESTED-ADDRESS-FAMILY of a request: family (1 byte) + 3 reserved bytes.
    pub fn requested(msg: &StunMessage) -> Result<Option<Self>, TurnError> {
        let Some(attribute) = msg.attribute(attr::REQUESTED_ADDRESS_FAMILY) else {
            return Ok(None);
        };
        match attribute.value[..] {
            [0x01, _, _, _] => Ok(Some(AddressFamily::Ipv4)),
            [0x02, _, _, _] => Ok(Some(AddressFamily::Ipv6)),
            [_, _, _, _] => Err(TurnError::UnsupportedAddressFamily),
            _ => Err(TurnError::BadRequest),
        }
    }
}

//! `IpRange`: a single IP, a CIDR block (10.0.0.0/8) or a range (10.0.0.0-10.255.255.255).

use std::net::IpAddr;
use std::str::FromStr;

/// Inclusive address range; both ends belong to the same family.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IpRange {
    first: IpAddr,
    last: IpAddr,
}

impl IpRange {
    pub fn contains(&self, ip: IpAddr) -> bool {
        // `IpAddr` sorts every IPv4 address before every IPv6 one, so families never mix.
        (self.first..=self.last).contains(&ip)
    }

    fn between(first: IpAddr, last: IpAddr) -> Result<Self, &'static str> {
        if first.is_ipv4() != last.is_ipv4() {
            return Err("mixed address families");
        }
        if first > last {
            return Err("range start is after its end");
        }
        Ok(IpRange { first, last })
    }

    fn cidr(ip: IpAddr, prefix: u32) -> Result<Self, &'static str> {
        let (first, last) = match ip {
            IpAddr::V4(v4) => {
                if prefix > 32 {
                    return Err("IPv4 prefix must be 0..=32");
                }
                let host_bits = u32::MAX.checked_shr(prefix).unwrap_or(0);
                let bits = u32::from(v4);
                (
                    IpAddr::V4((bits & !host_bits).into()),
                    IpAddr::V4((bits | host_bits).into()),
                )
            }
            IpAddr::V6(v6) => {
                if prefix > 128 {
                    return Err("IPv6 prefix must be 0..=128");
                }
                let host_bits = u128::MAX.checked_shr(prefix).unwrap_or(0);
                let bits = u128::from(v6);
                (
                    IpAddr::V6((bits & !host_bits).into()),
                    IpAddr::V6((bits | host_bits).into()),
                )
            }
        };
        Ok(IpRange { first, last })
    }
}

impl FromStr for IpRange {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        parse(s.trim()).map_err(|reason| format!("{reason} in {s:?}"))
    }
}

fn parse(s: &str) -> Result<IpRange, &'static str> {
    if let Some((first, last)) = s.split_once('-') {
        return IpRange::between(parse_ip(first)?, parse_ip(last)?);
    }
    if let Some((ip, prefix)) = s.split_once('/') {
        let prefix = prefix.trim().parse().map_err(|_| "invalid prefix length")?;
        return IpRange::cidr(parse_ip(ip)?, prefix);
    }
    let ip = parse_ip(s)?;
    IpRange::between(ip, ip)
}

fn parse_ip(s: &str) -> Result<IpAddr, &'static str> {
    s.trim().parse().map_err(|_| "invalid IP address")
}

//! Datagrams the kernel dropped before the relay could read them (Linux only).

use std::fs;

/// UDP receive-buffer overflows in this network namespace since it was created. In a container
/// that is the relay alone; with host networking it covers the whole host.
pub(super) fn receive_drops() -> Option<u64> {
    let ipv4 = parse_snmp(&fs::read_to_string("/proc/net/snmp").ok()?)?;
    let ipv6 = fs::read_to_string("/proc/net/snmp6")
        .ok()
        .and_then(|text| parse_snmp6(&text))
        .unwrap_or(0);
    Some(ipv4 + ipv6)
}

/// `/proc/net/snmp` has a line of column names followed by a line of values.
fn parse_snmp(text: &str) -> Option<u64> {
    let mut udp = text.lines().filter_map(|line| line.strip_prefix("Udp: "));
    let (names, values) = (udp.next()?, udp.next()?);
    let column = names.split(' ').position(|name| name == "RcvbufErrors")?;
    values.split(' ').nth(column)?.parse().ok()
}

/// `/proc/net/snmp6` has one `name value` pair per line.
fn parse_snmp6(text: &str) -> Option<u64> {
    let line = text.lines().find(|l| l.starts_with("Udp6RcvbufErrors"))?;
    line.split_whitespace().nth(1)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_receive_buffer_errors() {
        let snmp = "Tcp: A B\nTcp: 1 2\nUdp: InDatagrams NoPorts InErrors OutDatagrams RcvbufErrors SndbufErrors\nUdp: 10 4 7 11 5 0\nUdpLite: RcvbufErrors\nUdpLite: 9\n";
        assert_eq!(parse_snmp(snmp), Some(5));
        assert_eq!(parse_snmp("Tcp: A\nTcp: 1\n"), None);

        let snmp6 = "Udp6InErrors  \t3\nUdp6RcvbufErrors                \t2\n";
        assert_eq!(parse_snmp6(snmp6), Some(2));
        assert_eq!(parse_snmp6(""), None);
    }
}

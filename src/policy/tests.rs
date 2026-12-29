use super::*;

fn blocked(s: &str) -> bool {
    forbidden_reason(s.parse().unwrap()).is_some()
}

fn ip(s: &str) -> IpAddr {
    s.parse().unwrap()
}

#[test]
fn blocks_internal_ipv4() {
    for ip in [
        "127.0.0.1",
        "127.255.255.254",
        "10.1.2.3",
        "172.16.0.1",
        "172.31.255.255",
        "192.168.1.1",
        "169.254.169.254",
        "0.0.0.0",
        "0.1.2.3",
        "224.0.0.1",
        "239.255.255.255",
        "255.255.255.255",
        "100.64.0.1",
        "100.100.100.200",
        "100.127.255.255",
        "192.0.0.1",
        "198.18.0.1",
        "198.19.255.255",
        "240.0.0.1",
    ] {
        assert!(blocked(ip), "{ip} should be blocked");
    }
}

#[test]
fn allows_public_ipv4() {
    for ip in [
        "8.8.8.8",
        "203.0.113.10",
        "172.15.0.1",
        "172.32.0.1",
        "192.169.0.1",
        "1.1.1.1",
        "100.63.255.255",
        "100.128.0.0",
        "192.0.1.1",
        "198.17.255.255",
        "198.20.0.0",
        "223.255.255.255",
    ] {
        assert!(!blocked(ip), "{ip} should be allowed");
    }
}

#[test]
fn blocks_internal_ipv6() {
    for ip in [
        "::1",
        "::",
        "fc00::1",
        "fd12:3456::1",
        "fe80::1",
        "febf::1",
        "ff02::1",
        "::ffff:127.0.0.1",
        "::ffff:10.0.0.1",
        "::10.0.0.1",
        "64:ff9b::10.0.0.1",
        "64:ff9b:1::1",
        "2002:7f00:1::1",
        "2001::1",
        "fec0::1",
    ] {
        assert!(blocked(ip), "{ip} should be blocked");
    }
}

#[test]
fn allows_public_ipv6() {
    for ip in [
        "2001:4860:4860::8888",
        "2606:4700::1111",
        "::ffff:8.8.8.8",
        "64:ff9b::8.8.8.8",
    ] {
        assert!(!blocked(ip), "{ip} should be allowed");
    }
}

#[test]
fn parses_cidr_range_and_single() {
    let cidr: IpRange = "10.1.2.0/24".parse().unwrap();
    assert!(cidr.contains(ip("10.1.2.0")) && cidr.contains(ip("10.1.2.255")));
    assert!(!cidr.contains(ip("10.1.3.0")) && !cidr.contains(ip("10.1.1.255")));

    let range: IpRange = "192.168.0.0-192.168.0.9".parse().unwrap();
    assert!(range.contains(ip("192.168.0.0")) && range.contains(ip("192.168.0.9")));
    assert!(!range.contains(ip("192.168.0.10")));

    let single: IpRange = "203.0.113.7".parse().unwrap();
    assert!(single.contains(ip("203.0.113.7")) && !single.contains(ip("203.0.113.8")));

    let v6: IpRange = "fd00::/8".parse().unwrap();
    assert!(v6.contains(ip("fd12::1")) && !v6.contains(ip("fe80::1")));

    let all: IpRange = "0.0.0.0/0".parse().unwrap();
    assert!(all.contains(ip("8.8.8.8")) && !all.contains(ip("::1")));

    let host: IpRange = "1.2.3.4/32".parse().unwrap();
    assert!(host.contains(ip("1.2.3.4")) && !host.contains(ip("1.2.3.5")));
}

#[test]
fn rejects_invalid_ranges() {
    for bad in [
        "",
        "nope",
        "10.0.0.0/33",
        "::/129",
        "10.0.0.9-10.0.0.1",
        "10.0.0.1-::1",
        "10.0.0.0/x",
    ] {
        assert!(
            bad.parse::<IpRange>().is_err(),
            "{bad:?} should be rejected"
        );
    }
}

#[test]
fn allowed_overrides_builtin_and_denied_extends_it() {
    let p = PeerPolicy {
        allow_private: false,
        allowed: vec!["10.1.2.0/24".parse().unwrap()],
        denied: vec![
            "8.8.8.0-8.8.8.255".parse().unwrap(),
            "203.0.113.7".parse().unwrap(),
        ],
    };
    assert_eq!(p.check(ip("10.1.2.3")), None); // exception beats the built-in "private" rule
    assert_eq!(p.check(ip("10.9.9.9")), Some("private"));
    assert_eq!(p.check(ip("8.8.8.8")), Some("denied-by-config"));
    assert_eq!(p.check(ip("203.0.113.7")), Some("denied-by-config"));
    assert_eq!(p.check(ip("64:ff9b::8.8.8.8")), Some("denied-by-config"));
    assert_eq!(p.check(ip("1.1.1.1")), None);
    assert_eq!(p.check(ip("::ffff:10.1.2.3")), None); // IPv4-mapped is normalized
}

#[test]
fn allow_private_keeps_configured_denials() {
    let p = PeerPolicy {
        allow_private: true,
        allowed: vec![],
        denied: vec!["10.0.0.0/8".parse().unwrap()],
    };
    assert_eq!(p.check(ip("127.0.0.1")), None);
    assert_eq!(p.check(ip("10.0.0.1")), Some("denied-by-config"));
}

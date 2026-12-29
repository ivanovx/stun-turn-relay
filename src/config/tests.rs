use super::*;
use std::collections::HashMap;

const SECRET: &str = "0123456789abcdef0123";

/// Builds a config; AUTH_SECRET defaults to a valid value unless overridden.
fn cfg(pairs: &[(&str, &str)]) -> Result<Config, ConfigError> {
    let mut m: HashMap<String, String> = HashMap::new();
    m.insert("AUTH_SECRET".into(), SECRET.into());
    for (k, v) in pairs {
        m.insert(k.to_string(), v.to_string());
    }
    Config::from_lookup(|k| m.get(k).cloned())
}

#[test]
fn defaults_are_valid() {
    let c = cfg(&[]).unwrap();
    assert_eq!(c.listen_addr.port(), 3478);
    assert_eq!(c.relay_min_port, 49152);
    assert_eq!(c.allocation_lifetime_secs, 300);
    assert_eq!(c.realm, "relay");
    assert_eq!(c.auth_algos, vec![HmacAlgo::Sha256]);
    assert_eq!(c.credential_grace_secs, 3600);
    assert!(!c.allow_private_peers);
    assert!(!c.log_identities);
    assert!(c.allowed_peer_ips.is_empty() && c.denied_peer_ips.is_empty());
    assert_eq!(c.control_pool, 4096);
}

#[test]
fn secret_is_required_and_long_enough() {
    assert!(Config::from_lookup(|_| None).is_err());
    assert!(cfg(&[("AUTH_SECRET", "short")]).is_err());
}

#[test]
fn custom_values() {
    let c = cfg(&[
        ("LISTEN_ADDR", "127.0.0.1:5000"),
        ("EXTERNAL_IP", "203.0.113.10"),
        ("MAX_ALLOCATIONS", "10"),
        ("MAX_ALLOCATIONS_PER_USER", "2"),
        ("REALM", "example.org"),
        ("ALLOW_PRIVATE_PEERS", "true"),
        ("UDP_WORKERS", "8"),
    ])
    .unwrap();
    assert_eq!(c.listen_addr.port(), 5000);
    assert_eq!(c.external_ip, Some("203.0.113.10".parse().unwrap()));
    assert_eq!(c.max_allocations, 10);
    assert_eq!(c.realm, "example.org");
    assert!(c.allow_private_peers);
    assert_eq!(c.udp_workers, 8);
}

#[test]
fn coturn_migration_settings() {
    let c = cfg(&[
        ("REALM", "telex"),
        ("RELAY_MIN_PORT", "49160"),
        ("RELAY_MAX_PORT", "49200"),
        ("AUTH_HMAC_ALGO", "sha1"),
    ])
    .unwrap();
    assert_eq!(c.realm, "telex");
    assert_eq!(c.auth_algos, vec![HmacAlgo::Sha1]);
    assert_eq!(c.effective_max_allocations(), 41); // 49160..=49200
}

#[test]
fn algorithm_list_parsing() {
    let c = cfg(&[("AUTH_HMAC_ALGO", " SHA1 , sha256 , sha1 ")]).unwrap();
    assert_eq!(c.auth_algos, vec![HmacAlgo::Sha1, HmacAlgo::Sha256]);
    assert!(cfg(&[("AUTH_HMAC_ALGO", "md5")]).is_err());
    // A list with no usable entry is an error.
    assert!(cfg(&[("AUTH_HMAC_ALGO", " , ")]).is_err());
}

#[test]
fn peer_ranges_parsing() {
    let c = cfg(&[
        ("ALLOWED_PEER_IPS", "10.1.2.0/24"),
        (
            "DENIED_PEER_IPS",
            "8.8.8.0-8.8.8.255, 203.0.113.7 ,fd00::/8",
        ),
    ])
    .unwrap();
    assert_eq!(c.allowed_peer_ips.len(), 1);
    assert_eq!(c.denied_peer_ips.len(), 3);
    assert!(cfg(&[("DENIED_PEER_IPS", "10.0.0.0/99")]).is_err());
    assert!(cfg(&[("ALLOWED_PEER_IPS", "not-an-ip")]).is_err());
}

#[test]
fn grace_is_bounded() {
    assert_eq!(
        cfg(&[("CREDENTIAL_GRACE_SECS", "0")])
            .unwrap()
            .credential_grace_secs,
        0
    );
    assert!(cfg(&[("CREDENTIAL_GRACE_SECS", "86401")]).is_err());
}

#[test]
fn rejects_inverted_port_range() {
    assert!(cfg(&[("RELAY_MIN_PORT", "50000"), ("RELAY_MAX_PORT", "49999")]).is_err());
}

#[test]
fn listener_port_must_be_outside_relay_range() {
    let with_port = |addr| {
        cfg(&[
            ("LISTEN_ADDR", addr),
            ("RELAY_MIN_PORT", "50000"),
            ("RELAY_MAX_PORT", "50010"),
        ])
    };
    assert!(with_port("0.0.0.0:49999").is_ok());
    assert!(with_port("0.0.0.0:50000").is_err());
    assert!(with_port("0.0.0.0:50010").is_err());
    assert!(with_port("0.0.0.0:50011").is_ok());
}

#[test]
fn udp_workers_are_bounded() {
    assert_eq!(cfg(&[("UDP_WORKERS", "1")]).unwrap().udp_workers, 1);
    assert_eq!(cfg(&[("UDP_WORKERS", "64")]).unwrap().udp_workers, 64);
    assert!(cfg(&[("UDP_WORKERS", "0")]).is_err());
    assert!(cfg(&[("UDP_WORKERS", "65")]).is_err());
}

#[test]
fn rejects_garbage_and_excessive_lifetime() {
    assert!(cfg(&[("LISTEN_ADDR", "nope")]).is_err());
    assert!(cfg(&[("ALLOCATION_LIFETIME_SECS", "601")]).is_err());
    assert!(cfg(&[("ALLOW_PRIVATE_PEERS", "maybe")]).is_err());
}

#[test]
fn debug_redacts_secret() {
    let c = cfg(&[]).unwrap();
    assert!(!format!("{c:?}").contains(SECRET));
}

#[test]
fn bitrate_limit_is_bounded_and_can_be_disabled() {
    let bitrate = |value| cfg(&[("MAX_BITRATE_KBPS", value)]);
    assert_eq!(cfg(&[]).unwrap().max_bitrate_kbps, 5000);
    assert_eq!(bitrate("0").unwrap().max_bitrate_kbps, 0);
    assert!(bitrate("32").is_ok());
    assert!(bitrate("31").is_err());
    assert!(bitrate("10000001").is_err());
}

#[test]
fn external_ip_must_match_the_listener_family() {
    let with = |listen, external| cfg(&[("LISTEN_ADDR", listen), ("EXTERNAL_IP", external)]);
    assert!(with("0.0.0.0:3478", "203.0.113.10").is_ok());
    assert!(with("[::]:3478", "2001:db8::1").is_ok());
    assert!(with("0.0.0.0:3478", "2001:db8::1").is_err());
    assert!(with("[::]:3478", "203.0.113.10").is_err());
}

use super::{arg_or, invalid};
use crate::auth::HmacAlgo;
use crate::loadtest::{Params, run};
use std::net::{IpAddr, Ipv4Addr};
use std::process::ExitCode;

const USAGE: &str = "\
usage: stun-turn-relay loadtest <server_addr> [clients=50] [seconds=10] [pps=50] [payload=160]
env:   AUTH_SECRET (required, same as the server), REALM (default: relay),
       AUTH_HMAC_ALGO (first entry is used, default: sha256),
       LOADTEST_PEER_IP (default: 127.0.0.1; the relay must be allowed to reach it,
       e.g. run the server with ALLOW_PRIVATE_PEERS=true for loopback/private peers)";

pub async fn loadtest(args: &[String]) -> ExitCode {
    let params = match parse(args) {
        Ok(params) => params,
        Err(message) => return invalid(&format!("{message}\n{USAGE}")),
    };
    println!(
        "running load test ({} clients, {} s)...",
        params.clients, params.seconds
    );
    let report = run(&params).await;
    report.print(&params);
    if report.clients_ok == 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn parse(args: &[String]) -> Result<Params, String> {
    let server = args.first().ok_or("missing server_addr")?;
    let params = Params {
        server: server
            .parse()
            .map_err(|_| format!("invalid server_addr: {server}"))?,
        clients: arg_or(args, 1, "clients", 50)?,
        seconds: arg_or(args, 2, "seconds", 10)?,
        pps: arg_or(args, 3, "pps", 50)?,
        payload: arg_or(args, 4, "payload", 160)?,
        secret: env("AUTH_SECRET").ok_or("AUTH_SECRET is required")?,
        realm: env("REALM").unwrap_or_else(|| "relay".to_string()),
        algo: algorithm()?,
        peer_ip: peer_ip()?,
    };
    let in_range = params.clients >= 1
        && params.seconds >= 1
        && (1..=1000).contains(&params.pps)
        && params.payload <= 1400;
    if !in_range {
        return Err(
            "invalid arguments (clients/seconds >= 1, 1 <= pps <= 1000, payload <= 1400)".into(),
        );
    }
    Ok(params)
}

fn algorithm() -> Result<HmacAlgo, String> {
    let Some(list) = env("AUTH_HMAC_ALGO") else {
        return Ok(HmacAlgo::Sha256);
    };
    let first = list.split(',').next().unwrap_or("");
    first
        .parse()
        .map_err(|e| format!("invalid AUTH_HMAC_ALGO: {e}"))
}

fn peer_ip() -> Result<IpAddr, String> {
    match env("LOADTEST_PEER_IP") {
        Some(ip) => ip.parse().map_err(|_| "invalid LOADTEST_PEER_IP".into()),
        None => Ok(Ipv4Addr::LOCALHOST.into()),
    }
}

fn env(key: &str) -> Option<String> {
    std::env::var(key).ok()
}

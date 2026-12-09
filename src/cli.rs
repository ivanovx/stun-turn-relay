use crate::auth::hmac_auth::HmacAuth;
use crate::config;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

pub const USAGE: &str = "usage: stun-turn-relay                                   run the server (configured via environment)\n\
     stun-turn-relay mint-credentials <user_id> [ttl_secs]   print time-limited TURN credentials (needs AUTH_SECRET)\n\
     stun-turn-relay loadtest <server_addr> [clients] [seconds] [pps] [payload]";

pub fn mint_credentials(args: &[String]) -> ExitCode {
    let Some(user_id) = args.first() else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let ttl = parse_ttl(args.get(1));
    let ttl = match ttl {
        Ok(ttl) => ttl,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::from(2);
        }
    };
    let cfg = match config::Config::from_env() {
        Ok(cfg) => cfg,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::from(2);
        }
    };

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs());
    let expiry = now + ttl;
    let (username, password) = HmacAuth::new(&cfg.auth_secret, &cfg.realm)
        .with_algos(cfg.auth_algos.clone())
        .issue_credentials(user_id, expiry);

    println!("username={username}");
    println!("password={password}");
    println!("realm={}", cfg.realm);
    println!("expires_unix={expiry}");
    ExitCode::SUCCESS
}

fn parse_ttl(value: Option<&String>) -> Result<u64, String> {
    match value {
        None => Ok(3600),
        Some(value) => value
            .parse()
            .map_err(|_| format!("invalid ttl_secs: {value}")),
    }
}

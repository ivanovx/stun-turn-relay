//! Subcommands other than running the server.

mod loadtest;
mod mint;

pub use loadtest::loadtest;
pub use mint::mint_credentials;

use std::process::ExitCode;

const USAGE: &str = "\
usage: stun-turn-relay                                   run the server (configured via environment)
       stun-turn-relay mint-credentials <user_id> [ttl_secs]   print time-limited TURN credentials (needs AUTH_SECRET)
       stun-turn-relay loadtest <server_addr> [clients] [seconds] [pps] [payload]";

pub fn usage() -> ExitCode {
    invalid(USAGE)
}

/// Reports wrong usage or configuration (exit code 2).
fn invalid(message: &str) -> ExitCode {
    eprintln!("{message}");
    ExitCode::from(2)
}

/// Positional argument, or `default` when it is missing.
fn arg_or<T: std::str::FromStr>(
    args: &[String],
    index: usize,
    name: &str,
    default: T,
) -> Result<T, String> {
    match args.get(index) {
        None => Ok(default),
        Some(raw) => raw.parse().map_err(|_| format!("invalid {name}: {raw}")),
    }
}

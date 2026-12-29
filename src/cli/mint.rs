use super::{arg_or, invalid, usage};
use crate::auth::CredentialIssuer;
use crate::clock::unix_now;
use crate::config::Config;
use std::process::ExitCode;

const DEFAULT_TTL_SECS: u64 = 3600;

/// Prints credentials exactly as the messenger backend would issue them.
pub fn mint_credentials(args: &[String]) -> ExitCode {
    let Some(user_id) = args.first() else {
        return usage();
    };
    let ttl = match arg_or(args, 1, "ttl_secs", DEFAULT_TTL_SECS) {
        Ok(ttl) => ttl,
        Err(message) => return invalid(&message),
    };
    let cfg = match Config::from_env() {
        Ok(cfg) => cfg,
        Err(error) => return invalid(&error.to_string()),
    };

    let expiry = unix_now().saturating_add(ttl);
    let (username, password) =
        CredentialIssuer::new(cfg.auth_secret.expose()).issue(user_id, expiry, cfg.auth_algos[0]);
    println!("username={username}");
    println!("password={password}");
    println!("realm={}", cfg.realm);
    println!("expires_unix={expiry}");
    ExitCode::SUCCESS
}

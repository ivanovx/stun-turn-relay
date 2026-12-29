//! Lightweight STUN/TURN relay (UDP). See `docs/01-architecture.md` for the big picture.

mod allocation;
mod app;
mod auth;
mod cli;
mod clock;
mod config;
mod control;
mod error;
mod loadtest;
mod policy;
mod protocol;
mod rate_limit;
mod registry;
mod telemetry;
mod transport;
mod udp;

#[cfg(test)]
mod e2e;

use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => app::run().await,
        Some("mint-credentials") => cli::mint_credentials(&args[1..]),
        Some("loadtest") => cli::loadtest(&args[1..]).await,
        Some(_) => cli::usage(),
    }
}

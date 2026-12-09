mod allocation;
mod app;
mod auth;
mod cli;
mod config;
mod error;
mod loadtest;
mod protocol;
mod registry;
mod telemetry;
mod transport;
mod types;

#[cfg(test)]
mod e2e;

use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => {}
        Some("mint-credentials") => return cli::mint_credentials(&args[1..]),
        Some("loadtest") => return loadtest::run_cli(&args[1..]).await,
        Some(_) => {
            eprintln!("{}", cli::USAGE);
            return ExitCode::from(2);
        }
    }
    app::run().await
}

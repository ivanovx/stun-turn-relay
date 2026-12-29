//! End-to-end tests over loopback: real sockets, registry, allocations and credentials.
//! Every test server uses its own relay port range, so the tests can run in parallel.

mod auth;
mod client;
mod compatibility;
mod limits;
mod load;
mod peers;
mod relay;
mod robustness;
mod server;
mod session;

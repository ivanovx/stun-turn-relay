//! Client-facing transport: datagram classification and the receive loop.

mod classify;
mod listener;

pub use listener::Listener;

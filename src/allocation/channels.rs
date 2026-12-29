use crate::error::TurnError;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::Duration;
use tokio::time::Instant;

/// Channel binding lifetime (RFC 5766 §11).
const LIFETIME: Duration = Duration::from_secs(600);
const MAX_CHANNELS: usize = 128;

struct Binding {
    peer: SocketAddr,
    expires_at: Instant,
}

/// Channel bindings, looked up by channel (client -> peer) and by peer (peer -> client).
#[derive(Default)]
pub(super) struct Channels {
    by_channel: HashMap<u16, Binding>,
    by_peer: HashMap<SocketAddr, u16>,
}

impl Channels {
    /// RFC 5766 §11.2: a channel maps to exactly one peer address and vice versa;
    /// binding the same pair again refreshes it.
    pub fn check_bind(&mut self, channel: u16, peer: SocketAddr) -> Result<(), TurnError> {
        self.remove_expired();
        let bound_peer = self.by_channel.get(&channel).map(|b| b.peer);
        let bound_channel = self.by_peer.get(&peer).copied();
        match (bound_peer, bound_channel) {
            (None, None) if self.by_channel.len() >= MAX_CHANNELS => Err(TurnError::QuotaExceeded),
            (None, None) => Ok(()),
            (Some(p), Some(c)) if p == peer && c == channel => Ok(()),
            _ => Err(TurnError::BadRequest),
        }
    }

    /// Installs or refreshes a pair accepted by `check_bind`.
    pub fn bind(&mut self, channel: u16, peer: SocketAddr) {
        let expires_at = Instant::now() + LIFETIME;
        self.by_channel
            .insert(channel, Binding { peer, expires_at });
        self.by_peer.insert(peer, channel);
    }

    pub fn peer(&self, channel: u16) -> Option<SocketAddr> {
        self.by_channel
            .get(&channel)
            .filter(|binding| binding.expires_at > Instant::now())
            .map(|binding| binding.peer)
    }

    pub fn channel(&self, peer: SocketAddr) -> Option<u16> {
        let channel = *self.by_peer.get(&peer)?;
        self.peer(channel).map(|_| channel)
    }

    fn remove_expired(&mut self) {
        let now = Instant::now();
        self.by_channel
            .retain(|_, binding| binding.expires_at > now);
        self.by_peer
            .retain(|_, channel| self.by_channel.contains_key(channel));
    }
}

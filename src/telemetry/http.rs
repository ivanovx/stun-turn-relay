//! Minimal HTTP/1.1 endpoint for metrics (no extra dependencies):
//!   GET /metrics  -> Prometheus text format
//!   GET /healthz  -> 200 "ok", or 503 if the relay does not answer STUN
//! No authentication: bind it to loopback or an internal network only.

use super::Metrics;
use super::health::is_healthy;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Semaphore, watch};
use tokio::time::{sleep, timeout};
use tracing::{debug, warn};

const MAX_CONNECTIONS: usize = 64;

/// `relay` is the address of the UDP listener, probed by `/healthz`.
pub async fn serve(
    listener: TcpListener,
    relay: SocketAddr,
    metrics: Arc<Metrics>,
    mut shutdown: watch::Receiver<bool>,
) {
    let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        tokio::select! {
            _ = shutdown.changed() => break,
            res = listener.accept() => match res {
                Ok((stream, peer)) => {
                    let Ok(permit) = slots.clone().try_acquire_owned() else {
                        debug!(%peer, "metrics: too many connections");
                        continue;
                    };
                    let m = metrics.clone();
                    tokio::spawn(async move {
                        handle(stream, m, relay).await;
                        drop(permit);
                    });
                }
                Err(e) => {
                    warn!(error = %e, "metrics accept failed");
                    sleep(Duration::from_millis(100)).await;
                }
            }
        }
    }
}

async fn handle(mut stream: TcpStream, metrics: Arc<Metrics>, relay: SocketAddr) {
    let mut buf = [0u8; 1024];
    let n = match timeout(Duration::from_secs(2), stream.read(&mut buf)).await {
        Ok(Ok(n)) if n > 0 => n,
        _ => return,
    };
    let response = respond(&String::from_utf8_lossy(&buf[..n]), &metrics, relay).await;
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
}

async fn respond(request: &str, metrics: &Metrics, relay: SocketAddr) -> String {
    const TEXT: &str = "text/plain; charset=utf-8";
    const PROMETHEUS: &str = "text/plain; version=0.0.4; charset=utf-8";

    let mut request_line = request.lines().next().unwrap_or("").split_whitespace();
    let method = request_line.next();
    let path = request_line.next().and_then(|p| p.split('?').next());

    let (status, content_type, body) = match (method, path) {
        (Some("GET"), Some("/metrics")) => ("200 OK", PROMETHEUS, metrics.render_prometheus()),
        (Some("GET"), Some("/healthz")) if is_healthy(relay).await => {
            ("200 OK", TEXT, "ok\n".to_string())
        }
        (Some("GET"), Some("/healthz")) => (
            "503 Service Unavailable",
            TEXT,
            "relay does not answer\n".to_string(),
        ),
        (Some("GET"), _) => ("404 Not Found", TEXT, "not found\n".to_string()),
        _ => (
            "405 Method Not Allowed",
            TEXT,
            "method not allowed\n".to_string(),
        ),
    };
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn get(addr: SocketAddr, request: &str) -> String {
        let mut s = TcpStream::connect(addr).await.unwrap();
        s.write_all(request.as_bytes()).await.unwrap();
        let mut out = Vec::new();
        timeout(Duration::from_secs(2), s.read_to_end(&mut out))
            .await
            .unwrap()
            .unwrap();
        String::from_utf8(out).unwrap()
    }

    #[tokio::test]
    async fn serves_metrics_and_404() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let metrics = Arc::new(Metrics::default());
        metrics.active_allocations.add(7);
        let (tx, rx) = watch::channel(false);
        tokio::spawn(serve(listener, addr, metrics, rx));

        let r = get(addr, "GET /metrics HTTP/1.1\r\nHost: x\r\n\r\n").await;
        assert!(r.starts_with("HTTP/1.1 200 OK"));
        assert!(r.contains("relay_active_allocations 7"));

        // Nothing listens on that UDP port.
        let r = get(addr, "GET /healthz HTTP/1.1\r\nHost: x\r\n\r\n").await;
        assert!(r.starts_with("HTTP/1.1 503"));

        let r = get(addr, "GET /nope HTTP/1.1\r\nHost: x\r\n\r\n").await;
        assert!(r.starts_with("HTTP/1.1 404"));

        let r = get(addr, "POST /metrics HTTP/1.1\r\nHost: x\r\n\r\n").await;
        assert!(r.starts_with("HTTP/1.1 405"));

        tx.send(true).unwrap();
    }
}

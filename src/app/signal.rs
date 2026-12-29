/// Resolves on Ctrl-C or, on Unix, SIGTERM (`docker stop`).
#[cfg(unix)]
pub async fn shutdown_requested() {
    use tokio::signal::unix::{SignalKind, signal};
    let mut terminate = signal(SignalKind::terminate()).expect("install SIGTERM handler");
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = terminate.recv() => {}
    }
}

#[cfg(not(unix))]
pub async fn shutdown_requested() {
    let _ = tokio::signal::ctrl_c().await;
}

use super::server::{REALM, SECRET, start};
use crate::auth::HmacAlgo;
use crate::loadtest::{Params, run};

#[tokio::test]
async fn loadtest_smoke() {
    let server = start((52400, 52450), &[]).await;
    let report = run(&Params {
        server: server.addr,
        secret: SECRET.to_string(),
        realm: REALM.to_string(),
        algo: HmacAlgo::Sha256,
        peer_ip: "127.0.0.1".parse().unwrap(),
        clients: 3,
        seconds: 1,
        pps: 50,
        payload: 160,
    })
    .await;
    assert_eq!(report.clients_ok, 3, "all clients must allocate and bind");
    assert_eq!(report.sent, 150);
    let received = report.received();
    assert!(received > 100, "echo path must work, got {received}");
}

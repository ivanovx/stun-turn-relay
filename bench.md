# Relay Benchmark

## Environment

- Date: 2026-11-28
- Docker Desktop version: 29.9.3
- Docker image: `ivanovx/stun-turn-relay:0.0.1`
- Final image ID: `sha256:a1a482a9436dcd58544d6f63fa3495eadfc65fd93a6d618954d5457ba3e9d517`
- Network: isolated Docker bridge network
- Relay container: 4 UDP receive workers
- Allocation channel capacity: 2048
- Control pool capacity: 4096
- Packet payload: 160 bytes
- Benchmark duration: 5 seconds
- Peer: loadtest container in the same Docker network

## Benchmark Setup

The relay was started with the following important environment variables:

```text
LISTEN_ADDR=0.0.0.0:3478
EXTERNAL_IP=127.0.0.1
AUTH_SECRET=<benchmark-secret>
REALM=relay
ALLOW_PRIVATE_PEERS=true
RELAY_MIN_PORT=53000
RELAY_MAX_PORT=53100
CHANNEL_CAP=2048
UDP_WORKERS=4
```

The test used 20 clients in a Docker loadtest container. The relay and loadtest ran in separate containers on the same bridge network.

Example commands:

```powershell
docker network create coturn-bench-optimized

docker run -d --name coturn-bench-relay-opt `
  --network coturn-bench-optimized `
  --network-alias relay `
  -e LISTEN_ADDR=0.0.0.0:3478 `
  -e EXTERNAL_IP=127.0.0.1 `
  -e AUTH_SECRET=benchmark-secret-0123456789 `
  -e REALM=relay `
  -e ALLOW_PRIVATE_PEERS=true `
  -e RELAY_MIN_PORT=53000 `
  -e RELAY_MAX_PORT=53100 `
  -e CHANNEL_CAP=2048 `
  -e UDP_WORKERS=4 `
  ivanovx/stun-turn-relay:0.0.1

docker run --rm --network coturn-bench-optimized `
  --entrypoint /bin/sh `
  -e AUTH_SECRET=benchmark-secret-0123456789 `
  -e REALM=relay `
  ivanovx/stun-turn-relay:0.0.1 `
  -c 'export LOADTEST_PEER_IP=$(hostname -i | awk "{print \$1}"); exec /usr/local/bin/stun-turn-relay loadtest 172.19.0.2:3478 20 5 500 160'
```

## Optimizations Applied

### UDP Socket Buffer Tuning

The main and relay UDP sockets use 4 MB receive and send buffers:

```rust
pub const UDP_RECEIVE_BUFFER_BYTES: usize = 4 * 1024 * 1024;
```

The socket setup is implemented in `src/transport/socket.rs` and uses `socket2` to configure:

- Receive buffer: 4 MB
- Send buffer: 4 MB
- Non-blocking mode
- UDP socket reuse

### Concurrent UDP Receiving

The relay creates `UDP_WORKERS` Tokio receive tasks for the configured UDP socket. The default worker count is derived from the detected CPU parallelism and is limited to 1–64.

The benchmark used:

```text
UDP_WORKERS=4
```

Separate Linux `SO_REUSEPORT` socket-per-worker experiments were tested, but this Docker Desktop environment produced worse packet loss. The final implementation uses a shared socket plus multiple Tokio receive workers, avoiding duplicate socket binding.

### Allocation Queue Capacity

The allocation command queue default was increased from 512 to 2048 packets/messages:

```text
CHANNEL_CAP=2048
```

This gives the allocation actors larger bounded queues for bursts of ChannelData and control traffic.

### Windows UDP Reset Handling

Windows may report `WSAECONNRESET` (error 10054) when a UDP peer socket closes. This is now handled as a socket reset rather than a warning.

## 10k PPS Results

This run used 20 clients at 500 PPS each for 5 seconds.

| Version | Sent | Echoed | Loss | p50 RTT | p95 RTT | p99 RTT |
|---|---:|---:|---:|---:|---:|---:|
| Before optimization | 50,000 | 47,389 | 5.22% | 0.47 ms | 12.14 ms | 42.04 ms |
| After optimization | 50,000 | 49,956 | 0.09% | 0.48 ms | 9.64 ms | 32.74 ms |

Maximum RTT decreased from 84.07 ms to 77.82 ms.

## 20k PPS Results

This run used 20 clients at 1000 PPS each for 5 seconds.

| Version | Sent | Echoed | Loss | p50 RTT | p95 RTT | p99 RTT |
|---|---:|---:|---:|---:|---:|---:|
| Before optimization | 100,000 | 48,422 | 49.03% | 1.25 ms | 29.64 ms | 80.64 ms |
| After optimization | 100,000 | 63,360 | 36.64% | 0.76 ms | 23.91 ms | 47.29 ms |

Maximum RTT decreased from 190.51 ms to 103.11 ms.

## Conclusions

- At approximately 10k aggregate PPS, the optimized relay lost only 44 packets out of 50,000.
- Packet loss improved from 5.22% to 0.09% at 10k PPS.
- At 20k aggregate PPS, the relay remained saturated, but packet loss improved from 49.03% to 36.64%.
- The 20k result establishes the current Docker Desktop ceiling, not a production Linux host ceiling.
- The benchmark should be repeated on Linux hosts or two machines for production-scale sizing.

## Validation

- Unit and integration tests: 62 passed
- Strict Clippy: passed with `-D warnings`
- Docker build: passed
- Benchmark containers and bridge network: cleaned up after testing

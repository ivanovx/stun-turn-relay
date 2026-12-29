# 2. Клас диаграми

Диаграмите показват структурата на кода. За четимост типовете са опростени (без lifetimes и generic параметри); точните сигнатури са в сорс кода. Името на модула е в заглавието на всяка секция.

Условности: `+` публично, `-` частно, `<<enumeration>>` е Rust `enum`, `<<module>>` е група свободни функции.

## 2.1 Протоколен слой (`protocol::stun`, `protocol::turn`)

```mermaid
classDiagram
    direction LR
    class StunMessage {
        +MessageClass class
        +u16 method
        +bytes12 transaction_id
        +List attributes
        +parse(data) Result
        +encode(with_fingerprint) Bytes
        +encode_with_integrity(key, with_fingerprint) Bytes
        +attribute(kind) Option
        +binding_success(txn, mapped) StunMessage
    }
    class Attribute {
        +u16 kind
        +Bytes value
    }
    class MessageClass {
        <<enumeration>>
        Request
        Indication
        SuccessResponse
        ErrorResponse
    }
    class StunModule {
        <<module>>
        +looks_like_stun(buf) bool
        +verify_integrity(key, raw) bool
        +encode_xor_address(addr, txn) Bytes
        +decode_xor_address(value, txn) Result
    }
    class TurnModule {
        <<module>>
        +encode_lifetime(secs) Bytes
        +decode_lifetime(value) Result
        +encode_channel_number(channel) Bytes
        +decode_channel_number(value) Result
        +is_channel_data(buf) bool
        +parse_channel_data(data) Result
        +encode_channel_data(channel, payload) Bytes
        +data_indication(peer, txn, data) Bytes
        +error_response(method, txn, err) Bytes
        +error_response_with(method, txn, err, extra) Bytes
    }
    class CodecError {
        <<enumeration>>
        TooShort
        BadHeader
        BadMagicCookie
        BadLength
        BadAttribute
        BadFingerprint
        BadAddress
    }
    StunMessage "1" *-- "0..*" Attribute : съдържа
    StunMessage --> MessageClass
    StunMessage ..> CodecError : parse връща
    StunModule ..> StunMessage
    TurnModule ..> StunMessage : строи отговори
    TurnModule ..> CodecError
```

| Тип | Бележка |
|-----|---------|
| `MessageClass` | В кода се казва `Class` |
| `bytes12` | `[u8; 12]`, идентификатор на транзакцията |
| `Attribute.value` | `Bytes`: при `parse` е срез на входния datagram (без копиране) |
| `encode_with_integrity` | Добавя MESSAGE-INTEGRITY (HMAC-SHA1) преди незадължителния FINGERPRINT |

## 2.2 Транспорт, контрол и registry (`transport`, `control`, `registry`)

```mermaid
classDiagram
    direction LR
    class Listener {
        -UdpSocket socket
        -ControlContext ctx
        -Semaphore control_slots
        +new(socket, ctx, control_pool) Listener
        +run(shutdown)
    }
    class Datagram {
        <<enumeration>>
        Reply
        Request
        SendIndication
        ChannelData
        Drop
    }
    class ControlContext {
        +RegistryHandle registry
        +Telemetry telemetry
        -Authenticator auth
        -u32 default_lifetime_secs
        -PeerPolicy peer_policy
        -SourceLimiter unauthenticated
        +new(cfg, registry, telemetry) ControlContext
        +may_answer_unauthenticated(src) bool
        -check_peer(client_addr, ip) Result
    }
    class ControlModule {
        <<module>>
        +handle_request(ctx, msg, raw, src) Option~Bytes~
    }
    class RegistryHandle {
        -Sender tx
        -DashMap routes
        +lookup(client_addr) Option
        +allocate(request) Result
        +shutdown_all()
    }
    class AllocateRequest {
        +SocketAddr client_addr
        +String user_id
        +bytes12 transaction_id
        +u32 lifetime_secs
    }
    class AllocationInfo {
        +SocketAddr relayed_addr
        +u32 lifetime_secs
    }
    class RegistryActor {
        -DashMap routes
        -PortPool ports
        -Quotas quotas
        -HashMap allocations
        -u64 next_id
        +run(commands)
        -allocate(request) Result
        -open(request, relayed, port) AllocationInfo
        -on_closed(closed)
        -shutdown_all()
    }
    class PortPool {
        +bind() Option
        +release(port)
    }
    class Quotas {
        +check(user_id) Result
        +opened(user_id)
        +closed(user_id)
    }
    class Record {
        +AllocationHandle handle
        +SocketAddr client_addr
        +SocketAddr relayed_addr
        +bytes12 transaction_id
        +Instant expires_at
        +replay(request) Result
    }
    Listener o-- ControlContext
    Listener ..> Datagram : classify
    Listener ..> ControlModule : task за всяка заявка
    ControlModule ..> ControlContext
    ControlContext --> RegistryHandle
    ControlContext --> Authenticator
    ControlContext --> PeerPolicy
    ControlContext --> Telemetry
    RegistryHandle ..> RegistryActor : Command през mpsc
    RegistryHandle o-- AllocationHandle : routes
    RegistryHandle ..> AllocateRequest
    RegistryActor *-- PortPool
    RegistryActor *-- Quotas
    RegistryActor "1" *-- "0..*" Record
    Record --> AllocationHandle
    RegistryActor ..> AllocationInfo : връща
```

| Тип | Значение |
|------|----------|
| `routes` | Общ `Arc<DashMap>` от клиентски адрес към `AllocationHandle`; пише го `RegistryActor`, четат го `transport` и `control` |
| `Record` | Какво помни registry за жив allocation; `replay` отговаря на повторен (retransmit) `Allocate` |
| `Quotas` | Глобален лимит и брой активни allocation-и по `user_id` |
| `PortPool` | Заети релейни портове и round-robin избор на следващия |

`control` има по един файл за всеки TURN метод: `allocate`, `refresh`, `create_permission` и `channel_bind`.

## 2.3 Allocation (`allocation`)

```mermaid
classDiagram
    direction LR
    class AllocationHandle {
        +AllocationId id
        +Arc user_id
        -Sender tx
        +refresh(lifetime_secs) Result
        +create_permission(peer) Result
        +bind_channel(channel, peer) Result
        +send_to_peer(peer, payload) Result
        +send_on_channel(channel, payload) Result
        +shutdown()
    }
    class Actor {
        -UdpSocket relayed
        -UdpSocket main_socket
        -Receiver commands
        -Instant expires_at
        -Permissions permissions
        -Channels channels
        -u64 bytes_relayed
        +run() u64
        -handle(command) ControlFlow
        -relay_to_peer(peer, payload)
        -relay_to_client(peer, data)
    }
    class Permissions {
        +grant(ip) Result
        +allows(ip) bool
    }
    class Channels {
        +check_bind(channel, peer) Result
        +bind(channel, peer)
        +peer(channel) Option
        +channel(peer) Option
    }
    class AllocationClosed {
        +AllocationId id
        +u64 bytes_relayed
    }
    AllocationHandle ..> Actor : Command през mpsc
    Actor *-- Permissions
    Actor *-- Channels
    Actor ..> AllocationClosed : към RegistryActor
```

`allocation::spawn(params)` пуска task-а и връща `AllocationHandle`. Останалият код говори с allocation-а само през методите на handle-а.

| Тип | Съдържание |
|---------------------------|------------|
| `Permissions` | `IpAddr` към момент на изтичане (300 s, до 256 записа) |
| `Channels` | Канал към peer и обратно (600 s, до 128 записа) |
| `Actor.expires_at` | Краен срок на allocation-а; `Refresh` го мести |

## 2.4 Съобщения между task-овете

Типовете `Command` са частни за своя модул; отвън се вижда само съответният handle.

| Съобщение | Полета | Отговор |
|-----------|--------|---------|
| `allocation` `Command::Refresh` | lifetime | `oneshot<u32>`: даденият lifetime; `0` затваря allocation-а |
| `allocation` `Command::CreatePermission` | peer IP | `oneshot<Result>` |
| `allocation` `Command::BindChannel` | канал, peer адрес | `oneshot<Result>` |
| `allocation` `Command::SendToPeer` | peer адрес, payload | няма (`try_send`, при пълна опашка пакетът се пуска) |
| `allocation` `Command::SendOnChannel` | канал, payload | няма |
| `allocation` `Command::Shutdown` | няма | няма |
| `registry` `Command::Allocate` | `AllocateRequest` | `oneshot<Result<AllocationInfo>>` |
| `registry` `Command::ShutdownAll` | няма | `oneshot<()>` |
| `AllocationClosed` | `id`, `bytes_relayed` | няма |
| `TelemetryEvent` | `AllocationOpened`, `AllocationClosed`, `PolicyBlocked` | няма |

## 2.5 Автентикация, политика, конфигурация и грешки (`auth`, `policy`, `config`, `error`)

```mermaid
classDiagram
    direction LR
    class Authenticator {
        -CredentialIssuer issuer
        -NonceIssuer nonces
        -String realm
        -List algos
        -u64 grace_secs
        +new(secret, realm, algos, grace_secs) Authenticator
        +challenge(now) List
        +authenticate(msg, raw, now) Result
        +authenticate_owner(msg, raw, now, owner) Result
    }
    class CredentialIssuer {
        +issue(user_id, expiry, algo) tuple
        +password_for(username, algo) String
    }
    class NonceIssuer {
        +issue(now) String
        +is_valid(nonce, now) bool
    }
    class ClientCredentials {
        +bytes16 key
        +sign_request(method, txn, attributes) Bytes
    }
    class HmacAlgo {
        <<enumeration>>
        Sha1
        Sha256
    }
    class Authenticated {
        +String user_id
        +bytes16 key
    }
    class PeerPolicy {
        +bool allow_private
        +List allowed
        +List denied
        +check(ip) Option
    }
    class IpRange {
        -IpAddr first
        -IpAddr last
        +contains(ip) bool
    }
    class Config {
        +from_env() Result
        +from_lookup(get) Result
        +effective_max_allocations() usize
    }
    class Secret {
        +expose() str
    }
    class ConfigError {
        -str key
        -String value
        -String reason
    }
    Authenticator *-- CredentialIssuer
    Authenticator *-- NonceIssuer
    Authenticator o-- HmacAlgo : приема
    Authenticator ..> Authenticated : връща
    PeerPolicy o-- IpRange : allowed и denied
    Config o-- Secret
    Config o-- HmacAlgo
    Config o-- IpRange
    Config ..> ConfigError
```

`ClientCredentials` е клиентската страна на механизма и се ползва от `loadtest` и end-to-end тестовете. `Secret` скрива стойността си в `Debug`, затова `Config` може да се записва в лога. Полетата на `Config` са описани в [5.1](05-operations-testing.md#51-конфигурация).

`TurnError` (`error`) изброява причините за отказ; `protocol::turn` ги превръща в кодове, виж [4](04-protocol-security.md).

## 2.6 Telemetry (`telemetry`)

```mermaid
classDiagram
    direction LR
    class Telemetry {
        -Sender tx
        -Metrics metrics
        +spawn(capacity) tuple
        +emit(event)
        +metrics() Metrics
    }
    class Metrics {
        +Counter active_allocations
        +Counter relayed_bytes
        +Counter dropped_packets
        +packet_received(bytes)
        +packet_sent(bytes)
        +packet_dropped(reason)
        +render_prometheus() String
    }
    class Counter {
        +inc()
        +dec()
        +add(n)
        +get() u64
    }
    class HttpModule {
        <<module>>
        +serve(listener, metrics, shutdown)
    }
    Telemetry "1" *-- "1" Metrics
    Metrics *-- Counter
    HttpModule ..> Metrics : чете
    Telemetry ..> TelemetryEvent : приема
```

`Telemetry::emit` никога не блокира: при пълен канал събитието се пуска и `dropped_events` расте. Броячите са атомни (`Relaxed`) и се четат без заключване.

## 2.7 Инструмент за натоварване (`loadtest`)

```mermaid
classDiagram
    direction LR
    class Params {
        +SocketAddr server
        +String secret
        +String realm
        +HmacAlgo algo
        +IpAddr peer_ip
        +u32 clients
        +u32 seconds
        +u32 pps
        +usize payload
    }
    class Report {
        +u32 clients_ok
        +u32 clients_failed
        +u64 sent
        +List rtts_us
        +received() u64
        +print(params)
    }
    class TrafficStats {
        +u64 sent
        +List rtts_us
    }
    class Client {
        -UdpSocket socket
        -ClientCredentials credentials
        +connect(index, params) Option
        +allocate() Option
        +bind_channel(peer) Option
        +release()
    }
    Params ..> Report : run връща
    Report o-- TrafficStats : обобщава
    Client ..> TrafficStats : traffic measure
```

## 2.8 Връзки между типовете (обобщено)

```mermaid
flowchart LR
    Config --> ControlContext
    Config --> RegistryActor
    Listener --> ControlContext
    ControlContext --> Authenticator
    ControlContext --> PeerPolicy
    ControlContext --> RegistryHandle
    ControlContext --> Telemetry
    RegistryHandle -->|"Command"| RegistryActor
    RegistryActor -->|"allocation spawn"| Actor
    RegistryHandle -->|"routes: DashMap"| AllocationHandle
    AllocationHandle -->|"Command"| Actor
    Actor -->|"AllocationClosed"| RegistryActor
    RegistryActor --> Telemetry
```

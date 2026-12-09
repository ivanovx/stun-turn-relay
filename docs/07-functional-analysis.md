# Детайлен функционален и поведенчески анализ

Този документ описва текущото поведение на `stun-turn-relay` според кода в `src/`. Той свързва архитектурната концепция с основните типове, алгоритми, функции, протоколни пътища, правила и гранични случаи.

## 1. Предназначение и граници

`stun-turn-relay` е еднопроцесен STUN/TURN сървър за WebRTC клиенти. STUN Binding помага на клиента да открие адреса, от който сървърът вижда заявката. TURN Allocate създава релеен UDP адрес, към който peer може да изпраща трафик. Релеят препраща пакетите, без да има достъп до ключовете или plaintext съдържанието на E2EE медията.

Поддържаната функционалност в текущия код:

- STUN Binding Request и Binding Success Response.
- TURN Allocate, Refresh, CreatePermission и ChannelBind.
- TURN Send indication, Data indication и ChannelData през UDP.
- Stateless временни credentials и nonce с HMAC.
- Контрол на peer IP адресите, лимити за allocation-и, permissions и channels.
- Атомни метрики, логване и незадължителни `/metrics` и `/healthz`.
- Команди за издаване на credentials и изпълнение на вграден load test.

Не са реализирани TCP/TLS/DTLS TURN listeners, постоянна база данни, клъстерно споделяне на allocation state, автоматична failover логика или гарантирана доставка на UDP payload.

## 2. Концептуален модел

| Понятие | Роля в системата | Жизнен цикъл и собственик |
|---|---|---|
| Client address | `SocketAddr`, който идентифицира клиента за текущия allocation | Ключ в route map; промяна на адреса/порта от NAT може да прекъсне съществуващия route |
| Allocation | Състояние и relay UDP socket за един клиентски адрес | Създава се от `Allocate`; приключва при `Refresh` с lifetime 0, timeout или shutdown |
| Relayed address | Публично достижим IP и порт, рекламиран на клиента | Портът е резервиран от registry до затваряне на allocation-а |
| Permission | Разрешение за изпращане към даден peer IP | Срок 300 s; проверява се и при двата посока на relay |
| Channel binding | Съответствие между TURN channel number и peer socket address | Срок 600 s; номерът е в диапазона 0x4000..=0x7FFF |
| Nonce | Подписан, stateless challenge за автентикация | Валиден до 600 s, с допустимо изпреварване до 60 s |
| Registry actor | Единствен собственик на allocation registry, квоти и портове | Живее до спиране на процеса |
| Allocation actor | Единствен собственик на състоянието за един allocation | Един Tokio task на allocation |

Три основни разделения определят архитектурата:

1. **Control plane срещу data plane.** Control plane валидира credentials, променя allocation state и връща STUN/TURN отговори. Data plane маршрутизира ChannelData и Send пакети с lookup и bounded channel.
2. **Едно място за запис срещу бърз lookup.** Registry actor управлява истината за lifecycle и квоти. `DashMap` е споделен индекс за бърз route lookup по data path.
3. **Изолирано състояние срещу изпращане през сокет.** Всеки allocation actor притежава relay socket и permission/channel state; основният listener socket се споделя за отговори към клиенти.

## 3. Архитектура на приложението

<!-- mermaid-checked: no \n, no em-dash/en-dash, no {} in labels, subgraphs are id["label"], arrows use quoted labels, all subgraphs closed by end, ids unique -->
```mermaid
flowchart TD
    subgraph ArchClients["External clients"]
        ArchClient["WebRTC client"]
        ArchPeer["Remote peer"]
        ArchBackend["Credential issuer"]
    end
    subgraph ArchServer["stun-turn-relay process"]
        subgraph ArchRuntime["Tokio runtime"]
            ArchUdp["UDP transport"]
            ArchControl["TURN control and authentication"]
            ArchRegistry["Registry actor"]
            ArchAllocation["Allocation actors"]
        end
        ArchRoutes[("Client address route index")]
        ArchTelemetry["Atomic metrics and event consumer"]
        ArchHttp["Optional metrics HTTP"]
    end
    ArchPrometheus["Prometheus"]

    ArchClient -->|"STUN and TURN datagrams"| ArchUdp
    ArchUdp -->|"control requests"| ArchControl
    ArchControl -->|"allocate and manage state"| ArchRegistry
    ArchRegistry -->|"spawn allocation tasks"| ArchAllocation
    ArchUdp -->|"route lookup"| ArchRoutes
    ArchRoutes -->|"allocation handle"| ArchUdp
    ArchUdp -->|"bounded data commands"| ArchAllocation
    ArchAllocation -->|"relayed UDP"| ArchPeer
    ArchPeer -->|"UDP to relay port"| ArchAllocation
    ArchAllocation -->|"response via main socket"| ArchClient
    ArchBackend -.->|"shared auth secret"| ArchControl
    ArchControl -->|"counters and events"| ArchTelemetry
    ArchRegistry -->|"lifecycle events"| ArchTelemetry
    ArchAllocation -->|"packet counters"| ArchTelemetry
    ArchHttp -->|"reads metrics"| ArchTelemetry
    ArchPrometheus -->|"scrapes endpoint"| ArchHttp
```

### 3.1 Технологичен стек

| Слой | Технология | Версия от manifest | Предназначение |
|---|---|---|---|
| Език и build | Rust, Cargo edition 2024 | Rust toolchain не е фиксиран в `Cargo.toml` | Един изпълним процес |
| Async runtime | Tokio | `~1.53` | UDP/TCP I/O, tasks, channels, timers, shutdown |
| Пакетни буфери | `bytes` | `1.12` | Immutable `Bytes` и slicing на payload |
| Concurrent route map | `dashmap` | `6.1` | Lookup на allocation по клиентски адрес |
| Сокети | `socket2` | `0.6` | Конфигуриране на UDP socket buffers и reuse |
| Криптография | `hmac`, `sha1`, `sha2`, `md-5`, `base64` | Виж `Cargo.toml` и `Cargo.lock` | TURN credentials, nonce и MESSAGE-INTEGRITY |
| Логове | `tracing`, `tracing-subscriber` | Виж `Cargo.toml` и `Cargo.lock` | Structured logs и `RUST_LOG` филтър |
| Метрики | Собствен HTTP handler | Няма външен HTTP framework | `/metrics` и `/healthz` |
| Контейнер | Alpine runtime image | `Dockerfile` | Non-root, read-only и минимални capabilities |

### 3.2 Съхранение и външни системи

Няма база данни, cache service, broker или backend HTTP повиквания. Backend-ът издава временните credentials, а сървърът и backend-ът споделят `AUTH_SECRET`. Allocation state, routes, permissions и channel bindings живеят само в паметта на процеса. При рестарт те се губят и клиентите трябва да създадат нови allocation-и.

## 4. Връзки между компонентите

<!-- mermaid-checked: no \n, no em-dash/en-dash, no {} in labels, subgraphs are id["label"], arrows use quoted labels, all subgraphs closed by end, ids unique -->
```mermaid
flowchart LR
    subgraph CompIngress["Ingress and protocol"]
        CompTransport["transport udp"]
        CompStun["protocol stun"]
        CompTurn["protocol turn"]
    end
    subgraph CompControl["Control and policy"]
        CompHandler["transport control"]
        CompAuth["auth hmac"]
        CompPolicy["auth policy"]
    end
    subgraph CompState["State and routing"]
        CompHandle["RegistryHandle"]
        CompRegistry["RegistryActor"]
        CompRoutes[("DashMap routes")]
        CompActor["Allocation actor"]
        CompRelay["Relay UDP socket"]
    end
    subgraph CompOps["Operations"]
        CompConfig["Config"]
        CompTelemetry["Telemetry and Metrics"]
        CompHttp["telemetry http"]
    end

    CompTransport -->|"classify datagrams"| CompStun
    CompTransport -->|"parse ChannelData"| CompTurn
    CompTransport -->|"dispatch requests"| CompHandler
    CompHandler -->|"verify credentials"| CompAuth
    CompHandler -->|"check peer addresses"| CompPolicy
    CompHandler -->|"allocate or lookup"| CompHandle
    CompHandle -->|"commands"| CompRegistry
    CompRegistry -->|"spawn and close"| CompActor
    CompTransport -->|"data route lookup"| CompRoutes
    CompRoutes -->|"allocation handle"| CompTransport
    CompTransport -->|"bounded data command"| CompActor
    CompActor -->|"send and receive"| CompRelay
    CompConfig -->|"runtime settings"| CompHandler
    CompConfig -->|"port and quota settings"| CompRegistry
    CompHandler -->|"auth and policy events"| CompTelemetry
    CompRegistry -->|"allocation events"| CompTelemetry
    CompActor -->|"packet metrics"| CompTelemetry
    CompHttp -->|"render counters"| CompTelemetry
```

### 4.1 Компонентен инвентар

| Компонент или тип | Модул | Отговорност |
|---|---|---|
| `app::run` | `app.rs` | Инициализира tracing, конфигурация, sockets, registry, telemetry и server tasks |
| `Transport` | `transport/udp.rs` | Чете основния UDP socket, брои входящи пакети и ги класифицира |
| `Outcome` | `transport/udp.rs` | Резултат от класификация: отговор, TURN заявка, ChannelData или drop |
| `ControlCtx` | `transport/control.rs` | Споделен контекст за credentials, peer policy, registry и control pool |
| `StunMessage`, `Attribute`, `Class` | `protocol/stun.rs` | STUN message model, parser, encoder и атрибути |
| TURN helpers | `protocol/turn.rs` | Методи, атрибути, ChannelData framing и TURN error mapping |
| `HmacAuth`, `Authenticated` | `auth/hmac_auth.rs` | Credentials, nonce, session ownership и MESSAGE-INTEGRITY |
| `PeerPolicy`, `IpRange` | `auth/policy.rs` | Нормализация и проверка peer IP диапазони |
| `Config` | `config.rs` | Чете и валидира runtime конфигурацията |
| `RegistryHandle` | `registry/mod.rs` | Cloneable API към registry actor и бърз route lookup |
| `RegistryActor`, `AllocRecord` | `registry/mod.rs` | Admission, портове, per-user/global квоти и cleanup |
| `AllocationHandle`, `AllocationInfo`, `AllocationId` | `types.rs` | Публични вътрешни описания на allocation |
| `AllocationCmd`, `RegistryCmd`, `RegistryEvent` | `types.rs` | Типизирани actor съобщения |
| `allocation::Actor` | `allocation/mod.rs` | Частен actor за един allocation; притежава relay socket и peer state |
| `Telemetry`, `Metrics`, `TelemetryEvent` | `telemetry/mod.rs` | Bounded events, атомни counters и Prometheus rendering |
| Metrics HTTP handler | `telemetry/http.rs` | Ограничен брой TCP connections за `/metrics` и `/healthz` |
| `Params`, `Report`, `run_with` | `loadtest.rs` | Тестов клиент, echo peer и RTT/loss report |
| `CodecError`, `TurnError`, `ConfigError` | `error.rs` | Грешки за parser, TURN заявки и конфигурация |

Rust няма класове в OOP смисъл; структурата е изградена от `struct`, `enum`, модули и функции. В документацията „allocation actor“ означава концептуално поведение на частния `allocation::Actor`, а не тип с име `AllocationActor`.

## 5. Стартиране и спиране на процеса

### 5.1 Стартиране

<!-- mermaid-checked: no \n, no em-dash/en-dash, no {} in labels, subgraphs are id["label"], arrows use quoted labels, all subgraphs closed by end, ids unique -->
```mermaid
flowchart TD
    BootStart["Process starts"]
    ParseConfig["Read and validate environment"]
    ConfigCheck["Configuration valid"]
    ConfigExit["Log error and exit code 2"]
    BindSocket["Bind primary UDP socket"]
    SocketCheck["UDP socket bound"]
    BindExit["Log error and exit code 1"]
    BindMetrics["Bind metrics listener if configured"]
    MetricsCheck["Metrics bind successful"]
    MetricsExit["Log error and exit code 1"]
    BuildRuntime["Create telemetry registry and context"]
    SpawnUdp["Clone shared socket and spawn UDP workers"]
    WaitSignal["Wait for SIGTERM or Ctrl C"]
    SendShutdown["Signal workers to stop"]
    AwaitWorkers["Await transport task results"]
    StopRegistry["Close active allocations"]
    FlushTelemetry["Drop senders and flush telemetry"]
    BootDone["Process exits"]

    BootStart --> ParseConfig
    ParseConfig --> ConfigCheck
    ConfigCheck -->|"no"| ConfigExit
    ConfigCheck -->|"yes"| BindSocket
    BindSocket --> SocketCheck
    SocketCheck -->|"error"| BindExit
    SocketCheck -->|"success"| BindMetrics
    BindMetrics --> MetricsCheck
    MetricsCheck -->|"error"| MetricsExit
    MetricsCheck -->|"success or disabled"| BuildRuntime
    BuildRuntime --> SpawnUdp
    SpawnUdp --> WaitSignal
    WaitSignal --> SendShutdown
    SendShutdown --> AwaitWorkers
    AwaitWorkers --> StopRegistry
    StopRegistry --> FlushTelemetry
    FlushTelemetry --> BootDone
```

`bind_udp_sockets` създава един UDP socket и връща `UDP_WORKERS` clone-а на същия socket. Следователно worker-ите са конкурентни Tokio tasks, но не са отделни sockets със собствена receive queue. `SO_REUSEPORT` се поддържа от socket helper на Unix, но текущият startup път не го активира.

### 5.2 Спиране

При сигнал приложението изпраща `watch<bool>` сигнал към UDP workers и изчаква техните task резултати. След това `RegistryHandle::shutdown_all` изпраща `ShutdownAll`; registry actor праща `Shutdown` към активните allocation actors, обработва `AllocationClosed` събитията и освобождава route-ове и портове. След спиране на registry и metrics task-овете последните telemetry sender-и се освобождават и telemetry consumer записва обобщение.

Изпращането на shutdown command към allocation е ограничено с timeout от 1 s за всяко изпращане; събирането на close events има общ deadline от 3 s. Ако registry вече не съществува, allocation actor игнорира неуспешното изпращане на `AllocationClosed`.

## 6. Приемане и класификация на datagram

### 6.1 Алгоритъм

1. `Transport::run` приема datagram в буфер с размер `MAX_DATAGRAM + 1`.
2. Ако реалният размер е над 2048 байта, пакетът се изхвърля и oversize/drop counters се увеличават.
3. Допустимият пакет се копира в `Bytes`; protocol parser-ите използват immutable slices.
4. Първо се проверява дали пакетът изглежда като ChannelData. Каналът и заявената payload length се валидират.
5. Иначе се проверява STUN header, magic cookie, точната дължина, атрибутите и наличния FINGERPRINT.
6. Binding заявката се обработва директно. TURN control заявките заемат control semaphore slot и се пускат като task. Send indication и ChannelData използват data path.
7. Некоректните и неподдържани datagram-и се изхвърлят или, за неподдържана STUN request, връщат 400.

### 6.2 Диаграма на dispatch

<!-- mermaid-checked: no \n, no em-dash/en-dash, no {} in labels, subgraphs are id["label"], arrows use quoted labels, all subgraphs closed by end, ids unique -->
```mermaid
flowchart TD
    DispatchStart["UDP datagram received"]
    DispatchSize["Size exceeds 2048 bytes"]
    DispatchOversize["Drop and count oversize"]
    DispatchChannel["Looks like ChannelData"]
    DispatchChannelValid["Channel and payload length valid"]
    DispatchChannelDrop["Drop malformed ChannelData"]
    DispatchStun["Looks like STUN header"]
    DispatchStunValid["STUN parser accepts message"]
    DispatchMalformed["Drop malformed datagram"]
    DispatchMethod["Inspect class and method"]
    DispatchBinding["Binding request"]
    DispatchBindingReply["Encode mapped address response"]
    DispatchControl["TURN control request"]
    DispatchPermit["Control slot available"]
    DispatchControlTask["Spawn bounded control task"]
    DispatchControlDrop["Drop and count pool exhaustion"]
    DispatchSend["Send indication"]
    DispatchFast["Lookup route and try send"]
    DispatchUnsupported["Unsupported request"]
    DispatchBadRequest["Return 400"]
    DispatchIgnore["Ignore unsupported response or indication"]

    DispatchStart --> DispatchSize
    DispatchSize -->|"yes"| DispatchOversize
    DispatchSize -->|"no"| DispatchChannel
    DispatchChannel -->|"yes"| DispatchChannelValid
    DispatchChannelValid -->|"no"| DispatchChannelDrop
    DispatchChannelValid -->|"yes"| DispatchFast
    DispatchChannel -->|"no"| DispatchStun
    DispatchStun -->|"no"| DispatchMalformed
    DispatchStun -->|"yes"| DispatchStunValid
    DispatchStunValid -->|"no"| DispatchMalformed
    DispatchStunValid -->|"yes"| DispatchMethod
    DispatchMethod -->|"Binding request"| DispatchBinding
    DispatchBinding --> DispatchBindingReply
    DispatchMethod -->|"TURN request"| DispatchControl
    DispatchControl --> DispatchPermit
    DispatchPermit -->|"yes"| DispatchControlTask
    DispatchPermit -->|"no"| DispatchControlDrop
    DispatchMethod -->|"Send indication"| DispatchSend
    DispatchSend --> DispatchFast
    DispatchMethod -->|"Unsupported request"| DispatchUnsupported
    DispatchUnsupported --> DispatchBadRequest
    DispatchMethod -->|"Other message"| DispatchIgnore
```

Тук control semaphore ограничава едновременните TURN request handler-и. ChannelData и Send indication не чакат control handler pool; те изпращат командата към allocation actor чрез `try_send`.

## 7. Основни функционални потоци

### 7.1 STUN Binding

Binding Request не изисква TURN credentials и не създава allocation. Сървърът използва source address от `recv_from`, създава XOR-MAPPED-ADDRESS и изпраща Binding Success със FINGERPRINT.

`handle_datagram` в [src/transport/udp.rs](../src/transport/udp.rs) отговаря директно от транспортния worker; този път не преминава през registry или allocation actor.

### 7.2 TURN authentication и Allocate

1. Клиентът изпраща Allocate без валидни credentials или nonce и получава 401/438 с REALM и свеж NONCE.
2. Клиентът подава USERNAME, REALM, NONCE и MESSAGE-INTEGRITY.
3. `HmacAuth` проверява nonce, realm, expiry и HMAC password алгоритмите в конфигурацията.
4. За Allocate `ControlCtx` проверява, че `REQUESTED-TRANSPORT` е UDP, код 17.
5. Registry проверява дали client address вече има allocation, глобалната квота, user квотата и наличния relay port.
6. Registry bind-ва relay socket, създава bounded command channel и allocation actor, регистрира route и увеличава броячите.
7. Control handler изпраща подписан успех с XOR-RELAYED-ADDRESS, LIFETIME и XOR-MAPPED-ADDRESS.

Текущата имплементация няма response cache за STUN transaction ID. Повторен Allocate след загубен отговор може да бъде разгледан като втори Allocate и да получи 437.

<!-- mermaid-checked: every participant uses `participant Id as "Label"`, no \n in aliases/messages/notes, every alt/opt/loop closed by end, no `:` inside any alias -->
```mermaid
sequenceDiagram
    participant Client as "TURN client"
    participant Transport as "UDP transport"
    participant Control as "Control handler"
    participant Auth as "HMAC authenticator"
    participant Registry as "Registry actor"
    participant Allocation as "Allocation actor"
    participant Socket as "Main UDP socket"

    Client->>Transport: Send Allocate request
    Transport->>Control: Spawn bounded request handler
    Control->>Auth: Verify credentials and nonce
    alt Credentials or nonce invalid
        Auth-->>Control: Unauthorized or stale nonce
        Control->>Socket: Encode challenge with realm and nonce
        Socket-->>Client: Return 401 or 438
    else Credentials valid
        Auth-->>Control: Return owner and integrity key
        Control->>Control: Validate requested UDP transport
        Control->>Registry: Request allocation for client address
        alt Existing allocation or capacity unavailable
            Registry-->>Control: Return 437, 486, or 508
            Control->>Socket: Encode TURN error response
            Socket-->>Client: Return 437, 486, or 508
        else Allocation accepted
            Registry->>Allocation: Spawn actor with relay socket
            Registry-->>Control: Return relayed address and lifetime
            Control->>Socket: Encode signed success response
            Socket-->>Client: Return relayed and mapped addresses
        end
    end
```

### 7.3 CreatePermission

`CreatePermission` първо намира allocation по client address и проверява owner credentials. Всички XOR-PEER-ADDRESS атрибути се декодират. Peer IP policy се проверява за целия набор преди инсталиране на permissions; при policy отказ заявката връща 403. Успешните permissions са keyed по IP адрес, не по peer port, и важат 300 s.

### 7.4 ChannelBind

`ChannelBind` проверява наличието и формата на CHANNEL-NUMBER, валидния диапазон 0x4000..=0x7FFF, peer address и nonzero peer port. След policy check командата преминава към allocation actor. Actor-ът не допуска един channel към множество peer-ове или един peer socket address към множество channels. Успешният bind създава или подновява permission за peer IP.

### 7.5 Refresh и затваряне

- На съществуващ allocation Refresh се удостоверява спрямо owner-а.
- Lifetime над нула се ограничава до 600 s и променя `expires_at`.
- Lifetime 0 връща успешен отговор с 0 и кара actor-а да приключи.
- При timeout, explicit shutdown или затворен command channel actor-ът приключва и изпраща `AllocationClosed`.
- Registry премахва route само ако той още сочи към същия allocation ID, освобождава port и намалява user/global броячи.

### 7.6 Поток на медийни пакети

Client-to-peer пътят намира allocation в `DashMap` и изпраща `SendToPeer` или `SendOnChannel` чрез `try_send`. Ако няма route или опашката е пълна, пакетът не достига allocation actor. Actor-ът проверява permission, намира peer адреса за channel или използва peer address от Send indication, след което изпраща datagram през relay socket.

Peer-to-client пътят пристига на relay socket на allocation actor. Actor-ът проверява permission по source IP. Ако има валиден channel binding, пакетът се капсулира в ChannelData; иначе се създава Data indication. Отговорът се изпраща към client address през споделения main socket.

<!-- mermaid-checked: every participant uses `participant Id as "Label"`, no \n in aliases/messages/notes, every alt/opt/loop closed by end, no `:` inside any alias -->
```mermaid
sequenceDiagram
    participant Client as "TURN client"
    participant Transport as "UDP transport"
    participant Routes as "DashMap route index"
    participant Actor as "Allocation actor"
    participant Relay as "Relay UDP socket"
    participant Peer as "Remote peer"
    participant Main as "Main UDP socket"

    Client->>Transport: Send ChannelData or Send indication
    Transport->>Routes: Lookup by client socket address
    alt No active route
        Routes-->>Transport: No allocation handle
        Transport->>Transport: Drop packet
    else Route found
        Routes-->>Transport: Return allocation handle
        Transport->>Actor: try_send bounded media command
        alt Allocation queue full
            Transport->>Transport: Detect try_send failure and count drop
        else Command accepted
            Actor->>Actor: Check permission and channel binding
            alt Permission or binding missing
                Actor->>Actor: Drop packet
            else Peer is permitted
                Actor->>Relay: Send UDP datagram to peer
                Relay->>Peer: Forward payload from relay port
                Peer-->>Relay: Return UDP datagram to relay port
                Relay->>Actor: Deliver peer datagram
                Actor->>Actor: Check peer permission and select frame
                Actor->>Main: Send ChannelData or Data indication
                Main-->>Client: Forward packet to client address
            end
        end
    end
    Note over Client,Peer: UDP relay has no acknowledgement of peer delivery
```

## 8. Алгоритми и правила

### 8.1 Credentials и nonce

- Username е `<expiry_unix>:<user_id>`; bare timestamp също се приема.
- Временната парола е Base64 на HMAC-SHA1 или HMAC-SHA256 върху username, според `AUTH_HMAC_ALGO`.
- Long-term key за TURN MESSAGE-INTEGRITY е MD5 от `username:realm:password`.
- MESSAGE-INTEGRITY се проверява с HMAC-SHA1. Сравнението на MAC използва constant-time `verify_slice`.
- Nonce е timestamp в hex плюс съкратен HMAC-SHA256 tag; проверката приема до 600 s възраст и 60 s бъдещ skew.
- Allocate винаги изисква credentials в рамките на expiry. Съществуващ allocation може да има grace window за Refresh/permission/channel операции, но само за собственика му.

### 8.2 Peer IP policy

Проверяването следва следния ред:

1. Нормализира IPv4-mapped IPv6 адрес към IPv4.
2. Ако адресът попада в `ALLOWED_PEER_IPS`, разрешава го.
3. Ако `ALLOW_PRIVATE_PEERS=false`, блокира loopback, private, link-local, unspecified, multicast и broadcast диапазоните, както и IPv6 ULA.
4. Проверява `DENIED_PEER_IPS`; съвпадение блокира адреса.
5. В противен случай peer IP е разрешен.

Тъй като explicit allow списъкът се проверява първи, той може да override-не вградените и конфигурираните deny правила. `ALLOW_PRIVATE_PEERS=true` не изключва `DENIED_PEER_IPS`.

### 8.3 Admission и портове

Registry обработва Allocate последователно. Преди bind проверява duplicate client address, `MAX_ALLOCATIONS` и `MAX_ALLOCATIONS_PER_USER`. След това обхожда relay port range round-robin, пропуска портове в локалния `in_use_ports` set и опитва bind на останалите. Всеки allocation изисква един relay UDP порт; реалният capacity е ограничен от по-малкото от конфигурирания allocation limit и наличните портове.

При стандартния диапазон 49152..=49352 има 201 relay порта. `MAX_ALLOCATIONS=2000` не увеличава този практичен лимит без по-голям port range и съответно firewall/NAT настройване.

### 8.4 Permission и channel state

| Операция | Условие | Резултат |
|---|---|---|
| Добавяне на permission | Валидна peer policy; до 256 уникални peer IP | Permission изтича след 300 s |
| Повторно добавяне на permission | Същият peer IP | Подновява срока |
| ChannelBind | Валиден channel и peer; до 128 channels | Създава binding за 600 s и подновява permission |
| Конфликт channel към друг peer | Channel вече е зает от друг peer | 400 Bad Request |
| Конфликт peer към друг channel | Peer вече е вързан към друг channel | 400 Bad Request |
| ChannelData без активен binding | Channel липсва или е изтекъл | Пакетът се изхвърля |
| Peer пакет без permission | Source IP няма валидно permission | Пакетът се изхвърля |

Изтеклите permissions се третират като невалидни веднага и физически се премахват при следващо добавяне. Изтеклите channel bindings се премахват при следващ bind.

### 8.5 STUN parser и encoder

`StunMessage::parse` валидира minimum header, top bits, magic cookie, кратност на attribute length до 4 bytes, exact datagram length и границите на всеки attribute. Ако има FINGERPRINT, той трябва да е последният атрибут, да е с дължина 4 и да съвпада с CRC-32 стойността.

Attribute values са `Bytes` slices от входния `Bytes`. При входа в `Transport` първоначалният mutable receive buffer се копира в `Bytes`; последващият parser избягва допълнително копиране на самите attribute values.

`encode_with_integrity` добавя MESSAGE-INTEGRITY преди optional FINGERPRINT. XOR address encoder/decoder поддържа IPv4 и IPv6 address formats; relay socket family обаче следва `LISTEN_ADDR`, така че peer от другото семейство не е достижим през този allocation.

## 9. Основни функции и техните отговорности

| Функция | Модул | Поведение |
|---|---|---|
| `main` | `main.rs` | Избира server mode, `mint-credentials` или `loadtest` |
| `app::run` | `app.rs` | Инициализация, bind, actor wiring, worker startup и shutdown orchestration |
| `bind_udp_sockets` | `app.rs` | Bind-ва един socket и връща clones за receive workers |
| `await_servers` | `app.rs` | Проверява worker task errors/panics и избира exit code |
| `Config::from_env`, `from_lookup`, `validate` | `config.rs` | Чете и валидира среда; `from_lookup` прави конфигурацията тестируема |
| `HmacAuth::issue_credentials` | `auth/hmac_auth.rs` | Издава username и password за expiry |
| `HmacAuth::authenticate`, `authenticate_session` | `auth/hmac_auth.rs` | Проверяват credentials; session вариантът проверява owner и grace |
| `HmacAuth::check_nonce` | `auth/hmac_auth.rs` | Проверява timestamp и nonce HMAC |
| `verify_integrity` | `auth/hmac_auth.rs` | Валидира MESSAGE-INTEGRITY |
| `PeerPolicy::check` | `auth/policy.rs` | Нормализира и оценява peer IP спрямо allow/deny правилата |
| `handle_datagram` | `transport/udp.rs` | Класифицира един вече приет datagram |
| `Transport::run` | `transport/udp.rs` | Receive loop, oversize guard, counters, dispatch и worker shutdown |
| `ControlCtx::check_peer` | `transport/control.rs` | Прилага peer policy и записва policy metrics/events |
| `handle_request` | `transport/control.rs` | Authentication, избира control handler, encode-ва и изпраща отговора |
| `allocate` | `transport/control.rs` | Валидира requested transport/lifetime и вика registry |
| `refresh` | `transport/control.rs` | Намира allocation и изпраща Refresh command с oneshot reply |
| `create_permission` | `transport/control.rs` | Decode-ва peer IP-ове, проверява policy и добавя permissions |
| `channel_bind` | `transport/control.rs` | Валидира channel/peer и изпраща ChannelBind command |
| `handle_send_indication` | `transport/control.rs` | Бърз client-to-peer Send indication path |
| `handle_channel_data` | `transport/control.rs` | Бърз ChannelData route lookup и bounded enqueue |
| `RegistryHandle::lookup` | `registry/mod.rs` | Чете `DashMap` route index |
| `RegistryHandle::allocate` | `registry/mod.rs` | Изпраща registry command и чака oneshot резултат |
| `RegistryActor::allocate` | `registry/mod.rs` | Admission, socket bind, actor spawn, route/quota updates |
| `RegistryActor::bind_relay_socket` | `registry/mod.rs` | Round-robin scan и bind на свободен relay port |
| `RegistryActor::on_event` | `registry/mod.rs` | Премахва route, освобождава port и коригира quota при close |
| `Actor::event_loop`, `on_cmd` | `allocation/mod.rs` | Изчакват lifetime, control/data commands и peer packets |
| `Actor::add_permission`, `bind_channel` | `allocation/mod.rs` | Поддържат permission и channel maps |
| `Actor::send_to_peer`, `on_peer_packet` | `allocation/mod.rs` | Проверяват permission, изпращат и капсулират peer payload |
| `StunMessage::parse`, `encode_inner` | `protocol/stun.rs` | Декодиране и сериализация на STUN messages |
| `integrity_parts`, `encode_xor_address`, `decode_xor_address` | `protocol/stun.rs` | Извличане на MI материал и address encoding |
| `parse_channel_data`, `encode_channel_data` | `protocol/turn.rs` | ChannelData framing и bounds checks |
| `Telemetry::emit`, `Metrics::render_prometheus` | `telemetry/mod.rs` | Неблокиращо event emit и Prometheus exposition |
| `telemetry::http::serve`, `handle` | `telemetry/http.rs` | Ограничени HTTP metrics/health endpoints |
| `loadtest::run_with`, `run_client`, `Report::print` | `loadtest.rs` | Клиенти, UDP echo peer и RTT/loss статистика |

## 10. Типове и съобщения между задачите

| Тип | Полета/поведение | Комуникационна цел |
|---|---|---|
| `AllocationHandle` | ID, `mpsc::Sender<AllocationCmd>`, owner user ID | Cloneable reference за route lookup и control handlers |
| `AllocationCmd` | Refresh, CreatePermission, ChannelBind, SendToPeer, SendOnChannel, Shutdown | Registry/transport/control към allocation actor |
| `RegistryCmd` | Allocate, ShutdownAll | `RegistryHandle` към registry actor |
| `RegistryEvent` | AllocationClosed | Allocation actor към registry actor |
| `TelemetryEvent` | AllocationOpened, AllocationClosed, PolicyBlocked | Lifecycle and policy logging |
| `Outcome` | Reply, Turn, ChannelData, Drop | Datagram classifier към receive loop |
| `TurnError` | Protocol/domain error variants | Mapping към STUN/TURN error codes |
| `CodecError` | Header, length, attribute, fingerprint, address errors | Parser/codec errors |
| `ConfigError` | Invalid key/value/reason | Startup configuration errors |

Control commands с отговор използват oneshot channel. Media commands нямат отговор и използват `try_send`; пълната allocation queue отхвърля новата команда. Така се избягва неограничен backpressure в receive worker, но packet loss при претоварване остава възможен и умишлен.

## 11. Конфигурационни лимити и наблюдаемост

Следните стойности са по подразбиране в текущия код:

| Ограничение | Стойност | Забележка |
|---|---:|---|
| Максимален UDP datagram | 2048 bytes | Receive buffer е 2049 bytes, за да засече oversize |
| `CHANNEL_CAP` | 2048 | Ограничение по брой команди на allocation; няма отделен byte budget |
| `CONTROL_POOL` | 4096 | Максимален брой едновременни control handlers; максимумът е 16384 |
| `UDP_WORKERS` | CPU parallelism, clamp 1..64 | Всички worker-и споделят един bound socket |
| Registry command queue | 256 | Вътрешен константен лимит |
| Registry event queue | 1024 | Вътрешен константен лимит |
| Telemetry event queue | 1024 | `try_send`; при пълен канал събитието се губи и броячът расте |
| Максимум allocation-и | 2000 конфигурирани | Ефективният максимум е и ограничен от броя relay портове |
| Allocation-и на user | 16 | Проверява се по username-derived user ID |
| Permissions на allocation | 256 | Peer IP адреси |
| Channel bindings на allocation | 128 | Channel number към peer socket address |
| UDP receive/send buffers | Заявени 4 MiB | Операционната система може да ограничи реалната стойност |
| Metrics connections | 64 | TCP HTTP handler semaphore |
| Metrics read timeout | 2 s | Само за HTTP request read |

В `Metrics` има counters за received/sent packets и bytes, relay bytes, drops, queue-full, control-pool, permission, oversize, auth и policy events. Текущите counters не измерват queue occupancy, packet queue delay или latency percentiles. Някои пътища без allocation route връщат веднага, а control `send_to` грешките не се записват в packet counters. `/healthz` връща `200 OK`, но не проверява състоянието на UDP worker task-овете.

Metrics HTTP endpoint няма authentication и трябва да е bind-нат към loopback или доверена вътрешна мрежа.

## 12. Протоколни отговори и откази

| Ситуация | Поведение |
|---|---|
| Некоректен STUN header/attribute/fingerprint | Drop; не се опитва network response |
| Неподдържана STUN request | 400 Bad Request |
| Липсващи или невалидни credentials | 401 Unauthorized плюс REALM/NONCE challenge |
| Изтекъл или невалиден nonce | 438 Stale Nonce плюс свеж challenge |
| Забранен peer IP | 403 Forbidden |
| Няма подходящ allocation/client address | 437 Allocation Mismatch |
| User quota е достигната | 486 Allocation Quota Reached |
| Няма capacity или relay port | 508 Insufficient Capacity |
| Пълна media queue | Drop; queue-full и dropped counters се увеличават |
| Няма permission или channel binding | Drop; protocol-ът не връща отговор за Send indication |
| UDP send error от allocation actor | Debug log и dropped counter |
| Control response send error | В момента игнорира се от handler |

## 13. Производителност, паралелизъм и граници

- Tokio task-овете позволяват конкурентно I/O без thread на всеки пакет. Registry actor сериализира control admission и state updates; всеки allocation actor сериализира командите за своя allocation.
- `DashMap` държи receive data path извън registry actor-а. Този избор намалява централен hop, но създава синхронизирани копия на allocation routing state, които registry actor трябва да поддържа.
- Клиентски receive worker копира datagram в `Bytes`. Payload slicing след parse е евтино, но peer-to-client ChannelData/Data indication encoding създава изходен buffer.
- `CHANNEL_CAP` 2048 е per allocation. При максималния 2048-byte datagram това може да задържи приблизително до 4 MiB payload backing storage на напълно запълнена опашка, преди message/task overhead. Реалната употреба зависи от размера и burst характеристиките на пакетите.
- Worker count по CPU не доказва, че kernel receive path скалира линейно: текущите receive tasks споделят един socket. Отделни `SO_REUSEPORT` sockets или batched I/O трябва да се оценяват с native Linux benchmark, не да се приемат автоматично за по-бързи.
- Relay порта е лимит за едновременни allocation-и. Стандартният диапазон 49152..=49352 съдържа 201 порта.
- `loadtest` симулира TURN clients и echo peer; измереният RTT включва и host/container/network пътя, не само време вътре в relay-а. Кратък local benchmark не е production capacity guarantee.

### 13.1 Надеждност на UDP доставката

`send_to` успехът потвърждава локално приемане на datagram за изпращане, а не получаването му от peer. Няма ACK end-to-end за relayed payload и relay-ят не може да знае дали отдалеченото приложение е обработило пакета.

За live media е разумно да се запазят bounded queues и да се измерва загубата/закъснението, вместо relay-ят сляпо да повтаря стари datagram-и. За данни с изискване за потвърдена доставка са нужни ACK, sequence numbers, deduplication и ограничени retries между крайните приложения или надежден транспорт. TURN-over-TCP/TLS може да е fallback за мрежи, които блокират UDP, но такава поддръжка не е реализирана в този проект.

## 14. Функционално покритие на тестовете

Модулните тестове покриват STUN/TURN кодиране, malformed input, адреси, authentication vectors, nonce expiry, peer policy, конфигурация, datagram classification и metrics formatting. End-to-end тестовете упражняват loopback server, authentication challenge, Allocate, quotas, permissions, ChannelBind, двупосочно ChannelData, Refresh, peer policy, алгоритъмна съвместимост, credential grace и loadtest smoke path.

Тези тестове не доказват packet delivery през реален NAT/firewall, native Linux socket capacity, продължителна работа при saturation или възстановяване на загубени UDP пакети. Това изисква benchmark и тестове през реална мрежа и отделни машини.

## 15. Изходен код по зона

| Зона | Файлове |
|---|---|
| Startup и CLI | [src/main.rs](../src/main.rs), [src/app.rs](../src/app.rs), [src/cli.rs](../src/cli.rs) |
| Configuration и errors | [src/config.rs](../src/config.rs), [src/error.rs](../src/error.rs) |
| STUN/TURN protocol | [src/protocol/stun.rs](../src/protocol/stun.rs), [src/protocol/turn.rs](../src/protocol/turn.rs) |
| Authentication и peer policy | [src/auth/hmac_auth.rs](../src/auth/hmac_auth.rs), [src/auth/policy.rs](../src/auth/policy.rs) |
| UDP transport и control | [src/transport/udp.rs](../src/transport/udp.rs), [src/transport/control.rs](../src/transport/control.rs), [src/transport/socket.rs](../src/transport/socket.rs) |
| Registry и allocation | [src/registry/mod.rs](../src/registry/mod.rs), [src/allocation/mod.rs](../src/allocation/mod.rs), [src/types.rs](../src/types.rs) |
| Telemetry и loadtest | [src/telemetry/mod.rs](../src/telemetry/mod.rs), [src/telemetry/http.rs](../src/telemetry/http.rs), [src/loadtest.rs](../src/loadtest.rs) |
| E2E сценарии | [src/e2e.rs](../src/e2e.rs) |

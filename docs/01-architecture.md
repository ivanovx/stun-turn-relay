# 1. Архитектура

## 1.1 Цел и обхват

Релеят позволява на два клиента зад NAT да обменят медия, когато директна връзка (ICE) не е възможна. Поддържа:

- STUN Binding (откриване на публичния адрес);
- TURN Allocate, Refresh, CreatePermission, ChannelBind;
- Send/Data indication и ChannelData (релеиране на данни);
- time-limited HMAC credentials, IP политика срещу SSRF, лимити и метрики.

Извън обхвата: TURN-over-TCP, TLS/DTLS, външна база с потребители.

## 1.2 Системен контекст

```mermaid
flowchart LR
    A["Клиент A<br/>WebRTC приложение"]
    B["Клиент B / peer<br/>WebRTC приложение"]
    BE["Messenger backend"]
    R["stun-turn-relay"]
    P["Prometheus"]

    BE -- "1. username + password + realm<br/>HMAC, ограничен TTL" --> A
    A -- "2. STUN / TURN през UDP 3478" --> R
    R -- "3. UDP от релейните портове" --> B
    B -- "4. медия към relayed адреса" --> R
    R -- "5. Data indication / ChannelData" --> A
    P -- "GET /metrics" --> R
    BE -. "споделен AUTH_SECRET" .- R
```

Backend-ът и релеят **не си говорят** по мрежата. Те споделят само `AUTH_SECRET`; релеят проверява credentials без база данни.

## 1.3 Компоненти

```mermaid
flowchart TB
    subgraph proc["Процес stun-turn-relay - един tokio runtime"]
        subgraph tr["transport"]
            UDP["Listener<br/>recv цикъл и classify"]
            FAST["бърз път<br/>Send indication и ChannelData"]
        end
        CTL["control::handle_request<br/>Allocate, Refresh,<br/>CreatePermission, ChannelBind"]
        subgraph pr["protocol"]
            STUN["stun<br/>кодек, XOR адреси, FINGERPRINT,<br/>MESSAGE-INTEGRITY"]
            TURN["turn<br/>константи, ChannelData,<br/>кодове за грешки"]
        end
        subgraph au["auth"]
            HMAC["Authenticator<br/>credentials и nonce"]
        end
        POL["policy<br/>забранени peer IP-та"]
        REG["registry::RegistryActor<br/>допускане, квоти, порт-пул"]
        ALLOC["allocation::Actor<br/>един task на allocation"]
        subgraph te["telemetry"]
            TEL["Telemetry<br/>събития и атомни броячи"]
            HTTP["http::serve<br/>/metrics и /healthz"]
        end
        CFG["config::Config"]
    end

    UDP --> STUN
    UDP --> TURN
    UDP -- "Request" --> CTL
    UDP -- "ChannelData / Send" --> FAST
    CTL --> HMAC
    CTL --> POL
    CTL -- "Allocate" --> REG
    CTL -- "Command" --> ALLOC
    FAST -- "Command" --> ALLOC
    REG -- "spawn" --> ALLOC
    ALLOC -- "AllocationClosed" --> REG
    REG --> TEL
    CTL --> TEL
    HTTP --> TEL
    CFG --> REG
    CFG --> CTL
```

Отговорности:

| Модул | Отговорност | Състояние |
|-------|-------------|-----------|
| `transport` | Чете сокета, класифицира датаграмите, праща бързите пътища директно | Без споделено състояние |
| `control` | Автентикира и изпълнява TURN заявки, по един файл на метод | Без състояние (`ControlContext` е само за четене) |
| `registry` | Лимити, порт-пул, жизнен цикъл на allocation-и | Притежава се от един actor |
| `allocation` | Permissions, channels, lifetime, релеене | Притежава се от един actor на allocation |
| `auth` | Credentials и nonce | Чисти функции + secret |
| `rate_limit` | Token bucket за трафик и за заявки по IP | Постоянна памет, един кратък mutex на bucket |
| `policy` | Кои peer IP-та са позволени | Чисти функции |
| `telemetry` | Броячи и логове | Атомни стойности + bounded канал |

## 1.4 Зависимости между модулите

```mermaid
flowchart LR
    app --> transport
    app --> registry
    app --> telemetry
    app --> config
    cli --> loadtest
    cli --> config
    transport --> control
    control --> registry
    control --> auth
    control --> policy
    control --> rate_limit
    registry --> allocation
    allocation --> protocol
    allocation --> rate_limit
    allocation --> telemetry
    allocation --> udp
    auth --> protocol
    config --> auth
    config --> policy
    loadtest --> auth
    protocol --> error
```

За четимост са пропуснати някои преки връзки към `protocol`, `telemetry`, `config`, `udp` и `error`. Между модулите няма цикли: `protocol`, `policy`, `rate_limit`, `telemetry` и `udp` не знаят нищо за останалите (освен `error`).

## 1.5 Модел на конкурентност

Идея: **без mutex-и по пътя на медията** (само отговорите без автентикация минават през кратък mutex в `rate_limit`). Състоянието има един собственик, а общуването е през bounded канали.

```mermaid
flowchart TB
    SOCK(("UDP сокет :3478"))
    subgraph T1["tasks: Listener.run, UDP_WORKERS на брой"]
        LOOP["recv_from цикъл"]
    end
    subgraph T2["tasks: control заявки, до CONTROL_POOL едновременно"]
        H["handle_request"]
    end
    subgraph T3["task: RegistryActor"]
        RA["allocate, on_closed, shutdown_all"]
    end
    subgraph T4["tasks: allocation Actor, по един на allocation"]
        AA["select: lifetime таймер,<br/>команди, пакети от peer"]
    end
    subgraph T5["task: telemetry consumer"]
        TC["логва събитията"]
    end
    subgraph T6["task: metrics http, по избор"]
        MH["GET /metrics"]
    end
    DM[("DashMap<br/>client_addr към AllocationHandle")]

    SOCK --> LOOP
    LOOP -- "spawn + Semaphore CONTROL_POOL, default 4096" --> H
    LOOP -- "try_send SendToPeer / SendOnChannel" --> AA
    H -- "mpsc 256: Command + oneshot" --> RA
    H -- "mpsc CHANNEL_CAP + oneshot" --> AA
    RA -- "spawn" --> AA
    AA -- "mpsc 1024: AllocationClosed" --> RA
    RA -- "insert / remove_if" --> DM
    LOOP -- "lookup" --> DM
    H -- "lookup" --> DM
    RA -- "try_send, mpsc 1024" --> TC
    AA -- "peer към клиента: send_to през главния сокет" --> SOCK
```

Правила:

- **Горещ път** (`ChannelData`, `Send`): един lookup в `DashMap`, един `try_send`, без копиране на payload-а (`Bytes::slice`). Ако опашката е пълна, пакетът се пуска (`dropped_packets`), а не се буферира.
- **Контролен път** (Allocate, Refresh, ...): отделен task на заявка, ограничен с `Semaphore(CONTROL_POOL)`; текущата стойност по подразбиране е 4096.
- **Peer към клиент**: `allocation Actor` праща директно през главния сокет, без междинен hop.
- **Shutdown**: `watch<bool>` спира `Listener`, после `RegistryHandle::shutdown_all` затваря allocation-ите.

Размерите на опашките и останалите лимити са в `README.md` (конфигурация) и в [Замяна на coturn](06-coturn-migration.md#66-точка-5-политика-за-peer-адреси-и-лимити).

## 1.6 Данни в паметта

```mermaid
erDiagram
    ROUTES_INDEX {
        string client_addr PK
        u64 allocation_id FK
    }
    ALLOC_RECORD {
        u64 allocation_id PK
        string client_addr UK
        string user_id
        u16 relay_port UK
    }
    ALLOCATION_STATE {
        u64 allocation_id PK
        instant expires_at
        u64 bytes_relayed
        u32 seq
    }
    PERMISSION {
        string peer_ip PK
        instant expires_at
    }
    CHANNEL_BINDING {
        u16 channel PK
        string peer_addr UK
        instant expires_at
    }

    ROUTES_INDEX ||--|| ALLOC_RECORD : "огледало в DashMap"
    ALLOC_RECORD ||--|| ALLOCATION_STATE : "един actor"
    ALLOCATION_STATE ||--o{ PERMISSION : "най-много 256"
    ALLOCATION_STATE ||--o{ CHANNEL_BINDING : "най-много 128"
```

| Структура | Къде живее | Собственик |
|-----------|-----------|------------|
| `ROUTES_INDEX` | `Arc<DashMap>` в `RegistryHandle` | Пише `RegistryActor`, четат `Transport` и `control` |
| `ALLOC_RECORD`, `per_user`, `in_use_ports` | Полета на `RegistryActor` | `RegistryActor` |
| `ALLOCATION_STATE`, `PERMISSION`, `CHANNEL_BINDING` | Полета на `allocation Actor` | Съответният `allocation Actor` |

Инварианти:

- един allocation на клиентски адрес (иначе 437; повторена същата заявка получава същия отговор);
- един порт на allocation; портът се освобождава едва след `AllocationClosed`;
- един peer адрес е вързан най-много към един канал и обратно;
- `routes` се чисти с `remove_if`, само ако записът още сочи към същия allocation.

## 1.7 Deployment

```mermaid
flowchart LR
    NET(("Internet"))
    subgraph host["Docker host"]
        FW["Firewall:<br/>UDP 3478 и 49152-49352"]
        subgraph ctr["контейнер relay<br/>distroless, non-root, read-only, cap_drop ALL"]
            BIN["stun-turn-relay"]
        end
        MET["127.0.0.1:9100<br/>/metrics, само вътрешно"]
    end
    NET --> FW --> BIN
    BIN -. "по избор: METRICS_ADDR" .-> MET
```

- Публикуваният диапазон трябва да съвпада с `RELAY_MIN_PORT..RELAY_MAX_PORT`.
- `EXTERNAL_IP` е публичният адрес на хоста; той влиза във всеки `XOR-RELAYED-ADDRESS`.
- На Linux с висок трафик е по-добре `network_mode: host` (без Docker NAT за UDP).

## 1.8 Ключови архитектурни решения

| Решение | Причина | Компромис |
|---------|---------|-----------|
| Actor-и вместо споделено състояние с mutex | Няма lock contention, ясна собственост | Нужни са съобщения и опашки |
| `DashMap` за маршрутизация | Горещият път не минава през registry | Две места за истината (registry и map) - синхронизират се със събития |
| Stateless credentials и nonce | Няма база, лесно мащабиране | Няма отмяна преди `expiry` |
| `Bytes` zero-copy за Send/ChannelData | Малко копиране и алокации | Datagram-ът се копира веднъж при приемане |
| Bounded опашки + `try_send` | Предвидима памет, защита от претоварване | Пакети се губят при пренатоварване (приемливо за real-time медия) |
| Директно изпращане от allocation actor | По-малко hop-ове | Actor-ът знае за главния сокет |
| Без външни HTTP/крипто фреймуърци освен RustCrypto | Малка повърхност | Собствен минимален HTTP за метриките |

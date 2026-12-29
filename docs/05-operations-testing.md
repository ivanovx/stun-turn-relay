# 5. Експлоатация и тестове

## 5.1 Конфигурация

Всичко се задава с променливи на средата. Невалидна конфигурация спира процеса с изход код 2 и ясно съобщение в лога.

| Променлива | По подразбиране | Описание |
|-----------|-----------------|----------|
| `AUTH_SECRET` | **задължителна**, поне 16 символа | Споделен secret с backend-а |
| `AUTH_HMAC_ALGO` | `sha256` | `sha1` (coturn), `sha256` или `sha1,sha256` |
| `CREDENTIAL_GRACE_SECS` | `3600` | Колко след изтичане credentials важат за съществуващ allocation (0 до 86400) |
| `REALM` | `relay` | TURN realm |
| `LISTEN_ADDR` | `0.0.0.0:3478` | Входен UDP сокет; портът трябва да е извън релейния диапазон |
| `EXTERNAL_IP` | IP от `LISTEN_ADDR` | Адрес, достижим от peer-ите, влиза във всеки XOR-RELAYED-ADDRESS; от същото семейство (IPv4 или IPv6) като `LISTEN_ADDR` |
| `RELAY_MIN_PORT`, `RELAY_MAX_PORT` | `49152`, `49352` | Релеен порт-диапазон (един порт на allocation); минимум 1024 |
| `MAX_ALLOCATIONS` | `2000` | Глобален лимит (реално най-много размера на порт-диапазона) |
| `MAX_ALLOCATIONS_PER_USER` | `16` | На `user_id` |
| `ALLOCATION_LIFETIME_SECS` | `300` | Подразбиращ се lifetime, от 1 до 600 |
| `MAX_BITRATE_KBPS` | `5000` | Лимит на payload за allocation във всяка посока, с резерв от 1 s за ключови кадри; `0` = без лимит |
| `UNAUTH_RATE_PER_IP` | `100` | Отговори в секунда към един IP за заявки без валидни credentials, с резерв от 5 s; `0` = без лимит |
| `CHANNEL_CAP` | `2048` | Опашка на allocation |
| `CONTROL_POOL` | `4096` | Максимум едновременни TURN control handlers (1 до 16384) |
| `UDP_WORKERS` | CPU parallelism (1 до 64) | Receive tasks, които споделят един UDP socket |
| `ALLOWED_PEER_IPS` | празно | Изключения от забраните (IP, CIDR или `a-b`, през запетая) |
| `DENIED_PEER_IPS` | празно | Допълнителни забранени диапазони |
| `ALLOW_PRIVATE_PEERS` | `false` | **Само за разработка**: изключва вградените забрани |
| `METRICS_ADDR` | не е зададен | Напр. `127.0.0.1:9100`; включва `/metrics` и `/healthz` |
| `LOG_IDENTITIES` | `false` | Записва потребител и IP адреси в лога |
| `RUST_LOG` | `info` | Ниво на логовете, напр. `stun_turn_relay=debug` |

В `compose.yaml` допълнително има `TURN_PORT` (порт на слушане и на публикуване).

## 5.2 Команди

| Команда | Предназначение |
|---------|----------------|
| `stun-turn-relay` | Стартира сървъра |
| `stun-turn-relay mint-credentials <user_id> [ttl_secs]` | Печата `username`, `password`, `realm`, `expires_unix` (по подразбиране 3600 s) |
| `stun-turn-relay loadtest <server> [clients] [seconds] [pps] [payload]` | Симулира клиенти и показва RTT, jitter и загуби |

В Docker: `docker compose run --rm relay mint-credentials alice 3600`.

## 5.3 Стартиране и спиране

Стартова последователност: конфигурация (изход 2 при грешка), връзване на UDP сокета (изход 1 при грешка), по избор връзване на metrics порта, пускане на telemetry, registry и транспорта. При старт се записва конфигурацията без secret и предупреждения за:

- липсващ `EXTERNAL_IP` при неспецифициран `LISTEN_ADDR`;
- порт-диапазон по-малък от `MAX_ALLOCATIONS` (реалният капацитет е размерът на диапазона);
- `ALLOW_PRIVATE_PEERS=true`.

Спиране (`SIGTERM`, Ctrl-C): [диаграма 3.9](03-behavior.md#39-плавно-спиране). Compose дава 10 s `stop_grace_period`.

## 5.4 Метрики и логове

| Метрика | Тип | Значение |
|---------|-----|----------|
| `relay_active_allocations` | gauge | Текущо активни allocation-и |
| `relay_allocations_total` | counter | Създадени allocation-и |
| `relay_relayed_bytes_total` | counter | Релеирани байтове (двете посоки) |
| `relay_dropped_packets_total` | counter | Пуснати пакети: без permission, пълна опашка, грешка при изпращане, твърде голям |
| `relay_dropped_events_total` | counter | Пуснати telemetry събития |
| `relay_auth_challenges_total` | counter | Нормални 401/438 от handshake-а (първа заявка без nonce, изтекъл nonce) |
| `relay_auth_failures_total` | counter | Отказани credentials: грешен подпис, изтекли, чужд allocation |
| `relay_no_allocation_drops_total` | counter | Пакети с данни от клиент без allocation |
| `relay_bandwidth_drops_total` | counter | Пакети над `MAX_BITRATE_KBPS` |
| `relay_unauth_rate_drops_total` | counter | Заявки без отговор заради `UNAUTH_RATE_PER_IP` |
| `relay_receive_buffer_bytes` | gauge | Буферът за приемане, който ядрото реално е дало |
| `relay_kernel_receive_drops_total` | counter | Пакети, изгубени в ядрото заради пълен буфер (Linux; при host мрежа е за целия хост) |
| `relay_policy_blocked_total` | counter | Peer адреси, отказани от политиката (403) |

Логове: `info` записва откриване и затваряне на allocation-и с номер, порт и байтове, без потребител и IP. С `LOG_IDENTITIES=true` се добавят и те, а отказаните от политиката адреси излизат като `warn`. Внимание: `RUST_LOG=debug` също показва IP адреси на клиенти, затова е само за кратка диагностика.

`/healthz` прави истинска STUN заявка към собствения порт и връща 503, ако няма отговор. Ако приемащ task или registry-то спре неочаквано, процесът излиза с код 1, за да го рестартира Docker.

Ако при старт излезе `the OS limits UDP buffers`, вдигнете лимита на **хоста** (не може да се зададе от контейнера):

```bash
printf 'net.core.rmem_max=4194304\nnet.core.wmem_max=4194304\n' | sudo tee /etc/sysctl.d/90-relay.conf
sudo sysctl --system
```

Предложени сигнали за наблюдение:

| Сигнал | Какво означава |
|--------|----------------|
| `relay_active_allocations` близо до размера на порт-диапазона | Наближава се лимитът; очаквайте 508 |
| Нарастващ `relay_auth_failures_total` | Грешен secret или алгоритъм, разминат часовник, или опити за достъп |
| Нарастващ `relay_dropped_packets_total` | Пълни опашки, пакети без permission или твърде големи |
| Нарастващ `relay_kernel_receive_drops_total` | Буферите са малки или сървърът не смогва; виж `relay_receive_buffer_bytes` |
| Нарастващ `relay_bandwidth_drops_total` | Лимитът е нисък за реалните разговори или някой злоупотребява |
| Нарастващ `relay_unauth_rate_drops_total` | Flood, или клиентите изглеждат като един IP (виж 5.7) |
| `relay_policy_blocked_total` | Клиенти се опитват да достигнат забранени адреси |

## 5.5 Внедряване

Диаграма: [1.7](01-architecture.md#17-deployment). Стъпки:

1. Копирайте `.env.example` в `.env` и задайте `EXTERNAL_IP`, `AUTH_SECRET`, `REALM` (и при замяна на coturn: `AUTH_HMAC_ALGO=sha1`, портовете).
2. `docker compose up --build -d`.
3. Отворете във firewall-а UDP `TURN_PORT` и целия релеен диапазон.
4. Проверете с `mint-credentials` и външен TURN клиент (виж [6.7](06-coturn-migration.md#67-план-за-проверка-преди-замяна)).
5. По избор: `METRICS_ADDR=0.0.0.0:9100` в контейнера и `127.0.0.1:9100:9100` в `ports`.

Контейнерът работи като непривилегирован потребител, файловата система е само за четене, всички capabilities са свалени.

## 5.6 Капацитет

| Ограничение | Формула | Пример |
|-------------|---------|--------|
| Едновременни allocation-и | `min(MAX_ALLOCATIONS, порт-диапазон)` | 49160-49200 = 41 |
| Едновременни релейни разговори | allocation-и / участници на разговор | 41 / 2, около 20 |
| Честотна лента | около 2 x битрейт на поток (вход и изход) за всеки релеиран участник | 1 Mbit/s във всяка посока на разговор означава около 2 Mbit/s вход и около 2 Mbit/s изход |

Паметта и процесорът зависят от натоварването; използвайте `loadtest` и `docker stats`, вместо да разчитате на оценка. Всеки allocation има един UDP сокет и един tokio task с 2 KB буфер плюс опашка.

Примерен тест (в рамките на реалния порт-диапазон, от друга машина):

```bash
AUTH_SECRET=... REALM=telex AUTH_HMAC_ALGO=sha1 \
LOADTEST_PEER_IP=<адрес, достижим от релея> \
stun-turn-relay loadtest <host>:3478 40 60 50 160
```

При повече от 500 клиента от една машина или над 5 Mbit/s на клиент временно увеличете `UNAUTH_RATE_PER_IP` и `MAX_BITRATE_KBPS`.

Сървърът трябва да допуска peer адреса (`ALLOW_PRIVATE_PEERS=true` или `ALLOWED_PEER_IPS` за тестови мрежи).

## 5.7 Отстраняване на проблеми

| Симптом | Вероятна причина | Какво да направите |
|---------|------------------|--------------------|
| 401 в цикъл | Различен `AUTH_SECRET`, `REALM` или алгоритъм; изтекъл `expiry`; разминат часовник | Сравнете с `mint-credentials`; проверете NTP; `RUST_LOG=debug` показва `authentication failed` |
| 438 в цикъл | Nonce се отхвърля: разминат часовник | Проверете NTP на сървъра и клиента |
| 437 при Refresh | Allocation-ът е изтекъл или адресът на клиента се е сменил (NAT rebind) | Клиентът трябва да направи нов Allocate |
| 486 | Квота на потребителя (`MAX_ALLOCATIONS_PER_USER`) | Старите allocation-и не са затворени; увеличете лимита или намалете lifetime |
| Много клиенти не получават отговор, расте `relay_unauth_rate_drops_total` | Релеят вижда всички през един адрес (голям NAT, прокси, Docker Desktop) | Увеличете или изключете `UNAUTH_RATE_PER_IP`; на Linux ползвайте host мрежа |
| 508 | Глобален лимит или изчерпан порт-диапазон | Разширете `RELAY_MIN_PORT..RELAY_MAX_PORT` и публикуваните портове |
| 420 | Клиентът иска функция, която релеят няма (EVEN-PORT, DONT-FRAGMENT) | `RUST_LOG=debug` показва кодовете на атрибутите; при `turnutils_uclient` добавете `-c --no-even-port` |
| 440 или 443 | Клиентът иска IPv6 от IPv4 релей (или обратно) | Нормално при клиенти с двете семейства; те продължават с другото |
| 403 | Peer адресът е забранен | Проверете `relay_policy_blocked_total` и лога; добавете `ALLOWED_PEER_IPS` само за доверени адреси |
| Allocate е успешен, но няма медия | Грешен `EXTERNAL_IP`; затворен релеен диапазон; peer зад NAT, който не пуска; няма permission | Проверете relayed адреса от отговора, firewall, `CreatePermission` |
| `relay_dropped_packets_total` расте | Пакети без permission, пълна опашка, над 2048 B | `debug` логове; увеличете `CHANNEL_CAP`, ако опашките са пълни |
| Разговорът прекъсва след около час | Изтекли credentials извън grace | Увеличете TTL или `CREDENTIAL_GRACE_SECS`; приложението да подновява credentials |
| Процесът излиза с код 2 | Невалидна конфигурация | Прочетете съобщението в лога |
| Процесът излиза с код 1 | Портът е зает или критичен task е спрял (виж лога) | Освободете порта или сменете `LISTEN_ADDR` / `METRICS_ADDR` |
| `/metrics` е недостъпен | Слуша на `127.0.0.1` вътре в контейнера | Задайте `METRICS_ADDR=0.0.0.0:9100` и публикувайте порта само към loopback |

## 5.8 Тестове

Общо **88 теста**: 69 модулни и 19 end-to-end. Пускат се с `cargo test`. Модулните тестове са до кода, който проверяват (`tests.rs` или края на файла), а end-to-end тестовете са в [src/e2e/](../src/e2e/).

| End-to-end тест | Какво доказва |
|-----------------|---------------|
| `binding_returns_reflexive_address` | STUN Binding без credentials |
| `full_relay_flow` | 401 с challenge, Allocate с подписан отговор, 437 при повторение, permission, Send и Data indication, ChannelBind (и конфликти), ChannelData в двете посоки, Refresh (лимит 600, затваряне), повторен Allocate |
| `quotas` | 486 на потребител, 508 глобално |
| `requests_without_allocation_are_a_mismatch` | 437 без allocation |
| `only_udp_transport_is_offered` | 400 при не-UDP транспорт |
| `retransmitted_allocate_gets_the_same_answer` | Повторен Allocate не дава 437 и не създава втори allocation |
| `unsigned_peer_address_is_not_trusted` | Атрибут след MESSAGE-INTEGRITY се игнорира |
| `authentication_failures` | Фалшив secret, изтекли credentials, лош и остарял nonce |
| `forbidden_peers_are_rejected` | 403 за loopback, private и link-local; публични адреси минават |
| `hmac_algorithm_compatibility` | `sha1` приема SHA-1 и отказва SHA-256; режимът `sha1,sha256` приема и двата |
| `expired_credentials_session_grace_and_ownership` | Grace за съществуващ allocation, 401 за нов, чужд собственик, режим без grace (тестът чака около 3 s) |
| `configurable_peer_ranges` | `ALLOWED_PEER_IPS` бие вградените забрани; `DENIED_PEER_IPS` (диапазон и единичен адрес) |
| `unauthenticated_requests_are_rate_limited_but_users_are_not` | Над `UNAUTH_RATE_PER_IP` няма отговор; потребител с валидни credentials от същия IP продължава да работи |
| `bandwidth_is_limited_in_both_directions` | Трафикът над `MAX_BITRATE_KBPS` се изхвърля поотделно за всяка посока |
| `unknown_required_attributes_are_refused` | 420 със списък на атрибутите; незадължителните се игнорират; без credentials отговорът остава 401 |
| `send_indication_with_unknown_attribute_is_dropped` | Send indication с непознат задължителен атрибут не се препраща |
| `other_address_family_is_refused` | 440 при Allocate за IPv6, 443 при IPv6 peer и при Refresh за IPv6 |
| `loadtest_smoke` | 3 симулирани клиента, 150 изпратени пакета, ехо през релея |

При всеки push към `main`, при pull request и веднъж седмично [CI](../.github/workflows/ci.yml) пуска:

| Задача | Какво проверява |
|--------|-----------------|
| `test` | `cargo fmt --check`, `clippy` без предупреждения, `cargo test --locked` |
| `audit` | `cargo audit`: известни уязвимости и оттеглени (yanked) версии в `Cargo.lock` |
| `image` | Docker образът се компилира и контейнерът от `compose.yaml` става `healthy` |

Версиите са фиксирани: `Cargo.lock` чрез `--locked`, базовите образи чрез digest в `Dockerfile`, GitHub actions чрез commit. Не се обновяват сами, затова периодично пускайте `cargo update` и сменяйте digest-ите; при нова версия на Rust променете заедно `Dockerfile` и `RUSTUP_TOOLCHAIN` в CI.

Какво тестовете **не** покриват: съвместимост с реалния backend и WebRTC клиенти, реални NAT-ове, поведение под продължително натоварване, TCP. План: [6.7](06-coturn-migration.md#67-план-за-проверка-преди-замяна).

## 5.9 Възможни оптимизации (след измерване)

Не оптимизирайте преди данните от `loadtest` и `docker stats`. Кандидати, подредени по очакван ефект спрямо риск:

| Идея | Очакван ефект | Риск и цена |
|------|---------------|-------------|
| Няколко приемащи цикъла (`SO_REUSEPORT`) | По-висока пропускливост на многоядрени машини | Средна сложност; маршрутизацията е по адрес на клиента, така че пакетите на един клиент трябва да остават в един цикъл |
| Пакетно приемане и изпращане (`recvmmsg`, `sendmmsg`, UDP GSO) | По-малко системни извиквания | Платформено зависимо; средна сложност |
| Без копиране при приемане (вместо `copy_from_slice`) | По-малко алокации на пакет | Нужна е промяна на цикъла и жизнения цикъл на буферите |
| Директно кодиране на Data indication (без `StunMessage`) | По-малко копия на peer към клиент | Малка промяна, но повече ръчен код |
| IPv6 релеене и двойно семейство | Покритие на IPv6 мрежи | Средна сложност |
| TURN-over-TCP/TLS | Покритие на ограничени мрежи | Голяма задача; виж [6.4](06-coturn-migration.md#64-точка-2-turn-over-tcp) |

## 5.10 Контролен списък преди продукция

| Проверка | Състояние |
|----------|-----------|
| `cargo test` минава | към вас |
| Паролата от `mint-credentials` съвпада с backend-а | към вас |
| Външен TURN клиент получава `relay` кандидат | към вас |
| Разговор през принудителен relay с реални клиенти | към вас |
| Дълъг разговор през изтичане на credentials | към вас |
| Натоварване (`loadtest`) с измерена памет | към вас |
| Порт-диапазонът е достатъчен за очаквания брой разговори | към вас |
| Firewall: UDP `TURN_PORT` и релейният диапазон | към вас |
| Метриките и логовете са свързани с наблюдение | към вас |
| `ALLOW_PRIVATE_PEERS` не е `true` | към вас |
| NTP на сървъра | към вас |
| Решение за TCP | към вас |

FROM rust:1-alpine AS build

RUN apk add --no-cache musl-dev

WORKDIR /app

COPY Cargo.toml Cargo.lock* ./

RUN mkdir src \
    && echo 'fn main() {}' > src/main.rs \
    && cargo build --release \
    && rm -rf src

COPY src ./src

RUN touch src/main.rs && cargo build --release


FROM alpine:3

RUN addgroup -S nonroot && adduser -S -G nonroot nonroot

COPY --from=build /app/target/release/stun-turn-relay /usr/local/bin/stun-turn-relay

USER nonroot

EXPOSE 3478/udp

ENTRYPOINT ["/usr/local/bin/stun-turn-relay"]
# Base images are pinned by digest, so the same commit always builds on the same base.
# Update tag and digest together (and RUSTUP_TOOLCHAIN in .github/workflows/ci.yml):
#   docker buildx imagetools inspect rust:<version>-alpine
FROM rust:1.100-alpine@sha256:1906bb6dd3d6de828a5b0707f06fb35c1f1de4e79c3bceb0193df54e7caa6d32 AS build

RUN apk add --no-cache musl-dev

WORKDIR /app

COPY Cargo.toml Cargo.lock ./

RUN mkdir src \
    && echo 'fn main() {}' > src/main.rs \
    && cargo build --release --locked \
    && rm -rf src

COPY src ./src

RUN touch src/main.rs && cargo build --release --locked


FROM alpine:3.25.1@sha256:deacde40308b959536d03736c06b3d40e090189155a25fe244ec5c606cf9dc2e

RUN addgroup -S nonroot && adduser -S -G nonroot nonroot

COPY --from=build /app/target/release/stun-turn-relay /usr/local/bin/stun-turn-relay

USER nonroot

EXPOSE 3478/udp

ENTRYPOINT ["/usr/local/bin/stun-turn-relay"]

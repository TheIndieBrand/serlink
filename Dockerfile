# Build
FROM rust:1-slim-bookworm AS build

WORKDIR /app

COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY web ./web

RUN cargo build --release

# Runtime
FROM debian:bookworm-slim

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates tzdata \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --home-dir /data --shell /usr/sbin/nologin serlink \
    && mkdir -p /data \
    && chown -R serlink:serlink /data

COPY --from=build /app/target/release/serlink /usr/local/bin/serlink

USER serlink
WORKDIR /data

ENV SERLINK_DATA_DIR=/data \
    SERLINK_BIND=0.0.0.0:8787 \
    SERLINK_LOGIN_URL=https://login.theindiebrand.es

VOLUME ["/data"]

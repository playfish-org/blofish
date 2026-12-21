# syntax=docker/dockerfile:1
# Build from the workspace root:  docker build -f apps/argus-torrent/Dockerfile -t argus-torrent .

FROM rust:1-trixie AS build
RUN apt-get update && apt-get install -y --no-install-recommends cmake clang && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p argus-torrent \
 && cp target/release/argus-torrent /usr/local/bin/argus-torrent

FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates tini \
 && rm -rf /var/lib/apt/lists/* \
 && mkdir -p /config /data/torrents \
 && chown -R 99:100 /config /data
COPY --from=build /usr/local/bin/argus-torrent /usr/local/bin/argus-torrent

ENV ARGUS_TORRENT_BIND=0.0.0.0:9091 \
    ARGUS_TORRENT_DATA=/config \
    ARGUS_TORRENT_DOWNLOAD_DIR=/data/torrents \
    ARGUS_TORRENT_LISTEN_PORT=6881 \
    RUST_LOG=info,librqbit=warn,librqbit_dht=warn,librqbit_tracker_comms=warn

# Unraid defaults: nobody (99) / users (100). Override with `--user PUID:PGID`.
USER 99:100
EXPOSE 9091/tcp 6881/tcp 6881/udp
VOLUME ["/config", "/data"]
ENTRYPOINT ["/usr/bin/tini", "--", "/usr/local/bin/argus-torrent"]

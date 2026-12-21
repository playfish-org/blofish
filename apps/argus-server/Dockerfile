# syntax=docker/dockerfile:1
# Build from the workspace root:  docker build -f apps/argus-server/Dockerfile -t argus-server .

FROM node:24-slim AS web
WORKDIR /web
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web/ ./
RUN npm run build

FROM rust:1-trixie AS build
# Optional TMDB key compiled into the binary (see tmdb.rs). Passed by docker-compose from .env.
ARG ARGUS_TMDB_API_KEY=""
ENV ARGUS_TMDB_API_KEY=${ARGUS_TMDB_API_KEY}
WORKDIR /src
COPY . .
COPY --from=web /web/dist web/dist
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p argus-server \
 && cp target/release/argus-server /usr/local/bin/argus-server

FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates tini \
 && rm -rf /var/lib/apt/lists/* \
 && mkdir -p /config /data/media \
 && chown -R 99:100 /config /data
COPY --from=build /usr/local/bin/argus-server /usr/local/bin/argus-server

ENV ARGUS_BIND=0.0.0.0:7979 \
    ARGUS_CONFIG=/config \
    RUST_LOG=info

# Unraid defaults: nobody (99) / users (100). Override with `--user PUID:PGID`.
USER 99:100
EXPOSE 7979/tcp
VOLUME ["/config", "/data"]
ENTRYPOINT ["/usr/bin/tini", "--", "/usr/local/bin/argus-server"]

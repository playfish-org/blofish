# syntax=docker/dockerfile:1
# apps/blofish-server/Dockerfile
# Blofish: https://playfish.org
# Copyright (c) 2026 Michael Mattsson <michael@playfish.org>. All rights reserved.
#
# Multi-stage Docker image for the Blofish server (web build, Rust build, slim runtime).

# Build from the workspace root:  docker build -f apps/blofish-server/Dockerfile -t blofish-server .

FROM node:24-slim AS web
# (@libfish/web comes from the libfish submodule: file:../libfish/web.)
COPY libfish/web /app/libfish/web
WORKDIR /app/web
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web/ ./
# The version (from Cargo.toml) and the build (from the deploy), for the About.
COPY Cargo.toml /app/Cargo.toml
ARG FISH_BUILD=dev
RUN npm run build

FROM rust:1-trixie AS build
# The build (from the deploy): /api/about reports it.
ARG FISH_BUILD=dev
# Optional TMDB key compiled into the binary (see tmdb.rs). Passed by docker-compose from .env.
ARG BLOFISH_TMDB_API_KEY=""
ENV BLOFISH_TMDB_API_KEY=${BLOFISH_TMDB_API_KEY}
WORKDIR /src
COPY . .
COPY --from=web /app/web/dist web/dist
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p blofish-server \
 && cp target/release/blofish-server /usr/local/bin/blofish-server

FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates tini \
 && rm -rf /var/lib/apt/lists/* \
 && mkdir -p /config /data/media \
 && chown -R 99:100 /config /data
COPY --from=build /usr/local/bin/blofish-server /usr/local/bin/blofish-server

ENV BLOFISH_BIND=0.0.0.0:7979 \
    BLOFISH_CONFIG=/config \
    RUST_LOG="info,sqlx=warn,tower_http=warn,lofty=error,html5ever=error"

# Unraid defaults: nobody (99) / users (100). Override with `--user PUID:PGID`.
USER 99:100
EXPOSE 7979/tcp
VOLUME ["/config", "/data"]
ENTRYPOINT ["/usr/bin/tini", "--", "/usr/local/bin/blofish-server"]

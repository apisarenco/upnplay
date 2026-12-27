# Stage 1: Build Svelte 5 SPA
FROM node:24-slim AS web-builder
WORKDIR /app/web
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web/ ./
RUN npm run build

# Stage 2: Build Rust binary with embedded SPA
FROM rust:1.97-slim-bookworm AS rust-builder
WORKDIR /app
RUN apt-get update && apt-get install -y --no-install-recommends pkg-config && rm -rf /var/lib/apt/lists/*
COPY Cargo.toml Cargo.lock ./
COPY migrations ./migrations
COPY src ./src
COPY --from=web-builder /app/web/dist ./web/dist
RUN cargo build --release --bins

# Stage 3: Minimal runtime image
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=rust-builder /app/target/release/upnplay /usr/local/bin/upnplay
COPY --from=rust-builder /app/target/release/upnplay-plugin-discogs /usr/local/share/upnplay/plugins/upnplay-plugin-discogs
COPY config.example.yaml /etc/upnplay/config.yaml

EXPOSE 8080/tcp
EXPOSE 1900/udp

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
  CMD curl -fsS http://127.0.0.1:8080/api/health || exit 1

ENTRYPOINT ["upnplay"]
CMD ["--config", "/etc/upnplay/config.yaml"]

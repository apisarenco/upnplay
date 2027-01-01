# syntax=docker/dockerfile:1

# Stage 1: Build Svelte 5 SPA
FROM node:24-slim AS web-builder
WORKDIR /app/web
COPY web/package.json web/package-lock.json ./
RUN --mount=type=cache,target=/root/.npm \
    npm ci
COPY web/ ./
RUN npm run build

# Stage 2: Build Rust binary with embedded SPA
FROM rust:1.97-slim-bookworm AS rust-builder
WORKDIR /app
RUN apt-get update && apt-get install -y --no-install-recommends pkg-config && rm -rf /var/lib/apt/lists/*

# Pre-build dependencies in a dedicated layer so changes to src/, migrations/, or web/
# reuse compiled crates both locally and in GitHub Actions (type=gha layer cache).
COPY Cargo.toml Cargo.lock ./
RUN --mount=type=cache,id=cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=cargo-git,target=/usr/local/cargo/git \
    mkdir -p src/bin && \
    echo "" > src/lib.rs && \
    echo "fn main() {}" > src/main.rs && \
    echo "fn main() {}" > src/bin/plugin_discogs.rs && \
    echo "fn main() {}" > src/bin/plugin_fanarttv.rs && \
    echo "fn main() {}" > src/bin/plugin_shazam.rs && \
    echo "fn main() {}" > src/bin/plugin_acoustid.rs && \
    cargo build --release --bins && \
    rm -rf src \
      target/release/upnplay \
      target/release/upnplay-plugin-discogs \
      target/release/upnplay-plugin-fanarttv \
      target/release/upnplay-plugin-shazam \
      target/release/upnplay-plugin-acoustid \
      target/release/deps/upnplay* \
      target/release/deps/libupnplay* \
      target/release/.fingerprint/upnplay-*

# Now copy real source and embedded SPA; only the upnplay crate recompiles.
COPY migrations ./migrations
COPY search_folding ./search_folding
COPY src ./src
COPY --from=web-builder /app/web/dist ./web/dist
RUN --mount=type=cache,id=cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=cargo-git,target=/usr/local/cargo/git \
    cargo build --release --bins

# Stage 3: Minimal runtime image
FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=rust-builder /app/target/release/upnplay /usr/local/bin/upnplay
COPY --from=rust-builder /app/target/release/upnplay-plugin-discogs /usr/local/share/upnplay/plugins/upnplay-plugin-discogs
COPY --from=rust-builder /app/target/release/upnplay-plugin-fanarttv /usr/local/share/upnplay/plugins/upnplay-plugin-fanarttv
COPY --from=rust-builder /app/target/release/upnplay-plugin-shazam /usr/local/share/upnplay/plugins/upnplay-plugin-shazam
COPY --from=rust-builder /app/target/release/upnplay-plugin-acoustid /usr/local/share/upnplay/plugins/upnplay-plugin-acoustid
COPY search_folding /usr/local/share/upnplay/search_folding
COPY config.example.yaml /etc/upnplay/config.yaml

EXPOSE 8080/tcp
EXPOSE 1900/udp

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
  CMD curl -fsS http://127.0.0.1:8080/api/health || exit 1

ENTRYPOINT ["upnplay"]
CMD ["--config", "/etc/upnplay/config.yaml"]

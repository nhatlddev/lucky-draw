# Standalone Lucky Draw server image (Rust API + embedded React SPA).
#
# Quick start:
#   docker compose up -d --build
#
# Or with bundled PostgreSQL 16:
#   LD_POSTGRES_URL=postgresql://ld:ld-change-me@postgres:5432/lucky_draw?sslmode=disable \
#     docker compose --profile postgres up -d --build
#
# First run: open http://<host>:8899/setup to choose database (if not locked by env)
# and create the first admin account.

# ---- frontend stage --------------------------------------------------
FROM node:24-slim AS web
WORKDIR /web
COPY web/package.json web/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY web ./
# Vite emits into ../crates/ld-api/assets/web relative to /web.
RUN mkdir -p /crates/ld-api/assets && npm run build

# ---- build stage -----------------------------------------------------
FROM rust:1-slim-bookworm AS builder
WORKDIR /build

# rusqlite uses bundled SQLite (C source); ring/TLS also uses a C compiler.
RUN apt-get update \
    && apt-get install -y --no-install-recommends build-essential pkg-config ca-certificates \
    && rm -rf /var/lib/apt/lists/*

COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY --from=web /crates/ld-api/assets/web ./crates/ld-api/assets/web

RUN cargo build --release --locked --bin ld-api

# ---- runtime stage ---------------------------------------------------
FROM debian:bookworm-slim AS runtime

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --system --gid 10001 ld \
    && useradd --system --uid 10001 --gid ld --home-dir /app --shell /usr/sbin/nologin ld \
    && mkdir -p /app/data \
    && chown -R ld:ld /app

COPY --from=builder /build/target/release/ld-api /usr/local/bin/ld-api

USER ld
WORKDIR /app

ENV LD_BIND=0.0.0.0:8899

# Default SQLite DB (data/lucky-draw.db) and Setup Wizard config (data/lucky-draw.toml)
# live under /app/data. Mount a persistent volume here.
VOLUME ["/app/data"]
EXPOSE 8899

HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD curl -sf http://127.0.0.1:8899/health > /dev/null || exit 1

ENTRYPOINT ["/usr/local/bin/ld-api"]

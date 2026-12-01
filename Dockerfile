# Builds one image with the API server and the compiled frontend.
# Build from the repo root: docker build -t rollcall .

# ---- Frontend ----
FROM node:26-trixie-slim AS frontend
WORKDIR /src/frontend
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY frontend/ ./
# A placeholder base path, which Rollcall swaps for BASE_PATH when it starts.
ENV ROLLCALL_BUILD_BASE=/__rollcall_base__
RUN npm run build

# ---- Backend ----
FROM rust:1-trixie AS backend
WORKDIR /src/backend
# The commit and branch CI builds from, so Rollcall can tell admins when a
# newer build is out. Left empty, the check is off.
ARG ROLLCALL_COMMIT=
ARG ROLLCALL_BRANCH=
COPY backend/ ./
RUN cargo build --release --locked && cp target/release/rollcall /usr/local/bin/rollcall

# ---- Runtime ----
FROM debian:trixie-slim
# The upgrade picks up Debian security fixes released since the base image was
# published, so each weekly rebuild ships them.
RUN apt-get update \
 && apt-get upgrade -y \
 && apt-get install -y --no-install-recommends ca-certificates \
 && { command -v setpriv >/dev/null || apt-get install -y --no-install-recommends setpriv; } \
 && setpriv --version \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --system --uid 10001 --user-group rollcall \
 && mkdir -p /app/uploads /app/data \
 && chown 10001:10001 /app/uploads /app/data
COPY --from=backend /usr/local/bin/rollcall /usr/local/lib/rollcall/rollcall
# `rollcall` runs the server, and `docker exec ... rollcall reset-password`,
# as PUID:PGID. See docker/rollcall.sh.
COPY --chmod=755 docker/rollcall.sh /usr/local/bin/rollcall
COPY --from=frontend /src/frontend/build /app/static
ENV BIND_ADDR=0.0.0.0:8080 \
    STATIC_DIR=/app/static \
    UPLOAD_DIR=/app/uploads \
    BACKUP_DIR=/app/data/backups \
    CATALOG_CACHE=/app/data/catalog.json.gz \
    LOG_DIR=/app/data/logs \
    RUST_LOG=rollcall=info,tower_http=info
# Your uploaded photos, and the database file when DATABASE_URL is SQLite
# (sqlite:///app/data/rollcall.db). Mount volumes here so they outlive the container.
VOLUME /app/uploads /app/data
# Starts as root only to hand the folders above to PUID:PGID (10001 unless
# you set them), then drops root before Rollcall starts.
EXPOSE 8080
CMD ["rollcall"]

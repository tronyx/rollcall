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
# Set by BuildKit; keeps each platform's build folder apart.
ARG TARGETPLATFORM
WORKDIR /src/backend
# The commit and branch CI builds from, so Rollcall can tell admins when a
# newer build is out. Left empty, the check is off.
ARG ROLLCALL_COMMIT=
ARG ROLLCALL_BRANCH=
COPY backend/ ./
# The crate downloads and the build folder are BuildKit cache mounts, so a
# local rebuild after a source change only compiles Rollcall, not every
# crate again. They aren't part of the image. CI starts each build empty.
RUN --mount=type=cache,id=rollcall-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=rollcall-target-${TARGETPLATFORM},target=/src/backend/target,sharing=locked \
    cargo build --release --locked && cp target/release/rollcall /usr/local/bin/rollcall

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
 && mkdir -p /app/uploads /app/data /app/library \
 && chown 10001:10001 /app/uploads /app/data
COPY --from=backend /usr/local/bin/rollcall /usr/local/lib/rollcall/rollcall
# `rollcall` runs the server, and `docker exec ... rollcall reset-password`,
# as PUID:PGID. See docker/rollcall.sh.
COPY --chmod=755 docker/rollcall.sh /usr/local/bin/rollcall
COPY --from=frontend /src/frontend/build /app/static
ENV BIND_ADDR=0.0.0.0:8080 \
    STATIC_DIR=/app/static \
    UPLOAD_DIR=/app/uploads \
    LIBRARY_DIR=/app/library \
    BACKUP_DIR=/app/data/backups \
    CATALOG_CACHE=/app/data/catalog.json.gz \
    LOG_DIR=/app/data/logs \
    RUST_LOG=rollcall=info,tower_http=info
# Your uploaded photos and model files, and the database file when DATABASE_URL is SQLite
# (sqlite:///app/data/rollcall.db). Mount volumes here so they outlive the container.
VOLUME /app/uploads /app/data
# Starts as root only to hand the folders above to PUID:PGID (10001 unless
# you set them), then drops root before Rollcall starts.
EXPOSE 8080
# Asks the server's /api/health (at BIND_ADDR and BASE_PATH). Runs the binary
# itself, not docker/rollcall.sh, so it doesn't touch the folders' owners.
HEALTHCHECK --interval=30s --timeout=10s --start-period=60s --retries=3 \
    CMD ["/usr/local/lib/rollcall/rollcall", "health"]
CMD ["rollcall"]

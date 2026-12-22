# Builds one image with the API server and the compiled frontend.
# Build from the repo root: docker build -t rollcall .
#
# Each base image is pinned to a digest next to its tag, since a tag can be
# moved to other contents. The digest is what's used; the tag says which
# image it is, and Dependabot raises the digest to that tag's newest image
# every week (see .github/dependabot.yml).

# ---- Frontend ----
FROM node:26-trixie-slim@sha256:0266f6c9d930c7e62881a56f737231ea23fc02b0e96703da0784a09032f71389 AS frontend
WORKDIR /src/frontend
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci --no-audit --no-fund
# The What's new window builds in the changelog (src/lib/util/changelog.ts),
# with the unreleased entries waiting in changelog.d/.
COPY CHANGELOG.md /src/CHANGELOG.md
COPY changelog.d /src/changelog.d
COPY frontend/ ./
# A placeholder base path, which Rollcall swaps for BASE_PATH when it starts.
ENV ROLLCALL_BUILD_BASE=/__rollcall_base__
RUN npm run build

# ---- Backend ----
FROM rust:1-trixie@sha256:df62ac7989cb1de3fe91497ed50fdb5148534baafcb75bdabef0a5f7b965f7a2 AS backend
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
FROM debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0
# The upgrade picks up Debian security fixes released since the base image was
# published, so each weekly rebuild ships them, whatever the pinned digest.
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
# `rollcall` runs the server, `docker exec ... rollcall reset-password` and
# the health check below as PUID:PGID. See docker/rollcall.sh.
COPY --chmod=755 docker/rollcall.sh /usr/local/bin/rollcall
COPY --from=frontend /src/frontend/build /app/static
# SECRET_KEY_AUTO is the path of the key file Rollcall makes, not a secret.
# hadolint ignore=DL3064
ENV ROLLCALL_INSTALL=docker \
    BIND_ADDR=0.0.0.0:8080 \
    STATIC_DIR=/app/static \
    UPLOAD_DIR=/app/uploads \
    LIBRARY_DIR=/app/library \
    BACKUP_DIR=/app/data/backups \
    CATALOG_CACHE=/app/data/catalog.json.gz \
    LOG_DIR=/app/data/logs \
    SECRET_KEY_AUTO=/app/data/secret.key
# Your uploaded photos and model files, and the database file when DATABASE_URL is SQLite
# (sqlite:///app/data/rollcall.db). Mount volumes here so they outlive the container.
VOLUME /app/uploads /app/data
# Starts as root only to hand the folders above to PUID:PGID (10001 unless
# you set them), then drops root before Rollcall starts. That is why there is
# no USER here: with one, PUID and PGID couldn't work, and a folder mounted
# from the host with another owner couldn't be fixed. To never start as root,
# run it with a user of your own (docker run --user, or `user:` in Compose)
# and volumes that user already owns; see docs/installation.md.
EXPOSE 8080
# Asks the server's /api/health (at BIND_ADDR and BASE_PATH). Docker starts a
# health check as the container's user, so as root unless you set one; going
# through docker/rollcall.sh drops it to PUID:PGID like the server. For
# `health` the script leaves the folders' owners alone.
HEALTHCHECK --interval=30s --timeout=10s --start-period=60s --retries=3 \
    CMD ["/usr/local/bin/rollcall", "health"]
CMD ["rollcall"]

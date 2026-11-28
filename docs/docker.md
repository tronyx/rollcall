# 🐳 Docker

[← All documentation](README.md)

The image contains the Rollcall server and the built web interface. It runs on `amd64` and `arm64`, and uses a PostgreSQL or MySQL/MariaDB database next to it, or an SQLite file in its `/app/data` volume. [Installation](installation.md#-with-docker-compose) has a complete `docker-compose.yml` for each.

| Registry | Image |
| --- | --- |
| GitHub | `ghcr.io/tronyx/rollcall` |
| Docker Hub | `tronyx/rollcall` |

The `develop` tag comes from the `develop` branch. The `latest` tag will come from `main` once there is a release. Each week, a new build picks up Debian's security fixes. Before an image is published, it is started next to PostgreSQL 18, and on its own with SQLite, and tested, and [Trivy](https://trivy.dev) scans it for known vulnerabilities. An image with a critical vulnerability that has a fix is not published.

## 🔄 Updating

```bash
docker compose pull
docker compose up -d
```

Rollcall applies any new database migrations when it starts.

## 💾 Backups

Everything is in the database, except the photos you upload, which are files in the `uploads` volume. Back up the photos the same way for every database:

```bash
docker compose cp rollcall:/app/uploads ./rollcall-uploads
```

To restore them into an empty `uploads` volume:

```bash
docker compose cp ./rollcall-uploads/. rollcall:/app/uploads
```

Then the database itself:

| Database | Back up | Restore into an empty database |
| --- | --- | --- |
| PostgreSQL | `docker compose exec db pg_dump -U rollcall rollcall > rollcall-backup.sql` | `docker compose exec -T db psql -U rollcall rollcall < rollcall-backup.sql` |
| MariaDB | `docker compose exec db mariadb-dump -u rollcall -p rollcall > rollcall-backup.sql` | `docker compose exec -T db mariadb -u rollcall -p rollcall < rollcall-backup.sql` |
| MySQL | `docker compose exec db mysqldump -u rollcall -p rollcall > rollcall-backup.sql` | `docker compose exec -T db mysql -u rollcall -p rollcall < rollcall-backup.sql` |
| SQLite | `docker compose stop rollcall`, then `docker compose cp rollcall:/app/data ./rollcall-data` | `docker compose cp ./rollcall-data/. rollcall:/app/data`, then start it |

Stop Rollcall before copying an SQLite file, so the copy isn't taken halfway through a write.

## 🔒 The container

Rollcall runs as an unprivileged user and listens on port 8080. Uploaded photos are saved in `/app/uploads`, and an SQLite database in `/app/data`; both are volumes. Settings are environment variables; see [Configuration](configuration.md).

By default that user is UID and GID 10001. To have the files belong to your own user, for example when `/app/data` is a folder on the host, set `PUID` and `PGID`:

```yaml
services:
  rollcall:
    environment:
      PUID: 1000
      PGID: 1000
    volumes:
      - ./rollcall-data:/app/data
```

The container starts as root only long enough to give `/app/uploads` and `/app/data` to that user, then drops root before Rollcall starts. `docker compose exec rollcall rollcall reset-password` runs as that user too. To never start as root, use Compose's `user: "1000:1000"` instead; then `PUID` and `PGID` are ignored, and the folders must already be writable by that user.

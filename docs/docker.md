# 🐳 Docker

[← All documentation](README.md)

The image contains the Rollcall server and the built web interface. It runs on `amd64` and `arm64`, and uses a PostgreSQL or MySQL/MariaDB database next to it, or an SQLite file in its `/app/data` volume. [Installation](installation.md#-with-docker-compose) has a complete `docker-compose.yml` for each.

| Registry | Image |
| --- | --- |
| GitHub | `ghcr.io/tronyx/rollcall` |
| Docker Hub | `tronyx/rollcall` |

The `latest` tag is the newest release, from `main`, and each release also has its version as a tag, such as `0.1.0`, to stay on it (see [a fixed version](installation.md#-a-fixed-version)). The `develop` tag comes from the `develop` branch: the next release in progress. Each week, a new build picks up Debian's security fixes. Before an image is published, it is started next to PostgreSQL 18, and on its own with SQLite, and tested, and [Trivy](https://trivy.dev) scans it for known vulnerabilities. An image with a critical vulnerability that has a fix is not published.

## 🔄 Updating

```bash
docker compose pull
docker compose up -d
```

Rollcall applies any new database migrations when it starts.

## 💾 Backups

Rollcall backs itself up: once a day by default, keeping the last 7, into `/app/data/backups` (`BACKUP_DIR`). Mount a volume on `/app/data`, as every example in [Installation](installation.md#-the-two-volumes) does, or the backups are lost with the container. Each backup is one zip file with every account, spool, setting and photo. An admin changes the schedule, makes a backup now, downloads, restores or deletes backups in **Settings › Backups**. A backup file restored from your computer can be up to 4 GB; a larger one goes into `BACKUP_DIR` and is restored from the list or the command line. From the command line:

```bash
docker compose exec rollcall rollcall backup                 # prints the new file's path
docker compose exec rollcall rollcall restore /app/data/backups/rollcall-backup-20261128-030000.zip
# a backup made with a SECRET_KEY you no longer have: restore without its saved secrets
docker compose exec rollcall rollcall restore /app/data/backups/rollcall-backup-20261128-030000.zip --without-secrets
```

**Keep backups private.** A backup has every account's password hash and API token hashes, and the addresses of notification channels, which for Slack, Discord and webhooks include their secret. Without a `SECRET_KEY`, it leaves out printer access codes, channel tokens, and the AI, mail and MQTT passwords, so you enter those again after a restore. With a [`SECRET_KEY`](configuration.md#-saved-passwords-and-tokens) set, they're in the backup, encrypted with it, and a restore needs the same key. Rollcall writes backup files readable by its own user only; keep the copies you download as safe.

When a scheduled backup fails (a full disk, say), **Settings › Backups** says why, and admins can be [told](usage.md#-notifications) through their notification channels.

A restore replaces everything with the backup and signs everyone out. It works on any database, whichever one the backup came from. Keep copies somewhere other than the server too: `docker compose cp rollcall:/app/data/backups ./rollcall-backups`.

### 🚚 Moving to another database

1. Make a backup and download it (or copy it out of `/app/data/backups`).
2. Start Rollcall on the new database, with a new `DATABASE_URL`.
3. Restore the backup, from the command line or in **Settings › Backups**. The command line works before anyone has signed in: copy the file into the container with `docker compose cp`, then run `rollcall restore` on it.

### 🗃️ The database's own tools

You can also back up with each database's own tools. Everything is in the database, except the photos you upload, which are files in the `uploads` volume. Back up the photos the same way for every database:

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

Rollcall runs as an unprivileged user and listens on port 8080. Uploaded photos and model files are saved in `/app/uploads`, and backups, logs and an SQLite database in `/app/data`; both are volumes, and [both need mounting](installation.md#-the-two-volumes). Settings are environment variables; see [Configuration](configuration.md).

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

The image has a `HEALTHCHECK` that runs `rollcall health`, which asks the server's `/api/health`, so `docker ps` shows whether Rollcall is answering. The check includes the database: when Rollcall runs but its database doesn't answer within 2 seconds, `/api/health` answers `503` and the container shows as unhealthy.

The container starts as root only long enough to give `/app/uploads` and `/app/data` to that user, then drops root before Rollcall starts. `docker compose exec rollcall rollcall reset-password` and the health check run as that user too. The image sets no user of its own because that would rule this out: `PUID` and `PGID` couldn't work, and a host folder with another owner couldn't be fixed. To never start as root, use Compose's `user: "1000:1000"` instead; then `PUID` and `PGID` are ignored, and the folders must already be writable by that user.

[Hardening](installation.md#-hardening) has both ways as complete setups, with a read-only container, no capabilities beyond the ones the start-up needs, and limits on memory, processes and logs.

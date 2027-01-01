# 📦 Installation

[← All documentation](README.md)

Rollcall is one container (the API server with the web interface built in) plus a database: PostgreSQL, SQLite, or MySQL/MariaDB. SQLite is a single file in a volume, so it needs no second container. PostgreSQL is the one the examples use and the one Rollcall was first built on; all three run the same tests.

## 🧭 Which one do I need?

Most people need only Rollcall.

| Where Rollcall runs | What to install |
| --- | --- |
| On the same network as your printers | **Rollcall.** It connects to your printers itself. |
| Somewhere else, such as a rented server | **Rollcall** there, and the [Rollcall Connector](connector.md) on a computer at home, so Rollcall can reach your printers. |
| Anywhere, and you don't connect any printers | **Rollcall.** |

The Rollcall Connector doesn't include Rollcall and does nothing without one. Both come as a Docker image and as an installer for Windows.

## 📋 Requirements

- To run it: Docker with Docker Compose, or, without Docker, a [Windows PC](windows.md) (64-bit Windows 10 or 11), or [Linux (x86_64 or aarch64) or FreeBSD](native-install.md).
- A database: PostgreSQL 18, MySQL 8.0 or newer, MariaDB 10.6 or newer, or none at all with SQLite.
- To build it from source: Rust (stable, 1.94 or newer), Node.js 26, and Docker for the database.

The image runs on `amd64` and `arm64`, so a Raspberry Pi 4 or 5, or a NAS with an ARM processor, works too.

## 🐳 With Docker Compose

This uses PostgreSQL. For SQLite or MySQL/MariaDB, see [other databases](#-other-databases) below. Save this as `docker-compose.yml`:

```yaml
services:
  db:
    image: postgres:18
    restart: unless-stopped
    environment:
      POSTGRES_USER: rollcall
      POSTGRES_PASSWORD_FILE: /run/secrets/db_password
      POSTGRES_DB: rollcall
    secrets:
      - db_password
    volumes:
      - pgdata:/var/lib/postgresql
    healthcheck:
      test: ["CMD-SHELL", "pg_isready -U rollcall -d rollcall"]
      interval: 5s
      retries: 10

  rollcall:
    image: ghcr.io/tronyx/rollcall:latest
    restart: unless-stopped
    depends_on:
      db:
        condition: service_healthy
    environment:
      DATABASE_URL_FILE: /run/secrets/database_url
    secrets:
      - database_url
    ports:
      - "8080:8080"
    volumes:
      - uploads:/app/uploads
      - data:/app/data

volumes:
  pgdata:
  uploads:
  data:

secrets:
  db_password:
    file: ./db_password.txt
  database_url:
    file: ./database_url.txt
```

The database password isn't in that file. Both containers read it from a file each, as a [Docker secret](configuration.md#-docker-secrets), so `docker inspect` and the compose file show where the files are and not what's in them. Make the two files next to `docker-compose.yml`, with a password of your own in place of `change-me`:

```bash
echo 'change-me' > db_password.txt
echo 'postgres://rollcall:change-me@db:5432/rollcall' > database_url.txt
chmod 600 db_password.txt
sudo chgrp 10001 database_url.txt
chmod 640 database_url.txt
```

Rollcall reads `database_url.txt` as the user it runs as, which has UID and GID 10001 unless you set [`PUID` and `PGID`](docker.md#-the-container), so that group has to be able to read it. If it can't, Rollcall stops as it starts, and `docker compose logs rollcall` says `reading DATABASE_URL_FILE` and `Permission denied`. A password with characters such as `@`, `:` or `/` needs [percent-encoding](configuration.md#-the-database) in `database_url.txt`, and not in `db_password.txt`.

Then start it:

```bash
docker compose up -d
```

Open <http://localhost:8080> and create the first account, which is the admin. It asks for the setup code in Rollcall's log: `docker compose logs rollcall` shows it. Rollcall creates and updates its tables when it starts. If you make Rollcall reachable from the internet, put it behind a [reverse proxy](reverse-proxy.md) with HTTPS. See the [security policy](../.github/SECURITY.md), and [hardening](#-hardening) below for a tighter container.

> [!NOTE]
> PostgreSQL 18 images keep their data under `/var/lib/postgresql/18/docker`, so the volume is mounted at `/var/lib/postgresql`, not at `/var/lib/postgresql/data` as with older versions.
>
> The database sets its password from `db_password.txt` only the first time it starts, on an empty volume. To change the password later, change it in the database first (`ALTER USER rollcall PASSWORD '...'` in PostgreSQL, `ALTER USER 'rollcall'@'%' IDENTIFIED BY '...'` in MariaDB or MySQL), then in both files, and run `docker compose up -d --force-recreate`.

### 💾 The two volumes

Rollcall keeps its files in two folders. Every example on this page mounts a volume on both:

| Folder | What's in it |
| --- | --- |
| `/app/uploads` | The photos and model files you upload |
| `/app/data` | The backups (`/app/data/backups`), the log files, the catalog copies, the files for reading labels (`ocr-models`), the key for saved passwords and tokens (`secret.key`), and with SQLite the database file |

Mount both in your own setup too. The image declares both as volumes, so Docker gives a folder you leave out an anonymous volume: one with a random name that isn't in your compose file. `docker compose down` leaves it behind and the next start gets a new, empty one, and `docker compose down -v`, or a `docker volume prune` after a `down`, deletes it, backups included.

To use folders on the host instead of named volumes, write them as `/srv/rollcall/data:/app/data` and `/srv/rollcall/uploads:/app/uploads`. [Docker](docker.md#-the-container) has how to make the files belong to your own user.

Rollcall saves a backup every day in `/app/data/backups` and keeps the last 7. They are on the same disk as everything else, so copy them off this machine now and then, or download them in **Settings › Backups**:

```bash
docker compose cp rollcall:/app/data/backups ./rollcall-backups
```

[Backups](docker.md#-backups) has the rest: the schedule, restoring, and what a backup holds.

## 💾 Other databases

### SQLite

No database container and no password: the data is one file in the `data` volume.

```yaml
services:
  rollcall:
    image: ghcr.io/tronyx/rollcall:latest
    restart: unless-stopped
    environment:
      DATABASE_URL: sqlite:///app/data/rollcall.db
    ports:
      - "8080:8080"
    volumes:
      - data:/app/data
      - uploads:/app/uploads

volumes:
  data:
  uploads:
```

### MariaDB or MySQL

```yaml
services:
  db:
    image: mariadb:11.4
    restart: unless-stopped
    environment:
      MARIADB_DATABASE: rollcall
      MARIADB_USER: rollcall
      MARIADB_PASSWORD_FILE: /run/secrets/db_password
      MARIADB_ROOT_PASSWORD_FILE: /run/secrets/db_root_password
    secrets:
      - db_password
      - db_root_password
    volumes:
      - dbdata:/var/lib/mysql
    healthcheck:
      test: ["CMD", "healthcheck.sh", "--connect", "--innodb_initialized"]
      interval: 5s
      retries: 10

  rollcall:
    image: ghcr.io/tronyx/rollcall:latest
    restart: unless-stopped
    depends_on:
      db:
        condition: service_healthy
    environment:
      DATABASE_URL_FILE: /run/secrets/database_url
    secrets:
      - database_url
    ports:
      - "8080:8080"
    volumes:
      - uploads:/app/uploads
      - data:/app/data

volumes:
  dbdata:
  uploads:
  data:

secrets:
  db_password:
    file: ./db_password.txt
  db_root_password:
    file: ./db_root_password.txt
  database_url:
    file: ./database_url.txt
```

Make the files as [above](#-with-docker-compose), with `mysql://rollcall:change-me@db:3306/rollcall` in `database_url.txt`, and a third file, `db_root_password.txt`, with another password for the database's own root user (`chmod 600` it too).

For MySQL, use `image: mysql:8.4`, rename the `MARIADB_` variables to `MYSQL_`, and use `test: ["CMD", "mysqladmin", "ping", "-h", "127.0.0.1"]` as the health check. To use a server you already run, create a database with `CREATE DATABASE rollcall CHARACTER SET utf8mb4` and a user that can create tables in it.

[Configuration](configuration.md#-the-database) has the `DATABASE_URL` format for each database.

## 🚚 Upgrading from an older compose file

Earlier versions of this page left `/app/data` out of the PostgreSQL and MariaDB examples, and had the password in `DATABASE_URL`. If your file came from there, two changes are worth making. Make the first one: since 0.8.0, `/app/data` also holds the key Rollcall made for your saved passwords and tokens, and a new container without that volume starts without the key.

### Give `/app/data` a volume

Without one, your backups and logs are in an anonymous volume (see [the two volumes](#-the-two-volumes)). A named volume starts empty, so move the files across. Do the first step **before** you change the compose file, while the container it made still exists:

1. Copy the folder out of the container:

   ```bash
   docker compose cp rollcall:/app/data ./rollcall-data-old
   ```

2. Add `- data:/app/data` to the `rollcall` service's `volumes:` and `data:` to the `volumes:` at the end of the file, as in the examples above. Then start the new container:

   ```bash
   docker compose up -d
   ```

3. Copy the files into the new volume, and restart Rollcall so that its start-up hands them to its user (the copies arrive owned by root):

   ```bash
   docker compose cp ./rollcall-data-old/. rollcall:/app/data
   docker compose restart rollcall
   ```

4. Check that **Settings › Backups** lists your backups. Keep `./rollcall-data-old` somewhere safe as a copy, or delete it.

If the old container is already gone (after a `docker compose down`, say), its volume is still there until volumes are pruned. `docker volume ls --filter dangling=true` lists the volumes no container uses; an anonymous one has a long random name. Copy it out with the command below, then carry on from step 2, with `sudo` for the copy in step 3, since these files still belong to Rollcall's user:

```bash
docker run --rm -v VOLUME_NAME:/old:ro -v "$PWD/rollcall-data-old:/out" debian:trixie-slim cp -a /old/. /out/
```

If Rollcall says that its key for saved secrets is missing, this is where it is: copy `secret.key` back the same way, and restart Rollcall.

With SQLite, `/app/data` already had a named volume, since the database is in it.

### Move the password into a file

Make `db_password.txt` and `database_url.txt` as [above](#-with-docker-compose), with the password you already use, and change the two services to read them as the examples do: `POSTGRES_PASSWORD_FILE` in place of `POSTGRES_PASSWORD` (or the two `MARIADB_..._FILE` variables in place of theirs), `DATABASE_URL_FILE` in place of `DATABASE_URL`, and the `secrets:` entries. Take the old variables out, since the database's image won't start with both. The database keeps the password it has: the files only tell the containers what it is. If the old password has been anywhere it shouldn't, change it as the note above says.

## 🔒 Hardening

The examples above are kept short. The settings here limit what the container could do if something in it went wrong. All of them are optional, and they go on the `rollcall` service next to what's already there. Pick one of the first two setups, then look at the port and the image tag.

### 🚪 Starting as root, the default

The container starts as root, gives `/app/uploads` and `/app/data` to Rollcall's user (UID and GID 10001, or `PUID` and `PGID`), and drops root for good before the server starts. That start-up needs three capabilities, which are the separate powers root is made of, and none of the others:

```yaml
services:
  rollcall:
    read_only: true
    tmpfs:
      - /tmp
    cap_drop:
      - ALL
    cap_add:
      - CHOWN    # give the volumes to Rollcall's user
      - SETUID   # switch from root to that user
      - SETGID   # and to its group
    security_opt:
      - no-new-privileges:true
    mem_limit: 1g
    pids_limit: 1024
    logging:
      driver: json-file
      options:
        max-size: "10m"
        max-file: "3"
```

| Setting | What it does |
| --- | --- |
| `read_only` | The container's own files can't be changed. Rollcall only writes to its two volumes |
| `tmpfs` | A `/tmp` in memory, since the rest is read-only. SQLite may put temporary files there, and the [backup check](docker.md#-checking-that-a-backup-restores) loads each backup into a throwaway database there |
| `cap_drop`, `cap_add` | Takes every capability away, then gives back the three the start-up uses. Once Rollcall runs as its own user it holds none |
| `no-new-privileges` | No process in the container can gain privileges, for example through a program that runs as root whoever starts it. Giving root up, which is all the start-up does, still works |
| `mem_limit` | The most memory the container may use. Each password check takes about 19 MB for a moment, and a print's file from a printer is read into memory, so raise it if Docker stops the container on a very large print (`docker inspect` then shows `OOMKilled`) |
| `pids_limit` | The most processes and threads. Rollcall starts threads as it needs them, up to a few hundred when busy, so don't go much lower |
| `logging` | By default Docker keeps everything a container prints, without limit. This keeps three files of 10 MB. Rollcall's own log files in `/app/data/logs`, one a day for 14 days unless you change it in **Settings › Logging**, are apart from it |

`docker compose exec rollcall rollcall backup`, `reset-password` and the image's health check keep working: they start as root, and switch to the same user the same way.

If a folder you mount keeps other users out, such as a host folder with `chmod 700` or `750`, root can no longer look inside it once its capabilities are gone, and Rollcall stops as it starts with `find: '/app/data': Permission denied`. Add `DAC_OVERRIDE` to `cap_add`, or use the next setup.

### 🙅 Never as root

```yaml
services:
  rollcall:
    user: "10001:10001"
    read_only: true
    tmpfs:
      - /tmp
    cap_drop:
      - ALL
    security_opt:
      - no-new-privileges:true
    mem_limit: 1g
    pids_limit: 1024
    logging:
      driver: json-file
      options:
        max-size: "10m"
        max-file: "3"
```

With `user:`, nothing in the container runs as root at any point, so it needs no capabilities. In return nothing fixes the folders' owners for you: `PUID` and `PGID` are ignored, and the two volumes and `database_url.txt` must already be usable by that user.

- **Named volumes** made by the examples above already belong to 10001. If you set `PUID` and `PGID` before, they belong to those instead, so put the same numbers in `user:`.
- **Host folders** need the owner set once, with `sudo chown -R 10001:10001 /srv/rollcall/data /srv/rollcall/uploads`. Or put your own user's numbers in `user:`, from `id -u` and `id -g`.
- If you're [moving `/app/data`](#give-appdata-a-volume) from an anonymous volume, do that first, with the default start-up.

### 🌐 The port

`"8080:8080"` publishes Rollcall on every address the machine has. Docker lets published ports in ahead of a host firewall such as ufw, so a rule there may not keep others out. Publish it only where it's needed:

```yaml
    ports:
      - "127.0.0.1:8080:8080"        # this machine only, for a reverse proxy on it
      # - "192.168.1.10:8080:8080"   # or one address of this machine, such as its home network one
```

With a reverse proxy in the same compose file, leave `ports:` out and send the proxy to `rollcall:8080`. Without HTTPS, passwords and the sign-in cookie cross the network unprotected, which is for a home network you trust at most. [Reverse proxy](reverse-proxy.md) has the setups.

### 📌 A fixed version

`latest` becomes each new release the next time you pull, and `develop` every change as it's made. To decide yourself when to update, name a release:

```yaml
    image: ghcr.io/tronyx/rollcall:0.2.1
```

The newest release's tag is still rebuilt every week with Debian's security fixes. For the very same image every time, use its digest, which never changes (and so gets no fixes until you change it):

```bash
docker image inspect --format '{{index .RepoDigests 0}}' ghcr.io/tronyx/rollcall:0.2.1
```

Put what it prints, `ghcr.io/tronyx/rollcall@sha256:...`, in `image:`.

A new version may change the database's tables when it first starts, and an older version can't use a database changed that way, or restore a backup the newer one made. So take a backup before each update (`docker compose exec rollcall rollcall backup`) and keep it: going back means the older image, an empty database, and that backup.

## 🔨 From source

```bash
git clone https://github.com/tronyx/rollcall.git
cd rollcall

# 1. Database (or set DATABASE_URL=sqlite://rollcall.db in backend/.env and skip the container)
docker compose up -d db
cp .env.example backend/.env

# 2. Backend on :8080 (applies migrations on start)
cd backend
cargo run

# 3. Frontend on :5173, proxying /api to :8080
cd ../frontend
npm install
npm run dev

# Optional: sample data, on a new database with the setup code from the backend's log
ROLLCALL_SETUP_CODE=XXXX-XXXX-XXXX ../scripts/seed-dev.sh
```

To build the whole image yourself instead, run `docker compose --profile full up -d --build` from the repository root.

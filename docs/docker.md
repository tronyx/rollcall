# 🐳 Docker

[← All documentation](README.md)

The image contains the Rollcall server and the built web interface. It runs on `amd64` and `arm64`, and uses a PostgreSQL or MySQL/MariaDB database next to it, or an SQLite file in its `/app/data` volume. [Installation](installation.md#-with-docker-compose) has a complete `docker-compose.yml` for each.

| Registry | Image |
| --- | --- |
| GitHub | `ghcr.io/tronyx/rollcall` |
| Docker Hub | `tronyx/rollcall` |

The `latest` tag is the newest release, from `main`, and each release also has its version as a tag, such as `0.2.1`, to stay on it (see [a fixed version](installation.md#-a-fixed-version)). The `develop` tag comes from the `develop` branch: the next release in progress. Each week, a new build picks up Debian's security fixes. Before an image is published, it is started next to PostgreSQL 18, and on its own with SQLite, and tested, and [Trivy](https://trivy.dev) scans it for known vulnerabilities. An image with a critical vulnerability that has a fix is not published.

## 🔄 Updating

```bash
docker compose pull
docker compose up -d
```

Rollcall applies any new database migrations when it starts.

## 💾 Backups

Rollcall backs itself up: once a day by default, keeping the last 7, into `/app/data/backups` (`BACKUP_DIR`). Mount a volume on `/app/data`, as every example in [Installation](installation.md#-the-two-volumes) does, or the backups are lost with the container. Each backup is one zip file with every account, spool, setting and photo. An admin changes the schedule, makes a backup now, checks, downloads, restores or deletes backups in **Settings › Backups**, and can have each one [copied to other storage](#-a-copy-somewhere-else) and [protected with a password](#-password-protected-backups). A backup file restored from your computer can be up to 4 GB; a larger one goes into `BACKUP_DIR` and is restored from the list or the command line. From the command line:

```bash
docker compose exec rollcall rollcall backup                 # prints the new file's path
docker compose exec rollcall rollcall restore /app/data/backups/rollcall-backup-20261128-030000.zip
# a backup made with a key you no longer have: restore without its saved secrets
docker compose exec rollcall rollcall restore /app/data/backups/rollcall-backup-20261128-030000.zip --without-secrets
# a password-protected backup: the password is the first line of a file (- reads it from standard input)
docker compose exec rollcall rollcall restore /app/data/backups/rollcall-backup-20261128-030000.zip.enc --password-file /run/secrets/backup_password
```

**Keep backups private.** A backup has every account's password hash and API token hashes. Printer access codes, notification channel addresses and tokens, and the AI, mail and MQTT passwords are in it encrypted, with your [`SECRET_KEY`](configuration.md#-saved-passwords-and-tokens) or the key Rollcall made in `/app/data/secret.key`, and a restore needs the same key: keep it with your backups. With encryption turned off, they're left out, and you enter them again after a restore. Rollcall writes backup files readable by its own user only; keep the copies you download as safe.

When a backup fails (a full disk, a check that finds it can't be restored, storage that can't be reached), **Settings › Backups** says why, and admins can be [told](notifications.md#-notifications) through their notification channels. **Back up now** runs in the background: the page shows how far it is, and you can leave it and come back.

A restore replaces everything with the backup and signs everyone out. It works on any database, whichever one the backup came from. Keep copies somewhere other than the server too: `docker compose cp rollcall:/app/data/backups ./rollcall-backups`.

### ✅ Checking that a backup restores

A backup you can't restore is no backup, so Rollcall tries each one. After a backup is made, and when you select **Check** next to one in the list, it:

1. opens the file and reads every row and every photo and model file back, comparing them with the list the backup carries of what should be in it (row counts for each table, a checksum of the data, the size of every file);
2. checks that the backup isn't from a newer Rollcall than this one, and that its saved secrets can be read with this server's key (`SECRET_KEY` or `secret.key`);
3. restores the rows into a new, empty SQLite database in a temporary folder, the same way a real restore would, and deletes it again.

Nothing you have is touched. The list shows when each backup was last checked and how it went. A backup that fails its check counts as a failed backup: the page says why, admins are told, it isn't copied to other storage, and the newest backup that passed is kept even when that means one more file than **Keep the last** says.

**Check each backup after it is made** under **Settings › Backups** turns the automatic check off or on; it is on unless you change it, for scheduled backups, **Back up now** and `rollcall backup` alike. The check needs about as much free space in the temporary folder (`TMPDIR`, `/tmp` in the image) as your database takes; where that folder can't be written, Rollcall uses a hidden folder next to the backup. Backups made by older versions have no list of contents, so their check reads and restores them without comparing counts, and says so.

### ⛅ A copy somewhere else

Backups in `BACKUP_DIR` share a disk with everything else. Under **Settings › Backups › A copy somewhere else** an admin can name one S3-compatible storage, and Rollcall copies each backup there after it is made and checked: Amazon S3, Backblaze B2, Cloudflare R2, Wasabi, or MinIO or Garage on a machine of your own. On [a hosted Rollcall](configuration.md#-a-hosted-rollcall) the storage has to be at an internet address.

| Field | What goes in it |
| --- | --- |
| **Address** | The storage's address, like `https://s3.eu-central-1.amazonaws.com` or `http://nas.lan:9000`. An address on your own network is fine, except on [a hosted Rollcall](configuration.md#-a-hosted-rollcall) |
| **Bucket** | An existing bucket. Rollcall doesn't create it |
| **Folder in the bucket** | Optional. Backups go under it, like `rollcall/rollcall-backup-20261128-030000.zip` |
| **Region** | What the storage calls its region; `us-east-1` when left empty, which MinIO and most others accept |
| **Access key**, **Secret key** | A key that may list, write and delete in that bucket (`s3:ListBucket`, `s3:PutObject`, `s3:DeleteObject`). Give it nothing else. The secret key is a [saved secret](configuration.md#-saved-passwords-and-tokens) and is never shown again |
| **Put the bucket in the path** | On for MinIO and most storage you run yourself (`https://host/bucket/file`). Off for Amazon S3 and others that want the bucket in front of the address (`https://bucket.host/file`) |

**Save and try it** saves what is in the form and lists the bucket, so a wrong address or key shows right away. The storage keeps as many backups as **Keep the last** says, the same as the server; older ones under that folder with Rollcall's backup names are deleted, and nothing else in the bucket is touched. The page shows the last copy that worked, or why copying has been failing; a failed copy counts as a failed backup, so admins are told the same way.

- A backup is sent in one request, signed with AWS Signature Version 4, so one backup can be up to 5 GB. A larger one stays on the server and the page says so.
- Rollcall never restores from the storage by itself. To use a copy, download it from the storage and restore it under **Restore from a backup file**, or put it in `BACKUP_DIR`.
- A copy in someone else's storage is a good reason to [set a password](#-password-protected-backups).

### 🔒 Password-protected backups

Under **Settings › Backups › Password protection** an admin can set a backup password. From then on every backup is encrypted with it before it is written, and is named `.zip.enc` instead of `.zip`: the file on the server, the one you download and the copy in other storage are all the encrypted one.

**Losing the password loses the backups made with it.** There is no reset, no second key, and nothing Rollcall or anyone else can do to open such a file without it. Keep the password in a password manager or on paper, somewhere that isn't the server it protects.

- The server keeps the password as a [saved secret](configuration.md#-saved-passwords-and-tokens) so that scheduled backups, checks and restores work without asking. It is never shown again, never written to the log, and not in the backups themselves.
- Restoring a protected backup on the server that made it just works. Anywhere else (a new server, or after the password was changed or removed) the page asks for the password the backup was made with, and `rollcall restore` takes it with `--password-file`. A wrong password is refused with a message saying so, and nothing is changed.
- After a restore the server protects its backups with the password of the backup you restored, so a new server carries on where the old one stopped. Restoring a plain backup from before you set a password leaves the password you have in place.
- Changing the password affects new backups only. Older ones keep the password they were made with, so keep that for as long as you keep them. Removing it makes new backups plain zip files again.
- A password has at least 8 characters. Longer is better: the file can be tried against guesses by anyone who holds a copy.
- A password is separate from `SECRET_KEY` and `secret.key`: the key encrypts the saved secrets inside a backup, the password encrypts the whole file. Restoring on a new server with all secrets working needs both.

How it works, for the curious: the key is derived from the password with Argon2id (64 MiB, 3 passes, a random salt in each file), and the zip is sealed with ChaCha20-Poly1305 in 64 KiB pieces, each with its own number and the last one marked, so a file that was changed, cut short or reordered doesn't open. The format is described at the top of `backend/src/backup/crypt.rs`.

### 🚚 Moving to another database

1. Make a backup and download it (or copy it out of `/app/data/backups`).
2. Start Rollcall on the new database, with a new `DATABASE_URL`.
3. Restore the backup, from the command line or in **Settings › Backups**. The command line works before anyone has signed in: copy the file into the container with `docker compose cp`, then run `rollcall restore` on it.

### 📇 The database's own tools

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

Rollcall runs as an unprivileged user and listens on port 8080. Uploaded photos and model files are saved in `/app/uploads`, and backups, logs, the key for saved secrets and an SQLite database in `/app/data`; both are volumes, and [both need mounting](installation.md#-the-two-volumes). Settings are environment variables; see [Configuration](configuration.md).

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

### 🔎 Finding printers from a container

[Find printers](prints.md#-finding-printers) listens for the announcements printers broadcast on your network. Docker's default bridge network doesn't pass those on to a container, so Rollcall hears nothing there and the list stays empty. Connecting to a printer you typed in still works: the bridge network can reach your LAN.

There are two ways around it:

- **Scan an address range**, in the same form. The scan connects out to each address, which the bridge network allows. Nothing to change in the container.
- **Run the container on the host's network**, so it hears what the host hears:

  ```yaml
  services:
    rollcall:
      network_mode: host
  ```

  Take out `ports:`, which host networking ignores: Rollcall then listens on the host's port 8080 itself, on every address the machine has, so a host firewall decides who reaches it. Other containers reach it at the host's address, not as `rollcall:8080`, and Rollcall reaches a database in the same compose file at a port that one publishes on the host, not by its service name. This works on Linux. Docker Desktop on Windows and macOS runs containers in a virtual machine, where host networking doesn't hear your LAN: scan a range there.

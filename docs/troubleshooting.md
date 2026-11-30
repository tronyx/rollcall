# 🩺 Troubleshooting

[← All documentation](README.md)

## 🐘 The server can't connect to the database

Check `DATABASE_URL`, including its start (`postgres://`, `mysql://`, `mariadb://` or `sqlite://`). In Docker Compose the host is the service name (`db`), not `localhost`. The server tries to connect once when it starts and exits if the database isn't ready, so start the database first, or use `restart: unless-stopped` and the `depends_on` health check from [Installation](installation.md#-with-docker-compose).

## 📂 PostgreSQL 18 won't start with an old volume

A volume made by PostgreSQL 17 or older, mounted at `/var/lib/postgresql/data`, does not work with PostgreSQL 18. Mount the volume at `/var/lib/postgresql`. To keep old data, dump it with the old version (`pg_dump`) and restore it into the new one.

## 🔗 The link parser fills in almost nothing

- The store probably blocked the request. The form shows a warning when it did. Try the manufacturer's own product page, or fill in the form by hand.
- A link to a server on your own network is refused unless you set `SCRAPER_ALLOW_PRIVATE_HOSTS=true`.
- Pick an AI model in **Settings › AI** (one on your own server, or Claude) to fill the gaps on pages that the parser can reach but can't fully read.

## 🧱 Rollcall started with an empty inventory after changing `DATABASE_URL`

Each database keeps its own data. Pointing `DATABASE_URL` at another database, or at another kind (say from PostgreSQL to SQLite), starts with empty tables; nothing is copied over. Point it back to see your data again.

## 🗄️ MySQL or MariaDB: "Incorrect string value" or garbled names

The database was created with a character set other than `utf8mb4`. Create it again with `CREATE DATABASE rollcall CHARACTER SET utf8mb4`, or change it with `ALTER DATABASE rollcall CHARACTER SET utf8mb4` before Rollcall first starts.

## 🔒 SQLite: "unable to open database file"

The folder for the file must exist and be writable by the server. In Docker, put the file in `/app/data`, which the image hands to its user (UID 10001, or `PUID`) when it starts: `DATABASE_URL=sqlite:///app/data/rollcall.db`.

## 🔐 Locked out

Another admin can reset your password in **Settings › Accounts**. If there's no one else, run `docker compose exec rollcall rollcall reset-password USERNAME`. It prints a new random password and signs the account out everywhere.

## 🧾 The slicer script says HTTP 401

The script needs an API token. Create one under **Settings › Your account** and add `--token` with it to the script's line in the slicer, or set `ROLLCALL_TOKEN`.

## 🔌 A Bambu Lab printer won't connect

The printer card on **Printers and equipment** says why:

- **Refused the access code**: the code changes when you turn LAN mode off and on. Copy it again from the printer's network settings.
- **Can't reach the printer** or **refused the connection**: check the IP address, that Rollcall's server is on the same network, and that nothing blocks ports 8883 and 990. On newer firmware, turn on **LAN Only** mode and **Developer Mode** on the printer.
- **Couldn't download the print**: Rollcall reads each print's file from the printer's storage. Check that the printer has its SD card (or internal storage) in, and that Developer Mode is on.

## 🔄 Pages don't update by themselves

Live updates come over one long-lived request to `/api/events`. A reverse proxy that buffers responses or closes idle requests stops them. Rollcall sends `X-Accel-Buffering: no`, which nginx honors, and a keep-alive every 15 seconds. For other proxies, turn off response buffering for `/api/events` and allow requests to stay open for at least a minute. Pages still show changes when you reload them.

## 🪲 Still stuck?

[Open an issue](https://github.com/tronyx/rollcall/issues/new/choose) with the server log (`docker compose logs rollcall`).

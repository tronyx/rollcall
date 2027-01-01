# 🔧 Configuration

[← All documentation](README.md)

All settings are environment variables. For development, copy [`.env.example`](../.env.example) to `backend/.env`. Rollcall reads them from a file when `ROLLCALL_SETTINGS` names one.

Any variable can instead be read from a file: set `NAME_FILE` to the file's path, such as `DATABASE_URL_FILE=/run/secrets/database_url`. That's how [Docker secrets](#-docker-secrets) work. When both are set, the file wins.

| Variable | Default | Purpose |
| --- | --- | --- |
| `DATABASE_URL` | required | Which database to use and how to reach it. See [the database](#-the-database) |
| `DATABASE_MAX_CONNECTIONS` | 10, or 5 on SQLite | The most connections Rollcall keeps open to the database. Raise it for a server with many accounts and printers if requests start timing out waiting for one, as long as the database allows that many: PostgreSQL allows 100 by default, and a number above the database's limit fails only when Rollcall needs that many, not at start. Keep it at 2 or more |
| `BIND_ADDR` | `0.0.0.0:8080` | Listen address |
| `STATIC_DIR` | unset (`/app/static` in the image) | Serve the built frontend from this folder |
| `LOG_DIR` | unset (`/app/data/logs` in the image) | Where Rollcall also writes its log, a file a day (`rollcall.YYYY-MM-DD.log`) unless `LOG_ROTATION` says otherwise, keeping as many as `LOG_KEEP` says. Unset, it logs only to the console. See [logging](settings.md#-logging) |
| `LOG_LEVEL` | `normal` | How much goes in the log: `normal`, `debug` or `verbose`. **Settings › Logging** can pick another level for a day. A value it doesn't know is ignored, with a warning in the log |
| `LOG_ROTATION` | `daily` | How often a new log file starts in `LOG_DIR`: `hourly`, `daily` or `weekly` (on Sunday at midnight UTC). **Settings › Logging** can save another |
| `LOG_KEEP` | `14` | How many log files `LOG_DIR` keeps, 1 to 1000; older ones are deleted. **Settings › Logging** can save another number |
| `BACKUP_DIR` | `backups` (`/app/data/backups` in the image) | Where backups are saved. Copying them to S3-compatible storage, checking them and protecting them with a password are settings under **Settings › Backups**, not environment variables. See [Docker](docker.md#-backups) |
| `UPLOAD_DIR` | `uploads` (`/app/uploads` in the image) | Where uploaded photos and model files are saved. Created if it's missing |
| `LIBRARY_DIR` | `library` (`/app/library` in the image) | A folder of your model files that **Scan library folder** on the Models page reads. Rollcall never changes it, so it can be mounted read-only. See [the model library](models.md#-model-library) |
| `CORS_ORIGIN` | unset | An extra allowed origin, for calling the API from another site. Its pages may also change things with your sign-in (see [requests from other sites](#-requests-from-other-sites)) |
| `TRUSTED_PROXIES` | unset | The addresses of your reverse proxy: addresses or ranges separated by commas, such as `127.0.0.1` or `172.18.0.0/16`. Rollcall believes `X-Forwarded-For`, `X-Real-IP`, `X-Forwarded-Proto` and `X-Forwarded-Host` only from these. Unset, it believes them from no one and goes by the connection itself. See [reverse proxy](reverse-proxy.md#-tell-rollcall-about-the-proxy) |
| `BASE_PATH` | unset | Serve Rollcall under a sub-path, such as `/rollcall`. See [a sub-path](#-a-sub-path) |
| `FRAME_ANCESTORS` | `'self'` | Which pages may show Rollcall in a frame, as a [CSP `frame-ancestors`](https://developer.mozilla.org/docs/Web/HTTP/Headers/Content-Security-Policy/frame-ancestors) list separated by spaces. To put Rollcall on a Home Assistant dashboard, add its address: `'self' https://ha.example.com`. `'none'` allows no frames at all. See [security headers](#-security-headers) |
| `PUBLIC_URL` | unset | The address people open Rollcall at, such as `https://rollcall.example.com` (with the sub-path, if any). Notifications link to the spool or page they're about when it's set, [links for customers](orders.md#a-link-for-the-customer) start with it, and Rollcall knows that pages at this address are its own (see [requests from other sites](#-requests-from-other-sites)) |
| `SECRET_KEY` | unset | Encrypts the passwords and tokens Rollcall saves for other services, in the database and in backups. At least 16 characters. See [saved passwords and tokens](#-saved-passwords-and-tokens) |
| `SECRET_KEY_OLD` | unset | The `SECRET_KEY` you had before, while changing it or turning encryption off |
| `SECRET_KEY_AUTO` | `/app/data/secret.key` in the image, `secret.key` in the data folder for a new native install (`/var/lib/rollcall` on Linux, `/var/db/rollcall` on FreeBSD), else unset | Without `SECRET_KEY`, the file of the key Rollcall makes itself to encrypt those passwords and tokens. Empty turns that off. See [saved passwords and tokens](#-saved-passwords-and-tokens) |
| `METRICS_TOKEN` | unset | Turns on the Prometheus endpoint at `/metrics`, for requests that send this token. See [metrics](metrics-and-webhooks.md#-metrics) |
| `EXCHANGE_RATES_URL` | `https://api.frankfurter.dev/v1/latest` | Where Rollcall fetches the daily [exchange rates](settings.md#-exchange-rates) from: an `http://` or `https://` address that answers like Frankfurter's v1 does. Anything else stops Rollcall at start-up. Turn the fetch off under **Settings › Exchange rates** |
| `UPDATE_CHECK` | `true` | Once a day, ask GitHub whether a newer build of the image or download is out, and tell admins at the top of each page. **Settings › About Rollcall** shows the result and checks again on request. It sends no data about your install, only the build's commit. `false` turns it off. Builds you make yourself never check |
| `ROLLCALL_SETTINGS` | unset | A file with settings, one `NAME=value` on a line. Its settings win over the environment's, and no `.env` is read then. Rollcall doesn't start when it can't read the file |
| `SETUP_CODE_PATH` | unset | A file Rollcall also writes the first account's setup code to, and deletes once that account exists. The code is in the log either way. Keep the file where only an administrator can read it |
| `STATUS_PATH` | unset | A file Rollcall writes its port, its sub-path and whether other devices can open it to when it starts, for other programs on the same machine. [Rollcall on Windows](windows.md) uses it |
| `ROLLCALL_INSTALL` | unset | How this Rollcall was installed, for **Settings › About Rollcall**. The Windows installer sets it to `windows`; leave it as it is |
| `ROLLCALL_HOSTED` | `false` | `true` when a hosting service runs this Rollcall for other people. Rollcall then connects only to internet addresses, for every account, and doesn't connect to printers itself or look for them; printers there connect through a [Rollcall Connector](prints.md#-printers-through-a-rollcall-connector). Nothing in Rollcall can change it. See [a hosted Rollcall](#-a-hosted-rollcall) |
| `PUID`, `PGID` | `10001` | The user and group IDs the image runs Rollcall as. See [Docker](docker.md#-the-container) |
| `RUST_LOG` | unset | Log levels in [`tracing`'s own form](https://docs.rs/tracing-subscriber/latest/tracing_subscriber/filter/struct.EnvFilter.html), such as `rollcall=debug,sqlx=info`. Set, it decides the level instead of `LOG_LEVEL`, and **Settings › Logging** can't change it |
| `SCRAPER_TIMEOUT_SECS` | `12` | How long the link parser waits for a page. A value that isn't a whole number is ignored, with a warning in the log, and the default is used |
| `SCRAPER_USER_AGENT` | a browser-like value | User agent for fetching product pages |
| `SCRAPER_ALLOW_PRIVATE_HOSTS` | `false` | Allow the link parser to fetch pages on private networks. While it's off, every address the parser connects to is checked, redirects included, so a page can't send it to your network. Ignored on [a hosted Rollcall](#-a-hosted-rollcall), where the parser fetches internet addresses only |
| `CATALOG_URLS` | the Open Filament Database, then its GitHub releases | Where the community filament catalog is downloaded from, or `off`. See [the filament catalog](#-the-filament-catalog) |
| `CATALOG_CACHE` | `catalog.json.gz` (`/app/data/catalog.json.gz` in the image) | Where the last copy of the catalog is kept |
| `SPOOLMANDB_URLS` | SpoolmanDB's site | Where SpoolmanDB, the catalog's second source, is downloaded from, or `off`. See [the filament catalog](#-the-filament-catalog) |
| `SPOOLMANDB_CACHE` | `spoolmandb.json`, next to `CATALOG_CACHE` | Where the last copy of SpoolmanDB is kept |
| `ROLLCALLDB_URLS` | the Rollcall Filament Database's site | Where the Rollcall Filament Database, the catalog's third source, is downloaded from, or `off`. See [the filament catalog](#-the-filament-catalog) |
| `ROLLCALLDB_CACHE` | `rollcalldb.json`, next to `CATALOG_CACHE` | Where the last copy of the Rollcall Filament Database is kept |
| `ROLLCALLDB_LINKS_URLS` | the Rollcall Filament Database's site; `off` when `ROLLCALLDB_URLS` is | Where the makers' product pages for [Find it](spools.md#-find-it) are downloaded from, or `off`. See [the Rollcall Filament Database](#the-rollcall-filament-database) |
| `ROLLCALLDB_LINKS_CACHE` | `rollcalldb-links.json`, next to `CATALOG_CACHE` | Where the last copy of those is kept |
| `OCR_MODELS_URL` | the Rollcall Filament Database's site | Where the two files Rollcall reads label text with are downloaded from, the first time a label is read: an address ending in a folder, or a folder on the server. Rollcall checks each file against the copy it was built for, and refuses one that doesn't match. See [reading a label](spools.md#-reading-a-label) |
| `OCR_MODELS_DIR` | `ocr-models`, next to `CATALOG_CACHE` | Where those files are kept. On a server without internet access, copy `text-detection.onnx` and `text-recognition.onnx` from the address above into this folder |
| `ROLLCALLDB_SHARE_REPO` | `tronyx/rollcalldb` | The GitHub repository, as `owner/name`, whose forms **Share this filament** and **Suggest a correction** open, or `off` to hide them. See [the filament catalog](#-the-filament-catalog) |
| `ANTHROPIC_API_KEY` | unset | Turns on Claude for the AI step, until an admin picks something else in **Settings › AI**. See [the AI step](#-the-ai-step) |
| `LLM_MODEL` | `claude-opus-5-5` | Claude's model for that step |
| `ANTHROPIC_BASE_URL` | `https://api.anthropic.com` | Where Claude's API is, for a proxy or gateway in between |

## 🔒 Security headers

Every response has `X-Content-Type-Options: nosniff`, `Referrer-Policy: strict-origin-when-cross-origin`, and a `Content-Security-Policy` with `frame-ancestors` from `FRAME_ANCESTORS`, so other sites can't put Rollcall in a frame to trick you into clicking (clickjacking). The web interface's pages also allow only Rollcall's own scripts. Images can come from anywhere, since product photos come from the shops' sites.

Pages also send `Permissions-Policy: camera=(self), microphone=(), geolocation=(), payment=()`: Rollcall uses the camera to scan barcodes and nothing else that asks for permission. Writing NFC tags isn't affected.

Everything under `/api` is sent with `Cache-Control: no-store`, so browsers and proxies don't keep your inventory. Photos and model files, which never change under the same address, say for themselves how long they can be kept.

HTTPS, and `Strict-Transport-Security`, are your reverse proxy's job; see [reverse proxy](reverse-proxy.md).

## 🚧 Requests from other sites

A page on another site, or another app on the same server at a different port, can't use your sign-in to change anything. Rollcall refuses a request that changes something (anything but `GET`, `HEAD` and `OPTIONS`) with a `403` when the browser says another site's page sent it:

- `Sec-Fetch-Site` is `cross-site` or `same-site`, or
- there's no `Sec-Fetch-Site` (browsers send it only on HTTPS and `localhost` pages) and `Origin` isn't the host the request was sent to.

Requests with an API token (`Authorization: Bearer ...`) are never refused this way, and neither are requests with neither header, so the slicer script, MCP clients, a scale and `curl` work as before.

Rollcall's own pages always pass when the browser sends `Sec-Fetch-Site: same-origin`, or when `Origin` matches the request's `Host`. That covers a plain `http://` address on your network and the reverse proxy setups in [reverse proxy](reverse-proxy.md). If your proxy changes `Host` and you open Rollcall over plain HTTP, or with an older browser, set `PUBLIC_URL` to the address you open Rollcall at, or list the proxy in `TRUSTED_PROXIES` and have it send `X-Forwarded-Host`. `CORS_ORIGIN` is allowed too.

## 🔑 Saved passwords and tokens

To talk to your printers and services, Rollcall has to keep a few secrets it can read back: printer access codes and API keys, notification channel addresses and tokens, your Etsy app's shared secret and sign-in, the AI, mail server and MQTT passwords, and, when you use them, the [backup password](docker.md#-password-protected-backups) and the secret key of the [storage backups are copied to](docker.md#-a-copy-somewhere-else). (Account passwords, sessions and API tokens are different: only their hashes are kept, with or without a key.)

Rollcall encrypts each before it's stored. Without a `SECRET_KEY`, it makes a key of its own the first time it starts, in the file `SECRET_KEY_AUTO` names (`/app/data/secret.key` in the image), and uses that. This protects a copy of the database, or a database server kept on another machine. It doesn't protect a copy of the whole data folder, where the key sits next to the database. A `SECRET_KEY` kept somewhere else, such as a Docker secret, protects that too:

```bash
openssl rand -base64 32    # a good key
```

Set it as `SECRET_KEY`, or better as a file with `SECRET_KEY_FILE` (see [Docker secrets](#-docker-secrets)), and restart. Rollcall encrypts what's already saved with it when it starts, and says so in the log. If it made a key of its own before, it reads them with that one last time; keep the old `secret.key` while you may restore a backup made before, then delete it. **Settings › Email** shows whether secrets are encrypted, and with which key.

With neither a `SECRET_KEY` nor a `SECRET_KEY_AUTO`, these are stored in the database as they were typed, and left out of backups. Anyone who can read the database can read them.

- **Keep the key**, your `SECRET_KEY` or the `secret.key` file. Without it the saved secrets can't be read, and nobody can recover them. Rollcall still starts and everything else works; the settings page says how many can't be read, and you enter them again. If the `secret.key` Rollcall made goes missing while secrets saved with it are in the database, Rollcall doesn't make a new one: the log and **Settings › Email** say so, and putting the file back, or setting what was in it as `SECRET_KEY_OLD`, brings them back. Until then, secrets you enter are stored as typed.
- **Backups** then include the secrets, still encrypted, so a restore brings your printers and channels back working. Restoring needs the same key. A backup made with another key is refused with a message saying so; set that key (as `SECRET_KEY`, or as `SECRET_KEY_OLD` next to a new one; for a key Rollcall made, the contents of its `secret.key`) and restore again, or restore without the secrets: **Restore without the saved secrets** on the page, or `rollcall restore FILE --without-secrets`.
- **The backup password** is one of these secrets. If it can't be read (the key changed and the old one is gone), Rollcall stops making backups and says so, instead of writing unprotected ones: set the password again under **Settings › Backups**.
- **To change the key**, set the new one as `SECRET_KEY` and the one before as `SECRET_KEY_OLD`, and restart once. Everything is encrypted again with the new key, and `SECRET_KEY_OLD` can go.
- **To turn encryption off**, remove `SECRET_KEY`, set `SECRET_KEY_AUTO` empty, and set the key (or the contents of `secret.key`) as `SECRET_KEY_OLD` for one start. The secrets are stored plain again.

The key protects a copy of the database or a backup that gets out. It doesn't protect against someone who can read the server's environment or the key file as well.

How it works, for the curious: the encryption key is derived from `SECRET_KEY` with PBKDF2-HMAC-SHA256 (600,000 rounds, a fixed salt), so use a long random key and not a short password. Each secret is sealed with ChaCha20-Poly1305 and a random nonce of its own, using the [ring](https://github.com/briansmith/ring) library, and stored as `enc:v1:` and hex. A stored value that was changed doesn't open.

## 🌍 Outgoing connections and proxies

Where Rollcall has to be sure which address it connects to, it connects directly and ignores `HTTP_PROXY` and `HTTPS_PROXY`, because a proxy would look the name up itself. That is the link parser (unless `SCRAPER_ALLOW_PRIVATE_HOSTS=true`), and the notification channels and printer connections of accounts that aren't admins. Admins' notification channels, the filament catalog, the update check, the exchange rates and the AI step still use a proxy from the environment. On [a hosted Rollcall](#-a-hosted-rollcall) the link parser, admins' notification channels, the backup storage and a model server under **Settings › AI** connect directly too.

### Exchange rates

Once a day, starting a few minutes after it starts, Rollcall fetches the European Central Bank's exchange rates from Frankfurter, at `api.frankfurter.dev` (`EXCHANGE_RATES_URL`). It is a plain GET with no account and no key. It sends nothing about you, your install or your spools: the only thing it says is `Rollcall/<version>` as its user agent. If the fetch fails, the old rates stay, the log has a warning, and Rollcall tries again an hour later. An admin can also fetch at once with **Fetch now**. Turning the fetch on, or restoring a backup that leaves no bank rates, fetches within a minute or so.

To stop it, turn off **Fetch rates once a day** under [Settings › Exchange rates](settings.md#-exchange-rates). The bank rates fetched so far then stay in use, with their date, so you can see how old they are. A rate an admin types wins over them. An install that never had internet uses only typed rates.

## 🏢 A hosted Rollcall

`ROLLCALL_HOSTED=true` is for a Rollcall that a hosting service runs for other people. Its server sits on the hosting service's network, not on yours, so an address on the local network there is one of the hosting service's own machines. With the setting on, Rollcall connects only to internet addresses, for every account, admins included.

The hosting service sets it, in the environment. No page, API call or restored backup can change it, and no admin can. `true`, `1`, `yes` and `on` turn it on; `false`, `0`, `no`, `off` and an empty value leave it off. Any other value stops Rollcall at start-up. When it's on, the log says so at start-up.

What is off:

- **Local network addresses.** **Let everyone connect to addresses on the local network** isn't shown in **Settings › Accounts** and counts as off, also after a restore of a backup that had it on.
- **Printer connections.** Rollcall follows no printer itself. Printers connect through a [Rollcall Connector](prints.md#-printers-through-a-rollcall-connector) on your own network, for admins and members; Rollcall follows those, and tells you when one goes offline. A connection without a Rollcall Connector stays saved, with its slots and its certificate key, but isn't followed, and its card says "On a hosted Rollcall, printers connect through a Rollcall Connector on your own network. Choose it in the printer's connection." You can remove it, or choose a Rollcall Connector for it. Saving a connection without a Rollcall Connector, and trusting a new certificate for one, are refused. There is no **Directly** in the connection form.
- **Finding printers.** Rollcall listens for no printers, and **Scan an address range** isn't there. Once a Rollcall Connector is paired, **Find printers** shows the printers on the lists of the Rollcall Connectors that are connected.

What connects to internet addresses only:

- notification channels and the link parser, for every account. `SCRAPER_ALLOW_PRIVATE_HOSTS` is ignored
- the mail server under **Settings › Email**
- the MQTT broker under **Settings › Home Assistant**
- the storage backups are copied to
- the model server under **Settings › AI**

For each of these, Rollcall checks every address a name has as it connects, and connects to an address it checked. Local names (`localhost`, and names that end in `.local`, `.lan`, `.internal` or `.home.arpa`) are refused, and so is a name without a dot, such as `mosquitto` or `ollama`, since only a local network knows it. For a notification channel, the mail server, the MQTT broker, the backup storage and the model server, a local address, or a name that leads to one or doesn't resolve, is refused with only "This Rollcall is hosted, so it connects only to internet addresses, not to local network ones.", not with whether anything answered at the address or whether the name exists. The link parser refuses with its own message, as it does on any Rollcall, and it too answers the same for a name that doesn't resolve as for one that leads to a local address.

The setting is not a firewall: it goes by the kind of address, so it can't tell a service of the hosting that listens on an internet address from any other. The hosting service should also restrict the outbound traffic of the container Rollcall runs in.

What the setting leaves alone is what the hosting service sets itself or what is fixed: the database, Rollcall's own health check, the filament catalogs, the OCR models, the exchange rates, `ANTHROPIC_BASE_URL`, Etsy and the update check.

You can set it on a Rollcall you host yourself for the same protection, for example one that is open to people you don't know. It then can't reach anything on your network itself, your printers included; those connect through a Rollcall Connector.

## 💾 The database

Rollcall runs on PostgreSQL, SQLite, or MySQL/MariaDB. The start of `DATABASE_URL` picks which one:

| Database | `DATABASE_URL` | Notes |
| --- | --- | --- |
| PostgreSQL 18 | `postgres://user:password@host:5432/rollcall` | The default in the examples, and the version every change is tested on. An older server has no `uuidv7()` function, which Rollcall's tables name, so Rollcall adds one when it starts there. That has been tried on PostgreSQL 16 only. |
| SQLite | `sqlite:///app/data/rollcall.db` | One file, no database server. The file is created if it's missing. In the image, keep it in the `/app/data` volume. |
| MySQL 8.0+ or MariaDB 10.6+ | `mysql://user:password@host:3306/rollcall` | `mariadb://` works too. Create the database first, with `CHARACTER SET utf8mb4`. |

Special characters in a password, such as `@`, `:` or `/`, need percent-encoding in the URL: `p@ss` becomes `p%40ss`.

Rollcall creates and updates its tables when it starts, on any of them. Each database keeps its own data: switching `DATABASE_URL` to another one starts with an empty Rollcall. To bring your data along, restore a backup on the new one; see [moving to another database](docker.md#-moving-to-another-database).

Names are compared without regard to case on all three. On MySQL and MariaDB, the default collation also ignores accents, so two brands or locations whose names differ only by an accent count as the same name. Searches there ignore accents too, so "cafe" finds "Café"; on PostgreSQL and SQLite it doesn't. On PostgreSQL, upper and lower case of letters beyond A to Z, such as É and é, count as the same only when the database's locale knows them: a database created with the `C` locale tells them apart.

## 🧭 A sub-path

To serve Rollcall at `https://example.com/rollcall/` instead of its own host name, set `BASE_PATH=/rollcall` and have your reverse proxy pass the whole path through, without removing `/rollcall`. The web interface, the API (`/rollcall/api/...`), and photos all move under it, and `/` redirects to `/rollcall/`. [Reverse proxy](reverse-proxy.md#-a-sub-path) has the setup for each proxy. With nginx:

```nginx
location /rollcall/ {
    proxy_pass http://rollcall:8080;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
}
```

Set `TRUSTED_PROXIES` to the proxy's address as well, so Rollcall believes those headers (see [reverse proxy](reverse-proxy.md#-tell-rollcall-about-the-proxy)). The sign-in cookie is kept to the sub-path, so it isn't sent to whatever else `example.com` serves.

QR labels, API tokens and the slicer script use the full address, such as `https://example.com/rollcall` in the script's `rollcall-print.json`. The image works with any `BASE_PATH`. A frontend you build yourself needs `ROLLCALL_BUILD_BASE=/__rollcall_base__` set for `npm run build`, or its links point at `/`.

## 🔐 Docker secrets

With Compose, keep the database password out of `docker-compose.yml`:

```yaml
services:
  rollcall:
    environment:
      DATABASE_URL_FILE: /run/secrets/database_url
    secrets:
      - database_url

secrets:
  database_url:
    file: ./database_url.txt   # postgres://rollcall:the-password@db:5432/rollcall
```

A newline at the end of the file is ignored.

A secret's file holds a password or a key in plain text, so let only the accounts that need it read it. A Compose secret that comes from a file keeps that file's owner and permissions inside the container, and Rollcall reads it as the user it runs as: UID and GID 10001 in the image, or your [`PUID` and `PGID`](docker.md#-the-container). Give the file to that group and close it to everyone else:

```bash
sudo chgrp 10001 database_url.txt
chmod 640 database_url.txt
```

The same goes for any other `NAME_FILE` setting, such as `SECRET_KEY_FILE`. A file that is `644` works too, but then every account on the host can read the password. One that Rollcall can't read stops it as it starts, with `reading DATABASE_URL_FILE` and `Permission denied` in the log; see [Troubleshooting](troubleshooting.md#-reading-database_url_file-and-permission-denied). Keep these files out of Git and out of backups that leave the machine unencrypted.

## 📚 The filament catalog

**Search the community catalog** in **+ Add spool** searches three community databases, all under the MIT license:

- the [Open Filament Database](https://openfilamentdatabase.org/),
- [SpoolmanDB](https://github.com/Donkie/SpoolmanDB). Rollcall reads only its data file; it doesn't use Spoolman or its API, and
- the [Rollcall Filament Database](https://github.com/tronyx/rollcalldb), Rollcall's own. It holds filaments the other two don't have, and fixes to their records where they're wrong.

Rollcall loads each one when it starts, in the background, so a scanned box can be found in it right away. It downloads it the first time, keeps a copy (`CATALOG_CACHE`, `SPOOLMANDB_CACHE`, `ROLLCALLDB_CACHE`), and downloads it again when the copy is a day old, in the background. A color that's in more than one shows once: the Open Filament Database's entry, else SpoolmanDB's, with anything it lacks (such as a spool size, the empty spool's weight, or the HueForge TD) filled in from the others. Searching happens on your server; nothing about your spools is sent anywhere.

### The Open Filament Database

`CATALOG_URLS` lists where to get the file, separated by commas, tried in order until one answers:

1. `https://api.openfilamentdatabase.org/json/all.json.gz`, the database's own site.
2. `https://github.com/OpenFilamentCollective/open-filament-database/releases/latest/download/all.json.gz`, the same file attached to its GitHub releases.

If none answers, Rollcall keeps using the copy it has. An entry can also be a file on the server, such as `/app/data/all.json.gz`, for an install with no internet access. Set `CATALOG_URLS=off` to leave the Open Filament Database out.

### SpoolmanDB

`SPOOLMANDB_URLS` works the same way. The default is `https://donkie.github.io/SpoolmanDB/filaments.json`, the database's compiled file (about 6 MB). Set `SPOOLMANDB_URLS=off` to leave SpoolmanDB out.

### The Rollcall Filament Database

`ROLLCALLDB_URLS` works the same way. The default is `https://tronyx.github.io/rollcalldb/filaments.json`. Set `ROLLCALLDB_URLS=off` to leave it out; the other two sources then show exactly what they have.

It holds two kinds of entry:

- **Additions**: filaments the other two sources don't have, including another product line in a color they have, such as a matte black next to their silk one. They show in the search marked **Rollcall**. When one of the other sources adds the same color in the same product line later, the search shows that source's entry, with anything it lacks filled in from the addition.
- **Corrections**: fixes to an Open Filament Database or SpoolmanDB record, such as its temperatures or an empty spool's weight. They win over both sources. A correction to a brand, material, product line or color name applies before the sources are matched, so the renamed color lines up with the same color elsewhere.

Fields Rollcall's catalog doesn't use yet, such as spool dimensions, are left out. A size's box barcodes are kept, for [barcode scanning](labels-and-tags.md#-barcode-scanning).

A filament's page can send a new filament, or a fix to one, to the database through its GitHub forms (see [Sharing a filament](spools.md#-sharing-a-filament)). `ROLLCALLDB_SHARE_REPO` names the repository those forms are in, such as a fork; `off` hides the links for everyone.

It also has a second file, `https://tronyx.github.io/rollcalldb/links.json`, with each filament's page on its maker's own site. [Find it](spools.md#-find-it) uses it for **Maker's page**. Rollcall loads and refreshes it like the others. `ROLLCALLDB_LINKS_URLS` says where it comes from, in the same way; `off` leaves it out, and so does `ROLLCALLDB_URLS=off` unless you set this too.

The search works as long as one source loads. With all three set to `off`, the search box doesn't appear.

## 🤖 The AI step

An optional AI model helps in two places, and you check the form before saving either way:

- **Links**: when a product page still leaves important fields empty, it reads the page text and fills only those gaps (it never overwrites a value the parser found; see [Link parser](link-parser.md)).
- **Labels**: **Read a label** in **Add spool** reads the text on the photos without AI. The model fills in the brand, material, color or temperatures the text leaves out, from that text, and reads the photos itself when the text gives none of the brand, material and color (see [reading a label](spools.md#-reading-a-label)).

An admin picks the model in **Settings › AI**:

| Choice | What it is |
| --- | --- |
| **None** | No AI. Links are read by Rollcall's own parser only. Free, and nothing leaves your server. |
| **OpenAI-compatible (local or hosted)** | Any server with an OpenAI-compatible chat API: [Ollama](https://ollama.com/), llama.cpp, LM Studio, vLLM and others on your own server, or a hosted GPU such as [RunPod](local-ai.md#-a-hosted-gpu-runpod). Give its address as Rollcall's server sees it (such as `http://ollama:11434`; an internet address on [a hosted Rollcall](#-a-hosted-rollcall)), the model's name, and a key only if the server wants one. Any chat model reads links, such as `qwen2.5` or `llama3.2`; reading labels needs one that takes pictures, such as `qwen2.5vl`, `llama3.2-vision` or `gemma3`. On your own server it's free, and pages and photos stay on your network. |
| **Claude** | Anthropic's model, with an API key from [the Anthropic Console](https://console.anthropic.com/). Usually the most accurate, and billed by Anthropic. |

**Test** asks the model to read a short sample, so a wrong address, model name or key shows up right away. The key is kept in the database, encrypted like the other [saved passwords and tokens](#-saved-passwords-and-tokens), and never shown again; backups carry it encrypted, so a restore with the same key brings it back.

Until an admin picks something, `ANTHROPIC_API_KEY` decides, as before: Claude when it's set, none when it isn't. With it set, **Claude** works without a key in Settings.

To run Ollama next to Rollcall with Docker Compose, add it as a service and pull a model once:

```yaml
  ollama:
    image: ollama/ollama
    restart: unless-stopped
    volumes:
      - ollama:/root/.ollama
```

```bash
docker compose exec ollama ollama pull qwen2.5:7b
```

Then pick **OpenAI-compatible (local or hosted)** with the address `http://ollama:11434` and the model `qwen2.5:7b`, and add `ollama:` under `volumes:` at the bottom of the file. A 7B model wants roughly 6 GB of memory, and is much faster on a GPU than on a CPU. To read labels too, pull a vision model such as `qwen2.5vl:7b` instead and use it for both; it reads pages as well as photos. For Ollama on another computer (Windows or Linux), the model to pick and the context length labels need, see [Running your own AI model](local-ai.md).

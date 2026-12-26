# 🩺 Troubleshooting

[← All documentation](README.md)

## 🐘 The server can't connect to the database

Check `DATABASE_URL`, including its start (`postgres://`, `mysql://`, `mariadb://` or `sqlite://`). In Docker Compose the host is the service name (`db`), not `localhost`. The server tries to connect once when it starts and exits if the database isn't ready, so start the database first, or use `restart: unless-stopped` and the `depends_on` health check from [Installation](installation.md#-with-docker-compose).

## 🔑 "reading DATABASE_URL_FILE" and "Permission denied"

Rollcall reads the file as the user it runs as: UID and GID 10001 in the image, or your `PUID` and `PGID`. A Compose secret that comes from a file keeps that file's owner and permissions, so the file itself has to let that user read it. Give it to Rollcall's group, then restart:

```bash
sudo chgrp 10001 database_url.txt
chmod 640 database_url.txt
docker compose restart rollcall
```

## 📂 PostgreSQL 18 won't start with an old volume

A volume made by PostgreSQL 17 or older, mounted at `/var/lib/postgresql/data`, does not work with PostgreSQL 18. Mount the volume at `/var/lib/postgresql`. To keep old data, dump it with the old version (`pg_dump`) and restore it into the new one.

## 🔗 The link parser fills in almost nothing

- The store probably blocked the request. The form shows a warning when it did. Try the manufacturer's own product page, or fill in the form by hand.
- A link to a server on your own network is refused unless you set `SCRAPER_ALLOW_PRIVATE_HOSTS=true`. On [a hosted Rollcall](configuration.md#-a-hosted-rollcall) it is always refused.
- Pick an AI model in **Settings › AI** (an OpenAI-compatible one, on your own server or hosted, or Claude) to fill the gaps on pages that the parser can reach but can't fully read.

## 🧱 Rollcall started with an empty inventory after changing `DATABASE_URL`

Each database keeps its own data. Pointing `DATABASE_URL` at another database, or at another kind (say from PostgreSQL to SQLite), starts with empty tables; nothing is copied over. Point it back to see your data again.

## 💾 MySQL or MariaDB: "Incorrect string value" or garbled names

The database was created with a character set other than `utf8mb4`. Create it again with `CREATE DATABASE rollcall CHARACTER SET utf8mb4`, or change it with `ALTER DATABASE rollcall CHARACTER SET utf8mb4` before Rollcall first starts.

## 🔒 SQLite: "unable to open database file"

The folder for the file must exist and be writable by the server. In Docker, put the file in `/app/data`, which the image hands to its user (UID 10001, or `PUID`) when it starts: `DATABASE_URL=sqlite:///app/data/rollcall.db`.

## 🔐 Locked out

Another admin can reset your password in **Settings › Accounts**. If there's no one else, run `docker compose exec rollcall rollcall reset-password USERNAME`. It prints a new random password, signs the account out everywhere, and revokes its API tokens.

## 🔢 The first account asks for a setup code

While a new install has no account, Rollcall writes a one-time setup code to its log each time it starts, and creating the first account asks for it, so only someone who can read the log can become the admin. Find the line with "No account yet":

- Docker: `docker compose logs rollcall`
- Linux without Docker: `journalctl -u rollcall`
- FreeBSD: `/var/log/rollcall.log`

The code goes to the console even when `RUST_LOG` is set to hide warnings. A restart writes a new one, and the old one stops working. "That setup code isn't right" means the code doesn't match the one from the server's latest start. One address gets 10 tries an hour, wrong codes included; after that, wait, or restart Rollcall to clear the count (and read the new code). Once the first account exists, there is no code.

## 🚦 "Too many failed sign-ins"

After 10 failed sign-ins from one address in 15 minutes, Rollcall stops checking passwords from that address until the 15 minutes are up. Wait, or restart Rollcall to clear the count.

Behind a reverse proxy, set `TRUSTED_PROXIES` to the proxy's address and make sure the proxy sets `X-Forwarded-For`; otherwise everyone shares the proxy's address, and ten wrong passwords by anyone make everyone wait (see [reverse proxy](reverse-proxy.md#-tell-rollcall-about-the-proxy)). When Rollcall gets an `X-Forwarded-For` header from an address that isn't in `TRUSTED_PROXIES`, its log says so once, with that address.

"Too many failed sign-ins for this account" means 30 wrong passwords for that one username in 15 minutes, from any number of addresses. That stops someone guessing one account's password from many addresses. It doesn't apply in a browser the account has signed in on or opened Rollcall in within the last 400 days, which Rollcall marks with a `rollcall_device_…` cookie for each account and remembers across restarts until the account's password changes, or from an address the account has signed in from since Rollcall last started. So the account's owner can still sign in from their own browser. Signed-in browsers and API tokens aren't affected either way.

Rollcall keeps these counts, and the addresses, in memory. A restart clears them, and if you run several copies of Rollcall behind one load balancer, each copy counts on its own.

"Too many wrong passwords" on **Change password** means 10 wrong current passwords for your account in 15 minutes. Wait for the 15 minutes, or restart Rollcall.

## 🚧 "This request came from another site's page"

Rollcall refuses a change that a browser says another site's page sent. If you see it on Rollcall's own pages, your reverse proxy changes the `Host` header. Pass `Host` through, or set `PUBLIC_URL` to the address you open Rollcall at. See [requests from other sites](configuration.md#-requests-from-other-sites).

## 🌐 "Local network addresses are off for non-admins"

**Let everyone connect to addresses on the local network** in **Settings › Accounts** is off: it starts off on a new install, and an admin can turn it off later. Ask an admin to turn it on, to set up the printer or channel for you, or use a public address.

## 💻 "Only an admin can use an address on the machine Rollcall runs on"

A printer connection or notification channel of an account that isn't an admin can't point at Rollcall's own machine (`localhost`, `127.0.0.1`, `::1`) or at a link-local address (`169.254.x.x`, `fe80::...`), whatever the local network setting says. Use the device's address on your network, such as `192.168.1.50`, or ask an admin to set it up. A connection saved before this rule stays offline with the same message.

## 🏢 "This Rollcall is hosted" and "On a hosted Rollcall"

A hosting service runs this Rollcall with `ROLLCALL_HOSTED=true`, so its server isn't on your network. See [a hosted Rollcall](configuration.md#-a-hosted-rollcall).

- **"This Rollcall is hosted, so it connects only to internet addresses, not to local network ones."**: a notification channel, the mail server, the MQTT broker, the backup storage or the model server has a local address, or a name that leads to one. Use an address that is reachable from the internet.
- **"This Rollcall is hosted, so local network addresses are always off."**: this is in **Settings › Accounts** in place of the switch. Nobody can turn it on, admins included.
- **"On a hosted Rollcall, printers connect through a Rollcall helper on your own network."**: a hosted Rollcall doesn't connect to printers itself, and can't follow them yet. A connection saved before stays, and you can remove it. Log prints with the [slicer script](prints.md#set-up-the-slicer-script-once) instead, and mark each one **Printed it**, or add `--printed` to the script's line.

## 🧾 The slicer script doesn't run

When the slicer runs post-processing scripts depends on the slicer and the printer. Bambu Studio runs them each time it slices a plate. OrcaSlicer does too for a Bambu Lab printer; for other printers it runs them when you export the G-code or send it to the printer, not when you only slice. Snapmaker Orca skips them when you press **Print**. If yours doesn't run it, export the file instead, or [connect the printer to Rollcall](prints.md#-straight-from-a-klipper-printer), which logs a print however it was sent.

To see what the script says, export a G-code file and run the script's line on it yourself. In PowerShell, put `&` in front of the line, since it starts with a quoted path:

```powershell
& "C:\Path\To\python.exe" "C:\Path\To\rollcall-print.py" --url http://rollcall.local:8080 --token rc_... "C:\Path\To\print.gcode"
```

## 🧾 The slicer script says HTTP 401

The script needs an API token. Create one under **Settings › Your account** and add `--token` with it to the script's line in the slicer, or set `ROLLCALL_TOKEN`.

## 🔌 A Bambu Lab printer won't connect

The printer card on **Printers and equipment** says why:

- **Refused the access code**: the code changes when you turn LAN mode off and on. Copy it again from the printer's network settings.
- **Can't reach the printer** or **refused the connection**: check the IP address, that Rollcall's server is on the same network, and that nothing blocks ports 8883 and 990. On newer firmware, turn on **LAN Only** mode and **Developer Mode** on the printer.
- **Couldn't download the print**: Rollcall reads each print's file from the printer's storage. Check that the printer has its SD card (or internal storage) in, and that Developer Mode is on. Rollcall tries a print that ended three times, a few seconds apart, before it gives up on it and the printer's card says why; a print given up on isn't logged later, so add it on the Prints page.
- **Couldn't find the filament used by "…" in the printer's copy of it**: Rollcall couldn't find or read the print's file on the printer. It looks for the path the printer reports, then a file named like the print in `cache/`, the root and the folders in the root, then the newest print file. The log line before it, `no print file for …`, lists what each folder holds; include it if you [open an issue](https://github.com/tronyx/rollcall/issues/new/choose).
- **A print from the printer has a needs grams tag on the Prints page**: the printer has no copy of the print's file Rollcall can read (common on printers without an SD card, and for prints started on the screen or from MakerWorld). The print is logged with the slots and spools it used; enter its grams on the Prints page to take them off the spool. The printer's card doesn't show a message for this.
- **A print isn't on the Prints page**: look in the log for lines about that printer, such as `grep printer data/logs/rollcall.*.log`. Rollcall logs a print it saw start; one that started while Rollcall was stopped is left out.
- **A needs grams print has no estimate**: the estimate comes from the percent the AMS counts for a spool with a Bambu Lab RFID tag. There is none for a spool without a tag, for the external spool holder, when the spool was swapped during the print, or when the print used less than one percent of the spool (10 g of a 1 kg spool). Enter the grams from the slicer instead.
- **The estimate looks wrong**: the AMS counts in whole percent and can be off by a few, more so on a spool it has only just read. Correct the number before you choose **Take**; Rollcall never takes an estimate by itself.
- **No humidity readings from the AMS**: Rollcall adds them only when the AMS reports its humidity in percent, and only to spools picked for that unit's slots under **Spools in the printer**. Older AMS firmware reports a level from 1 to 5 alone, which shows on the printer's card but isn't recorded.
- **A problem shows on the card that the printer no longer shows**: Rollcall shows what the printer last reported. Clear the message on the printer's screen; the card follows with the printer's next report.

## 🔌 A Klipper printer won't connect

The printer card on **Printers and equipment** says why:

- **Turned Rollcall away**: Moonraker wants an API key, or the one saved is wrong. Copy it again from the Mainsail or Fluidd settings, or add Rollcall's address (or its Docker network) to `trusted_clients` under `[authorization]` in `moonraker.conf`.
- **Can't reach Moonraker**: check the address and port. Moonraker listens on 7125; if only port 80 is open, add `:80` to the address. Rollcall's server must reach the printer on your network.
- **Print history is off**: add a `[history]` section to `moonraker.conf` and restart Moonraker.
- **Couldn't find the filament used**: the slicer didn't write the grams into the G-code. OrcaSlicer, PrusaSlicer and SuperSlicer write them by default; other slicers may not.
- **Prints show up late, or the card lags a few seconds behind**: Rollcall couldn't open Moonraker's WebSocket and is asking every few seconds instead. Prints are still logged. If Rollcall reaches Moonraker through a reverse proxy, let it pass WebSocket upgrades on `/websocket`, or use Moonraker's own port, 7125.
- **The `rollcall_set_spool` macro does nothing**: it needs the WebSocket (see above), and Klipper must be running when Rollcall connects. Klipper's log says `Remote method 'rollcall_set_spool' not registered` when Rollcall isn't connected as an agent, for example because another program already holds that place. When the macro names a label code no spool of yours has, the printer's card says so.

## 🔌 A Prusa printer won't connect

The printer card on **Printers and equipment** says why:

- **Refused the password**: check the user name (usually `maker`) and password under **Settings › Network › PrusaLink** on the printer. For an older PrusaLink with an API key, leave the user name empty and enter the key as the password.
- **Can't reach the printer**: check that PrusaLink is turned on, that the IP address is right, and that Rollcall's server is on the same network.
- **PrusaLink is too old**: Rollcall uses PrusaLink's `/api/v1` API. Update the printer's firmware, or PrusaLink on a Raspberry Pi.
- **Couldn't find the filament used**: the print file doesn't say how much filament it needs. Slice it with PrusaSlicer.

## 🔌 OctoPrint won't connect

The printer card on **Printers and equipment** says why:

- **Refused the API key**: make a new key under **Settings › Application Keys** in OctoPrint and save it on the card. A key from a user who can't see the printer's state doesn't work.
- **Can't reach OctoPrint** or **answers, but not like OctoPrint**: check the address and the port. OctoPi answers on port 80; OctoPrint started by itself listens on 5000, so use an address like `192.168.1.80:5000`.
- **Every print waits with a needs grams tag**: Rollcall turns OctoPrint's filament length into grams with the spool picked for each tool. Pick a spool for every tool the print uses under **Spools in the printer**, and check that its filament has a density. Prints from the printer's SD card, and files OctoPrint hasn't finished analysing, have no length at all.
- **The card says OctoPrint has no printer**: OctoPrint runs but has no serial connection to the printer. Choose **Connect** in OctoPrint.

## 📦 "That doesn't fit in the storage this server gives each account"

An admin set **Storage for each account (MB)** in **Settings › Accounts**, and your photos and uploaded model files have reached it. **Settings › Your account** shows how much you use. Delete photos or model files you no longer need, or ask an admin for more room. When the message names the owner instead, the photo is for a spool someone shared with you, and it is their storage that is full.

## 📏 "G-code can be up to 256 MB" and other size limits

Rollcall caps what it reads so that one large or broken file can't use up the server's memory. An upload over a limit is refused with a `413` and a message, and a file on a printer over its limit is skipped, with a warning in the log:

| What | Limit |
| --- | --- |
| A G-code upload (**+ Add from G-code**, or the API) | 256 MB. The slicer script sends only a few kilobytes |
| A photo | 20 MB |
| A model upload, all its files together | 4 GB |
| A backup file restored from your computer | 4 GB. Put a larger one in `BACKUP_DIR` and restore it from the list or with `rollcall restore` |
| One row of a backup's data, when it's restored | 64 MB. A backup's data has no total limit, since it's restored a row at a time. A backup made before 0.8.0 is read whole, up to 512 MB of data |
| A print file Rollcall reads from a Klipper or Prusa printer | 4 GB, read in passing without keeping it |
| A sliced 3MF Rollcall fetches from a Bambu Lab printer | 256 MB |
| What a 3MF or ZIP may unpack to | 4 GB for a 3MF. 8 GB and 2,000 model files for a ZIP of models, and a ZIP of more than 100,000 entries isn't opened |

## 🔑 "Saved passwords and tokens can't be read"

Rollcall encrypts the passwords and tokens it saves for printers, notifications, AI, mail and MQTT, with [`SECRET_KEY`](configuration.md#-saved-passwords-and-tokens) or with the key it made in `/app/data/secret.key`. If the key is missing or was changed, they can't be read: printers stop connecting and notifications fail, and **Settings › Email** says how many are affected. Start Rollcall with the key they were saved with again (check that `SECRET_KEY` or `SECRET_KEY_FILE` still reaches the container, or that `secret.key` is still in the data folder after a new volume or a restore), or enter each one again.

To change the key on purpose, set the new one as `SECRET_KEY` and the old one as `SECRET_KEY_OLD` for one start.

## 💾 "This backup holds saved secrets encrypted with a SECRET_KEY that isn't the one this server has"

The backup was made with another key: another `SECRET_KEY`, or another server's `secret.key`. Set that key (as `SECRET_KEY`, or as `SECRET_KEY_OLD` next to a new one; for a key Rollcall made, the contents of its `secret.key`) and restore again, or restore without the secrets and enter them again afterwards: **Restore without the saved secrets** under **Settings › Backups**, or `rollcall restore FILE --without-secrets`.

## 🔒 "This backup is protected with a password"

The backup was made while a backup password was set, and the password this server has saved isn't that one (or it has none: a new server, or the password was changed or removed since). Type the password the backup was made with when the page asks, or give it to `rollcall restore FILE --password-file FILE`. "That isn't this backup's password" means the one you gave doesn't open it; nothing was changed. There is no way around a lost password: see [password-protected backups](docker.md#-password-protected-backups).

## ⛅ Backups aren't copied to the remote storage

**Settings › Backups** shows what the storage answered, and **Save and try it** asks it again:

- `SignatureDoesNotMatch` or `InvalidAccessKeyId` (403): the access key or secret key is wrong, or the server's clock is off by more than a few minutes. Signed requests carry the time.
- `NoSuchBucket` (404), or a redirect: the bucket's name or region is wrong, or **Put the bucket in the path** is set the wrong way for this storage. MinIO and most self-hosted storage want it on; Amazon S3 wants it off.
- `AccessDenied` (403) when everything else is right: the key may write but not list or delete. It needs all three on that bucket.
- A certificate error: the storage's certificate isn't one the server trusts. Use an address whose certificate is, or plain `http://` on your own network.
- "didn't pass its check": a backup that fails its [check](docker.md#-checking-that-a-backup-restores) is never copied. The message says what the check found.

## 📧 Emails don't send

**Send a test email** under **Settings › Email** says what went wrong:

- **Turned down the username or password**: Fastmail, Gmail, iCloud and most big providers need an *app password* made in their security settings, not the password you sign in with.
- **Won't send from** the address: the mail server only sends from addresses of the account it signs in with. Add the address as an alias or sending identity there, or send from the account's own address.
- **Refused the connection**, **didn't answer** or **no mail server called**: check the host and port. Most providers take port 587 with **STARTTLS** or 465 with **TLS**.
- **The secure connection failed** or **doesn't offer STARTTLS**: the security doesn't match the port; try the other one.

**Send from** can carry a name, such as `Your Shop, LLC <orders@example.com>`. Invoices show your business name instead.

## 📨 The MQTT broker won't connect with encryption on

The status next to the switch under **Settings › Home Assistant** gives the reason. A certificate error means the broker's certificate isn't from a public authority: paste the authority that signed it under **Certificate authority**, and use the host name the certificate was made for. Check the port too: brokers usually listen for TLS on 8883 and without it on 1883.

## 📱 Rollcall can't be installed as an app

**Settings › Appearance** says why under **Install as an app**. The usual reason is plain HTTP: browsers install apps, and run the part that keeps the app's files, only on HTTPS pages (and `localhost`). Put Rollcall behind a [reverse proxy](reverse-proxy.md) with HTTPS and open it at that address. A certificate the browser doesn't trust, such as a self-signed one you clicked through, counts as not secure for this.

If the browser has no install button, look in its menu for **Install app** or **Add to Home screen**; on an iPhone or iPad it's under **Share**. If a sign-in page of your proxy sits in front of Rollcall, sign in there first: the browser fetches `manifest.webmanifest` and `service-worker.js` from Rollcall's address, and both must come back from Rollcall and not as the proxy's sign-in page.

The installed app keeps only Rollcall's own files, never your data. To clear them, remove the app, or clear the site's data in the browser; Rollcall fetches them again the next time it's opened.

## 🔄 Pages don't update by themselves

Live updates come over one long-lived request to `/api/events`. A reverse proxy that buffers responses or closes idle requests stops them. Rollcall sends `X-Accel-Buffering: no`, which nginx honors, and a keep-alive every 15 seconds. For other proxies, turn off response buffering for `/api/events` and allow requests to stay open for at least a minute. [Reverse proxy](reverse-proxy.md) has working setups for the common ones. Pages still show changes when you reload them.

## 🆕 "A newer Rollcall is out" after updating

The notice and **Settings › About Rollcall** describe the server that is running, not the image you pulled. `docker compose pull` only downloads the new image: the container keeps running the old one until it is made again. Run `docker compose up -d` (add `--force-recreate` if it says the container is up to date), then reload the page. `docker compose exec rollcall rollcall --version` shows the version and build the container runs. On `develop`, the build is newer once its tests on GitHub finish and publish it, which takes about 15 minutes after a change is merged.

## 🪲 Still stuck?

[Open an issue](https://github.com/tronyx/rollcall/issues/new/choose) with the server log: **Download logs** under **Settings › Logging** (pick **Debug** there first and try again for more detail), the files in `logs/` in the data volume, or `docker compose logs rollcall`. Every response has an `X-Request-Id` header (the browser's developer tools show it under **Network**), and the log lines of that request carry the same id, which helps find the ones for a request that failed.

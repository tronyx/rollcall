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

Another admin can reset your password in **Settings › Accounts**. If there's no one else, run `docker compose exec rollcall rollcall reset-password USERNAME`. It prints a new random password, signs the account out everywhere, and revokes its API tokens. On Windows, see [a forgotten password](windows.md#-a-forgotten-password).

## 🔢 The first account asks for a setup code

While a new install has no account, Rollcall writes a one-time setup code to its log each time it starts, and creating the first account asks for it, so only someone who can read the log can become the admin. Find the line with "No account yet":

- Docker: `docker compose logs rollcall`
- Linux without Docker: `journalctl -u rollcall`
- FreeBSD: `/var/log/rollcall.log`
- Windows: right-click the Rollcall icon near the clock and choose **Show the setup code**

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
- **"On a hosted Rollcall, printers connect through a Rollcall Connector on your own network. Choose it in the printer's connection."**: a hosted Rollcall doesn't connect to printers itself. A connection without a Rollcall Connector stays saved and waits with this on its card, and saving one is refused with it. Edit the connection and choose a Rollcall Connector under **Connect through**, or remove it; see [printers through a Rollcall Connector](prints.md#-printers-through-a-rollcall-connector). While there is no Rollcall Connector, an admin adds one under **Settings › Apps and printers**, and runs [it](connector.md) on a computer on your network.

## 🧾 The slicer script doesn't run

When the slicer runs post-processing scripts depends on the slicer and the printer. Bambu Studio runs them each time it slices a plate. OrcaSlicer does too for a Bambu Lab printer; for other printers it runs them when you export the G-code or send it to the printer, not when you only slice. Snapmaker Orca skips them when you press **Print**. If yours doesn't run it, export the file instead, or [connect the printer to Rollcall](prints.md#-straight-from-a-klipper-printer), which logs a print however it was sent.

To see what the script says, export a G-code file and run the script's line on it yourself. In PowerShell, put `&` in front of the line, since it starts with a quoted path:

```powershell
& "C:\Path\To\python.exe" "C:\Path\To\rollcall-print.py" "C:\Path\To\print.gcode"
```

## 🧾 The slicer script says HTTP 401

The script needs an API token. Create one under **Settings › Your account** and put it in `rollcall-print.json`, next to the script.

## 🧾 The slicer script can't hand a slice to the Rollcall Connector

What the script says, and what to do:

- **"the Rollcall Connector isn't running on this PC"**: start **Rollcall Connector** from the Start menu, and slice again.
- **"couldn't reach the Rollcall Connector at …"**: the computer it runs on is off, has a new address, or a firewall blocks its port, 8443. If its address changed, remove this computer under **Slices** on its page, opened at the new address, and add it again.
- **"the certificate at … isn't the one in rollcall-print.json"**: the Rollcall Connector made a new certificate, or something else answers at that address. Nothing was sent. If you deleted its `tls` folder or its volume, add this computer again under **Slices**.
- **"the Rollcall Connector refused it (401)"**: this computer was removed from its page. Add it again.
- **"the Rollcall Connector refused it (409)"**: [pair the Rollcall Connector with Rollcall](connector.md#-pairing-it-with-rollcall).
- **"this Python is too old for the Rollcall Connector (no TLS 1.3)"**: install Python from [python.org](https://www.python.org/downloads/), and use its path in the slicer's line. The Python that comes with macOS can say this.

When the script has handed a slice over but it isn't on the Prints page, the Rollcall Connector's page says why under **Slices**. **"Choose an account for this Rollcall Connector's slices in Rollcall"** means an admin hasn't chosen one yet under **Log its slices under**, in **Settings › Apps and printers**.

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
- **Lost the connection, with "the printer answered with a redirect that Rollcall doesn't follow"**: the printer's saved address sends Rollcall on to another host. Rollcall follows a redirect only on the same host, such as from `http` to `https` or to another port, so the printer's API key isn't sent anywhere else. Save the address the printer really is at.
- **The `rollcall_set_spool` macro does nothing**: it needs the WebSocket (see above), and Klipper must be running when Rollcall connects. Klipper's log says `Remote method 'rollcall_set_spool' not registered` when Rollcall isn't connected as an agent, for example because another program already holds that place. When the macro names a label code no spool of yours has, the printer's card says so.

## 🔌 A Prusa printer won't connect

The printer card on **Printers and equipment** says why:

- **Refused the password**: check the user name (usually `maker`) and password under **Settings › Network › PrusaLink** on the printer. For an older PrusaLink with an API key, leave the user name empty and enter the key as the password.
- **Can't reach the printer**: check that PrusaLink is turned on, that the IP address is right, and that Rollcall's server is on the same network.
- **PrusaLink is too old**: Rollcall uses PrusaLink's `/api/v1` API. Update the printer's firmware, or PrusaLink on a Raspberry Pi.
- **Couldn't find the filament used**: the print file doesn't say how much filament it needs. Slice it with PrusaSlicer.
- **Lost the connection, with "the printer answered with a redirect that Rollcall doesn't follow"**: the printer's saved address sends Rollcall on to another host. Rollcall follows a redirect only on the same host, such as from `http` to `https` or to another port, so the printer's password or API key isn't sent anywhere else. Save the address the printer really is at.
- **Refused the password, though it is right**: a known limit. When the printer signs in with a user name and password and its saved address redirects to another port or to `https`, the sign-in doesn't go along with the redirect, so the printer refuses it. Save the address and port the printer answers at without a redirect.
- **Couldn't download "…", with "the printer gave an address that isn't its own, which isn't asked"**: the printer's link to the print's file leads somewhere other than its saved address. Rollcall asks only the saved address, so a printer can't send its password or API key to another one. If you see this with a real printer, please [open an issue](https://github.com/tronyx/rollcall/issues/new/choose) with what the card says.

## 🔌 OctoPrint won't connect

The printer card on **Printers and equipment** says why:

- **Refused the API key**: make a new key under **Settings › Application Keys** in OctoPrint and save it on the card. A key from a user who can't see the printer's state doesn't work.
- **Can't reach OctoPrint** or **answers, but not like OctoPrint**: check the address and the port. OctoPi answers on port 80; OctoPrint started by itself listens on 5000, so use an address like `192.168.1.80:5000`.
- **Every print waits with a needs grams tag**: Rollcall turns OctoPrint's filament length into grams with the spool picked for each tool. Pick a spool for every tool the print uses under **Spools in the printer**, and check that its filament has a density. Prints from the printer's SD card, and files OctoPrint hasn't finished analysing, have no length at all.
- **The card says OctoPrint has no printer**: OctoPrint runs but has no serial connection to the printer. Choose **Connect** in OctoPrint.
- **Lost the connection, with "the printer answered with a redirect that Rollcall doesn't follow"**: the printer's saved address sends Rollcall on to another host. Rollcall follows a redirect only on the same host, such as from `http` to `https` or to another port, so the printer's API key isn't sent anywhere else. Save the address the printer really is at.

## 🏠 A printer that connects through a Rollcall Connector won't connect

The printer card on **Printers and equipment** says why. See [printers through a Rollcall Connector](prints.md#-printers-through-a-rollcall-connector) for how Rollcall Connectors work.

- **"The Rollcall Connector this printer connects through isn't connected. Check that it's running on your network."**: the Rollcall Connector program isn't running, or can't get to Rollcall. **Settings › Apps and printers** shows each Rollcall Connector as **Connected** or **Not connected**, with when it was last seen. The printer waits, and is followed again as soon as the Rollcall Connector is back. If Rollcall is behind a reverse proxy, the proxy has to pass WebSocket upgrades on for `/api/connector/tunnel`: see [reverse proxy](reverse-proxy.md#-what-rollcall-needs-from-the-proxy). A Rollcall Connector that has only just connected says this for a moment too, until it has sent its list.
- **"The Rollcall Connector refused to connect to this printer. Add the printer to its list, on the Rollcall Connector's page."**: the printer's address, or its port, isn't on the Rollcall Connector's list. Rollcall can't put it there. Add it on the Rollcall Connector, with the address and port the connection has.
- **"The Rollcall Connector couldn't reach this printer. Check that the printer is on and that its address on the Rollcall Connector's list is right."**: the Rollcall Connector tried, and the printer didn't answer. For a Bambu Lab printer the card says "The Rollcall Connector couldn't reach this printer. Check that the printer is on, that LAN mode (or Developer Mode) is on, and that its address on the Rollcall Connector's list is right."
- **"The Rollcall Connector has too many printer connections open. Connect some of its printers through another Rollcall Connector."**: one Rollcall Connector carries at most 32 connections at a time, for all its printers together. Rollcall tries again by itself, so this can pass when another printer's file has been read.
- **"The Rollcall Connector couldn't open a connection to this printer. Rollcall keeps trying."**: the Rollcall Connector didn't open the connection for a reason of its own, which Rollcall isn't told.
- **"An admin has turned off local network addresses for non-admins."** on the card, or **"Only an admin can connect printers through a Rollcall Connector while local network addresses are off for everyone else."** when you save: on your own server, a Member uses a Rollcall Connector only while **Let everyone connect to addresses on the local network** is on in **Settings › Accounts**. Ask an admin to turn it on, or to set up the printer. You can still turn the connection off. A hosted Rollcall doesn't have this rule.
- **"A view-only account can't connect printers through a Rollcall Connector."**: the account that owns the printer is view only now. Its printers that connect through a Rollcall Connector aren't followed until an admin changes its role.
- **"The Rollcall Connector this printer connected through was removed. Edit the connection to choose how Rollcall reaches the printer."**: an admin removed the Rollcall Connector, which turned this connection off. Edit the connection, choose another Rollcall Connector or **Directly** under **Connect through**, and save. Turning it on without choosing is refused with "This printer's Rollcall Connector was removed. Choose how Rollcall reaches it before you turn it on: through a Rollcall Connector, or directly."
- **"That Rollcall Connector isn't in Rollcall. Choose another one for this printer."** when you save: the Rollcall Connector was removed while the form was open, or isn't paired yet.
- **Lost the connection, with "the printer answered with a redirect, and through a Rollcall Connector Rollcall follows none"**: put the address and port the printer really answers at on the Rollcall Connector's list, and choose it again with **Find printers**.
- **The Rollcall Connector's page says "That pairing code isn't right, or it has run out. Make a new one in Rollcall."**: the code was mistyped, used before, or is older than 10 minutes. Add the Rollcall Connector again under **Settings › Apps and printers** for a new code. After 5 wrong codes from one address in 10 minutes, Rollcall answers no more from it until the time is up, and the Rollcall Connector's page says "Too many tries. Try again in" and how long.

## 🏠 Setting up the Rollcall Connector

How to run and pair one is in [Rollcall Connector](connector.md). What its page and its log say when something is wrong:

- **"Can't reach the Rollcall Connector. Check that it's running."**: the page can't reach the Rollcall Connector program. Check that the container runs (`docker ps`), and read its log. Open the page at `https://`, on port 8443 or the `CONNECTOR_PORT` you set, at the address of the computer that runs it.
- **The browser warns that the connection isn't private**: the Rollcall Connector made its own certificate, which no browser knows. Compare the certificate's SHA-256 fingerprint with the `certificate fingerprint` line in the Rollcall Connector's log, and continue only if they're the same. See [first start](connector.md#-first-start).
- **"That setup code isn't right. It's in the container's log."**: each start makes a new setup code, and only the newest works. Use the code from the last `No password yet` line in the log.
- **"This Rollcall Connector's password is already set. Sign in with it."**: someone set the password already. Sign in with it. If you didn't set it, someone else on your network did: start the Rollcall Connector again with a new volume, and set it up again.
- **You forgot the page's password**: it can't be reset. Delete the Rollcall Connector's volume, start it again, and set it up, pair it and approve its printers as new. Then [move its printers](connector.md#-pairing-it-again) to the new Rollcall Connector in Rollcall.
- **"Too many tries. Try again in"** and how long: 5 wrong passwords or setup codes from one address in 10 minutes. Wait, then try again.
- **"You were signed out. Sign in again."**: a sign-in lasts 12 hours, and changing the password signs everyone else out. The Rollcall Connector restarting signs everyone out too.
- **"Rollcall's address must start with https://. The Rollcall Connector never connects without HTTPS."**: the Rollcall Connector doesn't connect to a Rollcall on plain HTTP. Put Rollcall behind a [reverse proxy](reverse-proxy.md) with HTTPS, open Rollcall at its `https://` address, and add the Rollcall Connector again there for its address.
- **"Type Rollcall's address, as its Settings page shows it."** or **"That isn't an address the Rollcall Connector can use. Copy it from Rollcall's Settings page, for example `https://rollcall.example.com`."**: copy **Rollcall's address** from **Settings › Apps and printers** with **Copy address**. It has no sign-in name, password, `?` or `#` in it.
- **"Rollcall's certificate isn't one this Rollcall Connector trusts. If Rollcall has a certificate of your own, paste it into Rollcall's certificate."**: Rollcall's certificate isn't from a public authority. Paste your certificate authority's certificate, or Rollcall's own self-signed one, into **Rollcall's certificate** when you pair. The certificate has to name the address you entered and be in date. See [a Rollcall with its own certificate](connector.md#-a-rollcall-with-its-own-certificate).
- **"That isn't a certificate. Paste the whole text, from -----BEGIN CERTIFICATE----- to -----END CERTIFICATE-----."** or **"That certificate can't be read. Export it again in PEM form."**: the Rollcall Connector takes a certificate as PEM text only, with its first and last lines. Export it again in that form, not as a `.der` or `.p12` file.
- **"The Rollcall Connector couldn't reach Rollcall at that address. Check the address and that this machine can reach it."**: the Rollcall Connector got no answer, or no TLS 1.3 connection. Check the address, that the computer the Rollcall Connector runs on can reach it (try `curl -I` with the address from that computer), and that the HTTPS in front of Rollcall offers TLS 1.3.
- **"What answered at that address isn't Rollcall, or is a version without Rollcall Connectors (status"** and a number **"). Check the address."**: something answered, but not as Rollcall does. Check the address, including any sub-path, and that Rollcall is up to date.
- **"The Rollcall Connector was added in Rollcall, but it couldn't save the pairing here. Remove it in Rollcall, then pair it again. Its log says why."**: the Rollcall Connector couldn't write its volume. Check that user 10001 can write to it (see [keeping the volume](connector.md#-keeping-the-volume)), remove the Rollcall Connector in Rollcall, and pair it again with a new code.
- **"This Rollcall Connector is already paired. Unpair it first."**: choose **Unpair** on the page before you pair it again.
- **"Only addresses on your own network can be added: 10.x, 172.16-31.x, 192.168.x, 169.254.x, or IPv6 fc00::/7."**: the Rollcall Connector reaches printers on your own network only. Enter the printer's address on your network, without `http://` or a port.
- **"That printer is already on the list."**: the same kind of printer, at the same address and ports, is on the list already.
- **"Enter a range like 192.168.1.0/24, 192.168.1.20-192.168.1.40 or one address."**, **"Only addresses on your local network can be scanned."** or **"Scan at most 256 addresses (a /24) at a time."**: enter a range in one of those forms, on your own network, of at most 256 addresses.
- **"No printers answered."** after a scan, or nothing under **Found on your network**: check that the Rollcall Connector runs on the host's network (`network_mode: host`, or `--network host`), since on a Docker bridge network it hears no printers. A Bambu Lab printer has to be on and on the same network; a Klipper printer announces itself only when `moonraker.conf` has a `[zeroconf]` section. You can always add a printer by its address.
- **"That printer isn't on the list any more. Reload the page."** or **"That printer isn't suggested any more. Reload the page."**: the list changed in another tab, or the Rollcall Connector dropped a printer it hadn't heard from for a day. Reload the page.

When the container stops at once, its log says why, after **"Rollcall Connector can't start."**:

- **"… couldn't be written: Permission denied"** or **"couldn't be made"**: user 10001 can't write the folder mounted on `/data`. Run `sudo chown -R 10001:10001` on it, or use a named volume.
- **"… isn't a state file this Rollcall Connector can read …"**: `state.json` is damaged, or from something else. The Rollcall Connector never replaces it on its own. Put the right file back, or delete it to set the Rollcall Connector up again.
- **"… isn't a key this Rollcall Connector can read. Delete it, then pair again."**: delete the `key` file in the volume, then pair the Rollcall Connector again with a new code from Rollcall.
- **"… isn't a certificate or key this Rollcall Connector can read."** or **"… is missing, but … is there."**: delete the `tls` folder in the volume, and the Rollcall Connector makes a new certificate for its page. Its fingerprint changes.
- **"Port 8443 couldn't be used"**: something else on the computer uses the port. Set `CONNECTOR_PORT` to another one.

## 🏠 The Rollcall Connector's page says "Not connected to Rollcall"

Under **Rollcall**, the Rollcall Connector's page says **Not connected to Rollcall.**, then why, then when it tries again. It tries again by itself, from 6 seconds up to 5 minutes apart. The reasons:

- **"The Rollcall Connector couldn't reach Rollcall."**: Rollcall's address doesn't answer from the Rollcall Connector's computer. Check that computer's internet connection, and that Rollcall is up.
- **"Rollcall isn't answering."**: something answered for Rollcall, such as a reverse proxy, but Rollcall didn't (`502`, `503` or `504`). Check that Rollcall runs.
- **"Rollcall's certificate isn't one this Rollcall Connector trusts."**: Rollcall's certificate changed, or isn't from a public authority. [Pair the Rollcall Connector again](connector.md#-pairing-it-again) with the right certificate in **Rollcall's certificate**.
- **"The saved copy of Rollcall's certificate can't be read."**: the certificate saved with the pairing is damaged. [Pair the Rollcall Connector again](connector.md#-pairing-it-again) with the certificate.
- **"Rollcall's address must start with https://. The Rollcall Connector never connects without HTTPS."**: the address in `state.json` was changed to `http://`. [Pair the Rollcall Connector again](connector.md#-pairing-it-again) with Rollcall's `https://` address.
- **"What answered at Rollcall's address isn't Rollcall, or is a version without Rollcall Connectors."**: often a reverse proxy that doesn't pass WebSocket upgrades on for `/api/connector/tunnel`. Add the lines from [reverse proxy](reverse-proxy.md#-what-rollcall-needs-from-the-proxy). Otherwise, update Rollcall.
- **"Something at Rollcall's address refused the Rollcall Connector before it reached Rollcall (401). If a sign-in page or a proxy is in front of Rollcall, let /api/connector through it."**: a sign-in in front of Rollcall, such as Authelia, Authentik or Cloudflare Access, stops the Rollcall Connector. Let `/api/connector` through it without a sign-in; Rollcall checks the Rollcall Connector's key itself.
- **"Rollcall asked the Rollcall Connector to wait."**: the Rollcall Connector connected too often, or Rollcall is busy. It waits as long as Rollcall says.
- **"The connection to Rollcall was lost."** or **"Rollcall stopped answering."**: the connection dropped, or nothing came from Rollcall for 60 seconds. A proxy with a timeout under 60 seconds does this; see [reverse proxy](reverse-proxy.md#-what-rollcall-needs-from-the-proxy).
- **"Rollcall is restarting."** or **"Rollcall restored a backup."**: the Rollcall Connector connects again once Rollcall is back.
- **"Rollcall closed the connection: another Rollcall Connector connected with the same key, or this one was removed."**: a second copy of this Rollcall Connector, with the same volume, runs somewhere else. Stop one. If the Rollcall Connector was removed, the next try says so.

When the page says **"This Rollcall Connector was removed from Rollcall. Pair it again."**, an admin removed it in Rollcall, and it stops trying. Choose **Unpair**, add the Rollcall Connector again in Rollcall, and pair it with the new code. Its list of printers is kept. Removing the Rollcall Connector turned off the printer connections that went through it: edit each one, choose the new Rollcall Connector under **Connect through**, and save. When it says **"This Rollcall Connector needs an update. Pull the new image."**, [update the Rollcall Connector](connector.md#-updating).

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

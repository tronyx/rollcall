# 🏠 The Rollcall Connector

[← All documentation](README.md)

The Rollcall Connector is a small program that runs on a computer on your printers' network, [in Docker](#-running-it) or as [an app for Windows](#-on-windows). It connects out to Rollcall and keeps that connection open, and Rollcall reaches your printers through it. It passes on connections only to the printers you approve in its own page.

You need a Rollcall Connector when Rollcall isn't on the same network as your printers:

- [a hosted Rollcall](configuration.md#-a-hosted-rollcall), which never connects to printers itself;
- your own Rollcall on a server in another place, such as a rented server or a friend's house.

When Rollcall runs on your home network next to the printers, you don't need one: Rollcall connects to them [directly](prints.md#-prints-from-your-slicer). The same goes for [Rollcall on a Windows PC](windows.md) at home.

The Rollcall Connector connects out, so you don't open a port on your router for it. Its connection to Rollcall is always HTTPS, with TLS 1.3. What Rollcall can and can't ask of a Rollcall Connector is under [printers through a Rollcall Connector](prints.md#-printers-through-a-rollcall-connector).

## 📋 What you need

- A computer on the same network as your printers that stays on. One of these:
  - with Docker: a home server, a NAS or a Raspberry Pi with a 64-bit system. The image is for Linux on `amd64` and `arm64`.
  - a PC with 64-bit Windows 10 or 11, for the [Windows app](#-on-windows). It runs only while you're signed in to Windows.
- A Rollcall with an `https://` address that this computer can reach. A Rollcall on plain `http://` can't have a Rollcall Connector. For your own server, put it behind a [reverse proxy](reverse-proxy.md) with HTTPS first.
- An admin account on Rollcall, to add the Rollcall Connector.

## 🪟 On Windows

The Rollcall Connector for Windows is an app with an icon near the clock. It needs no Docker and no administrator, and does the same as the Docker one. It runs while you're signed in to Windows, and stops when you sign out or the PC sleeps.

**This app isn't signed, so Windows warns you when you open it.** A signature costs money every year, and Rollcall doesn't have one. You can [check the download](#-checking-the-windows-download) yourself first.

1. Download [RollcallConnector-Setup-x86_64.exe](https://github.com/tronyx/rollcall/releases/latest/download/RollcallConnector-Setup-x86_64.exe) and open it.
2. When Windows says "Windows protected your PC", choose **More info**, then **Run anyway**.
3. Leave **Start when I sign in** ticked, choose **Next**, then **Install**. It installs for your Windows account only.
4. At the end, leave **Open Rollcall Connector** ticked. Its page opens in your browser.
5. [Pair it with Rollcall](#-pairing-it-with-rollcall), then [approve your printers](#-approving-printers).

On some PCs, Smart App Control blocks apps that aren't signed, with no way to allow a single one. Use Docker on those, or another computer.

Windows may ask whether the app may use your network. Allow it on private networks, so that it hears Bambu Lab printers announce themselves. If you can't, it still works: [scan a range](#-scanning-a-range) or [add the printer by its address](#-adding-a-printer-by-its-address).

### The icon

The icon shows whether the Rollcall Connector is connected to Rollcall. Click it to open its page. Its menu has:

| In the menu | What it does |
| --- | --- |
| **Open Rollcall Connector** | Opens its page |
| **Start when I sign in** | Turns starting with Windows on or off |
| **Open the log** | Opens its log, for when something doesn't work |
| **Get the latest version** | Opens this guide |
| **Quit** | Stops it, until you start it again from the Start menu |

The page opens only from the icon, and only on that PC, so it has no password or setup code. If it says "Open this page from the icon", do that.

### Where it keeps things

Its settings, its list of printers and its log are in `%LOCALAPPDATA%\Rollcall Connector`. Its key for Rollcall is in Windows Credential Manager, as `Rollcall Connector`.

### 🔏 Checking the Windows download

Each release has the SHA-256 checksum of the file in [SHA256SUMS](https://github.com/tronyx/rollcall/releases/latest/download/SHA256SUMS). In PowerShell, in the folder you downloaded it to, this shows the file's own, which should be the same:

```powershell
Get-FileHash RollcallConnector-Setup-x86_64.exe
```

GitHub also keeps a public record that the file came from Rollcall's own build. With the [GitHub CLI](https://cli.github.com/):

```powershell
gh attestation verify RollcallConnector-Setup-x86_64.exe --repo tronyx/rollcall
```

Neither one stops the warning.

## 🐳 Running it

The image is on two registries, for `amd64` and `arm64`:

| Registry | Image |
| --- | --- |
| GitHub | `ghcr.io/tronyx/rollcall-connector` |
| Docker Hub | `tronyx/rollcall-connector` |

The tags follow Rollcall's: `latest` is the newest release, a version such as `0.10.0` stays on that release, and `develop` is the next release in progress. A Rollcall Connector has the version of the Rollcall release it came with.

### With Docker Compose

Save this as `compose.yml` in a folder of its own, then run `docker compose up -d` there:

```yaml
services:
  connector:
    image: ghcr.io/tronyx/rollcall-connector:latest
    restart: unless-stopped
    network_mode: host
    cap_drop:
      - ALL
    security_opt:
      - no-new-privileges
    read_only: true
    volumes:
      - connector-data:/data

volumes:
  connector-data:
```

The same file, with comments, is [docker/connector/compose.yml](../docker/connector/compose.yml).

### With docker run

```bash
docker run -d --name rollcall-connector --restart unless-stopped \
  --network host -v rollcall-connector:/data \
  ghcr.io/tronyx/rollcall-connector:latest
```

### Settings

The Rollcall Connector needs no settings. These change what it does:

| Variable | Default | What it does |
| --- | --- | --- |
| `CONNECTOR_PORT` | `8443` | The port of the Rollcall Connector's page |
| `CONNECTOR_DATA` | `/data` | The folder the Rollcall Connector keeps its files in |
| `RUST_LOG` | `info` | How much the Rollcall Connector writes to its log, such as `debug` |

## 🌐 Why it uses the host's network

The Rollcall Connector finds printers the way Rollcall does: Bambu Lab printers announce themselves over SSDP, and Klipper, OctoPrint and Prusa printers answer over mDNS. Both are multicast, which doesn't cross into a Docker bridge network, and the printers' answers have to reach the Rollcall Connector. So the Rollcall Connector runs on the host's network: `network_mode: host` in Compose, or `--network host`.

For the same reason there is no `ports:` or `-p` setting. The Rollcall Connector's page is on port 8443 of the computer itself. If something else uses that port, set `CONNECTOR_PORT` to another one.

On the host's network the page can be reached by every device on your network. It asks for a password, but don't forward its port from your router to the internet.

## 🔑 First start

This is for Docker. The Windows app opens its page by itself, without a password.

1. Read the Rollcall Connector's log: `docker compose logs connector`, or `docker logs rollcall-connector`. Two lines matter:
   - `certificate fingerprint XX:XX:…`: the fingerprint of the page's own certificate. It is in the log at every start.
   - `No password yet. To set one, open this Rollcall Connector's page and enter the setup code XXXX-XXXX-XXXX`: the setup code, which lets you set the page's password.
2. Open `https://<this computer's address>:8443` in a browser. The Rollcall Connector made its own certificate on its first start, so the browser warns that it doesn't know it.
3. Before you go on, compare the certificate's SHA-256 fingerprint, in the browser's certificate details, with the one in the log. If they're the same, you're talking to your Rollcall Connector: continue to the page. If they aren't, something else answered at that address. Don't enter anything there.
4. On **Set a password**, enter the **Setup code** and a password of at least 12 characters, twice, and choose **Set the password**.

The setup code works once. Until a password is set, each start writes a new one to the log, and the old one stops working. Once the password is set, no setup code is made again.

After 5 wrong passwords or setup codes from one address in 10 minutes, the page says "Too many tries. Try again in" and how long to wait. A sign-in lasts 12 hours. Under **This Rollcall Connector**, you can change its **Name**, which starts as the computer's name, and its password. **Change password** signs everyone else out.

## 🤝 Pairing it with Rollcall

1. In Rollcall, as an admin, open **Settings › Apps and printers**. Under **Rollcall Connectors**, enter a name, such as where it runs, and choose **Add a Rollcall Connector**.
2. Rollcall shows **Rollcall's address** and a **Pairing code**. The code works once, for 10 minutes, and isn't shown again.
3. In the Rollcall Connector's page, under **Rollcall**, enter both in **Rollcall's address** and **Pairing code**, and choose **Pair**.

The page then says "Connected to Rollcall since" and the time, and Rollcall lists the Rollcall Connector as **Connected**, with what it runs on and its version.

Rollcall's address must start with `https://`. The Rollcall Connector never connects to Rollcall without HTTPS, and refuses an `http://` address with "Rollcall's address must start with https://. The Rollcall Connector never connects without HTTPS." Rollcall shows the address you opened it at, so open Rollcall at its `https://` address before you add the Rollcall Connector. When you opened it at `localhost`, Rollcall says "This address only works on this computer. Use the address other devices on your network use for Rollcall." A Rollcall under a sub-path, such as `https://example.com/rollcall`, is fine: the Rollcall Connector keeps the path.

### 🔀 Behind a reverse proxy

A reverse proxy in front of Rollcall has to pass WebSocket upgrades on for `/api/connector/tunnel`, or the Rollcall Connector pairs but never connects. The examples in [reverse proxy](reverse-proxy.md#-what-rollcall-needs-from-the-proxy) already do. A sign-in page in front of Rollcall, such as a forward-auth proxy, has to let `/api/connector` through.

### 📜 A Rollcall with its own certificate

The Rollcall Connector trusts the certificates of the usual public authorities, such as Let's Encrypt. When Rollcall's certificate comes from your own certificate authority, or is self-signed, paste it into **Rollcall's certificate** when you pair, in PEM form, from `-----BEGIN CERTIFICATE-----` to `-----END CERTIFICATE-----`:

- your certificate authority's certificate, which the Rollcall Connector then trusts as it does the public ones;
- or Rollcall's own self-signed certificate, which the Rollcall Connector then takes only when Rollcall shows exactly that certificate.

Either way the Rollcall Connector still checks the certificate's name and dates, so it has to name the address you entered, and be in date. The Rollcall Connector never turns certificate checking off, and has no setting to.

The certificate is saved with the pairing. To change it, unpair the Rollcall Connector and [pair it again](#-pairing-it-again) with the new one. Leaving the field empty then removes the saved one.

### 🔁 Pairing it again

Each pairing code makes a new Rollcall Connector in Rollcall. So when you pair a Rollcall Connector again, after **Unpair**, Rollcall has two: the new one, and the old one, which stays **Not connected**. The Rollcall Connector keeps its list of printers, so you don't approve them again. In Rollcall, open each printer's connection form, choose the new Rollcall Connector under **Connect through**, and save. Moving a printer from one Rollcall Connector to another keeps its access code, password or API key. Then remove the old Rollcall Connector.

## ✅ Approving printers

Rollcall can reach only the printers on the Rollcall Connector's list, and only through the ports each one needs. You keep that list on the Rollcall Connector's page, under **Printers**. Rollcall reads it and can't add to it or change it.

The Rollcall Connector listens for printers all the time, paired or not. What it hears shows under **Found on your network**, and "Nothing found is added until you approve it." Choose **Add** next to a printer to put it on the list. A printer not heard of for a day drops off that list.

Each printer on the list gets the ports its kind needs:

| Printer | Ports |
| --- | --- |
| Bambu Lab | 8883 and 990 |
| Klipper (Moonraker) | 7125, or the port it was found on |
| OctoPrint and PrusaLink | 80, or the port it was found on |

A Bambu Lab printer also sends a print's file over a second connection, on a port it picks. For that, the Rollcall Connector also connects to ports from 1024 up on the address of a Bambu Lab printer on its list, while Rollcall has that printer's port 990 open through the same Rollcall Connector. It opens at most two of these at a time for each port-990 connection, and only within 30 seconds of that connection opening or of the last one ending. It reaches nothing else.

**Remove** takes a printer off the list. Its connections close at once: the Rollcall Connector connects to Rollcall again, which closes every connection through it, and Rollcall connects again to the printers still on the list.

Then connect each printer in Rollcall: open its connection form, choose the Rollcall Connector under **Connect through**, pick the printer with **Find printers**, and enter its access code, password or API key. See [printers through a Rollcall Connector](prints.md#-printers-through-a-rollcall-connector).

### ➕ Adding a printer by its address

When the Rollcall Connector doesn't hear a printer, add it under **Add by address**: choose its **Kind**, enter its **Address** and, except for Bambu Lab, its **Port**, and choose **Add printer**. A **Printer name** is optional.

Only addresses on your own network can be added: `10.x.x.x`, `172.16.x.x` to `172.31.x.x`, `192.168.x.x`, `169.254.x.x` and IPv6 addresses in `fc00::/7`. A cloud server's metadata address (`169.254.169.254` or `fd00:ec2::254`) can't be added: it is never a printer. The address is one address, without `http://` or a port.

### 🔎 Scanning a range

Under **Scan a range**, enter a **Range** and choose **Scan**:

- a network, as `192.168.1.0/24`. A `/24` is the largest.
- a first and a last address in the same `/24`, as `192.168.1.20-192.168.1.40`.
- one address, as `192.168.1.50`.

The Rollcall Connector asks each address what it is on the printer ports (8883, 7125, 80 and 5000), for 20 seconds at most, and says how many printers answered. What answers like a printer joins **Found on your network** for you to approve. Nothing is added to the list by a scan. One scan runs at a time.

### 🚚 A printer at a new address

A printer that gets a new address from your router, a Bambu Lab printer with the same serial number or a printer with the same mDNS name, shows under **Found on your network** as "… is now at …", with "Rollcall reaches it at … until you move it. After the move, choose the printer again in Rollcall." The entry on the list stays where it was, and nothing reaches the new address until you choose **Move here**. Nothing on the network proves which device is your printer, so the Rollcall Connector only offers the move.

After the move, choose the printer again in Rollcall: open its connection form, pick it with **Find printers**, and save. The access code, password or API key stays, because the Rollcall Connector is the same. To stop a printer from moving, give it a fixed address in your router.

## 🧾 Slices from your slicer

The [slicer script](prints.md#set-up-the-slicer-script-once) can hand its slices to the Rollcall Connector, which passes them on to Rollcall. The computer with the slicer then needs no API token.

First, in Rollcall, an admin opens **Settings › Apps and printers** and chooses an account under **Log its slices under**, next to the Rollcall Connector. Until then, Rollcall takes no slices from it.

Then download `rollcall-print.py` from Rollcall's **Prints** page, and go on with one of these:

- **Docker**: on the Rollcall Connector's page, under **Slices**, enter the **Computer's name** and choose **Add a computer**. Choose **Download the settings file**, and put that `rollcall-print.json` in the same folder as the script, on that computer. It can't be downloaded again later. The slicer's line is the same as without a Rollcall Connector. Add each computer that has a slicer.
- **Windows app**, with the slicer on the same PC: add the line its page shows under **Slices** to the slicer, with the real paths. It ends in `--connector`, and there is no settings file. The app has to be running when you slice. It takes no slices from other computers.

While Rollcall can't be reached, the Rollcall Connector keeps up to 100 slices, each for 24 hours, and sends them when Rollcall is back. Its page says how many are waiting, and why. Slices wait on Rollcall's Prints page until they're printed, so `--printed` does nothing here.

The settings file has a code that can only hand over slices. Keep the file to yourself all the same. To stop a computer, choose **Remove** next to it: its file stops working, and its slices that are still waiting are dropped. **Unpair** drops every waiting slice.

## 🚦 What the page says

Under **Rollcall**, the page shows how the Rollcall Connector's connection is:

| The page says | What it means |
| --- | --- |
| **Not paired with Rollcall yet.** | Pair it with a code from Rollcall |
| **Connecting to Rollcall.** | It is connecting now |
| **Connected to Rollcall since** a time | All is well |
| **Not connected to Rollcall.**, a reason, and **It tries again at** a time | It lost Rollcall, or couldn't reach it, and tries again by itself. The reasons are in [troubleshooting](troubleshooting.md#-the-rollcall-connectors-page-says-not-connected-to-rollcall) |
| **This Rollcall Connector was removed from Rollcall. Pair it again.** | An admin removed it in Rollcall. Its key no longer works, and it stops trying |
| **This Rollcall Connector needs an update.** | Rollcall is newer than the Rollcall Connector. [Update it](#-updating) |

After a wait the Rollcall Connector tries again sooner at first, then less often: from 6 seconds up to 5 minutes. When Rollcall restarts or restores a backup, the Rollcall Connector connects again by itself.

## 🔄 Updating

Update the Rollcall Connector when you update Rollcall, so they speak the same version of their protocol.

On Windows, download the newest [RollcallConnector-Setup-x86_64.exe](https://github.com/tronyx/rollcall/releases/latest/download/RollcallConnector-Setup-x86_64.exe) and open it. It replaces the old version and keeps the pairing, the printers and your choice for starting with Windows. The app never updates itself.

With Compose:

```bash
docker compose pull
docker compose up -d
```

With `docker run`:

```bash
docker pull ghcr.io/tronyx/rollcall-connector:latest
docker rm -f rollcall-connector
```

Then start it again with the same `docker run` line. The volume keeps the password, the pairing and the list of printers.

## 💾 Keeping the volume

Everything the Rollcall Connector knows is in its volume at `/data`:

| File | What it is |
| --- | --- |
| `state.json` | Rollcall's address, the Rollcall Connector's name, its list of printers, what it found, the computers that may hand over slices with the hash of each one's code, the certificate you gave when pairing, and the hash of the page's password |
| `key` | The Rollcall Connector's key for Rollcall |
| `tls/cert.pem`, `tls/key.pem` | The page's certificate and its private key |
| `slices/` | Slices that Rollcall doesn't have yet |

Keep the volume when you update or recreate the container. Without it, the Rollcall Connector starts as a new one: you set a password, pair it again and approve the printers again. Keep the volume private too, since anyone with the `key` file can connect to Rollcall as this Rollcall Connector.

The Rollcall Connector runs as user 10001, never as root. A new named volume takes the right owner by itself. If you mount a folder from the host instead, make user 10001 its owner first:

```bash
sudo chown -R 10001:10001 /path/to/folder
```

If `state.json` can't be read, the Rollcall Connector doesn't start, and its log names the file. It never replaces the file on its own: put the right one back, or delete it to set the Rollcall Connector up again. To have the Rollcall Connector make a new certificate for its page, delete the `tls` folder and restart it; the fingerprint in the log changes. The settings files of the slicer script then stop working: remove each computer under **Slices** and add it again.

## 🔏 Checking the image's signature

Each published image is signed with [cosign](https://docs.sigstore.dev/cosign/) by the GitHub Actions run that built and tested it, with no long-lived key, and the signature is in Sigstore's public log. To check that an image came from Rollcall's own build of `main`:

```bash
cosign verify ghcr.io/tronyx/rollcall-connector:latest \
  --certificate-identity https://github.com/tronyx/rollcall/.github/workflows/tests.yml@refs/heads/main \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
```

For a `develop` image, use the `develop` tag and `refs/heads/develop` in the identity. For Docker Hub, use `tronyx/rollcall-connector` as the image.

## 🔒 What the Rollcall Connector never does

- It never connects to Rollcall over plain HTTP, and never with less than TLS 1.3.
- It never turns certificate checking off. There is no setting for it.
- It never connects to a printer you didn't approve, or to a port its list doesn't have for it. It refuses every other request from Rollcall, and logs the address and port it refused. The Bambu Lab file connection above is the one addition, and only to a Bambu Lab printer on the list.
- It never adds a printer to its list by itself. Rollcall can't add one either, or start a scan.
- It never logs its key, a pairing code, its password or anything it passes on between Rollcall and a printer. The one secret in its log is the setup code, until a password is set.

## 🧹 Removing a Rollcall Connector

1. In Rollcall, under **Settings › Apps and printers**, an admin chooses **Remove** next to the Rollcall Connector. Its key stops working at once, and every printer connection that went through it is turned off until you choose another way to reach it.
2. On Windows, uninstall **Rollcall Connector** in **Settings › Apps**, and choose **Yes** when it asks whether to delete its pairing and settings too. With Docker, stop it and delete its volume on the computer that runs it. With Compose, `docker compose down -v` in its folder. With `docker run`:

   ```bash
   docker rm -f rollcall-connector
   docker volume rm rollcall-connector
   ```

To pair a Rollcall Connector with another Rollcall, or again with the same one, choose **Unpair** on its page instead. It stops connecting to Rollcall and forgets its key, and keeps its list of printers. Remove it in Rollcall too.

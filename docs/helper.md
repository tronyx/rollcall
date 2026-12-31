# 🏠 The Rollcall Helper

[← All documentation](README.md)

The Rollcall Helper is a small program that runs in Docker on a computer on your printers' network. It connects out to Rollcall and keeps that connection open, and Rollcall reaches your printers through it. It passes on connections only to the printers you approve in its own page.

You need a helper when Rollcall isn't on the same network as your printers:

- [a hosted Rollcall](configuration.md#-a-hosted-rollcall), which never connects to printers itself;
- your own Rollcall on a server in another place, such as a rented server or a friend's house.

When Rollcall runs on your home network next to the printers, you don't need one: Rollcall connects to them [directly](prints.md#-prints-from-your-slicer).

The helper connects out, so you don't open a port on your router for it. Its connection to Rollcall is always HTTPS, with TLS 1.3. What Rollcall can and can't ask of a helper is under [printers through a helper](prints.md#-printers-through-a-helper).

## 📋 What you need

- A computer on the same network as your printers that stays on, with Docker: a home server, a NAS or a Raspberry Pi with a 64-bit system. The image is for Linux on `amd64` and `arm64`.
- A Rollcall with an `https://` address that this computer can reach. A Rollcall on plain `http://` can't have a helper. For your own server, put it behind a [reverse proxy](reverse-proxy.md) with HTTPS first.
- An admin account on Rollcall, to add the helper.

## 🐳 Running it

The image is on two registries, for `amd64` and `arm64`:

| Registry | Image |
| --- | --- |
| GitHub | `ghcr.io/tronyx/rollcall-helper` |
| Docker Hub | `tronyx/rollcall-helper` |

The tags follow Rollcall's: `latest` is the newest release, a version such as `0.9.4` stays on that release, and `develop` is the next release in progress. A helper has the version of the Rollcall release it came with.

### With Docker Compose

Save this as `compose.yml` in a folder of its own, then run `docker compose up -d` there:

```yaml
services:
  helper:
    image: ghcr.io/tronyx/rollcall-helper:latest
    restart: unless-stopped
    network_mode: host
    cap_drop:
      - ALL
    security_opt:
      - no-new-privileges
    read_only: true
    volumes:
      - helper-data:/data

volumes:
  helper-data:
```

The same file, with comments, is [docker/helper/compose.yml](../docker/helper/compose.yml).

### With docker run

```bash
docker run -d --name rollcall-helper --restart unless-stopped \
  --network host -v rollcall-helper:/data \
  ghcr.io/tronyx/rollcall-helper:latest
```

### Settings

The helper needs no settings. These change what it does:

| Variable | Default | What it does |
| --- | --- | --- |
| `HELPER_PORT` | `8443` | The port of the helper's page |
| `HELPER_DATA` | `/data` | The folder the helper keeps its files in |
| `RUST_LOG` | `info` | How much the helper writes to its log, such as `debug` |

## 🌐 Why it uses the host's network

The helper finds printers the way Rollcall does: Bambu Lab printers announce themselves over SSDP, and Klipper, OctoPrint and Prusa printers answer over mDNS. Both are multicast, which doesn't cross into a Docker bridge network, and the printers' answers have to reach the helper. So the helper runs on the host's network: `network_mode: host` in Compose, or `--network host`.

For the same reason there is no `ports:` or `-p` setting. The helper's page is on port 8443 of the computer itself. If something else uses that port, set `HELPER_PORT` to another one.

On the host's network the page can be reached by every device on your network. It asks for a password, but don't forward its port from your router to the internet.

## 🔑 First start

1. Read the helper's log: `docker compose logs helper`, or `docker logs rollcall-helper`. Two lines matter:
   - `certificate fingerprint XX:XX:…`: the fingerprint of the page's own certificate. It is in the log at every start.
   - `No password yet. To set one, open this helper's page and enter the setup code XXXX-XXXX-XXXX`: the setup code, which lets you set the page's password.
2. Open `https://<this computer's address>:8443` in a browser. The helper made its own certificate on its first start, so the browser warns that it doesn't know it.
3. Before you go on, compare the certificate's SHA-256 fingerprint, in the browser's certificate details, with the one in the log. If they're the same, you're talking to your helper: continue to the page. If they aren't, something else answered at that address. Don't enter anything there.
4. On **Set a password**, enter the **Setup code** and a password of at least 12 characters, twice, and choose **Set the password**.

The setup code works once. Until a password is set, each start writes a new one to the log, and the old one stops working. Once the password is set, no setup code is made again.

After 5 wrong passwords or setup codes from one address in 10 minutes, the page says "Too many tries. Try again in" and how long to wait. A sign-in lasts 12 hours. Under **This helper**, you can change the helper's **Name**, which starts as the computer's name, and its password. **Change password** signs everyone else out.

## 🤝 Pairing it with Rollcall

1. In Rollcall, as an admin, open **Settings › Apps and printers**. Under **Helpers**, enter a name, such as where the helper runs, and choose **Add a helper**.
2. Rollcall shows **Rollcall's address** and a **Pairing code**. The code works once, for 10 minutes, and isn't shown again.
3. In the helper's page, under **Rollcall**, enter both in **Rollcall's address** and **Pairing code**, and choose **Pair**.

The page then says "Connected to Rollcall since" and the time, and Rollcall lists the helper as **Connected**, with what it runs on and its version.

Rollcall's address must start with `https://`. The helper never connects to Rollcall without HTTPS, and refuses an `http://` address with "Rollcall's address must start with https://. The helper never connects without HTTPS." Rollcall shows the address you opened it at, so open Rollcall at its `https://` address before you add the helper. When you opened it at `localhost`, Rollcall says "This address only works on this computer. Use the address other devices on your network use for Rollcall." A Rollcall under a sub-path, such as `https://example.com/rollcall`, is fine: the helper keeps the path.

### 🔀 Behind a reverse proxy

A reverse proxy in front of Rollcall has to pass WebSocket upgrades on for `/api/helper/tunnel`, or the helper pairs but never connects. The examples in [reverse proxy](reverse-proxy.md#-what-rollcall-needs-from-the-proxy) already do. A sign-in page in front of Rollcall, such as a forward-auth proxy, has to let `/api/helper` through.

### 📜 A Rollcall with its own certificate

The helper trusts the certificates of the usual public authorities, such as Let's Encrypt. When Rollcall's certificate comes from your own certificate authority, or is self-signed, paste it into **Rollcall's certificate** when you pair, in PEM form, from `-----BEGIN CERTIFICATE-----` to `-----END CERTIFICATE-----`:

- your certificate authority's certificate, which the helper then trusts as it does the public ones;
- or Rollcall's own self-signed certificate, which the helper then takes only when Rollcall shows exactly that certificate.

Either way the helper still checks the certificate's name and dates, so it has to name the address you entered, and be in date. The helper never turns certificate checking off, and has no setting to.

The certificate is saved with the pairing. To change it, unpair the helper and [pair it again](#-pairing-it-again) with the new one. Leaving the field empty then removes the saved one.

### 🔁 Pairing it again

Each pairing code makes a new helper in Rollcall. So when you pair a helper again, after **Unpair**, Rollcall has two: the new one, and the old one, which stays **Not connected**. The helper keeps its list of printers, so you don't approve them again. In Rollcall, open each printer's connection form, choose the new helper under **Connect through**, and save. Moving a printer from one helper to another keeps its access code, password or API key. Then remove the old helper.

## ✅ Approving printers

Rollcall can reach only the printers on the helper's list, and only through the ports each one needs. You keep that list on the helper's page, under **Printers**. Rollcall reads it and can't add to it or change it.

The helper listens for printers all the time, paired or not. What it hears shows under **Found on your network**, and "Nothing found is added until you approve it." Choose **Add** next to a printer to put it on the list. A printer not heard of for a day drops off that list.

Each printer on the list gets the ports its kind needs:

| Printer | Ports |
| --- | --- |
| Bambu Lab | 8883 and 990 |
| Klipper (Moonraker) | 7125, or the port it was found on |
| OctoPrint and PrusaLink | 80, or the port it was found on |

A Bambu Lab printer also sends a print's file over a second connection, on a port it picks. For that, the helper also connects to ports from 1024 up on the address of a Bambu Lab printer on its list, while Rollcall has that printer's port 990 open through the same helper. It opens at most two of these at a time for each port-990 connection, and only within 30 seconds of that connection opening or of the last one ending. It reaches nothing else.

**Remove** takes a printer off the list. Its connections close at once: the helper connects to Rollcall again, which closes every connection through it, and Rollcall connects again to the printers still on the list.

Then connect each printer in Rollcall: open its connection form, choose the helper under **Connect through**, pick the printer with **Find printers**, and enter its access code, password or API key. See [printers through a helper](prints.md#-printers-through-a-helper).

### ➕ Adding a printer by its address

When the helper doesn't hear a printer, add it under **Add by address**: choose its **Kind**, enter its **Address** and, except for Bambu Lab, its **Port**, and choose **Add printer**. A **Printer name** is optional.

Only addresses on your own network can be added: `10.x.x.x`, `172.16.x.x` to `172.31.x.x`, `192.168.x.x`, `169.254.x.x` and IPv6 addresses in `fc00::/7`. A cloud server's metadata address (`169.254.169.254` or `fd00:ec2::254`) can't be added: it is never a printer. The address is one address, without `http://` or a port.

### 🔎 Scanning a range

Under **Scan a range**, enter a **Range** and choose **Scan**:

- a network, as `192.168.1.0/24`. A `/24` is the largest.
- a first and a last address in the same `/24`, as `192.168.1.20-192.168.1.40`.
- one address, as `192.168.1.50`.

The helper asks each address what it is on the printer ports (8883, 7125, 80 and 5000), for 20 seconds at most, and says how many printers answered. What answers like a printer joins **Found on your network** for you to approve. Nothing is added to the list by a scan. One scan runs at a time.

### 🚚 A printer at a new address

A printer that gets a new address from your router, a Bambu Lab printer with the same serial number or a printer with the same mDNS name, shows under **Found on your network** as "… is now at …", with "Rollcall reaches it at … until you move it. After the move, choose the printer again in Rollcall." The entry on the list stays where it was, and nothing reaches the new address until you choose **Move here**. Nothing on the network proves which device is your printer, so the helper only offers the move.

After the move, choose the printer again in Rollcall: open its connection form, pick it with **Find printers**, and save. The access code, password or API key stays, because the helper is the same. To stop a printer from moving, give it a fixed address in your router.

## 🚦 What the page says

Under **Rollcall**, the page shows how the helper's connection is:

| The page says | What it means |
| --- | --- |
| **Not paired with Rollcall yet.** | Pair it with a code from Rollcall |
| **Connecting to Rollcall.** | It is connecting now |
| **Connected to Rollcall since** a time | All is well |
| **Not connected to Rollcall.**, a reason, and **It tries again at** a time | It lost Rollcall, or couldn't reach it, and tries again by itself. The reasons are in [troubleshooting](troubleshooting.md#-the-helpers-page-says-not-connected-to-rollcall) |
| **This helper was removed from Rollcall. Pair it again.** | An admin removed it in Rollcall. Its key no longer works, and it stops trying |
| **This helper needs an update. Pull the new image.** | Rollcall is newer than the helper. [Update it](#-updating) |

After a wait the helper tries again sooner at first, then less often: from 6 seconds up to 5 minutes. When Rollcall restarts or restores a backup, the helper connects again by itself.

## 🔄 Updating

Update the helper when you update Rollcall, so they speak the same version of their protocol. With Compose:

```bash
docker compose pull
docker compose up -d
```

With `docker run`:

```bash
docker pull ghcr.io/tronyx/rollcall-helper:latest
docker rm -f rollcall-helper
```

Then start it again with the same `docker run` line. The volume keeps the password, the pairing and the list of printers.

## 💾 Keeping the volume

Everything the helper knows is in its volume at `/data`:

| File | What it is |
| --- | --- |
| `state.json` | Rollcall's address, the helper's name, its list of printers, what it found, the certificate you gave when pairing, and the hash of the page's password |
| `key` | The helper's key for Rollcall |
| `tls/cert.pem`, `tls/key.pem` | The page's certificate and its private key |

Keep the volume when you update or recreate the container. Without it, the helper starts as a new one: you set a password, pair it again and approve the printers again. Keep the volume private too, since anyone with the `key` file can connect to Rollcall as this helper.

The helper runs as user 10001, never as root. A new named volume takes the right owner by itself. If you mount a folder from the host instead, make user 10001 its owner first:

```bash
sudo chown -R 10001:10001 /path/to/folder
```

If `state.json` can't be read, the helper doesn't start, and its log names the file. It never replaces the file on its own: put the right one back, or delete it to set the helper up again. To have the helper make a new certificate for its page, delete the `tls` folder and restart it; the fingerprint in the log changes.

## 🔏 Checking the image's signature

Each published image is signed with [cosign](https://docs.sigstore.dev/cosign/) by the GitHub Actions run that built and tested it, with no long-lived key, and the signature is in Sigstore's public log. To check that an image came from Rollcall's own build of `main`:

```bash
cosign verify ghcr.io/tronyx/rollcall-helper:latest \
  --certificate-identity https://github.com/tronyx/rollcall/.github/workflows/tests.yml@refs/heads/main \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
```

For a `develop` image, use the `develop` tag and `refs/heads/develop` in the identity. For Docker Hub, use `tronyx/rollcall-helper` as the image.

## 🔒 What the helper never does

- It never connects to Rollcall over plain HTTP, and never with less than TLS 1.3.
- It never turns certificate checking off. There is no setting for it.
- It never connects to a printer you didn't approve, or to a port its list doesn't have for it. It refuses every other request from Rollcall, and logs the address and port it refused. The Bambu Lab file connection above is the one addition, and only to a Bambu Lab printer on the list.
- It never adds a printer to its list by itself. Rollcall can't add one either, or start a scan.
- It never logs its key, a pairing code, its password or anything it passes on between Rollcall and a printer. The one secret in its log is the setup code, until a password is set.

## 🧹 Removing a helper

1. In Rollcall, under **Settings › Apps and printers**, an admin chooses **Remove** next to the helper. Its key stops working at once, and every printer connection that went through it is turned off until you choose another way to reach it.
2. On the computer that runs the helper, stop it and delete its volume. With Compose, `docker compose down -v` in its folder. With `docker run`:

   ```bash
   docker rm -f rollcall-helper
   docker volume rm rollcall-helper
   ```

To pair a helper with another Rollcall, or again with the same one, choose **Unpair** on its page instead. It stops connecting to Rollcall and forgets its key, and keeps its list of printers. Remove it in Rollcall too.

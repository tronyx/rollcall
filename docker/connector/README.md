# Rollcall Connector

The Rollcall Connector lets a [Rollcall](https://rollcallapp.dev) that runs somewhere else reach the 3D printers on your own network. Run it on any computer on the same network as your printers. It connects out to Rollcall over HTTPS, so you don't open a port on your router, and it relays only the connections Rollcall makes to printers you approved in its page.

The image is for amd64 and arm64, from `ghcr.io/tronyx/rollcall-connector` or `tronyx/rollcall-connector`. The tags follow Rollcall's: `latest` is the newest release, a version such as `0.9.4` pins one release, and `develop` is the newest test build. A Rollcall Connector's version number is the Rollcall release it comes with.

## Start it

With Docker:

```sh
docker run -d --name rollcall-connector --restart unless-stopped \
  --network host -v rollcall-connector:/data \
  ghcr.io/tronyx/rollcall-connector:latest
```

Or with Docker Compose, in a `compose.yml`:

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

Then run `docker compose up -d`. The same file, with comments, is in [docker/connector/compose.yml](https://github.com/tronyx/rollcall/blob/main/docker/connector/compose.yml).

## Why it uses the host's network

The Rollcall Connector finds printers by multicast (mDNS and SSDP). Multicast doesn't cross into a Docker bridge network, and the printers' replies must reach the Rollcall Connector. So the Rollcall Connector runs on the host's network (`--network host`, or `network_mode: host` in Compose). For the same reason it has no `-p` or `ports:` setting: its page is on port 8443 of the host.

To use another port for the page, set `CONNECTOR_PORT`, for example `-e CONNECTOR_PORT=9443`.

## First start

1. Read the Rollcall Connector's log: `docker logs rollcall-connector` (or `docker compose logs connector`). It has two lines you need:
   - `setup code XXXX-XXXX-XXXX`, which lets you set the page's password.
   - `certificate fingerprint XX:XX:...`, the fingerprint of the page's own certificate.
2. Open `https://<this computer's address>:8443` in a browser. The Rollcall Connector makes its own certificate, so the browser warns that it doesn't know it. Compare the fingerprint the browser shows for the certificate with the one in the log. If they are the same, continue to the page.
3. Enter the setup code and choose a password of at least 12 characters. The setup code then stops working. Until a password is set, every start writes a new setup code to the log.

## Pair it with Rollcall

1. In Rollcall, open **Settings › Apps and printers** and add a Rollcall Connector. Rollcall shows its address and a pairing code.
2. In the Rollcall Connector's page, enter that address and the pairing code. The address must start with `https://`: the Rollcall Connector never connects to Rollcall without HTTPS.
3. The page then shows the printers the Rollcall Connector finds. Approve the ones Rollcall may reach, or add a printer by its address. The Rollcall Connector relays nothing to a printer you didn't approve.

If your Rollcall uses a certificate from your own certificate authority, or a self-signed one, paste that certificate (PEM) into the pairing form too: your authority's certificate, or Rollcall's own self-signed one.

## Keep the volume

The volume at `/data` holds the Rollcall Connector's key for Rollcall, its list of printers, its password and its page's certificate. Keep it when you update or recreate the container. Without it, it is a new Rollcall Connector: you set its password and pair it again.

The Rollcall Connector runs as user 10001, never as root. A new named volume gets the right owner by itself. If you mount a folder from the host instead, make user 10001 its owner first: `sudo chown -R 10001:10001 /path/to/folder`.

## Update it

With Docker:

```sh
docker pull ghcr.io/tronyx/rollcall-connector:latest
docker rm -f rollcall-connector
```

Then start it again with the same `docker run` line. With Compose, run `docker compose pull && docker compose up -d`. The volume keeps the pairing and the list of printers.

## Check the image's signature

Each published image is signed with [cosign](https://docs.sigstore.dev/cosign/) by the GitHub Actions workflow that built it, with no long-lived key. To check that an image came from Rollcall's own build of the `main` branch:

```sh
cosign verify ghcr.io/tronyx/rollcall-connector:latest \
  --certificate-identity https://github.com/tronyx/rollcall/.github/workflows/tests.yml@refs/heads/main \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
```

For a `develop` image, use `develop` as the tag and `refs/heads/develop` in the identity. For Docker Hub, use `tronyx/rollcall-connector` as the image.

## More

- Rollcall's documentation: [docs.rollcallapp.dev](https://docs.rollcallapp.dev/)
- Source code and issues: [github.com/tronyx/rollcall](https://github.com/tronyx/rollcall)
- License: [GNU AGPL 3.0 or later](https://github.com/tronyx/rollcall/blob/main/LICENSE.md)

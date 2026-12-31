# 🔀 Reverse proxy

[← All documentation](README.md)

A reverse proxy gives Rollcall a name such as `https://rollcall.example.com`, adds HTTPS, and is the safe way to reach it from the internet. This page has working setups for nginx, Nginx Proxy Manager, Apache, Caddy, Traefik and HAProxy, and notes for Cloudflare Tunnel.

The examples send requests to Rollcall at `127.0.0.1:8080`, which fits a proxy on the same machine. When the proxy runs in the same Docker Compose project as Rollcall, use the service name instead, such as `rollcall:8080`. Replace `rollcall.example.com` with your own name.

## 📋 What Rollcall needs from the proxy

Each example below already does all of this. The nginx and Apache examples also pass on WebSocket upgrades for `/spoolman/` and `/api/connector/tunnel`; Nginx Proxy Manager does with its **Websockets Support** switch.

| Need | Why |
| --- | --- |
| Pass `Host` through unchanged | Rollcall checks that a request that changes something comes from its own pages, by comparing the browser's `Origin` with `Host`. If your proxy can't, set `PUBLIC_URL` |
| Set `X-Forwarded-Proto: https` | Tells Rollcall the page is on HTTPS, so the sign-in cookie is marked secure. Believed only from a proxy in `TRUSTED_PROXIES`; without it, Rollcall goes by what the browser says about its own page |
| No response buffering for `/api/events` | Pages update themselves over this one long-lived request ([live updates](settings.md#-live-updates)). Buffering holds the updates back. Rollcall sends `X-Accel-Buffering: no`, which nginx honors |
| Requests may stay open for at least a minute | `/api/events` stays open. Rollcall sends a keep-alive every 15 seconds, so a proxy timeout of 60 seconds or more is enough |
| Set `X-Forwarded-For` (or `X-Real-IP`) | Rollcall limits failed sign-ins, new accounts and visits to [customers' links](#-links-for-customers) per address. Behind a proxy, every request comes from the proxy, so Rollcall uses the address the proxy adds to `X-Forwarded-For` instead. Believed only from a proxy in `TRUSTED_PROXIES` |
| Large uploads allowed | Photos are up to 20 MB, a G-code upload up to 256 MB, and model files or a backup to restore up to 4 GB. Many proxies stop at 1 MB unless you raise it |

Rollcall's own pages don't use WebSockets. The [Spoolman API](printers.md#-spoolman-api) does: if a printer or app reaches it through the proxy, the proxy has to pass WebSocket upgrades on for `/spoolman/`. Caddy, Traefik, HAProxy and Cloudflare Tunnel do that by themselves; nginx and Apache need the lines in their sections below, and Nginx Proxy Manager needs **Websockets Support** on. A printer that reaches Rollcall directly, at `http://SERVER:8080`, needs nothing here.

A [Rollcall Connector](prints.md#-printers-through-a-rollcall-connector) uses a WebSocket too. It connects to Rollcall at `/api/connector/tunnel` and keeps that connection open, so a proxy in front of Rollcall has to pass WebSocket upgrades on for that path, in the same way. Rollcall sends a ping on it every 20 seconds, so a proxy timeout of 60 seconds or more is enough. The Rollcall Connector's key is in the `Authorization` header, never in the address. Pairing is a plain request to `/api/connector/pair`, so a Rollcall Connector can pair through a proxy that doesn't pass the upgrade on and then never connect. A sign-in in front of Rollcall, such as Authelia or Cloudflare Access, has to let `/api/connector` through; Rollcall checks the Rollcall Connector's key itself. How to set one up is in [Rollcall Connector](connector.md).

After setting up the proxy, [tell Rollcall about it](#-tell-rollcall-about-the-proxy). If the proxy runs on the same machine, set `BIND_ADDR=127.0.0.1:8080` (or publish the port as `127.0.0.1:8080:8080` in Docker), so only the proxy can reach Rollcall.

## 🔗 Links for customers

If shops may [send customers a link to their quote](orders.md#a-link-for-the-customer), people without an account open a page of your Rollcall. For that:

- Serve Rollcall over HTTPS, and set `PUBLIC_URL` to the address customers can reach. The links start with it.
- List the proxy in `TRUSTED_PROXIES`. Rollcall takes 60 requests from an address in 5 minutes for these links. Without the setting, all your customers count as one address, the proxy's, and one busy visitor can keep the others out.
- A sign-in in front of Rollcall, such as Authelia or Cloudflare Access, has to let `/quote`, `/api/customer/` and the page's own files under `/_app/` through. Leave the rest behind it.

The secret in a link comes after the `#`, which browsers don't send, so it isn't in your proxy's logs.

## 🤝 Tell Rollcall about the proxy

Two settings (see [configuration](configuration.md)):

- `PUBLIC_URL`: the address people open Rollcall at, such as `https://rollcall.example.com`. Notifications link back to it, and Rollcall knows pages at that address are its own.
- `TRUSTED_PROXIES`: the address the proxy connects to Rollcall from. Anyone can send an `X-Forwarded-For` header, so Rollcall believes the `X-Forwarded-*` headers only from the addresses listed here, and from no one when it's unset.

| Where the proxy runs | `TRUSTED_PROXIES` |
| --- | --- |
| On the same machine as Rollcall, outside Docker | `127.0.0.1,::1` |
| In Docker, on a network shared with Rollcall | That network's range, such as `172.18.0.0/16`. `docker network inspect NETWORK --format '{{range .IPAM.Config}}{{.Subnet}} {{end}}'` prints it |
| On another machine | That machine's address, such as `192.168.1.2` |
| Behind another proxy or a tunnel (Cloudflare in front of nginx) | The address of the one that connects to Rollcall. List the ones in front of it too if they add to `X-Forwarded-For` and you want the visitor's own address counted |

```yaml
services:
  rollcall:
    environment:
      PUBLIC_URL: https://rollcall.example.com
      TRUSTED_PROXIES: 172.18.0.0/16
```

Without `TRUSTED_PROXIES`, Rollcall still works behind a proxy, but it sees every visitor as the proxy's one address. Ten failed sign-ins by anyone then make everyone wait 15 minutes (see ["Too many failed sign-ins"](troubleshooting.md#-too-many-failed-sign-ins)).

List only addresses that are really your proxy. Whoever can connect to Rollcall from a listed address can claim to be any visitor, so don't list your whole home network when Rollcall's port is open to it.

The nginx, Apache, Caddy, Traefik and HAProxy setups here, with and without a sub-path, were tested against a running Rollcall (nginx 1.24, Apache 2.4.58, Caddy 2, Traefik 3, HAProxy 2.8): sign-in, live updates, and a 30 MB upload. Nginx Proxy Manager runs nginx with the same settings. The WebSocket lines for `/spoolman/` haven't been tested through a proxy yet; if one doesn't work for you, please [open an issue](https://github.com/tronyx/rollcall/issues).

To serve Rollcall under a path such as `https://example.com/rollcall/` instead of its own name, see [a sub-path](#-a-sub-path) at the end.

## 🟩 nginx

```nginx
# For the Spoolman API's WebSocket: "upgrade" when the client asks for one.
map $http_upgrade $connection_upgrade {
    default upgrade;
    ''      close;
}

server {
    listen 443 ssl;
    http2 on;
    server_name rollcall.example.com;

    ssl_certificate     /etc/letsencrypt/live/rollcall.example.com/fullchain.pem;
    ssl_certificate_key /etc/letsencrypt/live/rollcall.example.com/privkey.pem;

    # Backups to restore can be large; 0 means no limit.
    client_max_body_size 0;

    # Browsers that have been here come back on HTTPS only, for a year.
    add_header Strict-Transport-Security "max-age=31536000" always;

    location / {
        proxy_pass http://127.0.0.1:8080;
        proxy_http_version 1.1;
        proxy_set_header Host $host;
        proxy_set_header X-Real-IP $remote_addr;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;
        proxy_read_timeout 1h;
        proxy_request_buffering off;
    }

    # The Spoolman API, for Klipper printers and apps: passes its WebSocket on.
    # Its addresses hold a secret: see printers.md for keeping it out of the access log.
    location /spoolman/ {
        proxy_pass http://127.0.0.1:8080;
        proxy_http_version 1.1;
        proxy_set_header Upgrade $http_upgrade;
        proxy_set_header Connection $connection_upgrade;
        proxy_set_header Host $host;
        proxy_set_header X-Real-IP $remote_addr;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;
        proxy_read_timeout 1h;
    }

    # A Rollcall Connector's connection to Rollcall: passes its WebSocket on.
    location = /api/connector/tunnel {
        proxy_pass http://127.0.0.1:8080;
        proxy_http_version 1.1;
        proxy_set_header Upgrade $http_upgrade;
        proxy_set_header Connection $connection_upgrade;
        proxy_set_header Host $host;
        proxy_set_header X-Real-IP $remote_addr;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;
        proxy_read_timeout 1h;
    }
}

server {
    listen 80;
    server_name rollcall.example.com;
    return 301 https://$host$request_uri;
}
```

On nginx older than 1.25.1, write `listen 443 ssl http2;` and leave out `http2 on;`. Rollcall's `X-Accel-Buffering: no` header already turns buffering off for live updates. The `map` goes outside the `server` blocks; in a file under `sites-available` or `conf.d`, the top of the file is the right place. You need the `location /spoolman/` block only when a printer or app reaches the [Spoolman API](printers.md#-spoolman-api) through nginx, and the `location = /api/connector/tunnel` block only when a [Rollcall Connector](prints.md#-printers-through-a-rollcall-connector) does.

`Strict-Transport-Security` (HSTS) tells a browser to use HTTPS for this site from then on, so a password is never sent in plain text by mistake. Rollcall doesn't send it itself, because it can't tell how it is reached. Add it once HTTPS works, since a browser keeps to it for the `max-age` (here a year) even if you go back to plain HTTP. Caddy and Traefik don't add it by themselves either: in Caddy, add `header Strict-Transport-Security "max-age=31536000"` inside the site block.

## 🧭 Nginx Proxy Manager

1. Choose **Hosts › Proxy Hosts › Add Proxy Host**.
2. On **Details**:
   - **Domain Names**: `rollcall.example.com`
   - **Scheme**: `http`
   - **Forward Hostname / IP**: the address of the machine running Rollcall, or the container name (`rollcall`) when both are on the same Docker network
   - **Forward Port**: `8080`
   - **Websockets Support** is needed only for a printer or app that uses the [Spoolman API](printers.md#-spoolman-api) through the proxy, or for a [Rollcall Connector](prints.md#-printers-through-a-rollcall-connector). Leave **Cache Assets** off, so an update's new pages show at once.
3. On **SSL**, pick or request a certificate, and turn on **Force SSL** and **HTTP/2 Support**.
4. On **Advanced**, under **Custom Nginx Configuration**, paste:

   ```nginx
   client_max_body_size 0;
   proxy_read_timeout 1h;
   proxy_request_buffering off;
   ```

5. Choose **Save**.

Nginx Proxy Manager sets `Host`, `X-Forwarded-For` and `X-Forwarded-Proto` by itself.

## 🪶 Apache

Turn on the modules first. On Debian and Ubuntu:

```bash
sudo a2enmod proxy proxy_http headers ssl
sudo systemctl restart apache2
```

Then add a site, such as `/etc/apache2/sites-available/rollcall.conf`, and turn it on with `sudo a2ensite rollcall`:

```apache
<VirtualHost *:443>
    ServerName rollcall.example.com

    SSLEngine on
    SSLCertificateFile    /etc/letsencrypt/live/rollcall.example.com/fullchain.pem
    SSLCertificateKeyFile /etc/letsencrypt/live/rollcall.example.com/privkey.pem

    ProxyPreserveHost On
    RequestHeader set X-Forwarded-Proto "https"
    # Backups to restore can be large; 0 means no limit.
    LimitRequestBody 0

    # Live updates: send each event on at once, and don't compress them.
    SetEnvIf Request_URI "/api/events" no-gzip
    ProxyPass        /api/events http://127.0.0.1:8080/api/events flushpackets=on timeout=3600
    ProxyPassReverse /api/events http://127.0.0.1:8080/api/events

    # The Spoolman API, for Klipper printers and apps: passes its WebSocket on.
    ProxyPass        /spoolman/ http://127.0.0.1:8080/spoolman/ upgrade=websocket timeout=3600
    ProxyPassReverse /spoolman/ http://127.0.0.1:8080/spoolman/

    # A Rollcall Connector's connection to Rollcall: passes its WebSocket on.
    ProxyPass        /api/connector/tunnel http://127.0.0.1:8080/api/connector/tunnel upgrade=websocket timeout=3600
    ProxyPassReverse /api/connector/tunnel http://127.0.0.1:8080/api/connector/tunnel

    ProxyPass        / http://127.0.0.1:8080/ timeout=3600
    ProxyPassReverse / http://127.0.0.1:8080/
</VirtualHost>

<VirtualHost *:80>
    ServerName rollcall.example.com
    Redirect permanent / https://rollcall.example.com/
</VirtualHost>
```

The `/api/events`, `/spoolman/` and `/api/connector/tunnel` lines must come before the `/` lines, because Apache uses the first `ProxyPass` that matches. `upgrade=websocket` needs Apache 2.4.47 or newer; on an older one, such as 2.4.37 on RHEL 8, leave it off (Apache won't start with it), and the Spoolman WebSocket and a Rollcall Connector's connection won't pass through. On RHEL, Rocky and Oracle Linux, the modules are on already in the `httpd` and `mod_ssl` packages, and the site goes in `/etc/httpd/conf.d/rollcall.conf`.

## 🔒 Caddy

Caddy gets a certificate by itself, sets the forwarded headers, sends live updates on at once and passes the Spoolman API's WebSocket on, so this is the whole `Caddyfile`:

```caddyfile
rollcall.example.com {
    reverse_proxy 127.0.0.1:8080
}
```

With Docker Compose, next to Rollcall:

```yaml
services:
  caddy:
    image: caddy:2
    restart: unless-stopped
    ports:
      - "80:80"
      - "443:443"
    volumes:
      - ./Caddyfile:/etc/caddy/Caddyfile:ro
      - caddy_data:/data

volumes:
  caddy_data:
```

Then use `reverse_proxy rollcall:8080` in the `Caddyfile`, and set `TRUSTED_PROXIES` on the `rollcall` service to the Compose network's range (see [tell Rollcall about the proxy](#-tell-rollcall-about-the-proxy)).

## 🚦 Traefik

Add labels to the `rollcall` service in Rollcall's `docker-compose.yml`. This assumes Traefik already has an entry point called `websecure` on port 443 and a certificate resolver called `letsencrypt`; change the names to match yours:

```yaml
services:
  rollcall:
    # ...the rest as in Installation, without "ports:"
    labels:
      - traefik.enable=true
      - traefik.http.routers.rollcall.rule=Host(`rollcall.example.com`)
      - traefik.http.routers.rollcall.entrypoints=websecure
      - traefik.http.routers.rollcall.tls.certresolver=letsencrypt
      - traefik.http.services.rollcall.loadbalancer.server.port=8080
    environment:
      PUBLIC_URL: https://rollcall.example.com
      # The range of the Docker network shared with Traefik.
      TRUSTED_PROXIES: 172.18.0.0/16
```

Rollcall and Traefik must share a Docker network. Traefik sets the forwarded headers, sends live updates on at once and passes WebSockets on by itself, and doesn't limit upload size unless you add a buffering middleware.

## 🔀 HAProxy

```haproxy
defaults
    mode http
    timeout connect 5s
    timeout client  1h
    timeout server  1h

frontend https
    bind :80
    bind :443 ssl crt /etc/haproxy/certs/rollcall.example.com.pem
    http-request redirect scheme https code 301 unless { ssl_fc }
    http-request set-header X-Forwarded-Proto https if { ssl_fc }
    option forwardfor
    use_backend rollcall if { hdr(host) -i rollcall.example.com }

backend rollcall
    server rollcall 127.0.0.1:8080
```

The `.pem` file holds the certificate chain followed by its private key. HAProxy passes the `Host` header and WebSockets through, and doesn't buffer live updates or limit upload size.

## ⛅ Cloudflare Tunnel

A tunnel needs no open ports. In the Cloudflare dashboard, under **Networks › Tunnels**, add a public hostname such as `rollcall.example.com` with the service `http://rollcall:8080` (or `http://localhost:8080` when `cloudflared` runs on the same machine as Rollcall). Cloudflare sets `X-Forwarded-Proto` and passes live updates and WebSockets through. For `TRUSTED_PROXIES`, the proxy is `cloudflared`: `127.0.0.1` when it runs on the same machine, or its Docker network's range.

On Cloudflare's free and Pro plans, uploads through Cloudflare are limited to 100 MB, which can stop a large backup restore or G-code upload. Restore a large backup from the server instead (see [backups](docker.md#-backups)).

## 🧭 A sub-path

To serve Rollcall at `https://example.com/rollcall/`, set `BASE_PATH=/rollcall` and have the proxy pass the whole path through, without removing `/rollcall` (see [a sub-path](configuration.md#-a-sub-path)). Keep the other settings from the examples above.

**nginx**:

```nginx
location /rollcall/ {
    proxy_pass http://127.0.0.1:8080;
    proxy_http_version 1.1;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
    proxy_read_timeout 1h;
    proxy_request_buffering off;
}
```

Write `proxy_pass` without a path after the port, so nginx passes `/rollcall/` on unchanged. For the [Spoolman API](printers.md#-spoolman-api)'s WebSocket, add a `location /rollcall/spoolman/` block like the one above with the two `Upgrade` and `Connection` lines from the [nginx](#-nginx) example, and the same `map`. A Rollcall Connector's connection is at `/rollcall/api/connector/tunnel` then: give it a block of its own in the same way, and in Apache a `ProxyPass` line with `upgrade=websocket` before the `/rollcall/` lines.

**Nginx Proxy Manager**: in the proxy host for `example.com`, add the block above under **Advanced › Custom Nginx Configuration**, with the container name or address in `proxy_pass`. A **Custom location** there replaces the path, so use the Advanced box instead. The `map` can't go in that box, so on a sub-path neither the Spoolman WebSocket nor a Rollcall Connector's connection passes through: point the printer at Rollcall directly, or give Rollcall its own name.

**Apache**:

```apache
SetEnvIf Request_URI "/rollcall/api/events" no-gzip
ProxyPass        /rollcall/api/events http://127.0.0.1:8080/rollcall/api/events flushpackets=on timeout=3600
ProxyPassReverse /rollcall/api/events http://127.0.0.1:8080/rollcall/api/events
ProxyPass        /rollcall/spoolman/ http://127.0.0.1:8080/rollcall/spoolman/ upgrade=websocket timeout=3600
ProxyPassReverse /rollcall/spoolman/ http://127.0.0.1:8080/rollcall/spoolman/
ProxyPass        /rollcall/ http://127.0.0.1:8080/rollcall/ timeout=3600
ProxyPassReverse /rollcall/ http://127.0.0.1:8080/rollcall/
```

**Caddy**: use `handle`, not `handle_path`, which removes the path:

```caddyfile
example.com {
    handle /rollcall* {
        reverse_proxy 127.0.0.1:8080
    }
}
```

**Traefik**: change the rule, and don't add a `StripPrefix` middleware:

```yaml
- traefik.http.routers.rollcall.rule=Host(`example.com`) && PathPrefix(`/rollcall`)
```

**HAProxy**:

```haproxy
use_backend rollcall if { hdr(host) -i example.com } { path_beg /rollcall }
```

## 🩺 If something doesn't work

- **Pages don't update by themselves**: the proxy is buffering `/api/events`, or closing it too soon. See [pages don't update by themselves](troubleshooting.md#-pages-dont-update-by-themselves).
- **Moonraker or Fluidd can't keep a connection to the Spoolman API**: the proxy doesn't pass WebSocket upgrades on for `/spoolman/`. Add the lines from your proxy's section above, or give the printer Rollcall's own address on your network.
- **A Rollcall Connector stays Not connected under Settings › Apps and printers**: the proxy doesn't pass WebSocket upgrades on for `/api/connector/tunnel`. Add the lines from your proxy's section above. The Rollcall Connector's page then usually says "What answered at Rollcall's address isn't Rollcall, or is a version without Rollcall Connectors."
- **The Rollcall Connector's page says "Something at Rollcall's address refused the Rollcall Connector before it reached Rollcall (401)."**: a sign-in in front of Rollcall stops the Rollcall Connector. Let `/api/connector` through it.
- **A photo, G-code or backup upload fails with `413`**: raise the proxy's upload limit, as in the examples.
- **You're signed out at once, or every page asks you to sign in**: a proxy in `TRUSTED_PROXIES` sets `X-Forwarded-Proto: https` for a page opened over plain `http://`, so the browser drops the secure sign-in cookie. Open the `https://` address, and redirect `http://` to it as the examples do.
- **Saving anything fails with "This request came from another site's page"**: the proxy changes the `Host` header, so Rollcall can't tell the page is its own. Pass `Host` through as the examples do, or set `PUBLIC_URL`. See [requests from other sites](configuration.md#-requests-from-other-sites).
- **"Too many failed sign-ins" for everyone at once**: Rollcall sees every visitor as the proxy. Set `TRUSTED_PROXIES`.
- **Links in notifications point at the wrong address**: set `PUBLIC_URL`.

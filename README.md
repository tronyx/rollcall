# 🧵 Rollcall

![Rollcall logo](frontend/static/logo.svg)

[![Tests](https://img.shields.io/github/actions/workflow/status/tronyx/rollcall/tests.yml?branch=develop&label=tests)](https://github.com/tronyx/rollcall/actions/workflows/tests.yml?query=branch%3Adevelop)
[![Databases](https://img.shields.io/badge/database-PostgreSQL%20%7C%20SQLite%20%7C%20MySQL%2FMariaDB-blue)](docs/configuration.md#%EF%B8%8F-the-database)
[![Docker pulls](https://img.shields.io/docker/pulls/tronyx/rollcall?label=docker%20pulls)](https://hub.docker.com/r/tronyx/rollcall)
[![Image size (amd64)](https://img.shields.io/docker/image-size/tronyx/rollcall/latest?arch=amd64&label=image%20size%20amd64)](https://hub.docker.com/r/tronyx/rollcall/tags?name=latest)
[![Image size (arm64)](https://img.shields.io/docker/image-size/tronyx/rollcall/latest?arch=arm64&label=image%20size%20arm64)](https://hub.docker.com/r/tronyx/rollcall/tags?name=latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-green)](LICENSE.md)

Rollcall is a self-hosted home for your 3D printing: the filament you own, the prints you make with it, and the models you print. It keeps track of every spool, how much is left, where it lives, and the settings that print it well.

Add a spool by pasting a store link, searching the community catalogs, taking a photo of its label for the AI to read, scanning its barcode or pasting an order email. Connect your Bambu Lab, Klipper, Prusa or OctoPrint printers, and each print is taken off the spool it used, with what it cost in filament and power. Rollcall tells you when a spool runs low, needs drying or should be reordered, prints QR labels and writes NFC tags, and shares locations with the other people in your workshop.

It runs as one Docker image or a plain service, on PostgreSQL, MySQL/MariaDB or SQLite, with scheduled backups, notifications, Home Assistant sensors and an API.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/dashboard-dark.png">
  <img src="docs/images/dashboard.png" alt="The Rollcall dashboard">
</picture>

> [!WARNING]
> This is beta software. Until 1.0, things may still change between releases. Keep [backups](docs/docker.md#-backups) of anything you care about.

## ✨ Features

### Your inventory

- **Spools**: brand, material, color, weights, spool or refill, location, status (sealed, active, drying, empty, archived), how you got it (bought or gifted, when, where from, price, discount), photos, notes and your own custom fields.
- **Several spools, one entry**: `3 × 1 kg` of the same filament is one entry with the combined weight left. **Take one out** gives a spool its own entry when you open or dry it, and duplicates are spotted and merged.
- **Weights**: `−10g`, `−50g`, **Log print**, scale weigh-ins and **Set remaining**, with undo and the full history. Empty spool weights for common brands and your reusable spools are built in, and metres left come from the density.
- **Dashboard**: card or list view, search, filters by material, brand, color, location and your fields, starred spools, low-stock alerts, a reorder list that also knows which filaments run out soon at the pace you use them, and bulk changes to many spools at once.
- **Locations**: dry boxes, shelves and AMS slots, nested inside each other with how many spools each holds. Add many at once, and share one with other accounts to view or edit.
- **Drying and humidity**: each material says how long an open spool stays dry, and a spool past it gets a **needs drying** tag. Log hygrometer readings with a trend line, for a spool or for a whole dry box, and keep drying runs with a timer that puts the spool back when it's done.
- **Filament details**: the maker's temperatures, abrasive materials flagged against printers without a hardened nozzle, the HueForge TD value, and colors from your stock that go with a spool. Add your own materials next to the ones Rollcall comes with, and give a filament a finish (silk, matte, translucent, sparkle and more) and up to eight colors, which its swatch shows.

### Adding spools

- **Paste a link**: Rollcall reads the product page (Shopify stores, schema.org data, Amazon pages, spec tables) and fills in the form. An optional AI step, a model on your own server or Claude, fills the gaps. See [Link parser](docs/link-parser.md).
- **Community catalog**: search the [Open Filament Database](https://openfilamentdatabase.org/) and [SpoolmanDB](https://github.com/Donkie/SpoolmanDB), over 20,000 colors together.
- **Read a label**: take a photo of a spool's label or box, and the AI step (Claude, or a vision model on your own server) reads the brand, material, color, temperatures and lot number. Rollcall offers the matching catalog records first, and adds a new filament from the label when none fits. See [Reading a label](docs/usage.md#-reading-a-label).
- **Order emails**: paste an order confirmation and add everything in it at once, with quantities and prices.
- **Barcodes**: a USB or Bluetooth scanner, or a phone's camera. Scan a new box to add its spool, and the barcode is linked to that filament, so the next box of it is a scan and a save.
- **Spreadsheets**: import and export your spools as CSV, and export a HueForge filament library.

### Labels and tags

- **QR labels**: one spool or a whole sheet, for label printers or paper, in the standard design or your own from the label designer. Scanning one opens the spool.
- **NFC tags**: write a spool to a sticker in the [OpenSpool](https://openspool.io/) format for a printer's reader, or as a link a phone opens with a tap. A tag on a location shows what's there and moves a spool into it.

### Printing

- **Prints from your printers**: Rollcall connects to Bambu Lab (over MQTT, with AMS RFID tags, humidity and faults), Klipper (Moonraker), Prusa (PrusaLink) and OctoPrint printers on your network and logs each print from the spool in the slot it used. A print whose file the printer doesn't share waits for you to enter its grams, with an estimate from the AMS when it has one.
- **Prints from your slicer**: OrcaSlicer and Bambu Studio send each print's grams through a small script, and Rollcall remembers which spool each slicer preset means, per color.
- **The Prints page**: pick spools, add or remove filaments, mark failed prints, print again, and group prints into projects with planned filament and how much you're short.
- **Costs**: what each print cost in filament and in power, from your spools' prices, each printer's watts and your electricity rate.
- **Tuned settings**: the temperatures, flow ratio, pressure advance, retraction and more that work for each filament on each printer, exported as OrcaSlicer or Bambu Studio presets.
- **Printers and equipment**: your printers, and the nozzles, AMS units, dryers, build plates, tools and spares for each, with print hours and grams counted for what's on a printer and a badge when it's due for replacement, plus a full-screen wall view of the printers and their spools.

### Models

- **Model library**: STL, 3MF, OBJ and STEP files with a 3D view, pictures, designer, license, tags and parts, from uploads or a folder Rollcall scans, with search, duplicate finding and ZIP downloads.
- **Ready to print**: a model's page lists the filament it needs from its sliced 3MF, whether you have each one in stock, and what it costs, and opens the file in Bambu Studio or OrcaSlicer. Prints link to their model by name.

### Keeping track

- **Stats**: prints, filament used, cost and failed-print waste by month, material, brand, printer and project, and a share image of your stock.
- **Activity**: who added, changed, moved, weighed or printed with what.
- **Notifications**: low stock, prints that finished, failed or wait for a spool, printers that go offline or report an error, damp filament, drying, failed backups and more, picked per channel, through ntfy, Home Assistant, email, Slack, Discord, Telegram, Pushover, Gotify or a signed webhook.
- **Home Assistant and AI assistants**: sensors over MQTT with discovery (TLS too), humidity sensors and scales read from MQTT topics, a scale endpoint, Prometheus metrics, and an MCP server so an assistant such as Claude can answer questions about your inventory.
- **Live updates**: open pages update themselves when something changes in another tab, on your phone, or in a shared location.

### Running it

- **Accounts**: each account has its own inventory. The first account is the admin, who decides whether people can register and what each account may do: admin, member, or view only. API tokens let scripts sign in, each limited to reading, to reading and writing, or to everything its account can do, and with a last day if you want one.
- **Backups**: scheduled and on-demand, of everything including photos and uploaded models, restorable on any supported database. Each one is checked by restoring it on the side, and can be encrypted with a password and copied to S3-compatible storage.
- **One container, or none**: one image for `amd64` and `arm64`, or a service on Linux or FreeBSD [without Docker](docs/native-install.md). Serve it under a sub-path, run it as your own user with `PUID` and `PGID`, and read passwords from Docker secrets.
- **Your choice of database**: PostgreSQL, MySQL or MariaDB, or SQLite with no database server at all. See [the database](docs/configuration.md#%EF%B8%8F-the-database).
- **Themes and shortcuts**: Rollcall's orange or a printer maker's colors, light or dark, and keyboard shortcuts (`?` lists them).
- **Updates**: admins are told when a newer release or preview is out, and **Settings › About Rollcall** shows the version, build, Docker tags and the software it is built with.

### A look around

| Prints logged straight from the printers | What a model takes, and whether you have it |
| :---: | :---: |
| ![Prints logged by two connected printers, each filament taken from a spool](docs/images/prints.png) | ![A model's page with its 3D view and what it takes to print](docs/images/model-page.png) |
| **Stats by month, material, brand and printer** | **Activity: who printed with or changed what** |
| ![The Stats page](docs/images/stats.png) | ![The Activity page](docs/images/activity.png) |

## 🚀 Quick start

### 🐳 With Docker

The image is on Docker Hub as `tronyx/rollcall` and on GitHub as `ghcr.io/tronyx/rollcall`, for `amd64` and `arm64`. [Installation](docs/installation.md#-with-docker-compose) has a complete `docker-compose.yml` for each database. Then:

```bash
docker compose up -d
```

Open <http://localhost:8080> and create the first account, which is the admin. Rollcall sets up its database tables when it starts.

### 🖥️ Without Docker

On Linux (x86_64 or aarch64, any distribution with systemd) or FreeBSD, download Rollcall from [Releases](https://github.com/tronyx/rollcall/releases), unpack it, and run its install script:

```bash
curl -fLO https://github.com/tronyx/rollcall/releases/latest/download/rollcall-linux-x86_64.tar.gz
tar -xzf rollcall-linux-x86_64.tar.gz && cd rollcall-linux-x86_64
sudo ./install.sh
```

It sets Rollcall up as a service on port 8080 with SQLite. [Installing without Docker](docs/native-install.md) covers each system, PostgreSQL and MySQL/MariaDB, upgrades, and FreeBSD.

### 🛠️ From source

You need Rust (stable), Node.js 26, and Docker for the database.

```bash
git clone https://github.com/tronyx/rollcall.git
cd rollcall
docker compose up -d db
cp .env.example backend/.env

cd backend && cargo run          # API on :8080
cd frontend && npm install && npm run dev   # web interface on :5173, in a second terminal
```

[Installation](docs/installation.md) has the details and sample data.

## 📖 Documentation

| Page | Contents |
| --- | --- |
| [📦 Installation](docs/installation.md) | Requirements, running Rollcall with Docker Compose, and building it from source |
| [🚀 Usage](docs/usage.md) | Accounts and sharing, adding spools, weights, barcodes, QR labels and NFC tags (OpenSpool or links), tuned settings, prints from your printer or slicer, stats, equipment, the model library, settings, and the API |
| [🖥️ Installing without Docker](docs/native-install.md) | Running Rollcall as a service on Linux (Debian, Ubuntu, RHEL, Oracle Linux and others) or FreeBSD, with each database |
| [🐳 Docker](docs/docker.md) | The images, their tags, the database volume, updates, and backups |
| [⚙️ Configuration](docs/configuration.md) | Every environment variable |
| [📡 Webhooks, MQTT and metrics](docs/metrics-and-webhooks.md) | The body of each webhook and how to check its signature, the MQTT topics Rollcall publishes and reads, and the Prometheus metrics |
| [🔀 Reverse proxy](docs/reverse-proxy.md) | HTTPS and your own address with nginx, Nginx Proxy Manager, Apache, Caddy, Traefik, HAProxy or Cloudflare Tunnel, and under a sub-path |
| [🔗 Link parser](docs/link-parser.md) | How Rollcall reads a product page, and what it does when a store blocks it |
| [🏗️ Architecture](docs/architecture.md) | The stack, the repository layout, and the data model |
| [🧪 How it is tested](docs/testing.md) | The tests, and the checks that GitHub runs on each change |
| [🩺 Troubleshooting](docs/troubleshooting.md) | Common problems, and what to do |

## 🤝 Contributing

You can send bug reports, ideas, and pull requests. The [contributing guide](.github/CONTRIBUTING.md) tells you how. Branch from `develop` and open your pull request into `develop`. Do not open an issue to report a security vulnerability, because issues are public. Use the procedure in the [security policy](.github/SECURITY.md) instead. The [changelog](CHANGELOG.md) lists the changes in each release.

## 💖 Sponsoring

Rollcall is free, and everything in it is available to everyone. If it's useful to you and you'd like to support it, you can [sponsor @tronyx on GitHub](https://github.com/sponsors/tronyx). [Sponsoring Rollcall](.github/SPONSORS.md) says where the money goes and the other ways to help.

## 🤖 A note on how this was built

Rollcall was largely written with [Claude](https://claude.ai), Anthropic's AI coding assistant. I described what I needed, directed the design, and asked for changes across many iterations rather than writing most of the code by hand. The backend has API tests against real PostgreSQL 18, SQLite, MariaDB and MySQL databases and parser tests on saved product pages, and every change runs them, plus a build and test of the Docker image, before it lands.

I'd rather say that plainly than let it pass as fully hand-written. There's a lot of AI-generated code floating around that hasn't been reviewed or tested and ends up breaking people's setups, and I don't want this to be mistaken for that. If something looks off, please [open an issue](https://github.com/tronyx/rollcall/issues).

## 📄 License

The license is MIT. See [LICENSE.md](LICENSE.md).

The community filament catalog is the [Open Filament Database](https://openfilamentdatabase.org/), © OpenFilamentCollective, and [SpoolmanDB](https://github.com/Donkie/SpoolmanDB), © Donkie, both under the MIT license. Rollcall downloads them when it runs and doesn't include a copy.

# 🧵 Rollcall

![Rollcall logo](frontend/static/logo.svg)

[![Tests](https://img.shields.io/github/actions/workflow/status/tronyx/rollcall/tests.yml?branch=develop&label=tests)](https://github.com/tronyx/rollcall/actions/workflows/tests.yml?query=branch%3Adevelop)
[![Databases](https://img.shields.io/badge/database-PostgreSQL%20%7C%20SQLite%20%7C%20MySQL%2FMariaDB-blue)](docs/configuration.md#%EF%B8%8F-the-database)
[![Docker pulls](https://img.shields.io/docker/pulls/tronyx/rollcall?label=docker%20pulls)](https://hub.docker.com/r/tronyx/rollcall)
[![Image size (amd64)](https://img.shields.io/docker/image-size/tronyx/rollcall/latest?arch=amd64&label=image%20size%20amd64)](https://hub.docker.com/r/tronyx/rollcall/tags?name=latest)
[![Image size (arm64)](https://img.shields.io/docker/image-size/tronyx/rollcall/latest?arch=arm64&label=image%20size%20arm64)](https://hub.docker.com/r/tronyx/rollcall/tags?name=latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-green)](LICENSE.md)

Rollcall is a self-hosted inventory for 3D printer filament. It tracks every spool, how much is left, where it lives, and the print settings that work for you.

Paste an Amazon or manufacturer link, and Rollcall fills in the brand, material, color, and recommended temperatures. You check the form and save it.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/dashboard-dark.png">
  <img src="docs/images/dashboard.png" alt="The Rollcall dashboard">
</picture>

> [!WARNING]
> This is beta software. It is new, and the database layout may still change before the first release. Keep [backups](docs/docker.md#-backups) of anything you care about.

## ✨ Features

- 📦 **Inventory**: brand, material, color swatch, weights, spool or refill, how you got it (bought or gifted, when, where from, price, and any discount), storage location (dry box, AMS slot), and status (sealed, active, drying, empty, archived).
- 🔢 **Several spools, one entry**: track `2 × 1 kg` of the same filament as one entry with the combined weight left. Rollcall spots duplicate entries and merges them.
- ⚖️ **Quick weight updates**: `−10g`, `−50g`, and **Log print** buttons on every spool, with undo, and scale weigh-ins on the spool page. Every change is logged.
- 📚 **Community catalog**: search the [Open Filament Database](https://openfilamentdatabase.org/) and [SpoolmanDB](https://github.com/Donkie/SpoolmanDB), over 20,000 colors together, when you add a spool, and the form fills itself in.
- 🏷️ **QR labels**: print a label for one spool or a whole sheet, for label printers or paper, in the standard design or your own from the label designer. Scanning one opens that spool's page.
- 📶 **NFC tags**: write a spool to an NFC sticker in the [OpenSpool](https://openspool.io/) format for your printer's OpenSpool reader, or as a link any phone opens with a tap.
- 🧩 **Custom fields**: add your own fields to spools, such as the dryer you use, and filter by them.
- 🔄 **Live updates**: open pages update themselves when something changes in another tab, on your phone, or in a shared location.
- 💾 **Backups**: scheduled and on-demand backups of everything, restorable on any supported database, plus CSV export and import of your spools.
- 🎯 **Tuned settings**: save the temperatures, flow ratio, pressure advance, retraction and more that work for each filament on each printer, next to the maker's values, and export them as OrcaSlicer or Bambu Studio filament presets.
- 💧 **Humidity log**: record hygrometer readings for each spool, with a dry, OK, or humid tag and a trend line.
- 🧰 **Printers and equipment**: add your printers, then the nozzles, AMS units, dryers, build plates, tools, and spares for each one, with brand, quantity, and how you got them, filtered by brand and printer.
- 📷 **Photos**: add your own photos to spools, filaments, equipment, and accessories, with captions.
- 🧾 **Print logging**: Rollcall connects to Bambu Lab, Klipper (Moonraker) and Prusa (PrusaLink) printers on your network and takes each print's filament off the spool in the slot or on the tool it used, even for a print stopped partway. For other printers, OrcaSlicer and Bambu Studio send each print's filament use through a small script.
- 🧊 **Model library**: keep your STL, 3MF, OBJ and STEP files with a 3D view, pictures, designer, license, tags and parts, from uploads or a folder Rollcall scans, with search, duplicate finding and one-click ZIP downloads.
- 🧵 **Spool page**: the full weight history, and editing of the spool and its filament.
- 🔐 **Accounts**: each account has its own inventory, and you can share a location with other accounts to view, or to edit and add spools. Sign in with a username and password. The first account is the admin, who decides whether people can register and manages the others. API tokens let scripts, such as the print logger, sign in.
- ⚙️ **Settings**: your locations, the low-stock threshold, and the default currency.
- 🔗 **Link parser**: reads Shopify stores, schema.org data, Amazon pages, spec tables, and the page text. A blocked page still gives you a partly filled form. An optional AI step fills the remaining gaps: a free model on your own server (such as Ollama) or Claude with your API key, picked in Settings. See [Link parser](docs/link-parser.md).
- 🖨️ **Print profiles**: the manufacturer's temperature ranges stored with each filament, and the HueForge TD value.
- 📊 **Dashboard**: spool count, kilograms left, low-stock alerts (under 200 g by default), and search and filters by material, brand, color, and location.
- 🐳 **One container, or none**: the server and the web interface in one image for `amd64` and `arm64`, or installed as a service on Linux or FreeBSD [without Docker](docs/native-install.md). Serve it under a sub-path such as `/rollcall`, run it as your own user with `PUID` and `PGID`, and read passwords from Docker secrets.
- 🗄️ **Your choice of database**: PostgreSQL, MySQL or MariaDB, or SQLite with no database server at all. See [the database](docs/configuration.md#%EF%B8%8F-the-database).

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
curl -fLO https://github.com/tronyx/rollcall/releases/download/develop-build/rollcall-linux-x86_64.tar.gz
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
| [🚀 Usage](docs/usage.md) | Accounts and sharing, adding spools, weights, QR labels and NFC tags (OpenSpool or links), tuned settings, prints from your printer or slicer, equipment, settings, and the API |
| [🖥️ Installing without Docker](docs/native-install.md) | Running Rollcall as a service on Linux (Debian, Ubuntu, RHEL, Oracle Linux and others) or FreeBSD, with each database |
| [🐳 Docker](docs/docker.md) | The images, their tags, the database volume, updates, and backups |
| [⚙️ Configuration](docs/configuration.md) | Every environment variable |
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

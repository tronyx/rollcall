# 🧵 Rollcall

![Rollcall logo](frontend/static/logo.svg)

[![Tests](https://img.shields.io/github/actions/workflow/status/tronyx/rollcall/tests.yml?branch=develop&label=tests)](https://github.com/tronyx/rollcall/actions/workflows/tests.yml?query=branch%3Adevelop)
[![Docker pulls](https://img.shields.io/docker/pulls/tronyx/rollcall?logo=docker&label=pulls)](https://hub.docker.com/r/tronyx/rollcall)
[![Docker stars](https://img.shields.io/docker/stars/tronyx/rollcall?logo=docker&label=stars)](https://hub.docker.com/r/tronyx/rollcall)
[![amd64 image](https://img.shields.io/docker/image-size/tronyx/rollcall/latest?arch=amd64&logo=docker&label=amd64%20image)](https://hub.docker.com/r/tronyx/rollcall/tags?name=latest)
[![arm64 image](https://img.shields.io/docker/image-size/tronyx/rollcall/latest?arch=arm64&logo=docker&label=arm64%20image)](https://hub.docker.com/r/tronyx/rollcall/tags?name=latest)
[![License: AGPL v3](https://img.shields.io/badge/license-AGPL--3.0-blue)](LICENSE.md)

🌐 [rollcallapp.dev](https://rollcallapp.dev) · 📖 [Documentation](https://docs.rollcallapp.dev/)

Rollcall is a self-hosted home for your 3D printing: the filament you own, the prints you make with it, and the models you print. It keeps track of every spool, how much is left, where it lives, and the settings that print it well.

Add a spool by pasting a store link, searching the community catalogs, taking a photo of its label for Rollcall to read, scanning its barcode or pasting an order email. Connect your Bambu Lab, Klipper, Prusa or OctoPrint printers, add the slicer script where a printer doesn't share its grams, and each print is taken off the spool it used, with what it cost in filament and power. Rollcall tells you when a spool runs low, needs drying or should be reordered, prints QR labels and writes NFC tags, and shares locations with the other people in your workshop.

It runs as one Docker image, a plain service or [an app for Windows](docs/windows.md), on PostgreSQL, MySQL/MariaDB or SQLite, with scheduled backups, notifications, Home Assistant sensors and an API.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/dashboard-dark.png">
  <img src="docs/images/dashboard.png" alt="The Rollcall dashboard">
</picture>

> [!WARNING]
> This is beta software. Until 1.0, things may still change between releases. Keep [backups](docs/docker.md#-backups) of anything you care about.

## ✨ Highlights

- **Add spools fast**: paste a store link, search the [Open Filament Database](https://openfilamentdatabase.org/), [SpoolmanDB](https://github.com/Donkie/SpoolmanDB) and the [Rollcall Filament Database](https://github.com/tronyx/rollcalldb) (and share a filament they're missing), photograph the label for Rollcall to read (with an AI step to fill any gaps, if you like), scan a barcode, or paste an order email. Coming from Spoolman or OctoPrint's SpoolManager? Bring your spools over with their export file.
- **Prints logged by your printers**: Bambu Lab, Klipper, Prusa and OctoPrint printers on your network log each print with the spool in the slot it used. OrcaSlicer and Bambu Studio send the grams through a small script, which Bambu Lab printers need. Klipper printers, the Snapmaker U1 and the SpoolPainter and SpoolSense apps can also use Rollcall as their [Spoolman server](docs/printers.md#-spoolman-api).
- **What it all costs**: filament and power for each print, stats by month, material, brand, printer and project, what you paid for a filament before, and totals in several currencies added up at the day's exchange rates. Weigh a spool before and after a few prints to see how close the slicer's grams are to your scale's.
- **Never run out**: low-stock alerts, a reorder list that knows what runs out soon at the pace you print, and a warning when nozzles, plates or other spares run low.
- **Stocktake and maintenance**: walk up to a shelf and scan each spool to check that Rollcall's records match it, and keep each printer's maintenance jobs, with a log of what was done.
- **Dry filament**: a **needs drying** tag when an open spool has been out too long, humidity readings, and your dryers slot by slot, with a timer for each spool, also on the wall view and in Home Assistant.
- **Labels and tags**: QR labels from your own designs, and NFC tags in the [OpenSpool](https://openspool.io/) format. Link tags you already have by their serial number, and match one another app wrote to your spools.
- **Model library**: your STL, 3MF, OBJ and STEP files in 3D, with the filament each model needs and whether you have it, which of your printers each fits on, and a print queue for what's next.
- **A shop for what you sell**: optional orders and customers, with Etsy orders coming in by themselves, prints counted toward each order, which pays only its share of a plate, what you made, and invoices to print.
- **Tuned settings**: what prints well for each filament on each printer, exported as slicer presets.
- **Notifications and Home Assistant**: alerts through ntfy, email, Discord, Telegram and more, MQTT sensors, and an MCP server for AI assistants.
- **Yours to run**: accounts with roles, shared locations, PostgreSQL, MySQL/MariaDB or SQLite, and backups that are checked, encrypted and copied off-site if you like.

The [full feature list](docs/features.md) has everything, and the [tour of the app](docs/tour.md) shows each page.

## 🚀 Quick start

The image is on Docker Hub as `tronyx/rollcall` and on GitHub as `ghcr.io/tronyx/rollcall`, for `amd64` and `arm64`. [Installation](docs/installation.md#-with-docker-compose) has a complete `docker-compose.yml` for each database. Then:

```bash
docker compose up -d
```

Open <http://localhost:8080> and create the first account, which is the admin, with the setup code from `docker compose logs rollcall`. Rollcall sets up its database tables when it starts.

Without Docker, Rollcall runs on a Windows PC with [an installer](docs/windows.md), or as a service on [Linux or FreeBSD](docs/native-install.md). To build it yourself, see [From source](docs/installation.md#-from-source).

If Rollcall isn't on the same network as your printers, the [Rollcall Connector](docs/connector.md) lets it reach them. It runs in Docker or as [an app for Windows](docs/connector.md#-on-windows).

## 📖 Documentation

| Page | Contents |
| --- | --- |
| [✨ Features](docs/features.md) | Everything Rollcall does |
| [🧭 Tour of the app](docs/tour.md) | Each page, with screenshots |
| [📦 Installation](docs/installation.md) | Docker Compose, other databases, and building from source |
| [🪟 Rollcall on Windows](docs/windows.md) | An installer for your PC, and using it from your phone at home |
| [🖥️ Installing without Docker](docs/native-install.md) | A service on Linux or FreeBSD |
| [🏠 The Rollcall Connector](docs/connector.md) | Reaching your printers from a Rollcall on another network, with Docker or the Windows app |
| [🚀 Usage](docs/usage.md) | How each part of Rollcall works, and the API |
| [🐳 Docker](docs/docker.md) | Images, tags, volumes, updates and backups |
| [⚙️ Configuration](docs/configuration.md) | Every environment variable |
| [🔀 Reverse proxy](docs/reverse-proxy.md) | HTTPS, your own address, and sub-paths |
| [🩺 Troubleshooting](docs/troubleshooting.md) | Common problems, and what to do |

The same pages are on the [documentation site](https://docs.rollcallapp.dev/), and [rollcallapp.dev](https://rollcallapp.dev) is Rollcall's website. [All documentation](docs/README.md) also covers webhooks and metrics, the link parser, the architecture and how it is tested.

## 🤝 Contributing

You can send bug reports, ideas, and pull requests. The [contributing guide](.github/CONTRIBUTING.md) tells you how. Branch from `develop` and open your pull request into `develop`. Do not open an issue to report a security vulnerability, because issues are public. Use the procedure in the [security policy](.github/SECURITY.md) instead. The [changelog](CHANGELOG.md) lists the changes in each release.

## 💖 Sponsoring

Rollcall is free, and everything in it is available to everyone. If it's useful to you and you'd like to support it, you can [sponsor @tronyx on GitHub](https://github.com/sponsors/tronyx) or [leave a tip on Ko-fi](https://ko-fi.com/tronyx). [Sponsoring Rollcall](.github/SPONSORS.md) says where the money goes and the other ways to help.

## 🤖 A note on how this was built

Rollcall was largely written with [Claude](https://claude.ai), Anthropic's AI coding assistant. I described what I needed, directed the design, and asked for changes across many iterations rather than writing most of the code by hand. The backend has API tests against real PostgreSQL 18, SQLite, MariaDB and MySQL databases and parser tests on saved product pages, and every change runs them, plus a build and test of the Docker image, before it lands.

I'd rather say that plainly than let it pass as fully hand-written. There's a lot of AI-generated code floating around that hasn't been reviewed or tested and ends up breaking people's setups, and I don't want this to be mistaken for that. If something looks off, please [open an issue](https://github.com/tronyx/rollcall/issues).

## 📄 License

Rollcall is © 2026 tronyx, licensed under the [GNU Affero General Public License](LICENSE.md), version 3 or (at your option) any later version. You can use, change and share it freely. If you share a changed version, or run one as a service that other people use, you have to make your changes available under the same license.

Releases up to 0.4.0 came out under the MIT license, and copies of those stay under it.

The Rollcall name and logo aren't covered by the license. Forks are welcome, but please give yours a name and logo of its own.

The community filament catalog is the [Open Filament Database](https://openfilamentdatabase.org/), © OpenFilamentCollective, [SpoolmanDB](https://github.com/Donkie/SpoolmanDB), © Donkie, and the [Rollcall Filament Database](https://github.com/tronyx/rollcalldb), © tronyx, all under the MIT license. Rollcall downloads them when it runs and doesn't include a copy, apart from which slicer presets the Open Filament Database links to a filament.

Slicer profiles are filled in from the filament presets of [Bambu Studio](https://github.com/bambulab/BambuStudio), © Bambu Lab, and [OrcaSlicer](https://github.com/OrcaSlicer/OrcaSlicer), © its contributors, both under the GNU Affero General Public License, version 3. Rollcall includes [a copy of their values](frontend/src/lib/slicer-data/README.md).

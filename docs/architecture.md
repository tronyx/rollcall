# 🧱 Architecture

[← All documentation](README.md)

Self-hosted 3D printer filament inventory, with accounts: each account has its own inventory, and locations can be shared between accounts.

## 🧱 Stack decisions

| Area | Choice | Why |
| --- | --- | --- |
| Backend | Rust, `axum` 0.8, `tokio`, `serde`, `tower-http` (CORS, tracing, compression) | Small binary, low memory on a home server or Pi |
| DB access | `sqlx` with the PostgreSQL, SQLite and MySQL drivers, behind `db::Db` | One set of queries for every database; checked by running the API tests on each in CI |
| Database | PostgreSQL 18, SQLite, or MySQL 8.0+/MariaDB 10.6+, picked by `DATABASE_URL` | PostgreSQL for a server; SQLite for one container with nothing else to run; MySQL/MariaDB where one already runs |
| Scraping | `reqwest` (rustls) + `scraper` | Pure Rust, no OpenSSL headaches in Docker |
| Frontend | SvelteKit 3 + Svelte 5 (runes) + TypeScript 6 + Tailwind 4 + Vite 8, `adapter-static` SPA | Built to static files and served by the Rust binary, so deployment is one container plus a database (or none, with SQLite) |
| Errors | `thiserror` for domain errors, a single `AppError` mapped to JSON responses | Consistent `{ "error": { "code", "message" } }` |
| Config | env vars via `dotenvy` + a typed `Config` struct | `DATABASE_URL`, `BIND_ADDR`, `STATIC_DIR`, `BASE_PATH`, scraper settings, optional `ANTHROPIC_API_KEY`; any of them from a file with `NAME_FILE` |

During development the SvelteKit dev server (port 5173) proxies `/api` to the backend (port 8080).

## 🔗 URL parser strategy

`POST /api/filaments/parse-url` runs extractors from most to least trustworthy and fills each field from the first one that finds it. It never fails because data is missing; it returns partial data, the list of missing fields, the source of every field, and plain-language warnings.

1. **Safety check**: http(s) only; hosts that resolve to private, loopback or link-local addresses are refused (and redirects to private IP literals). A host that can't be resolved skips the fetch and falls back to URL hints.
2. **Fetch**: browser-like user agent, 12 s timeout, 4 MB cap, 5 redirects. Captcha and access-denied pages (Amazon robot check, Cloudflare challenge, 403/429/503) are flagged as `blocked`.
3. **Shopify product JSON**: stores on Shopify (Polymaker, eSUN, HATCHBOX and many more) serve `/products/<handle>.js`, which gives vendor, title, the selected `?variant=` color, price and description.
4. **schema.org JSON-LD** `Product` (including `@graph`, `additionalProperty`).
5. **Site adapters**: Amazon (title, byline brand, overview and tech-spec tables, bullets, hi-res image, price).
6. **Generic spec tables**: `<table>` rows, `<dl>` lists and "Key: Value" bullets.
7. **OpenGraph and meta tags**.
8. **Title regex**: brand, material, color phrase ("Galaxy Blue"), weight, diameter.
9. **Visible page text regex** (scripts and styles excluded): temperature ranges, speeds, drying conditions.
10. **Optional AI pass** with structured output, Claude or an OpenAI-compatible local model as picked in **Settings › AI** (or `ANTHROPIC_API_KEY`), only when essentials are still missing. It only fills gaps. The prompt lists the material codes from the `materials` table.
11. **URL hints**: brand from the store domain, material and color from the slug.
12. **Derived**: swatch hex from the color name, finish from the product and color names, canonical brand spelling, product name from a short title.

The frontend highlights fields that came from guesses (amber) or were not found (red). Nothing is saved until the user confirms.

## 📁 Repository layout

```text
rollcall/
├── .github/
│   ├── workflows/
│   │   ├── tests.yml            # lint, backend, frontend, the Rollcall Connector's page, Docker images (amd64 + arm64), native downloads, publish
│   │   ├── scan.yml             # midweek Trivy scan of the published images
│   │   ├── sync-develop.yml     # fast-forwards develop after a merge into main
│   │   ├── docs.yml             # builds the docs site (MkDocs) and publishes it on GitHub Pages
│   │   ├── preview-cleanup.yml  # removes a preview-<name> image tag when its preview/ branch is deleted
│   │   └── dockerhub-description.yml
│   ├── scripts/                 # test-native-install.sh, test-windows-installer.ps1, test-rollcall-service.ps1, test-rollcall-installer.ps1
│   ├── mkdocs/                  # the docs site's hooks (GitHub-style anchors) and requirements
│   ├── ISSUE_TEMPLATE/          # bug report and feature request forms
│   └── CONTRIBUTING.md, SECURITY.md, SPONSORS.md, CODE_OF_CONDUCT.md, FUNDING.yml, dependabot.yml
├── backend/
│   ├── Cargo.toml               # Rollcall's crate, and the workspace of all six: Rollcall (.), link, connector, connector-tray, windows-app and windows-tray
│   ├── link/                    # rollcall-link: what Rollcall and the Rollcall Connector share: the tunnel's protocol, finding printers, TLS to a printer, the setup and pairing codes
│   ├── connector/               # rollcall-connector: the Rollcall Connector, which holds a tunnel to Rollcall and connects only to the printers on its list; its page's server in src/web/
│   ├── connector-tray/          # rollcall-connector-tray: the Rollcall Connector as an app for Windows, with an icon near the clock and the page built in
│   ├── windows-app/             # rollcall-windows-app: what the programs for Windows share: the icon, one running app at a time, starting at sign-in
│   ├── windows-tray/            # rollcall-windows-tray: Rollcall's icon near the clock on Windows
│   ├── migrations/
│   │   ├── postgres/            # numbered migrations, applied in order
│   │   ├── sqlite/              # the same changes for SQLite
│   │   └── mysql/               # the same changes for MySQL/MariaDB
│   ├── src/
│   │   ├── main.rs              # boot: config, tracing, pool, migrate, serve; stops on SIGTERM or Ctrl-C, within about 6 seconds
│   │   ├── config.rs            # env vars (or NAME_FILE), BASE_PATH
│   │   ├── web.rs               # the built frontend, served from memory with BASE_PATH filled in
│   │   ├── db.rs                # Db (one pool per backend), queries and their values, migrations
│   │   ├── error.rs             # AppError -> IntoResponse
│   │   ├── catalog/             # the Open Filament Database, SpoolmanDB and the Rollcall Filament Database (with its corrections): download, cache, merged in-memory search (one file per feed, plus search.rs and cache.rs)
│   │   ├── backup.rs            # backups: every table and photo in a zip, restorable on any database
│   │   ├── backup/
│   │   │   ├── tables.rs        # every table and column a backup holds, and what it leaves out on purpose
│   │   │   ├── values.rs        # a value to JSON and back, for each kind of column
│   │   │   ├── make.rs          # making a backup: reads the tables as of one moment, writes the zip; listing and pruning
│   │   │   ├── restore.rs       # restoring: unlocks and reads a backup, checks it in full, puts rows and files back
│   │   │   ├── stream.rs        # restoring a backup a row at a time, without reading its data into memory whole
│   │   │   ├── schedule.rs      # the backup settings, the schedule, and what happens after a backup is written
│   │   │   ├── check.rs         # the restore check: reads a backup back and restores it into a throwaway SQLite database
│   │   │   ├── crypt.rs         # password-protected backups: Argon2id, ChaCha20-Poly1305 in chunks, readable in place
│   │   │   └── remote.rs        # copies backups to S3-compatible storage (AWS Signature V4 over reqwest, no SDK)
│   │   ├── jobs.rs              # background jobs: progress, cancel, one of a kind per account, "interrupted" after a restart
│   │   ├── auth.rs              # passwords, session cookie, API tokens, require_user middleware
│   │   ├── site.rs              # TRUSTED_PROXIES: the client's address, HTTPS or not, and refusing writes from other sites' pages
│   │   ├── ratelimit.rs         # sign-in and registration limits, per address and per account
│   │   ├── logging.rs           # the log: its level, where it's written, how often a new file starts and how many are kept (Settings › Logging)
│   │   ├── logging/mask.rs      # replaces passwords, tokens and access codes with *** in what printers and services sent, and cuts long payloads
│   │   ├── net.rs               # local or public addresses: how far an account's channels and printers may reach
│   │   ├── events.rs            # live updates: announce middleware, GET /api/events (server-sent events); tells the streams and background jobs when the server shuts down
│   │   ├── gcode.rs             # reads each filament's grams from a slicer's G-code comments
│   │   ├── materials.rs         # material codes: how one is written, and the family and defaults a new one starts with
│   │   ├── connect/             # printer connections: one background task per printer
│   │   │   ├── mod.rs           # the registry: starts, restarts and stops them
│   │   │   ├── supervisor.rs    # keeps a connection up: one loop for every kind, with backoff and jitter
│   │   │   ├── follow_*.rs      # one per kind: what a session with that printer does
│   │   │   ├── log.rs           # logs a print when it ends, shared by every kind
│   │   │   ├── bambu.rs         # Bambu Lab: follows the MQTT reports, finds each filament's AMS slot, reads the AMS and faults
│   │   │   ├── moonraker.rs     # Klipper: Moonraker's state and print history over HTTP
│   │   │   ├── moonraker_ws.rs  # Klipper: the same over Moonraker's WebSocket (JSON-RPC), tried first
│   │   │   ├── ws.rs            # a small WebSocket client (RFC 6455, text frames)
│   │   │   ├── prusalink.rs     # Prusa: polls PrusaLink's state and job, with Digest sign-in
│   │   │   ├── octoprint.rs     # OctoPrint: polls its job and printer state, grams from its file analysis
│   │   │   ├── http.rs          # shared by those: addresses, errors, reading G-code and binary G-code
│   │   │   ├── mqtt.rs, ftps.rs # small MQTT 3.1.1 and implicit-FTPS clients
│   │   │   ├── threemf.rs       # reads the grams per filament from a print's 3MF
│   │   │   └── tls.rs           # TLS to printers, which sign their own certificates
│   │   ├── spoolman/            # the Spoolman-compatible API at /spoolman/<token>/api/v1, for Moonraker, the U1 firmware, SpoolPainter and SpoolSense
│   │   │   ├── mod.rs           # the routes, and what each client uses
│   │   │   ├── auth.rs          # the token in the address, limits on wrong ones, answers in Spoolman's shape
│   │   │   ├── routes.rs, shape.rs  # reading spools, filaments and vendors, in Spoolman's JSON shapes
│   │   │   ├── write.rs         # the use of filament, a patch, and NFC tags
│   │   │   └── socket.rs        # the WebSocket Moonraker and Fluidd open: kept open, no events sent
│   │   ├── mcp.rs               # MCP server for AI assistants (POST /api/mcp); changes only when the account allows them
│   │   ├── notify/              # notifications (ntfy, webhook, email, Home Assistant, Slack, Discord, Telegram, Pushover, Gotify), checked after changes and every 15 minutes
│   │   │   ├── mod.rs           # the Notifier: when accounts are checked, what was told, channels that rest after failing
│   │   │   ├── event.rs         # the events, what they are about, and the message each is told with
│   │   │   ├── current.rs       # what is true now for an account: every event that holds
│   │   │   ├── send.rs          # sending through a channel: ntfy, webhook (signed or not), email, Slack, Discord, Telegram, Pushover, Gotify
│   │   │   ├── homeassistant.rs # Home Assistant sensors over MQTT, with discovery, availability and TLS
│   │   │   └── ingest.rs        # humidity and scale readings that arrive on MQTT topics
│   │   ├── secrets.rs           # encrypts saved passwords and tokens with SECRET_KEY or the key it makes (SECRET_KEY_AUTO) (ChaCha20-Poly1305)
│   │   ├── mail.rs              # sending email through the mail server: notifications, the test email, invoices as PDF
│   │   ├── etsy.rs              # Etsy: the orders of your Etsy shop come into Rollcall by themselves
│   │   ├── model_size.rs        # how big a model file is, for which printers it fits on
│   │   ├── metrics.rs           # Prometheus text at GET /metrics, behind METRICS_TOKEN
│   │   ├── update.rs            # the update check: the newest release (and on develop, the newest build) from GitHub, once a day or on request
│   │   ├── about.rs             # what Settings › About shows: this build, where it runs, the database and the software it's built with
│   │   ├── model_files.rs       # the model library's files on disk: model file kinds, ZIPs of parts, a 3MF's picture, walking the folder
│   │   ├── openapi.rs           # the OpenAPI description of the API, made from the handlers; GET /api/openapi.json, `rollcall openapi`
│   │   ├── routes/              # one module per resource
│   │   │   ├── mod.rs           # Router assembly (every route with its description), /api prefix, frontend fallback, BASE_PATH
│   │   │   ├── spools.rs        # CRUD, weight changes, duplicates and merging, CSV
│   │   │   ├── filaments.rs     # list/get/edit, POST /filaments/parse-url
│   │   │   ├── prints.rs        # slicer uploads, assigning spools, slicer presets
│   │   │   ├── lookups.rs       # brands, materials, locations and sharing, printers
│   │   │   └── ...              # activity, auth, ai, backups, barcodes, catalog, connections, custom, dryers, drying, equipment, humidity, jobs, labels, library, logging, notifications, orders, photos, projects, queue, reorder, settings, stats, tuned, update
│   │   ├── models/              # FromRow structs + request/response DTOs
│   │   ├── repo/                # SQL lives here, routes stay thin; the largest are folders of their own
│   │   │   ├── spools/          # listing.rs (queries, filters, order), change.rs, weight.rs, groups.rs (several in one entry, merging, taking one out)
│   │   │   ├── prints/          # slices.rs (from the slicer), from_printer.rs, slots.rs, by_hand.rs, queries.rs
│   │   │   ├── library/         # queries.rs, change.rs, files.rs, scan.rs, prints.rs
│   │   │   └── ...              # one file per resource
│   │   └── scraper/
│   │       ├── mod.rs           # pipeline + merge + normalization
│   │       ├── draft.rs         # result type, field-by-field merge with sources
│   │       ├── fetch.rs         # HTTP client, SSRF guard, block detection
│   │       ├── structured.rs    # JSON-LD / OpenGraph
│   │       ├── heuristics.rs    # regex extraction
│   │       ├── brands.rs        # domain → brand, canonical spelling
│   │       ├── colors.rs        # color phrases, swatch hex guesses
│   │       ├── llm.rs           # the AI step with Claude
│   │       ├── local.rs         # the AI step with an OpenAI-compatible server (Ollama and others)
│   │       ├── ocr.rs           # reads the text on a label photo (ocrs); fetches its two model files the first time
│   │       ├── label.rs, label_text.rs  # Read a label: checks the photos, turns their text into filament fields, and what the AI step is sent
│   │       ├── order.rs         # the filament in a pasted order email, without AI
│   │       ├── page_image.rs    # a picture from a link or a product page, for printer and dryer pictures
│   │       └── sites/           # amazon.rs, shopify.rs, spec_table.rs
│   ├── examples/parse_file.rs   # run the parser on a saved page
│   └── tests/
│       ├── api/                 # end-to-end API tests, on the database TEST_DATABASE_URL names: one test program
│       │   ├── main.rs          # the helpers every area shares: a fresh database, the signed-in app, `call`, stand-in servers
│       │   └── *.rs             # one module per area: spools, filaments, prints, printers, auth, sharing, backups, ...
│       └── fixtures/            # saved pages for scraper tests (no live network in CI)
├── frontend/
│   ├── package.json             # #lib/* subpath import for src/lib
│   ├── vite.config.ts           # SvelteKit options (adapter-static), /api proxy in dev
│   ├── eslint.config.js         # ESLint rules; `npm run lint` runs it after Prettier
│   ├── playwright.config.ts     # the end-to-end smoke test (`npm run e2e`, run by hand)
│   ├── e2e/                     # that test: sign up, add a spool, log a print, see it deducted
│   ├── static/                  # icons, manifest.webmanifest and offline.html for the installed app
│   └── src/
│       ├── app.css              # Tailwind, the themes, dark mode and workshop mode
│       ├── app.html             # applies the saved theme before the page paints
│       ├── service-worker/      # keeps the app's own files; never the API or pages
│       ├── lib/
│       │   ├── api/             # typed fetch client; schema.d.ts (generated from docs/openapi.json) and types.ts, which names its types
│       │   ├── components/      # SpoolCard, AddSpoolModal, DuplicateMerge, LabelDesigner, the settings sections, ...
│       │   │   └── spool/, home/, prints/, equipment/   # the parts of the larger pages
│       │   ├── drawings/        # Rollcall's drawings of printer and dryer models, and which model a name means
│       │   ├── actions/         # small Svelte actions: focus, fading a scrolled edge
│       │   ├── help.ts          # the short explanations behind each ? beside a field, with their docs links
│       │   ├── slicer-data/     # Bambu Studio's and OrcaSlicer's generic presets for Bambu Lab printers, made by scripts/slicer-presets.py
│       │   ├── state/           # live updates, the shared lists (locations, materials, brands), what the spool page, dashboard and prints page show, installing as an app
│       │   ├── testing/         # a spool and a stand-in server for the component tests
│       │   ├── theme.ts         # the theme, light or dark, and workshop mode saved in the browser
│       │   └── util/            # formatting, labels, slicer presets, OpenSpool NFC tags and other helpers (+ vitest tests)
│       └── routes/              # dashboard (/), spools/[id], prints, prints/queue, models, stats, activity, labels, equipment, wall, shop (orders, customers, pricing, sales), settings, login, etsy (where Etsy sends you back); orders, customers and calculator only send old links on to the Shop
├── connector-ui/                # the Rollcall Connector's page: SvelteKit, with its own packages and lock file; the Rollcall Connector serves the built files
├── Dockerfile                   # multi-stage: node build -> cargo build -> slim runtime
├── Dockerfile.connector         # the Rollcall Connector's image: connector-ui build -> cargo build -p rollcall-connector -> slim runtime
├── docker/rollcall.sh           # the image's `rollcall`: runs the server as PUID:PGID
├── docker/connector/            # the Rollcall Connector's example compose.yml, and its README for Docker Hub
├── docker-compose.yml           # postgres:18 (+ healthcheck, volume); app service under a "full" profile
├── .env.example
├── packaging/                   # native install: install.sh, systemd unit, FreeBSD rc.d script, settings file, `rollcall` command; the Windows installers of Rollcall and the Rollcall Connector in windows/
├── scripts/seed-dev.sh          # sample data through the API
├── scripts/package-native.sh    # packs a native download (server + web interface + packaging/)
├── scripts/changelog.py         # checks the entries in changelog.d/, and moves them into CHANGELOG.md for a release
├── scripts/versions.py          # checks that Rollcall, link, the Rollcall Connector and its page carry the same version
├── scripts/slicer-presets.py    # builds frontend/src/lib/slicer-data from a release of Bambu Studio and OrcaSlicer
├── scripts/spoolz.py            # builds backend/data/spoolz.json, the empty spool weights by brand, from spoolz
├── changelog.d/                 # one file per change for the next release (see changelog.d/README.md)
├── docs/                        # these pages (also published as the docs site), and openapi.json, the API's description
├── mkdocs.yml                   # the docs site: theme, navigation, checks
├── CHANGELOG.md
└── README.md
```

## 📜 The API's description

The API is described by one OpenAPI 3.1 document that is made from the code, so it can't fall behind it. The pieces:

- **Each handler carries its description.** A `#[utoipa::path(...)]` above the function gives the method, the address, a one-line summary and the answer (`responses(...)`). The macro reads the `{...}` parts of the address and a JSON body from the handler's own `Path<...>` and `Json<...>` arguments; a query type is named in `params(...)`. The shapes come from the Rust types (`#[derive(utoipa::ToSchema)]` on bodies and answers, `utoipa::IntoParams` on query types). A unit test holds the two hand-written parts to the function under them: the `Json<...>` it returns and the `Query<...>` it takes.
- **A route is registered through its description.** A route file's `routes()` returns an `OpenApiRouter` and adds handlers with `.routes(routes!(list, create))` ([utoipa-axum](https://docs.rs/utoipa-axum)): `routes!` reads the method and address from the `#[utoipa::path]`, so there is no second place to write them and a handler without a description doesn't compile into a route. `routes::described()` puts all of them together, once for the router and once for the document.
- **`backend/src/openapi.rs` fills in what follows from where a route sits**, so nobody writes it by hand: the area (`area("Spools", ...)`, which is the tag and the start of the operation's id), who may call it (open for the routes outside `require_user`; `read` for a `GET` and `write` for anything else, as `auth::Rights::check` decides; `admin` is the one thing a handler says itself, next to its `Admin` argument), the `X-Next-Cursor` and `X-Total-Count` headers on every list that takes a `cursor`, and the one error shape as each operation's `default` answer. It also marks the nullable fields of answers as always present, since an `Option` in an answer is sent as `null`, not left out.
- **Three copies, one source.** `GET /api/openapi.json` serves it to signed-in accounts, `rollcall openapi` prints it without settings or a database, and `docs/openapi.json` is the committed copy for reading and for reviewing a change to the API as a diff.
- **The frontend's types come from it.** `npm run gen:api` (openapi-typescript) turns `docs/openapi.json` into `frontend/src/lib/api/schema.d.ts`, and `types.ts` names those types for the rest of the app (`export type Spool = S['SpoolView']`). What the server only knows as text (a job's state, a channel's kind) is narrowed there by hand, under a comment that says so.

What keeps it honest is in [How it is tested](testing.md#-the-apis-description). Not described: `GET /metrics` (plain text for Prometheus, outside `/api`) and `GET`/`DELETE /api/mcp`, which only answer 405.

## 📇 Data model

See [`backend/migrations/postgres/`](../backend/migrations/postgres/), or the single-file schema for [SQLite](../backend/migrations/sqlite/0001_initial_schema.sql) and [MySQL/MariaDB](../backend/migrations/mysql/0001_initial_schema.sql). Key choices:

- **Filament vs spool.** `filaments` is the product (brand, material, color, manufacturer specs, scraped source). `spools` is a physical roll with its own weight, price, location and status. A second roll of the same color and finish reuses the filament row and its specs, so a matte and a Standard roll of one product are two filaments. One spool can also be given a filament of its own (`PUT /api/spools/{id}/filament`).
- **Materials and locations are tables, not enums**, so you can add "PLA-WOOD" or "AMS Slot 5" from the UI. A material is created the first time a filament names its code (`repo::lookups::material_id_by_code`), with defaults worked out from the code in `materials.rs`; admins rename and remove them. Status and event kinds are a fixed list of text values, kept by a `CHECK`, because code branches on them.
- **A filament's colors** are `color_hex` and `color_hex_secondary` for the first two, and `extra_color_hexes` (comma-separated) for the rest; the API gives them as one list, `color_hexes`. `finish` and `multi_color` are text values kept by a `CHECK`. One component, `ColorSwatch.svelte`, draws them everywhere, with the finishes in `app.css` (`.swatch`).
- **Weights are net grams** (`NUMERIC(8,1)`; SQLite keeps them as numbers without a fixed scale). Tare is stored per spool so a scale weigh-in can be converted: `remaining = gross - tare`.
- **Several spools in one entry.** `spools.spool_count` says how many rolls a row stands for; `initial_weight_g` and `remaining_weight_g` are totals across them, so the `remaining <= initial × 1.1` check still holds. The API adds `spool_weight_g` (one roll) and `spools_left`. A weigh-in measures the roll in use and adds the unopened ones as full. `is_refill` marks filament sold without a spool.
- **History is kept as it was.** A print slot records what it took when it took it (`print_slots.filament_id`, `brand_name`, `material_code`, `color_name`, `spool_color_hex`, `cost`, `currency`), and a print records its energy and power cost (`prints.power_w`, `power_rate`, `power_wh`, `power_cost`, `power_currency`), all written by `repo::snapshots`. Undo clears a slot's values; changing a print's time reprices it from the watts and rate kept with it. A value that was missing (no price, no rate, no watts) is filled the first time it can be and then stays, which is also how rows from before these columns get theirs: `snapshots::backfill` runs at startup and after a restore and only touches rows that have nothing. Stats, project totals and the Prints page read these columns. Project totals sum them in SQL; stats read each slot and add them up in Rust (`repo::stats`), as `Decimal`. Both stay unrounded; only the total is rounded, and a total added up in the default currency is converted from the unrounded amounts and rounded once, after converting.
- **Other use.** A weight change that isn't a print or a spool's first weight (`quick_adjust`, `weigh_in`, `correction`) also writes a row to `other_use` with its signed grams, cost and the filament as it was. `spool_id` and `weight_event_id` are plain values there, not foreign keys, so the row outlives its spool. `repo::stats` nets them per spool and month and counts what is above zero, so a print's undo (a positive correction) or a weigh-in that confirms a print doesn't count as use.
- **Long lists are paged** (`repo::page`, `routes::paged`). The body stays an array and the `X-Next-Cursor` and `X-Total-Count` headers carry the rest. Prints and humidity readings page in SQL on `(time, id)`. Spools and models are filtered in SQL, then a narrow row per match is sorted in Rust (color family, color order and "due for drying" have no portable SQL), and full rows are read only for the page; the cursor names the last row sent and what came before it, so a deleted row doesn't break the next page.
- **Duplicates** are your other entries with the same filament, refill flag and roll size (`repo::spools::duplicates`). `merge_spools` adds them into one row in a transaction, moves their photos, humidity readings, prints and missing custom values, logs one correction, and deletes them.
- **Weight log** (`spool_weight_events`) records every deduction or weigh-in, written in the same transaction as the update to `spools.remaining_weight_g`.
- **Tuned overrides** (`tuned_settings`) are per filament per printer, with an optional "any printer" row. The spool page shows a tuned value next to the manufacturer value it overrides.
- **Photos** (`photos`) belong to exactly one spool, filament, piece of equipment, print, printer or dryer, and a printer or dryer has one at most (a `CHECK` on PostgreSQL and SQLite; the app checks it on MySQL, which won't put a `CHECK` on columns whose foreign keys cascade) and are deleted with it. The image is a file named `<id>.<ext>` in `UPLOAD_DIR`; the row keeps its type, size, and caption. The type is read from the file's first bytes, and the file is served with `nosniff` and a sandboxing CSP. At startup, files no row names are removed.
- **Dryers** are a table of their own, with 1 to 32 slots. A drying run is one spool in one dryer slot (or in no dryer), with its temperature, planned time and how it ended. Runs stay after they end, as the history.
- **Prints** (`prints`, `print_slots`) are what a slicer upload used, per filament slot. A logged slot points at the weight event that took its grams, so undo can give back exactly that. `slicer_profiles` maps a slicer preset name and color (`color_hex`, `''` for any color) to a filament; `repo::prints::match_spool` prefers the preset in the print's color. The G-code parser is `backend/src/gcode.rs`.
- **Spoolman tokens** are kept apart from API tokens, as a hash, with their own last day, so one works only for the Spoolman API.
- **Accounts** (`users`, `sessions`, `api_tokens`; `0007_accounts.sql`). Passwords are Argon2id hashes. A browser session is a random token in an `HttpOnly`, `SameSite=Lax` cookie, and an API token is sent as `Authorization: Bearer`; the database keeps only the SHA-256 of either. `auth::require_user` guards every API route but `/health` and `/auth/*`. It is also the one place roles and token scopes are enforced (`0055_roles_token_scopes.sql`): `users.role` is `admin`, `member` or `viewer`, `api_tokens.scope` is `read`, `write` or `full`, and the two together are a request's `auth::Rights`. A request that isn't `GET`, `HEAD` or `OPTIONS` from a viewer or a `read` token gets a 403 there, apart from a short list (a signed-in viewer's own password and tokens, and `POST /mcp`, where the MCP server refuses the tools that write). Handlers see the account as the role the request acts as, so an admin's `read` or `write` token is a member to them, and the `Admin` extractor lets only an admin's session or `full` token through. `users.is_admin` stays, always equal to `role = 'admin'`, for older backups and API clients. `app_settings.registration_enabled` decides whether anyone but the first account can register. Changes that could remove the last admin first write the single `app_settings` row, so they run one at a time.
- **Per-account inventory** (`0008_per_account_inventory.sql`). `locations`, `printers`, `filaments`, `spools`, `equipment`, `prints`, and `slicer_profiles` have an `owner_id`; their unique names and codes are unique per owner. Rows from before accounts get the first admin, or, on an install with no account yet, are adopted by the first account (`repo::accounts::adopt_unowned`). Per-account settings are in `user_settings`; `app_settings` holds the defaults for new accounts. `location_shares` gives another account `view` or `edit` access to a location's spools, and `repo::spool_access` builds the SQL that gives `owner`, `edit`, `view`, or NULL for a spool. Every query filters by the signed-in account; repo functions take `me`.
- **Keys are UUIDv7**, made by the app (`db::new_id`), so new rows sort by creation time and index inserts stay local. They're `UUID` on PostgreSQL and 16 bytes (`BLOB`, `BINARY(16)`) on the others.
- **A print's times.** `prints.created_at` is when the row was made (the upload, the slice) and never moves. `finished_at` is when it was printed: set when a slice is confirmed, a printer reports the job, or a print is logged as printed, and null while a slice waits. `started_at` is the finish less the time the printer measured, so only printer-reported prints have one. Lists, the 10-minute duplicate window, power costs and the usage months go by `prints.printed_at` (`repo::prints::PRINTED_AT`), a column the database works out as `coalesce(finished_at, created_at)` and indexes with the owner. Usage months are months on the reader's clock: the page sends its offset from UTC as `tz`.
- **One at a time for each account.** Two things must not happen twice at once: the same G-code upload being logged, and a second default printer (MySQL has no partial unique index to stop it). Both transactions start by writing the account's `user_settings` row (`repo::settings::lock_account`), which the database holds until they end, the same way account changes use the `app_settings` row.
- **Storage limit.** `app_settings.storage_quota_mb` (null for none) caps each account's uploads. `repo::storage` adds up the photos of what the account owns and its uploaded model files, and photo and model uploads check the room left before they keep anything. Two uploads at the same moment can together pass the limit by one upload; the next one is refused.
- **Reads have limits.** Printer answers, print files, archives and uploads are read through caps (`connect::http`, `connect::threemf::Archive`, `gcode::Comments`, `model_files`), streamed where they can be large, and parsed on the blocking pool, so a large or hostile file costs neither memory nor the async workers.
- **Times are UTC**, set by the app (`db::now`) rather than the database, so every backend stores the same values: `TIMESTAMPTZ`, `DATETIME(6)`, or RFC 3339 text on SQLite.
- **One set of queries.** They're written once, with `$1` placeholders, in SQL all three databases understand (no `ILIKE`, `FILTER`, `RETURNING`, or `::` casts). `db::Query` collects the values and binds them with each driver's types; for MySQL, `$N` becomes `?`, outside quoted text and comments. The few statements that differ, such as upserts, come from helpers in `db`. Rows decode with `sqlx::FromRow`, and `db::Dec` reads `NUMERIC` columns on SQLite, which has no decimal type.
- **TD value** (HueForge transmission distance) is stored per filament.
- **Label designs** (`label_templates`) are JSON the labels page writes and reads (`frontend/src/lib/util/labelDesign.ts`); the server checks only that each is a JSON object of at most 16 KB.
- **Live updates** need no table. After a signed-in change succeeds, `events::announce` sends the first part of its path (the topic) and the tab's `X-Rollcall-Client` id to the accounts that can see it: the actor and everyone they share locations with in either direction, counted after the change, and also before it for the changes that can end a share (locations, accounts, a restore), so an unshare reaches the other account. `GET /api/events` passes on the ones for the signed-in account. They live in memory, so one Rollcall process serves them; a page that reconnects reloads everything. In the frontend, `onLiveChange` (`lib/state/live.ts`) tells a listener which topics changed, so a page reads again only what they can have changed, and `lib/state/lookups.svelte.ts` keeps one copy of the lists nearly every page needs (locations, materials, brands, custom fields), which those topics and the tab's own saves mark out of date.
- **Background jobs** (`jobs`; `0063_jobs.sql`). `jobs::start` writes a row, runs the work in its own task and gives it a `Progress` handle; progress is written at most every 400 ms and announced on the `jobs` topic to the owner and admins. There is no queue and no retry: a job runs in the process that started it, an account runs one of a kind at a time, and rows still `running` when Rollcall starts are marked `interrupted`. The table isn't in backups. Restoring isn't a job, since it replaces the accounts a job would belong to.
- **Backups after they're written** (`backup::after_writing`). Whoever started it (the schedule, **Back up now**, `rollcall backup`), a new backup is checked (`backup::check`, results in `backup_checks`, by file name), old ones are pruned, and it is copied to the remote storage (`backup::remote`, settings in `app_settings`). A failure in any step is recorded as `last_backup_error`, which is what the page shows and `backup_failed` tells. A backup that fails its check isn't copied, and the newest one that passed is never pruned. The backup password and the storage's secret key are saved secrets (`secrets::COLUMNS`).
- **Dashboard** totals are counted over the spools you can see; each spool is low by its owner's threshold in `user_settings` (default 200 g).

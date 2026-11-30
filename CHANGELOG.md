# 📜 Changelog

The notable changes to Rollcall, newest first.

The project doesn't use version numbers. Each entry is one merge into `main`, which always has the latest release, and links to its pull request for the full details. Changes waiting on `develop` are listed under **Unreleased**.

## Unreleased

### Added

- Drying reminders: each material has a number of days an open spool stays dry (PLA 60, PETG 30, nylon 3, PVA 2 and so on). An open spool past that since it was opened or last dried gets a **needs drying** tag, the dashboard says how many are due, and **Dried it today** on the spool page resets it. Spools get `dry_by` and `needs_drying` in the API.
- Abrasive filament: carbon and glass fibre materials are marked abrasive, a filament can say otherwise, and printers get **Hardened nozzle**. Cards show an **abrasive** tag, and putting an abrasive spool in a printer without a hardened nozzle shows a warning. Filaments get `is_abrasive` (null: as the material), spools the result, printers `hardened_nozzle`.
- Material defaults: materials have default nozzle and bed temperatures as well as drying and density, and a new filament takes them where its product page or form leaves them empty. Admins change them under **Settings › Materials** (`PUT /api/materials/{id}`).
- Metres left on cards and the spool page, from the density and diameter (`remaining_length_m`).
- A migration for each database adds the columns, and backups include them.

- Color chips on the dashboard narrow the list to a color family, and are kept in the address (`hue=`).
- A **List** view on the dashboard: one dense row per spool, for long inventories. The browser remembers it.
- What filament is worth: a spool with a purchase price shows the value of what's left on its card, list row and page, and the prints page shows what each logged filament and print cost. Print slots' `spool` gets `cost` and `currency` in the API.
- Keyboard shortcuts: `?` lists them. `/` searches, `g` then a letter goes to a page, `n` adds a spool, `v` switches the dashboard view, and `w`, `p`, `r` weigh, log a print and set remaining on a spool's page.
- **Take all** on the prints page takes every waiting filament of a print from the spools shown for them.
- Section links at the top of Settings.

- Logging prints straight from a Prusa printer: pick **Prusa (PrusaLink)** when connecting a printer, with its IP address and PrusaLink user name and password (or an older PrusaLink's API key), and pick the spool on each tool. Rollcall polls PrusaLink's state and job, takes the grams per tool from the print file's metadata or the file itself (binary G-code included), and logs each print that ends, or its share for a stopped one. See [Usage](docs/usage.md#-straight-from-a-prusa-printer).
- Logging prints straight from a Klipper printer: pick **Klipper (Moonraker)** when connecting a printer, with its address and, if Moonraker asks for one, its API key, and pick the spool on each tool. Rollcall polls Moonraker's state and print history, takes the grams per tool from the G-code metadata Moonraker keeps (or the G-code itself), and logs each print that ends, or its share for a cancelled one, including prints that ended while Rollcall was down. A saved access code or API key no longer carries over when a connection changes kind. See [Usage](docs/usage.md#-straight-from-a-klipper-printer).
- Logging prints straight from a Bambu Lab printer: connect the printer on **Printers and equipment** with its IP address, serial number and LAN access code, and pick the spool in each AMS slot. Rollcall follows the printer over its local MQTT connection, reads each print's grams per filament from its 3MF on the printer (over FTPS), and takes them off the spool in the slot it used, or its share for a print stopped partway. The slicer script stays for other printers. New endpoints `GET /api/printer-connections`, `PUT`/`DELETE /api/printers/{id}/connection` and `PUT /api/printers/{id}/slots/{slot}`; prints get `printer_id` and `printer_name`. A migration for each database adds the tables, and backups include them without the access code. See [Usage](docs/usage.md#-straight-from-a-bambu-lab-printer).
- Installing without Docker: downloads for Linux (x86_64 and aarch64, a static server that runs on any distribution) and FreeBSD (x86_64), on the rolling `develop-build` and `latest` releases. Each has an `install.sh` that adds a `rollcall` user, a settings file, and a systemd or rc.d service, and upgrades or uninstalls. A `rollcall` command runs `reset-password`, `backup` and `restore` with the service's settings, and `rollcall --version` is new. CI installs each download and checks it on Debian, Ubuntu, Rocky Linux, Oracle Linux and FreeBSD before publishing. See [Installing without Docker](docs/native-install.md).
- SpoolmanDB as a second source for the community catalog: **Search the community catalog** now also finds [SpoolmanDB](https://github.com/Donkie/SpoolmanDB)'s colors (only its data file; Rollcall doesn't use Spoolman). A color in both shows once, with gaps such as spool sizes, empty spool weights and the HueForge TD filled in from SpoolmanDB. New settings `SPOOLMANDB_URLS` and `SPOOLMANDB_CACHE`; `GET /api/catalog` results get `source` and `td_value`, and the answer lists every source under `sources`. See [Configuration](docs/configuration.md#-the-filament-catalog).
- Duplicate spools: saving a spool you already have offers to add it to the existing entry, and a spool's page lists your other entries of the same filament and spool size with **Merge into this one**. Merging adds up the spools, weights and prices and moves photos, humidity readings, custom values and prints over. New endpoints `GET /api/spools/{id}/duplicates` and `POST /api/spools/{id}/merge`. See [Usage](docs/usage.md#-duplicates).
- Several spools in one entry: **How many spools** when adding a spool, and **Spools** when editing it. Enter one spool's net weight; the card shows `2 × 1,000 g`, the weight left across all of them, and how many spools are left once some are used up. A weigh-in counts the unopened spools as full, changing the count adds or takes off full spools (logged in the history), and the dashboard counts each spool. Spools get `spool_count`, plus `spool_weight_g` and `spools_left` in the API (`initial_weight_g` and `remaining_weight_g` are totals), and spreadsheets get a `spool_count` column. A migration for each database adds it, and backups include it. See [Usage](docs/usage.md#-adding-a-spool).
- Spool or refill: **+ Add spool** and the spool page ask whether it **comes as** a spool or a refill (filament without a spool of its own). A refill shows a tag on its card, its empty spool weight is for the reusable spool it goes on, and the catalog's spool weight isn't filled in for it. New `is_refill` field on spools and a `refill` column in spreadsheets; a migration for each database adds it, and backups include it.
- Pick the AI step in **Settings › AI**: none, a model on your own server through an OpenAI-compatible API (Ollama, llama.cpp, LM Studio, vLLM), or Claude with an API key. It reads product pages the parser can't finish, and **Test** checks it with a short sample. The key is never shown again and backups leave it out. New endpoints `/api/admin/ai` and `POST /api/admin/ai/test`; a migration for each database adds the settings. See [Configuration](docs/configuration.md#-the-ai-step).
- **Upgrading:** nothing changes until an admin picks something: `ANTHROPIC_API_KEY` still turns Claude on.
- Community filament catalog: **+ Add spool** can search the [Open Filament Database](https://openfilamentdatabase.org/) and fill in the form from the color you pick, including its size and empty spool weight. Rollcall downloads the catalog when first searched, keeps a copy, refreshes it daily, and falls back to the copy on the database's GitHub releases. New settings `CATALOG_URLS` and `CATALOG_CACHE`, and endpoint `GET /api/catalog`. See [Usage](docs/usage.md#-adding-a-spool).
- Label designer: design your own labels on the labels page (size, QR code position, up to 8 lines from the spool's details, custom fields or your own text, and a corner field) and save them with your account. New endpoints: `/api/label-templates`. A migration for each database adds the table, and backups include it. See [Usage](docs/usage.md#-designing-labels).
- NFC tags: write a spool to an NFC sticker from its page, as one of two kinds. An [OpenSpool](https://openspool.io/) tag (NTAG215 or NTAG216) lets an OpenSpool reader set the filament's type, color, brand and temperatures on your printer, and carries the spool's id (`rollcall_id`). A link tag holds the spool page's address, so tapping it with any phone opens the spool. **Scan tag** on the dashboard opens the spool from either kind. Uses Web NFC (Chrome on Android, over HTTPS). See [Usage](docs/usage.md#-nfc-tags).
- Live updates: the dashboard, spool page and prints page reload by themselves when you change something in another tab or device, or someone you share a location with does. New endpoint: `GET /api/events` (server-sent events). See [Usage](docs/usage.md#-live-updates).
- Custom fields: add your own fields to spools in **Settings › Custom fields** (text, number, yes or no, date, or a list of choices), fill them in on the spool page, see them on the cards, and filter the spool list by one. New endpoints: `/api/custom-fields` and `PUT /api/spools/{id}/custom`, and `field.<id>=value` on `GET /api/spools`. A migration for each database adds the tables, and backups include them. See [Usage](docs/usage.md#-custom-fields).

- Spreadsheets: download your spools as a CSV file, or add spools from one, in **Settings › Spreadsheet**. An import checks every row first and adds nothing if any has a problem. New endpoints: `GET /api/spools/export.csv` and `POST /api/spools/import`. See [Usage](docs/usage.md#-spreadsheets).

- Backups: every account, spool, setting and photo in one zip file, made once a day by default and kept for the last 7, in the new `BACKUP_DIR` (`/app/data/backups` in the image). Admins set the schedule, back up now, and download, restore or delete backups in **Settings › Backups**, or run `rollcall backup` and `rollcall restore FILE`. A backup restores on any of the three databases, so it also moves Rollcall from one to another. New endpoints under `/api/admin/backups` and `/api/admin/restore`. See [Docker](docs/docker.md#-backups).
- **Upgrading:** a new migration adds the backup settings, on every database. The first automatic backup is made a minute after Rollcall starts.

- Deployment options: `BASE_PATH` serves Rollcall under a sub-path such as `/rollcall` behind a reverse proxy; `PUID` and `PGID` pick the user the image runs as, and the image hands its folders to that user; and every variable can be read from a file with `NAME_FILE`, for Docker secrets. See [Configuration](docs/configuration.md#-a-sub-path) and [Docker](docs/docker.md#-the-container).
- **Upgrading:** the image now starts as root and drops to UID 10001 (or `PUID`) before Rollcall starts, so nothing changes for existing volumes. If you run it with `user:` set, it keeps running as that user.

- SQLite and MySQL/MariaDB support, next to PostgreSQL. The start of `DATABASE_URL` picks the database: `postgres://`, `sqlite://` (one file, no database server; use the new `/app/data` volume in the image), or `mysql://` / `mariadb://`. The same queries and tests run on all of them. See [Configuration](docs/configuration.md#%EF%B8%8F-the-database) and the [Compose examples](docs/installation.md#%EF%B8%8F-other-databases).
- **Upgrading on PostgreSQL:** a new migration runs by itself at startup and keeps all data. It turns the enum columns into text with a check, and drops the database functions and triggers that moved into Rollcall. Nothing to do by hand, and no new variables. Data doesn't move between databases: switching `DATABASE_URL` to SQLite or MySQL starts empty.
- Each account has its own inventory: spools, filaments, locations, printers, equipment, prints, slicer presets, and settings. Everything from before goes to the first admin account. Share a location from **Settings › Locations** with another account by username, so they can view its spools, or edit them and add spools there (the spools stay yours). Brands and materials are still one shared list. New endpoints: `/api/locations/{id}/shares`. See [Usage](docs/usage.md#-your-inventory-and-sharing).
- Sign-in. Every page and API call now needs an account, except `/api/health`. The first account you create is the admin. Registration is off until the admin turns it on in **Settings › Accounts**, and the admin can add accounts, make other admins, reset passwords, and remove accounts. Each account can create API tokens for scripts. Forgot the password? Run `rollcall reset-password USERNAME` in the container. See [Usage](docs/usage.md#-accounts-and-signing-in).
- **Upgrading:** the first person to open Rollcall after this update creates the admin account, so open it right away. Existing data stays as it is. The slicer print script now needs `--token` with an API token from **Settings**.
- A Rollcall logo: the full logo (`logo.svg`), an icon-only mark (`logo-mark.svg`) in the app header, and a new favicon.
- Print logging from OrcaSlicer and Bambu Studio: a post-processing script (`rollcall-print.py`) sends the grams of each filament, and Rollcall takes them from the spool of the preset's filament, or asks on the new **Prints** page. Exported presets are recognized, and so is a preset after you pick its spool once. Undo, skip, and delete put the filament back. New endpoints: `/api/prints` and `/api/slicer-profiles`. See [Usage](docs/usage.md#-prints-from-your-slicer).
- Export tuned settings as an OrcaSlicer or Bambu Studio filament preset, based on the slicer's generic preset for the material and printer, to import with **Import Configs**. See [Usage](docs/usage.md#-export-to-your-slicer).
- Your own photos for spools, filaments, and equipment and accessories, with captions and a viewer. The first photo of an item shows on its card. Photos are files in the new `UPLOAD_DIR` folder (`/app/uploads`, a volume, in the image). New endpoints: `/api/photos` and `/api/photos/{id}`. See [Usage](docs/usage.md#-photos).
- Equipment and accessories at `/equipment`: kind, name, brand, model, printer, quantity, how you got it, and notes, with tabs and brand and printer filters, and a link from each printer in Settings. Retired items are hidden by default. New endpoints: `/api/equipment` and `/api/equipment/{id}`. See [Usage](docs/usage.md#-printers-and-equipment).
- Humidity readings for each spool (time, humidity, optional temperature and note), with a dry, OK, or humid tag and a trend line on the spool page. New endpoints: `/api/spools/{id}/humidity` and `DELETE /api/humidity/{id}`. See [Usage](docs/usage.md#-humidity).
- How you got each spool: bought, a gift, or other; the date; where or who it came from; the price, if known; and whether it was discounted, with a note about the deal. Adding a spool from a link fills in the store. See [Usage](docs/usage.md#-how-you-got-a-spool).
- Tuned settings on the spool page: the temperatures, speeds, flow ratio, pressure advance, retraction, fan, and drying that work for a filament, per printer or for any printer, marked as tested when you've printed with them. New endpoints: `/api/filaments/{id}/tuned` and `DELETE /api/tuned/{id}`. See [Usage](docs/usage.md#-tuned-settings).
- QR labels for spools, from the spool page or for many spools at once at `/labels`, in four sizes for label printers or as a sheet on paper. Scanning a label opens the spool's page. See [Usage](docs/usage.md#%EF%B8%8F-qr-labels).
- A settings page: the low-stock threshold, the default currency, storage locations (add, rename, reorder, delete), and printers with a default. New endpoints: `PUT /api/locations/{id}`, `/api/printers`, and `/api/settings`. See [Usage](docs/usage.md#%EF%B8%8F-settings).
- A page for each spool, opened from its card. It shows the full weight history and can weigh the spool, set the remaining weight, edit the spool and its filament, and delete the spool. `PUT /api/filaments/{id}` changes a filament's details. See [Usage](docs/usage.md#-the-spool-page).
- The first version of Rollcall: a spool inventory with brands, materials, colors, weights, prices, locations, and statuses, backed by PostgreSQL 18.
- Quick weight updates (`−10g`, `−50g`, **Log print**) with undo, scale weigh-ins, and a history of every change.
- The link parser, which fills in the add-spool form from Shopify stores, schema.org data, Amazon pages, spec tables, page text, the link itself, and an optional LLM step.
- A dashboard with the spool count, kilograms left, low-stock alerts, and search and filters.
- A Docker image for `amd64` and `arm64`, published to `ghcr.io/tronyx/rollcall` as `develop`.

### Changed

- A round of fixes from a review of the app as a new user, on a phone, for accessibility, and for someone with a lot of spools:
  - **Weigh** comes first on the spool page and always works: without an empty-spool weight it asks for one and saves it. The weight forms are labeled, focus their field, show what will be left, and close with Escape.
  - Status and location save straight from the spool page, without opening the edit form. Delete offers **Archive instead**.
  - A bar on every page links to Spools, Printers, Prints, Labels and Settings, with words under the icons, in place of the dashboard button.
  - The dashboard can sort (least left first, recently changed, color), shows how many entries match, keeps filters and sort in the address, folds the filters on a phone, and explains the first steps when you have no spools.
  - The cards' **Log print** has labeled fields on their own row, the cards and spool page mark low stock with a "low" tag as well as red, and Undo says when a sealed spool was marked opened.
  - The prints page leads with connecting a printer and folds the script guide; its spool picker fills the row, and suggests the spool with enough left, the brand the preset names, and the closest color, before preferring an open spool.
  - Printers show **connected**, **offline** or **not connected**, and a new printer is selected so you can connect it. Equipment kinds show as words (`BUILD_PLATE` as Build plate).
  - Prints logged by hand with **Log print** on a card or spool page show on the **Prints** page, and Undo removes them there too. Undoing a slicer's or printer's print from a spool's history puts it back under **Needs a spool**. Weight corrections take an optional `undoes` with the id of the event they undo.
  - Every "are you sure" in place looks and works the same: what happens, a red button that's focused, and a way back.
  - Adding a spool explains what went wrong in plain words with what to do next, and keeps what you entered when saving fails.
  - Deleting a humidity reading asks first, and delete confirmations put focus on the button.
  - Stronger contrast for orange buttons and grey text in dark mode, a visible focus outline, larger tap targets on touch screens, no zooming when a field is tapped on iPhone, and number keyboards for number fields.

- Printers moved from **Settings** to the equipment page, now **Printers and equipment**. Add, edit and delete printers there, see how many items each has, and select one to see and add its items; **All printers** or **× Show all** shows everything again. See [Usage](docs/usage.md#-printers-and-equipment).
- New logo and icon: the app header, sign-in page, browser tab and README use them, and PNG icons (32, 64, 256 and 512 px, plus `logo.png`) are in `frontend/static`. Phones that save Rollcall to the home screen get the 256 px icon.
- The link back to the dashboard on the spool, settings, labels and equipment pages is now a **← Dashboard** button instead of "← All spools".

### Removed

- Phone scanning (**Scan barcode**, **Photo of label** and `/api/scan`), to keep Rollcall simple. **Upgrading from `develop`:** a migration for each database drops the `barcodes` table. Print logging and the **Log print** button were taken out for a day and are back: if you ran `develop` in between, the print tables were dropped and a new migration creates them again, empty. Spool weights that logged prints took off, and each spool's weight history, stayed as they were. The AI step in **Settings › AI** still reads product pages.

### Fixed

- The browser tab says Rollcall again on the dashboard, instead of keeping the name of the last page you opened, like Equipment.

### Security

- The Docker image is now built on Debian 13 (trixie) instead of Debian 12, which clears the 8 PAM vulnerabilities (CVE-2025-6020, CVE-2024-22365) that Trivy reported in the Debian 12 base.
- The Docker image installs Debian's latest security updates when it's built, so fixes released after the base image (such as those for zstd and shadow) ship in the next build.

### Project

- The frontend now uses SvelteKit 3, Vite 8, vite-plugin-svelte 7, TypeScript 6, Vitest 5 and Node.js 26. The SvelteKit settings moved from `svelte.config.js` into `vite.config.ts`, and `$lib` imports became `#lib` (a `package.json` subpath import), as SvelteKit 3 requires. Dependabot skips TypeScript 7 for now, since svelte-check can't use it yet.

- The license is now MIT, like the author's other projects.
- Added a code of conduct, a contributing guide, a security policy, issue forms, a pull request template, and GitHub Sponsors.
- One `tests.yml` workflow lints the workflows, the Dockerfile, and the documentation, tests the backend and the frontend, builds and smoke-tests the image on both architectures, scans it with Trivy, and publishes it. A midweek scan checks the published images again.
- Dependabot keeps the actions, the base images, the crates, and the npm packages up to date, with pull requests into `develop`.
- `docs/` is copied to the wiki on each release, and `develop` is fast-forwarded after each merge into `main`.

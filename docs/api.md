# 🔌 The API

[← Usage](usage.md) · [All documentation](README.md)

## 🔌 API

The web interface uses a JSON API under `/api`. Scripts send an [API token](accounts.md#-api-tokens) as `Authorization: Bearer <token>`; with a token, a request works from anywhere. What a request may do depends on the account's role and the token's scope: a `read` token and a view-only account only make `GET` requests (and MCP calls that look), and only an admin's session or `full` token reaches the admin-only endpoints. A browser page on another site can't change anything with your sign-in (see [requests from other sites](configuration.md#-requests-from-other-sites)).

An error comes back with its HTTP status and `{"error": {"code": "...", "message": "..."}}`. The codes are `bad_request` (400, also for a malformed id in the address), `unauthorized` (401, also for an API token that has expired), `forbidden` (403), `view_only` (403, a change from a view-only account), `token_scope` (403, something the API token's scope doesn't allow), `not_found` (404, also for an `/api` address that doesn't exist), `method_not_allowed` (405), `conflict` (409), `payload_too_large` (413), `unsupported_media_type` (415), `validation_failed` (422), `too_many_requests` (429, with `Retry-After`), `internal` (500) and `unavailable` (503).

The whole API is described in one [OpenAPI](https://www.openapis.org/) 3.1 document: every address, what it takes, what it answers and who may call it. A signed-in account reads it at `GET /api/openapi.json` (an API token works: `curl -H "Authorization: Bearer $TOKEN" https://rollcall.example.com/api/openapi.json`), and the copy for the version on GitHub is [`docs/openapi.json`](https://github.com/tronyx/rollcall/blob/develop/docs/openapi.json). `rollcall openapi` prints the same document without starting the server. Any OpenAPI viewer or client generator can open it; Rollcall itself has no viewer built in, because its pages load no scripts from other sites. The document is made from the server's own code, so it matches the version you run.

Every response has an `X-Request-Id` header, and the server's log lines for that request carry the same id, so one failed request can be found in the log. Send your own `X-Request-Id` (up to 64 letters, digits, `-`, `_` or `.`), as a reverse proxy can, and Rollcall uses that one.

### 📄 Long lists come in pages

The lists that grow without end take `limit` and `cursor`. The answer is the same JSON array either way, so a script that ignores paging keeps working, and two response headers say what's left:

- `X-Next-Cursor`: send it back as `cursor` (with the same filters and sort) for the rows after these. It's missing on the last page. Treat it as an opaque string.
- `X-Total-Count`: how many rows match in all.

```bash
curl -si -H "Authorization: Bearer $TOKEN" "https://rollcall.example.com/api/prints?limit=100"
# x-next-cursor: 323032362d...   ← pass as &cursor= for the next 100
# x-total-count: 3120
```

Rows added or deleted between requests don't make the pages repeat a row or skip one. (A spool whose place in the order changes between requests, such as by its weight when you sort by what's left, can still show on two pages or on none.) A `cursor` that the list didn't give out is a `400`. Every list has a most it returns at once, and a larger `limit` is brought down to it:

| List | Without `limit` | Most at once | Order |
| --- | --- | --- | --- |
| `GET /api/prints` | 50 | 500 | Newest first, by when it finished |
| `GET /api/spools` | All, up to 5000 | 5000 | Yours first, then each sharer's; then as `sort` says |
| `GET /api/models` | All, up to 5000 | 5000 | As `sort` says |
| `GET /api/spools/{id}/humidity` | 200 | 1000 | Newest first |
| `GET /api/spools/{id}/weight-events` | 50 | 500 | Newest first (no cursor) |
| `GET /api/activity` | 50 | 200 | Newest first; pages with `before` |

`GET /api/spools` and `GET /api/models` answer with everything when you leave `limit` out, as they always did, up to 5000 rows; past that, `X-Next-Cursor` says there is more. The CSV export is not capped.

### ⏳ Background jobs

Work that takes a while runs in the background as a job: a scan of the library folder (`library_scan`), **Back up now** (`backup`) and a backup check (`backup_check`). The request that starts one answers `202` with the job, and you ask for it again until it has ended:

```json
{
  "id": "0193a7c2-…",
  "kind": "library_scan",
  "state": "running",
  "done": 12,
  "total": 40,
  "message": "Reading Benchy",
  "result": null,
  "error": null,
  "created_at": "2026-12-05T03:00:00Z",
  "updated_at": "2026-12-05T03:00:04Z",
  "finished_at": null
}
```

- `state` is `running`, then `done` (with `result`: what the scan found, the new backup, or the check), `failed` (with `error`), `cancelled`, or `interrupted` when Rollcall stopped or restarted while it ran. Nothing is picked up again by itself: start it again.
- `done` of `total` says how far it is; `total` is 0 while that isn't known yet.
- An account runs one job of a kind at a time. Starting a second answers `409`.
- `GET /api/jobs` lists your newest jobs (`?kind=` for one kind; an admin sees everyone's with `?all=true`) and `GET /api/jobs/{id}` reads one. A job is its owner's and admins'; to anyone else it is `404`. Rollcall keeps the last 20 finished jobs of each kind for each account.
- `POST /api/jobs/{id}/cancel` asks a running job to stop. It stops at the next safe point (a scan after the model it is reading, a backup before the file is in place), so the answer may still say `running`.
- [Live updates](settings.md#-live-updates) carry a `change` with topic `jobs` as a job moves and when it ends, so a page can follow one without asking every second.

The main endpoints are:

| Method and path | What it does |
| --- | --- |
| `GET /api/spools`, `POST /api/spools` | List or add spools. The list takes the filters `q`, `material`, `material_family`, `brand_id`, `filament_id`, `location_id` (with the locations inside it), `status`, `color`, `low_stock`, `include_empty`, `favorite`, `finish` and `field.<field id>` (`material`, `material_family`, `brand_id`, `location_id`, `status` and `finish` each take several values separated by commas, such as `status=active,drying`, and match any of them); `sort` (`default`, `remaining`, `recent` or `color`), `hue` (a color family: `red`, `orange`, `yellow`, `green`, `blue`, `purple`, `pink`, `brown`, `black`, `grey` or `white`), `needs_drying=true` and `owner` (`mine` or `shared`); and `limit` and `cursor` for [pages](#-long-lists-come-in-pages) |
| `GET /api/spools/summary` | Counts over every spool the same filters match, for showing beside a partly loaded list: `total`, `mine`, `shared`, `needs_drying` and `hues` (the color families that have a spool). `hue`, `needs_drying` and `owner` narrow `total` only |
| `GET`, `POST /api/label-templates`; `PUT`, `DELETE /api/label-templates/{id}` | Your saved label designs: `{ "name", "design" }`, where `design` is the JSON the labels page writes |
| `DELETE /api/spools/{id}/printer-tag` | Forget the Bambu Lab RFID tag linked to a spool. Spools have `printer_tag` with the tag, or null |
| `GET /api/events` | Live updates as [server-sent events](https://developer.mozilla.org/docs/Web/API/Server-sent_events): a `change` event with `{"topic": "spools", "client": "..."}` after any change you can see, where `topic` is the first part of the changed path and `client` is the `X-Rollcall-Client` header the change was sent with. Topic `*` means some were missed |
| `GET`, `POST /api/custom-fields`; `PUT`, `DELETE /api/custom-fields/{id}` | Your custom fields |
| `PUT /api/spools/{id}/custom` | Set a spool's custom values: `{ "<field id>": "value" or null }`. Filter the spool list with `field.<field id>=value` |
| `GET /api/spools/export.csv`, `POST /api/spools/import` | Your spools as CSV, or add spools from CSV sent as the request body |
| `GET`, `PUT`, `DELETE /api/spools/{id}` | Read, change, or delete a spool |
| `POST /api/spools/{id}/weight` | Adjust the weight, log a print (listed under prints too), or record a weigh-in; a `correction` with `undoes` set to a print's event puts that print back. `allow_empty: false` refuses a change that would use the spool up, with `409` and `{"error": {"code": "would_empty", ...}, "remaining_g", "spool_id"}`; `true` says you mean it. Left out, it is taken as before and stops at 0 g. Taking more than 1.1 times the spool's full weight by hand (`print`, `quick_adjust` or `correction`) is `400` either way, and so is a weigh-in below 0 g |
| `POST /api/spools/{id}/move` | Move a spool and deal with the spool in its way: `{ "location_id", "occupants": "leave" (the default), "swap" or "move", "occupants_to" }`. `swap` puts the spools that are there where this one came from, `move` puts them in `occupants_to` (null for no location). One transaction; returns `spool` and `moved_out` |
| `POST /api/prints/by-hand` | Log a print of several filaments without a file: `{ "name", "filaments": [{ "spool_id", "grams" }], "allow_empty" }` (1 to 32 filaments, each spool once). All are taken or none; returns the print (201) |
| `GET /api/spools/{id}/weight-events?limit=50` | A spool's weight history, newest first; `limit` up to 500 |
| `GET /api/spools/{id}/duplicates`, `POST /api/spools/{id}/merge` | Your other sealed entries of the same filament and spool size; merge `{"spool_ids": [...]}` into this one |
| `GET /api/filaments/hueforge.csv` | Your filaments with a color and a TD value, in HueForge's filament library layout (`Brand,Type,Color,Name,TD,Tags,Secondary_Type,Secondary_Color,Secondary_Strength,Owned,Uuid`). Filaments with more than one color are left out; `X-Skipped` counts those and the ones without a color or a TD value |
| `PUT /api/spools/{id}/favorite` | Star a spool or take its star off: `{ "favorite": true }`. `GET /api/spools?favorite=true` lists only starred spools |
| `POST /api/spools/batch` | One change to up to 500 spools: `{ "ids": [...], "action": "move", "location_id": … }`, `"action": "status", "status": …`, `"action": "favorite", "favorite": …` or `"action": "delete"`. Returns `changed` and, for any spool it couldn't change, `failed` with the reason |
| `POST /api/spools/{id}/split` | Takes one spool out of an entry of several into its own entry; returns the new entry (201) |
| `GET /api/filaments`, `GET /api/filaments/{id}` | Filament products. `color_hexes` lists every color in order (its first two are also `color_hex` and `color_hex_secondary`), `multi_color` is `coextruded`, `gradient` or null, and `finish` is `matte`, `glossy`, `silk`, `translucent`, `sparkle`, `glow`, `marble`, `wood`, `carbon` or null. Spools carry the same three fields; `GET /api/spools?finish=silk` lists only that finish |
| `PUT /api/filaments/{id}` | Change a filament's details (for every spool that uses it). Send `color_hexes` (up to eight) to set every color; without it, `color_hex` and `color_hex_secondary` set the first two. `finish`, `multi_color` and the colors after the second stay as they are when left out, and `null` clears them. A `material_code` that is new is added to the materials. When adding a spool (`POST /api/spools`), a `finish` or `multi_color` that is left out is worked out from the names |
| `PUT /api/filaments/{id}/reorder`; `GET /api/reorder` | Keep at least `{ "reorder_below": n }` spools of a filament (`null` turns it off); the filaments to buy again. Each has `reasons` (`count` for fewer spools than you keep, `days` for running out soon), `reason` in words, `grams_left`, `grams_per_day` and `days_left`; `reorder_below` is null for one listed only for running out |
| `GET /api/reorder/outlook`; `PUT /api/reorder/settings`; `PUT /api/reorder/skip/{filament id}` | How long the `filaments` and `materials` you're using last (`grams_left`, `grams_per_day`, `days_left`) and your `days_ahead`; set it with `{ "days_ahead": 0 to 365 }` (0 goes by count only); `{ "skip": true }` stops suggesting a filament for running out |
| `GET`, `PUT /api/filaments/{id}/tuned`; `DELETE /api/tuned/{id}` | Tuned settings for a filament, per printer or for any printer, and per `nozzle_diameter_mm` (null or left out for any nozzle). `PUT` changes the set with the same printer and nozzle size, or adds one |
| `GET`, `POST /api/spools/{id}/humidity`; `DELETE /api/humidity/{id}` | A spool's humidity readings, newest first: its own (`spool_id` set) and those of the location it's kept in (`location_id` and `location_name` set, `spool_id` null). The newest 200 unless you send `limit` (up to 1000), and `cursor` for the [ones before](#-long-lists-come-in-pages) |
| `GET /api/locations/humidity`; `GET`, `POST /api/locations/{id}/humidity` | The newest reading and `trend` of each location that has one; a location's readings, or add one: `{ "humidity_pct", "temperature_c", "measured_at", "note" }` |
| `GET`, `POST /api/spools/drying`; `POST /api/spools/drying/{id}/end`; `DELETE /api/spools/drying/{id}`; `GET /api/spools/{id}/drying` | The drying runs going on, or start one: `{ "spool_ids": [...], "temperature_c", "planned_min", "dryer_id", "note" }` (all but the spools optional; returns one run per spool). End one now, delete a finished one, or read a spool's runs with what its filament suggests |
| `GET /api/catalog?q=` | Search the community filament catalog. The answer has `enabled`, which is `false` (with no results) when the catalog is turned off |
| `GET`, `PUT /api/admin/ai` | The AI step: `none`, `local` (with `url`, `model`, optional `api_key`) or `claude` (with `api_key`, `model`). Admins only; the key is never returned |
| `POST /api/admin/ai/test` | Ask the chosen model to read a short sample |
| `POST /api/filaments/parse-url` | Read a product page and return a draft |
| `POST /api/filaments/read-label` | Read up to three photos of a label or box with the AI step, `{ "photos": [{ "media_type", "data" }] }` with `data` in base64 (JPEG, PNG, WebP or GIF, each up to 5 MB), and return a draft like `parse-url`'s, with `lot_number` and every field's source `llm`. Saves nothing and keeps no photo. 400 when there is no AI step |
| `GET /api/ai` | Whether there is an AI step: `provider` (`none`, `claude` or `local`) and `reads_labels`, for any account |
| `GET`, `PUT`, `DELETE /api/barcodes/{code}`; `GET /api/filaments/{id}/barcodes` | What a scanned code is (`spool_id` for a spool's label code; `filament`, its in-stock `spools` and `restock_from`, your newest spool of it to buy again, for a linked barcode); link it to one of your filaments with `{ "filament_id" }`, or unlink it; the codes linked to a filament |
| `POST /api/orders/parse` | Read the filament in a pasted order email: `{ "text": … }` returns `items`, each with `line`, `brand_name`, `material_code`, `color_name`, `color_hex`, `finish`, `weight_g`, `diameter_mm`, `quantity`, `unit_price` and `currency`. Saves nothing |
| `GET`, `PUT /api/orders/settings` | Whether you track orders: `{ "enabled" }`. It only shows or hides the pages; the order endpoints work either way |
| `GET`, `POST /api/orders`; `GET`, `PUT`, `DELETE /api/orders/{id}` | Your [orders](orders.md). The list takes `status` (several separated by commas: `quote`, `confirmed`, `printing`, `ready`, `pickup`, `shipped`, `completed`, `cancelled`), `customer_id` and `q` (`#12` matches order 12). An order has `number`, `status`, `customer_id`, `address_id` (one of the customer's addresses, with `address` in full), `source`, `external_ref`, `currency`, `discount`, `shipping`, `tax`, `due_date`, `paid_at`, `shipped_at`, `carrier`, `tracking`, `notes`, `invoice_note` and `items` (`description`, `quantity`, `unit_price`, `model_id`, `filament_id`, `notes`), and adds `payments`, `amount_paid`, `balance`, `subtotal`, `total`, `pieces`, `printed`, `grams`, `cost`, `profit` and, for one order, `events`. `paid_at` is when the payments first covered the total. `POST` and `PUT` take the same fields; `paid: true` records a payment of what is still owed; a `PUT` sets every field, and keeps an item that sends its `id` |
| `POST /api/orders/{id}/status` | Move an order to `{ "status", "note" }`; it is added to its `events`, and `shipped` sets `shipped_at` |
| `GET`, `PUT /api/orders/invoice` | What your invoices and quotes carry: `business_name`, `business_details`, `logo` (a `data:image/png`, `jpeg`, `webp` or `gif` `;base64,` URL, at most 500 KB) and `note`. A `PUT` sets all four |
| `GET`, `PUT /api/orders/email` | How your invoices are emailed: `reply_to`, `subject` and `message` (with `{Kind}`, `{number}`, `{customer}`, `{business}`, `{total}` and `{due}` for the app to fill in), plus `server_ready` and `sent_from` from the server's mail settings |
| `POST /api/orders/{id}/email` | Email an order's invoice or quote: `to`, `subject`, `text`, and `pdf` (the file in base64, at most 5 MB, optional) with `pdf_name`. Sent from the server's address with your business name, replies to your `reply_to`; noted in the order's `events`. 503 with the reason when it can't be sent (an admin sees the mail server's own reason; a member a plain one). A member sends only to the order's customer's saved address (400 otherwise), at most 20 an hour (429), and only with Orders on (404). Answers with the order |
| `POST /api/orders/{id}/payments`; `DELETE /api/orders/{id}/payments/{payment_id}` | Record a payment toward an order (`amount`, `method`, `paid_on` (today unless given), `note`), or delete one. Both answer with the order |
| `GET`, `POST /api/payment-methods`; `PUT`, `DELETE /api/payment-methods/{id}` | The ways you take payment, listed on invoices: `name`, `details`, `surcharge_pct`, `surcharge_flat`, `recommended`, `on_invoices` (true unless given). Payments keep a deleted method's name |
| `POST /api/orders/{id}/items/{item id}/prints`; `DELETE /api/orders/{id}/items/{item id}/prints/{print id}` | Count one of your prints toward an item: `{ "print_id", "pieces" }` (1 to 100000; sending it again changes the pieces), or take it off |
| `GET`, `POST /api/customers`; `GET`, `PUT`, `DELETE /api/customers/{id}` | Your customers: `name`, `email`, `phone`, `notes`, with `addresses`, `order_count` and `spent` (per currency). Deleting one keeps its orders, without a customer |
| `POST /api/customers/{id}/addresses`; `PUT`, `DELETE /api/customers/{id}/addresses/{address id}` | A customer's addresses: `{ "label", "recipient", "line1", "line2", "city", "region", "postal_code", "country" }` (`label` and `line1` needed). Each returns the customer. Orders shipping to a deleted address keep their customer, without an address |
| `PUT /api/orders/{id}/items/{item id}/printed` | Mark pieces of an item printed by hand: `{ "pieces" }` (0 or more), besides the prints counted toward it. The item's `printed` adds both, and `printed_by_hand` says how many were marked |
| `GET /api/auth/status` | Whether anyone is signed in, and whether registration is open |
| `POST /api/auth/login`, `POST /api/auth/register`, `POST /api/auth/logout` | Sign in, create an account, sign out |
| `PUT /api/account/password`; `GET`, `POST /api/account/tokens`; `DELETE /api/account/tokens/{id}` | Your password and API tokens. A new token takes `{ "name", "scope": "read", "write" (the default) or "full", "expires_in_days": 1 to 3650 (left out, it doesn't expire) }`. Tokens list `scope`, `last_used_at`, `expires_at` and `expired` |
| `GET`, `PUT /api/locations/{id}/shares`; `DELETE /api/locations/{id}/shares/{user_id}` | Who your location is shared with; share it, change the access, or stop sharing |
| `PUT /api/locations/shares`; `DELETE /api/locations/shares/{user}` | Share every location you own with an account at once: `{ "username", "access": "view" (the default) or "edit" }` returns `{ "locations": n }`. The `DELETE` stops sharing all of them with an account, named by its id or username |
| `GET`, `POST /api/users`; `PUT`, `DELETE /api/users/{id}`; `PUT /api/users/{id}/password` | Accounts (admins only). An account has `role` (`admin`, `member` or `viewer`) and `is_admin`, which is true for an admin. `POST` takes an optional `role` (`member` when left out); `PUT` takes `{ "role" }`, or `{ "is_admin" }` as before 0.2.0, where `false` takes admin away and leaves a viewer a viewer |
| `GET`, `PUT /api/admin/settings` | Whether registration is open, whether non-admins can use local network addresses, and the megabytes each account may upload (`registration_enabled`, `local_network_for_all`, `storage_quota_mb`, where `null` is no limit; admins only). A `PUT` changes only the ones it names |
| `GET /api/storage` | The room your photos and uploaded model files take: `used_bytes`, and `quota_bytes` (`null` with no limit). An upload that doesn't fit answers `413` |
| `GET /api/update`; `POST /api/update/check` | Whether a newer build is out: `version`, `commit`, `channel`, `checking`, `checked_at`, `error`, `newer` with its `commit`, `changes`, `published_at` and `url`, and `latest_release` (`version`, `published_at`, `url`) with `release_newer` when that release's version is higher than this one. `POST` looks now, at most once a minute (admins only) |
| `GET /api/about` | This Rollcall: `version`, `commit` and `commit_url`, `channel` (`release` or `preview`), the Docker `image_tags` of that channel, `repository_url`, `changelog_url`, `docs_url` and `license`. For admins, `details` adds `install` (`docker` or `native`), `platform`, `started_at`, `database`, `database_version` and `software` (Rust and the main libraries, each `{ "name", "version" }`) |
| `GET`, `POST /api/admin/backups` | List the backups, their schedule and the remote storage (`settings`, `folder`, `backups`, `remote`), or make a backup now (admins only). Each backup has `encrypted` and `check` (`checked_at`, `ok`, `detail`; null when it was never checked). `POST` waits and answers `201` with the new file; `POST /api/admin/backups?background=true` answers `202` with a [job](#-background-jobs) of kind `backup` |
| `PUT /api/admin/backups/settings` | Change the schedule: `enabled`, `interval_hours`, `keep`, and `check_after` (check each backup after it is made; left out, it stays as it is) |
| `PUT /api/admin/backups/password` | `{ "password" }` sets the password new backups are encrypted with (at least 8 characters); empty removes it. Never returned: `settings.password_set` says whether there is one |
| `PUT /api/admin/backups/remote`, `POST /api/admin/backups/remote/test` | The S3-compatible storage backups are copied to: `enabled`, `endpoint`, `region`, `bucket`, `prefix`, `access_key`, `secret_key`, `path_style`. A `secret_key` left out keeps the saved one, and it is never returned (`secret_key_set`). `last_at`, `last_name`, `last_error` and `last_error_at` say how copying went. `test` lists the bucket and answers `{ "backups": n }`, or `400` with what the storage said |
| `GET`, `DELETE /api/admin/backups/{name}` | Download or delete a backup |
| `POST /api/admin/backups/{name}/check` | Check that a backup can be restored, without touching anything: `202` with a [job](#-background-jobs) of kind `backup_check`, whose `result` is the check. For a protected backup the saved password doesn't open, send `{ "password" }` |
| `POST /api/admin/backups/{name}/restore` | Replace everything with a saved backup. `409` when its saved secrets were encrypted with another `SECRET_KEY`; `?without_secrets=true` restores without them. `409` with code `backup_password` when it is protected and the saved password doesn't open it (`wrong` is true when the one you sent didn't either): send the password, percent-encoded, in the `X-Backup-Password` header |
| `POST /api/admin/restore` | The same, with the backup file (`.zip` or `.zip.enc`) as the request body |
| `GET /api/jobs`, `GET /api/jobs/{id}`, `POST /api/jobs/{id}/cancel` | [Background jobs](#-background-jobs): list yours, read one, or ask a running one to stop |
| `POST /api/models/scan` | Scan the library folder (admins only): `202` with a [job](#-background-jobs) of kind `library_scan`, whose `result` is `models_added`, `files_added` and `files_removed`. It used to wait and answer `200` with those counts |
| `GET`, `POST /api/models`; `GET`, `PUT`, `DELETE /api/models/{id}` | Your [model library](models.md#-model-library). The list takes `q`, `tag`, `designer`, `license`, `format`, `parent_id`, `sort`, and `limit` and `cursor` for [pages](#-long-lists-come-in-pages). `POST` adds a model from files sent as `multipart/form-data`. One model comes with its files and the prints of it |
| `POST /api/models/{id}/files`; `DELETE /api/model-files/{id}`; `GET /api/model-files/{id}/file` | Add files to a model, delete one, or read one (`?download=true` to save it) |
| `GET /api/models/{id}/download` | All of a model's files in one ZIP |
| `GET`, `PUT`, `DELETE /api/models/{id}/thumbnail` | A model's picture |
| `POST /api/models/batch` | Tag, move or delete several models at once |
| `GET /api/models/duplicates`; `GET /api/models/facets` | Files that are in your library more than once; the tags, file kinds and sources, for filters |
| `POST /api/model-files/{id}/open-link`; `GET /api/open/{token}/{name}` | A short-lived link a slicer opens a model file with (**Open in Bambu Studio** or **OrcaSlicer**), and the file by that link, without a sign-in |
| `PUT /api/prints/{id}/model` | Say which model a print was: `{ "model_id" }`, or null |
| `GET /api/brands`, `GET /api/materials` | Lookup lists. Each material has `filament_count`, the filaments of every account that use it |
| `POST /api/materials`; `PUT`, `DELETE /api/materials/{id}` | Add a material by its `code` (the rest is optional and otherwise worked out from the code), change one (its defaults, and its `code` and `family` when sent), or remove one that no filament uses (`409` otherwise). Admins only; anyone adds a material by using a new `material_code` on a filament |
| `GET`, `POST /api/reusable-spools`; `PUT`, `DELETE /api/reusable-spools/{id}` | The reusable spools refills go on, with their empty weight (admins change them) |
| `GET /api/spool-weights` | The empty weights of regular spools by brand, which new spools start with |
| `GET`, `POST /api/locations`; `PUT`, `DELETE /api/locations/{id}` | Storage locations, with `parent_id` (the one it sits in), `capacity` (spools it holds) and `spools_here` |
| `PUT /api/locations/order` | Put your locations in order: `{ "ids": [...] }` lists your own locations, first to last, and gives each its place (`sort_order` 1, 2, 3 and so on). Send the ones that share a parent; returns every location |
| `POST /api/locations/batch` | Add `count` locations (at most 100) named "`name` 1", "`name` 2" and so on, from `start` (1 by default), otherwise like `POST /api/locations`; names you have are skipped |
| `GET /api/activity?before=&spool_id=&limit=50` | Who changed what, newest first; `before` takes the last entry's id to page back |
| `GET`, `POST /api/printers`; `PUT`, `DELETE /api/printers/{id}` | Printers, with `power_w` (watts while printing) and `extra_nozzles`: `[{ "tool", "diameter_mm" }]` for tools 1 to 15 (`nozzle_diameter_mm` is tool 0's; left out of a `PUT`, they stay), `filament_slots` (1 to 32, for loading spools when the printer isn't connected; null means one per tool), and `loaded`: the spools in its slots, `[{ "slot", "spool_id", "name", "color_hex" }]` |
| `GET /api/printer-connections`; `PUT`, `DELETE /api/printers/{id}/connection`; `PUT /api/printers/{id}/slots/{slot}` | How Rollcall follows a printer: `{ "kind": "bambu", "moonraker", "prusalink" or "octoprint", "host", "serial", "username", "secret", "enabled" }` (the secret is never sent back), with `live` (state, job, `trays`, and for Bambu Lab `ams` units and `faults`) and the spool picked for each slot (`{ "spool_id" }`, null to empty it). A Bambu Lab slot number is `unit * 4 + tray`, 254 for the external spool; elsewhere it is the tool's index |
| `GET`, `PUT /api/settings` | Low-stock threshold, default currency, `electricity_rate` (per kWh; null leaves power out), `humidity_alert_pct` (0 to 100; null tells about no humidity) and `quick_deduct_1_g`, `quick_deduct_2_g` (the two quick buttons, more than 0 and at most 5000; left out, they stay). A `PUT` sets the first four, so send back the ones you don't change |
| `GET /api/equipment/wear`; `PUT /api/equipment/{id}/wear`; `POST /api/equipment/{id}/wear/reset` | What each item has printed while on a printer (`prints`, `hours`, `grams`, `abrasive_grams`, `due`, `due_reason`, `periods`); set `{ "replace_after_hours", "replace_after_g", "replace_after_abrasive_g", "installed_since" }` (null for no limit); start the counters again |
| `GET`, `POST /api/equipment`; `GET`, `PUT`, `DELETE /api/equipment/{id}` | Equipment and accessories, with `nozzle_diameter_mm`, `plate_surface` and `installed` (on its printer now; false without a printer). Filters: `category`, `brand_id`, `printer` (an id or `none`), `q`, `include_retired` |
| `GET /api/photos?spool_id=` (or `filament_id`, `equipment_id`); `POST /api/photos` | List photos, or upload one as `multipart/form-data` with an owner id, a `file`, and an optional `caption` |
| `GET`, `PATCH`, `DELETE /api/photos/{id}`; `GET /api/photos/{id}/file` | A photo's details, its caption, deleting it, and the image itself |
| `GET /api/prints?pending=true`; `POST /api/prints?name=<file name>` | Prints, or log one: send G-code (or just its comment lines) as the body. It waits to be printed (`awaiting_print: true`) unless you add `printed=true`. A body can be up to 256 MB (`413` beyond that). A print has `created_at` (when it was logged or sliced, which never changes), `finished_at` (when it finished or was marked printed; null while it waits) and `started_at` (when a connected printer started it, when that is known); lists are ordered by `finished_at`, or `created_at` without one, and come 50 at a time unless you send `limit` (up to 500), with `cursor` for the [ones before](#-long-lists-come-in-pages). Each filament of a print (`slots`) has what it was when it was taken, which stays when the spool is deleted or its price changes: `filament_id`, `used` (`brand_name`, `material_code`, `color_name`, `color_hex`), `cost` and `currency`; `spool` is the spool as it is now, or null once it's deleted. The print has `power_wh`, `power_cost` and `power_currency`, worked out when it was logged. A filament a printer reported without grams has `printer_slot_label` (like `AMS 2 · slot 3`) and, when the AMS counted it, `estimated_grams`: a suggestion only, taken when you send `grams` |
| `POST /api/prints/{id}/printed` | A waiting slice was printed: take its filament now (`409` if it already was) |
| `GET`, `PUT`, `DELETE /api/prints/{id}`; `PUT /api/prints/{id}/slots/{slot}`; `POST /api/prints/{id}/slots/{slot}/undo` | A print; delete it and put its filament back; take a filament from a spool (`spool_id`, `remember`, `grams` for one that has none yet, and `allow_empty` as for a spool's weight) or skip it (`skip: true`); `grams` alone only sets them; undo one. `PUT` sets `{ "project_id", "outcome", "duration_s" }`, where `outcome` is `success` or `failed` and `duration_s` (seconds; left out, it stays) how long it ran. Prints have `duration_s`, `power_cost` and `power_currency` |
| `POST /api/prints/{id}/again` | Log a print once more, from the same spools |
| `GET`, `PUT /api/slicer-profiles`; `DELETE /api/slicer-profiles/{name}` | Which Rollcall filament each slicer preset is, in each color (`color_hex`, empty for any color) |
| `GET /api/stats` | Dashboard numbers. `spools_in_stock` and `remaining_kg` cover everything you can see; `shared_spools_in_stock` and `shared_remaining_kg` are the part of them that belongs to other people. `value_left` is what the filament left on your own spools in stock is worth (price times the share left), one `{currency, amount}` per currency, largest first; `unpriced_spools` counts your spools in stock without a price |
| `POST /api/mcp` | The MCP server for AI assistants (Streamable HTTP, JSON-RPC). `GET`, `PUT /api/mcp/settings` with `{ "write" }` turns changes on or off |
| `POST /api/spools/scale` | A scale's reading: `{ "spool", "tag_uid", "weight_g" }`. See [a scale](spools.md#-a-scale-that-reads-nfc-tags) |
| `GET`, `POST /api/notifications/channels`; `PUT`, `DELETE /api/notifications/channels/{id}`; `POST .../{id}/test` | Where your notifications go. The token is never sent back; `token_set` says there is one. `events` lists what it's told besides `on_low_stock`, `on_print_pending` and `on_drying_due`: any of `print_finished`, `print_failed`, `printer_offline`, `printer_error`, `humidity_high`, `spool_emptied`, `drying_finished`, `backup_failed`, `backup_ok`, `update_available`. Left out, a new channel gets the defaults and a saved one keeps its own. A webhook with `"target": "hmac"` signs its body |
| `GET`, `POST /api/mqtt-inputs`; `DELETE /api/mqtt-inputs/{id}` | The MQTT topics your sensors are read from: `{ "topic", "kind": "humidity" or "scale", "spool", "location_id" }`. The list comes as `{ "broker", "inputs" }`, where `broker` says whether the server has one |
| `GET`, `PUT /api/admin/integrations` | The mail server and MQTT broker (admins), with `mqtt_tls` (`off`, `on` or `insecure`) and `mqtt_ca` (PEM; empty removes it). `secrets_encrypted` and `secrets_unreadable` say how saved secrets are kept |
| `POST /api/admin/integrations/test-email` | Send a test email with the saved mail server to `{ "to" }` (admins). 503 with the reason when it doesn't go through |
| `GET /api/stats/stores` | The names you've typed in a spool's or an equipment item's From, each once, most used first |
| `GET /api/stats/usage?months=12&tz=-300` | What your prints used over the last 1 to 120 months: totals, by month, material, brand, printer and project. `tz` is how many minutes your clock is ahead of UTC (`-300` for New York in winter, `60` for Berlin), from `-840` to `840`; months are that clock's months, and UTC months without it. Costs are the ones kept with each print. `other_grams` and `other_costs`, on the totals, each month, and each material and brand, are filament that left spools without a logged print (weigh-ins, quick deducts, new remaining weights, scale readings): per spool and month, what those removed less what they put back and never below zero. They are not part of `grams` and `costs` |
| `GET`, `POST /api/projects`; `GET`, `PUT`, `DELETE /api/projects/{id}` | Your projects: `{ "name", "notes", "archived" }`, with their print count, grams, costs, `hours` and `power_cost`. `GET /api/prints?project_id=` lists a project's prints |
| `GET`, `PUT /api/projects/{id}/filaments` | What a project plans to use: `PUT` replaces it with `[{ "filament_id", "grams" }]`; each comes back with `used_g`, `in_stock_g` and `short_g` |
| `GET`, `POST /api/queue`; `PUT`, `DELETE /api/queue/{id}`; `PUT /api/queue/order` | The print queue, top first: `POST` adds `{ "model_id", "plate", "copies", "printer_id", "note" }` at the bottom, `PUT /api/queue/{id}` changes those (but the model) and `done_by_hand`, and `PUT /api/queue/order` takes `{ "ids" }`, every entry top first. Each entry comes back with `done`, `seconds_each`, `needs` (`grams`, `in_stock_g` and `short_g` for the copies left) and `covered` |
| `GET /api/health` | Health check: `{"status":"ok"}`, or `503` with `{"status":"unavailable", "error": …}` when the database doesn't answer within 2 seconds. No sign-in needed |
| `GET /metrics` | [Prometheus metrics](metrics-and-webhooks.md#-metrics), with the `METRICS_TOKEN` as bearer token. Not under `/api` |

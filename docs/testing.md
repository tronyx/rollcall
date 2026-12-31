# 🧪 How it is tested

[← All documentation](README.md)

## 🦀 Backend

```bash
cd backend
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p rollcall-connector
```

`backend/` is a Cargo workspace of three crates: Rollcall itself, `link` (what Rollcall and the Rollcall Connector share) and `connector` (the [Rollcall Connector](connector.md)). Without `--all` or `--workspace`, `cargo fmt`, `cargo clippy` and `cargo test` cover Rollcall's crate only. `cargo test --workspace` builds the Rollcall Connector with `test-plain`, a tunnel and pairing without TLS that Rollcall's tests turn on, so `cargo test -p rollcall-connector` runs the Rollcall Connector's tests again without it, as the image builds it.

The API tests run on the database that `TEST_DATABASE_URL` names (or `DATABASE_URL` if it isn't set). Each test gets its own fresh database with the migrations applied, so tests never see each other's data:

| Database | `TEST_DATABASE_URL` | Each test gets |
| --- | --- | --- |
| PostgreSQL | `postgres://rollcall:rollcall@localhost:5432/rollcall` (`docker compose up -d db`) | A new database `rc_test_<random>`, copied by the server from one migrated once per run (`CREATE DATABASE ... TEMPLATE`) |
| SQLite | `sqlite:` | A new file in the temp folder |
| MySQL/MariaDB | `mysql://root:password@localhost:3306/` | A new database `rc_test_<random>`, a copy of one migrated once per run (the migrations are slow there). A test checks that a copy matches its template table for table and row for row |

The user needs permission to create databases. The test databases are left behind, so use a throwaway server.

- **API tests** (`backend/tests/api/`) call the real router: a spool's whole life (adding it, weight changes and undo, the dashboard numbers), search and filters, and validation errors. They are one test program, `api`, with a module for each area (`spools.rs`, `prints.rs`, `printers.rs`, `backups.rs`, `auth.rs` and so on) and the Rollcall Connectors they share in `backend/tests/common/mod.rs`. A new test goes next to related tests in the module for its area; `cargo test --test api <name>` runs the ones whose name matches.
- **Hosted tests** (`backend/tests/hosted/`) are a second test program, `hosted`, for a Rollcall with `ROLLCALL_HOSTED` on. The setting is one for the whole process, so these tests can't live in `api`; they use the same Rollcall Connectors. `cargo test --test hosted` runs them.
- **Parser tests** run the link parser on saved product pages in `backend/tests/fixtures/`. They never use the network, so a store changing its page can't break the build.
- **Unit tests** next to the code cover the color and brand tables, the title and text patterns, and the safety check for private addresses.
- **The tunnel and the Rollcall Connector** (`backend/link`, `backend/connector`) have unit tests next to their code: the tunnel's frames, discovery, the Rollcall Connector's list and what it refuses, its state files, pairing, connecting again after Rollcall restarts, and its page's sign-in and API.

### 📜 The API's description

The OpenAPI document is made from the code (see [the architecture](architecture.md#-the-apis-description)), and these tests keep every copy and every hand-written part of it true:

- **`docs/openapi.json` is current** (`openapi::tests::the_committed_document_is_current`, a unit test). After changing an endpoint or a type it sends or takes, run `cargo run -- openapi > ../docs/openapi.json` in `backend/`, then `npm run gen:api` in `frontend/`.
- **Every operation is a real route, guarded as it says** (`backend/tests/api/openapi.rs`). Each documented operation is called on the real router: without signing in, the open ones answer and the others say 401; as a member, none is "not routed", and exactly the ones marked admin-only refuse.
- **No route without a description**: a plain `route` call in `backend/src` fails a unit test (the two exceptions are named there), and so does a schema name used by two types, a reference that leads nowhere, or an operation without a summary, an area or an answer.
- **A description says what its handler does**: the answer type in `responses(...)` must be the `Json<...>` the function returns, and a `Query<...>` it takes must be in `params(...)` (`openapi::tests::a_description_says_what_its_handler_takes_and_answers`).
- **The frontend's generated types are current**: `npm run lint` ends with `npm run check:api`, which fails when `src/lib/api/schema.d.ts` isn't what `docs/openapi.json` gives.

Queries aren't checked when the code compiles, since one query runs on three databases. The API tests are what catch a broken query, so a change to a query or the schema should be tested on all of them; CI does that on every pull request. A schema change needs a migration for each database: a new file in `backend/migrations/postgres/`, `sqlite/` and `mysql/`.

## 💻 Frontend

```bash
cd frontend
npm run lint && npm run check && npm test && npm run build
```

- **`npm run lint`** runs Prettier for the formatting, then ESLint (`eslint.config.js`: the recommended rules of ESLint, typescript-eslint and `eslint-plugin-svelte`) for mistakes, then `npm run check:api`, which fails when the generated API types (`src/lib/api/schema.d.ts`) are not what `docs/openapi.json` gives. `npm run gen:api` writes them again.
- **`npm run check`** is `svelte-check`, which is TypeScript for the components too.
- **`npm test`** runs the Vitest tests, which sit next to what they test as `*.test.ts`:
  - **Unit tests** for the helpers in `src/lib/util/`: formatting, search, labels, the scan codes and so on.
  - **The API client** (`src/lib/api/client.test.ts`): errors in the server's words, timeouts, retries of slow requests, being signed out, and the view-only notice.
  - **Live updates** (`src/lib/state/live.test.ts`): one connection for all listeners, which topics a listener is told, and connecting again after the connection drops.
  - **The shared lists and the paged spool list** (`src/lib/state/lookups.svelte.test.ts`, `spoolList.test.ts`): what is fetched when, and what a change makes them read again.
  - **Component tests** render a component in jsdom with `@testing-library/svelte` and press its buttons: the spool picker, quick deduct on a spool card with its "Take the rest" warning, the end of a paged list, the reorder list, the view-only notice, the catalog search, the update notice, the About page and the barcode scan dialog (**Add a new spool**, **Add another**). A component test starts with `// @vitest-environment jsdom`; `src/lib/testing/` has a spool to test with and a stand-in for the server.
- **`npm run build`** is the production build.

### End to end

One Playwright test (`frontend/e2e/smoke.spec.ts`) goes through the app in a real browser, as a new user would: it creates the first account, adds a spool by hand, logs a print by hand, and checks that the print's filament came off the spool.

It needs a Rollcall server on an **empty database**, because the first account can only be created once. With the frontend built and the backend compiled:

```bash
cd frontend
npm run build
npx playwright install chromium   # once

# In another terminal: a server on a throwaway SQLite file.
cd backend
rm -f /tmp/rollcall-e2e.db
DATABASE_URL=sqlite:///tmp/rollcall-e2e.db BIND_ADDR=127.0.0.1:8099 \
  STATIC_DIR=../frontend/build UPLOAD_DIR=/tmp/rollcall-e2e-uploads \
  BACKUP_DIR=/tmp/rollcall-e2e-backups cargo run --release

# Back in frontend/, with the setup code the server logged at start-up:
E2E_BASE_URL=http://127.0.0.1:8099 E2E_SETUP_CODE=XXXX-XXXX-XXXX npm run e2e
```

Delete the database file before each run. CI doesn't run this test: it is for checking a larger change to the interface by hand before it is merged.

## 🏠 The Rollcall Connector's page

The Rollcall Connector's page (`connector-ui/`) has its own packages and lock file, and the same checks as the frontend:

```bash
cd connector-ui
npm ci
npm run lint && npm run check && npm test && npm run build
```

`npm run lint` there is Prettier and ESLint, with no generated API types to check.

## 🔧 On GitHub

`.github/workflows/tests.yml` runs on every pull request, and on every push to `develop`, `main` and `preview/` branches. Other branches are tested by their pull request's run, and a new commit on a pull request stops the run for the one before it:

| Job | What it checks |
| --- | --- |
| Lint | actionlint (with shellcheck) on the workflows, shellcheck on the shell scripts, hadolint on the two Dockerfiles, `scripts/versions.py` for the version numbers, `scripts/changelog.py check` on the entries in `changelog.d/`, and markdownlint on the documentation |
| Backend | The API tests on PostgreSQL 18, SQLite, MariaDB 11.4 and MySQL 8.4, as four jobs side by side, each server keeping its data in memory. The PostgreSQL job also runs rustfmt, clippy, the unit tests of the whole workspace, and the Rollcall Connector's tests on their own. **Backend (Rust)** passes when all four do |
| Frontend | The four checks above (not the end-to-end test) |
| Rollcall Connector page | The same four checks in `connector-ui/` |
| Dependency advisories | `cargo audit` on the backend's crates and `npm audit` on the frontend's and the Rollcall Connector page's packages, for known vulnerabilities. A finding fails the job (for npm, one rated high or critical), on a pull request too; an unmaintained or yanked crate is only listed. No other job waits for it, so it never holds back an image. An advisory with no fix yet, or about code Rollcall doesn't use, gets an `--ignore` for exactly that id in the workflow, with the reason |
| Docker image | Builds the image on `amd64` and `arm64`, starts it next to PostgreSQL 18 and on its own with SQLite, checks the API, the web interface, saving a spool and the health check, and scans it with Trivy |
| Rollcall Connector image | Builds the Rollcall Connector's image on `amd64` and `arm64`, checks that it is built without `test-plain`, starts it, checks that the setup code and the certificate fingerprint reach its log and that its page answers, and scans it with Trivy |
| Native build | Builds the static Linux server for x86_64 and aarch64 and packs the downloads. It installs each one as a systemd service with `install.sh`, then checks the API, the `rollcall` command, an upgrade, and uninstalling. The x86_64 download is also installed in Debian 13, Ubuntu 24.04, Rocky Linux 9 and Oracle Linux 9 containers |
| Native build (FreeBSD) | In a FreeBSD 14 virtual machine: builds the server, runs the API tests on SQLite, and installs and starts the rc.d service. It's slow, so it runs only for a pull request into `main`, a push to `main`, the weekly run and a run started by hand |
| Still the newest commit | On `develop` and `main` only: whether this run's commit is still the newest on its branch. When a later push has landed, the two publish jobs skip, so an older run that finishes last can't put an older build on the tags |
| Publish | On `develop` and `main` only: tags the tested images (see [Docker](docker.md)) |
| Publish the Rollcall Connector's Docker image | On `develop` and `main` only: tags the tested Rollcall Connector images, and signs them with cosign (see [checking the image's signature](connector.md#-checking-the-images-signature)) |
| Publish the native downloads | On `develop` and `main` only: puts the tested downloads on the `develop-build` or `latest` release (see [Installing without Docker](native-install.md)) |

It also runs each Monday, so a new Rust release or runner image that breaks the build shows up without a push. The Dockerfile's base images are pinned by digest, and Dependabot raises them.

`.github/workflows/docs.yml` builds the [docs site](https://docs.rollcallapp.dev/) with `mkdocs build --strict` when a change touches the docs, so a link or anchor that leads nowhere fails the check. A release publishes the site on GitHub Pages.

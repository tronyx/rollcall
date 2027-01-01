# 🤝 Contributing

Thanks for wanting to help! Bug reports, ideas and pull requests are all welcome.

## 🐛 Reporting a bug

Found a security vulnerability? Please don't open an issue: see the [security policy](SECURITY.md).

[Open a bug report](https://github.com/tronyx/rollcall/issues/new?template=bug_report.yml). The form asks for:

- What you did and what happened, with a screenshot for anything in the web interface.
- The product link, if a link was parsed wrongly.
- How you run Rollcall (Docker image or built from source) and which version.
- The server log around the problem: `docker compose logs rollcall --tail 100`, or **Download logs** under **Settings › Logging**. For more detail, pick **Debug** there first and try again.

## 💡 Suggesting a feature

[Open a feature request](https://github.com/tronyx/rollcall/issues/new?template=feature_request.yml) describing what you'd like to do and why. For anything bigger than a small fix, please do this before writing code, so we can agree on the approach and your time isn't wasted.

## 🔨 Making a change

1. Fork the repository, then clone your fork:

   ```bash
   git clone https://github.com/<your_name>/rollcall.git
   cd rollcall
   ```

2. Create a branch from `develop`:

   ```bash
   git checkout -b my-new-feature develop
   ```

3. Make your change. Keep each pull request to one change.

4. Start PostgreSQL and run the checks. You need Rust (stable), Node 26 and Docker:

   ```bash
   docker compose up -d db
   cp .env.example backend/.env

   cd backend
   cargo fmt --all --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   cargo test -p rollcall-connector

   cd ../frontend
   npm ci
   npm run lint
   npm run check
   npm test
   npm run build
   ```

   `backend/` is a Cargo workspace: Rollcall, `link` (what Rollcall and the Rollcall Connector share) and `connector` (the [Rollcall Connector](../docs/connector.md)), hence `--all` and `--workspace`. If you change the Rollcall Connector's page, run the same four npm checks in `connector-ui/` too.

   `cargo test` needs `TEST_DATABASE_URL` (or `DATABASE_URL`, from `backend/.env`): each API test gets a fresh database of its own and runs the migrations in it. The parser tests use saved pages in `backend/tests/fixtures/` and never go online.

   Rollcall runs on PostgreSQL, SQLite and MySQL/MariaDB with the same queries. If you change a query or the schema, run the API tests on each; [How it is tested](../docs/testing.md#-backend) has the URLs. SQLite needs no server:

   ```bash
   TEST_DATABASE_URL=sqlite: cargo test --test api
   ```

   A schema change needs a migration for each database, in `backend/migrations/postgres/`, `sqlite/` and `mysql/`.

   GitHub also lints the workflows ([actionlint](https://github.com/rhysd/actionlint)), the shell scripts ([ShellCheck](https://www.shellcheck.net/)), the `Dockerfile` ([hadolint](https://github.com/hadolint/hadolint), set up in `.hadolint.yaml`), the entries in `changelog.d/`, and the Markdown files ([markdownlint](https://github.com/DavidAnson/markdownlint-cli2), set up in `.markdownlint.json`). If you change any of those, you can run the same checks locally:

   ```bash
   docker run --rm -v "$PWD:/repo" -w /repo rhysd/actionlint:1.7.12
   shellcheck -s sh docker/rollcall.sh packaging/install.sh packaging/rollcall-cli.sh packaging/rollcall.rc scripts/package-native.sh
   shellcheck .github/scripts/test-native-install.sh
   docker run --rm -v "$PWD:/repo" -w /repo hadolint/hadolint hadolint --config .hadolint.yaml Dockerfile Dockerfile.connector
   python3 scripts/versions.py
   python3 scripts/changelog.py check
   docker run --rm -v "$PWD:/workdir" davidanson/markdownlint-cli2 "**/*.md"
   ```

   If you change the `Dockerfile`, build the image and try it. GitHub also builds and tests it on amd64 and arm64:

   ```bash
   docker compose --profile full up -d --build
   ```

5. Commit, push, and open a pull request against `develop`:

   ```bash
   git add -A
   git commit -m "Add some feature"
   git push origin my-new-feature
   ```

## 📏 Code style

- **Formatting is automatic.** `cargo fmt` for Rust and Prettier (`npm run format`) for the frontend. CI checks both.
- **No warnings.** Clippy runs with `-D warnings`, `svelte-check` with `--fail-on-warnings`, and ESLint is part of `npm run lint`. Fix the code rather than silencing a lint.
- **SQL lives in `backend/src/repo/`**, written once for all three databases with `db::q(...).bind(...)`. Values are always bound, never pasted into the SQL. Routes stay thin.
- **Schema changes are new migrations.** Never edit a migration that has been released; add a new file in `backend/migrations/`.
- **Rebuilding a table on SQLite** (it can't drop or change a CHECK) deletes the rows that point at it through `ON DELETE CASCADE`, because foreign keys are on while a migration runs. Copy each such table aside first and put its rows back after, as `sqlite/0062_order_status_unchecked_indexes.sql` does. Better still, check a value list such as a status in the app, not in a CHECK, so a new value needs no rebuild.
- **The parser never fails because data is missing.** A new extractor fills only the fields it is sure of, and gets a saved fixture page and a test in `backend/tests/fixtures/`.
- **Mobile first.** The interface is used next to a printer, on a phone. Check new screens at phone width, with large enough tap targets, and in dark mode.
- **Colors come from the theme.** Use `accent-*` for the accent and Tailwind's `slate-*` for greys, which every theme redefines, and the names in `frontend/src/app.css` for surfaces and lines (`bg-page`, `bg-card`, `bg-raised`, `ring-line`, `ring-line-strong`, `border-line-soft`), which are right in light and dark without a `dark:` pair. Status colors (green, amber, red) stay as they are in every theme. Look at a new screen in dark mode, in one other theme and with **Workshop mode** on.
- **Doc comments, briefly.** Say what something does and, where it isn't obvious, why.
- **A new or changed endpoint needs its description.** Put a `#[utoipa::path(...)]` on the handler (method, address, a one-line `summary`, the answer in `responses(...)`, a query type in `params(...)`; `security(("session" = ["admin"]), ("token" = ["admin"]))` when it takes `Admin`; a JSON body and the ids in the address are read from the function's arguments), derive `utoipa::ToSchema` on the types it takes and sends, and register it with `.routes(routes!(...))` in the file's `routes()`. Then run `cargo run -- openapi > ../docs/openapi.json` in `backend/` and `npm run gen:api` in `frontend/`, and commit both files. The frontend's types in `src/lib/api/types.ts` are names for the generated ones, so a new type there is one line. CI fails when either file is out of date (see [How it is tested](../docs/testing.md)).
- **Add or update tests** for any change in behavior: unit tests next to the code, API tests in `backend/tests/api/`, next to related tests in the module for that area, frontend helpers and components with Vitest (see [How it is tested](../docs/testing.md)).
- **Update the docs** if you add a setting or change what Rollcall does. The details are in `docs/`; the README only has what a newcomer needs. The [docs site](https://docs.rollcallapp.dev/) is built from `docs/` (`mkdocs.yml`), and its home page from the README; preview it with `pip install -r .github/mkdocs/requirements.txt && mkdocs serve`, and `mkdocs build --strict` fails on a broken link or anchor.
- **Add a line to the changelog** in a new file in `changelog.d/`, named after your branch, saying what changes for someone using Rollcall. [changelog.d/README.md](../changelog.d/README.md) shows the format. Don't edit `CHANGELOG.md` itself: a file of its own keeps your pull request from conflicting with the others.

## 🚀 Releasing

1. On `develop`, bump the version in `backend/Cargo.toml`, `backend/link/Cargo.toml`, `backend/connector/Cargo.toml`, `backend/connector-tray/Cargo.toml`, `backend/windows-app/Cargo.toml`, `backend/windows-tray/Cargo.toml`, `frontend/package.json` and `connector-ui/package.json` (and their lock files: `backend/Cargo.lock`, `frontend/package-lock.json` and `connector-ui/package-lock.json`), run `python3 scripts/versions.py` to check that they all match, regenerate `docs/openapi.json` and the frontend types (the spec carries the version), and run `python3 scripts/changelog.py release X.Y.Z`, which moves the entries in `changelog.d/` into `CHANGELOG.md` under a `## X.Y.Z (beta), YYYY-MM-DD` heading and deletes their files. If Bambu Studio or OrcaSlicer has a new release, run `scripts/slicer-presets.py` on it first, in a pull request of its own.
2. Open a pull request from `develop` to `main` and merge it with a merge commit once its checks pass. That publishes the GitHub release, the `:X.Y.Z` and `:latest` images of Rollcall and the Rollcall Connector, and the docs site, and fast-forwards `develop`.
3. The `develop` → `main` pull request must run the full checks. GitHub runs no checks for a pull request whose newest commit has `[skip ci]` anywhere in its message, and `main` won't take the merge without them. So merge the version bump into `develop` without it.

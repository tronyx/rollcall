# ⚙️ Configuration

[← All documentation](README.md)

All settings are environment variables. For development, copy [`.env.example`](../.env.example) to `backend/.env`.

| Variable | Default | Purpose |
| --- | --- | --- |
| `DATABASE_URL` | required | Which database to use and how to reach it. See [the database](#%EF%B8%8F-the-database) |
| `BIND_ADDR` | `0.0.0.0:8080` | Listen address |
| `STATIC_DIR` | unset (`/app/static` in the image) | Serve the built frontend from this folder |
| `UPLOAD_DIR` | `uploads` (`/app/uploads` in the image) | Where uploaded photos are saved. Created if it's missing |
| `CORS_ORIGIN` | unset | An extra allowed origin, for calling the API from another site |
| `RUST_LOG` | `rollcall=info,tower_http=info` in the image | Log levels |
| `SCRAPER_TIMEOUT_SECS` | `12` | How long the link parser waits for a page |
| `SCRAPER_USER_AGENT` | a browser-like value | User agent for fetching product pages |
| `SCRAPER_ALLOW_PRIVATE_HOSTS` | `false` | Allow the link parser to fetch pages on private networks |
| `ANTHROPIC_API_KEY` | unset | Turns on the optional LLM step in the link parser |
| `LLM_MODEL` | `claude-opus-5-5` | Model for that step |

## 🗄️ The database

Rollcall runs on PostgreSQL, SQLite, or MySQL/MariaDB. The start of `DATABASE_URL` picks which one:

| Database | `DATABASE_URL` | Notes |
| --- | --- | --- |
| PostgreSQL 18 | `postgres://user:password@host:5432/rollcall` | The default in the examples. |
| SQLite | `sqlite:///app/data/rollcall.db` | One file, no database server. The file is created if it's missing. In the image, keep it in the `/app/data` volume. |
| MySQL 8.0+ or MariaDB 10.6+ | `mysql://user:password@host:3306/rollcall` | `mariadb://` works too. Create the database first, with `CHARACTER SET utf8mb4`. |

Special characters in a password, such as `@`, `:` or `/`, need percent-encoding in the URL: `p@ss` becomes `p%40ss`.

Rollcall creates and updates its tables when it starts, on any of them. Each database keeps its own data: switching `DATABASE_URL` to another one starts with an empty Rollcall, and nothing moves over by itself.

Names are compared without regard to case on all three. On MySQL and MariaDB, the default collation also ignores accents, so two brands or locations whose names differ only by an accent count as the same name.

## 🤖 The LLM step

When `ANTHROPIC_API_KEY` is set and a page still leaves important fields empty, Rollcall asks Claude to read the page text and fill only those gaps. It never overwrites a value that the parser found. Without a key, this step is skipped. See [Link parser](link-parser.md).

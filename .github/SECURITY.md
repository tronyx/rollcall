# 🔒 Security policy

## ✅ Supported versions

Only the latest release is supported: the `main` branch, the newest [release](https://github.com/tronyx/rollcall/releases), and the `latest` Docker image on Docker Hub (`tronyx/rollcall`) and GitHub (`ghcr.io/tronyx/rollcall`), with the Rollcall Connector's `latest` image (`tronyx/rollcall-connector` and `ghcr.io/tronyx/rollcall-connector`) and its app for Windows from the newest release. Rollcall is in beta (0.x), so fixes go into the next release rather than older ones. Fixes aren't made to older copies, so update to the latest before reporting (`git pull`, or `docker compose pull`).

The `develop` branch and image are the next release in progress. A vulnerability there is welcome too, since fixing it early keeps it out of the next release.

## 📮 Reporting a vulnerability

**Please don't open a public issue.** Report it privately instead, through GitHub: on the [Security tab](https://github.com/tronyx/rollcall/security), choose **Report a vulnerability**, or go straight to the [form](https://github.com/tronyx/rollcall/security/advisories/new). Only you and the maintainer can see the report.

It helps to include:

- what an attacker could do, and what they'd need first (for example, access to the web interface on your network);
- how to reproduce it: the request, the product link, or the steps in the web interface;
- how you run Rollcall (Docker image and its digest, `docker image inspect --format '{{.Id}}' tronyx/rollcall`, or the commit you built), and your database and its version.

If you can't use the form, [open an issue](https://github.com/tronyx/rollcall/issues) asking for a private way to get in touch, with no details of the problem.

## ⏱️ What to expect

This project is maintained by one volunteer in their spare time, so please allow for that:

- You'll get a reply within **7 days** saying whether the report is accepted.
- An accepted report is fixed privately, then released, with an advisory on the [Security tab](https://github.com/tronyx/rollcall/security) that credits you, unless you'd rather not be named. The aim is a release within **90 days** of the report, sooner for something serious, and you'll be kept up to date along the way.
- Please keep it private until the fix is released and the advisory published.

## 🎯 Scope

Rollcall is meant to run on a home network, or behind a reverse proxy with HTTPS when it can be reached from the internet. People sign in to accounts: the first account is the admin, and making it takes the one-time setup code Rollcall writes to its log; admins manage the others, and each account has its own inventory. An account is an admin, a member or view only; a view-only account sees what is shared with it and changes nothing. An account can share a location with another account, to view its spools or to edit them. Scripts and AI assistants sign in with API tokens, each with a scope (read only, read and write, or full access) and, if you set one, a last day. Printers and apps that speak Spoolman's API use an address with a secret in it, made under **Settings › Apps and printers**, which acts as its account on that API only and can have a last day too. These are in scope:

- **Accounts and signing in:** signing in, or acting as someone, without their password, their session or one of their tokens; creating the first account on a new install without its setup code; learning a password, a session, a token or the setup code from what Rollcall stores or sends; or getting past the limits on failed sign-ins and new accounts from one address.
- **Keeping accounts apart:** reading or changing another account's spools, filaments, locations, printers, equipment, prints, photos, model files or settings; doing more with a shared location than its level allows (**Can view** changes nothing, and only the owner deletes a spool or takes it out of the location); doing an admin's work, such as managing accounts, backups and the server-wide settings, without being an admin; or changing anything at all from a view-only account, other than its own password, its API tokens and deleting its Spoolman addresses.
- **API tokens, Spoolman addresses and the MCP endpoint** (`/api/mcp`): a token that can do more than its account or more than its scope (a read-only token that changes something, a read-and-write token that reaches backups, accounts or server settings), or that still works after its last day, after it was deleted or after the account's password was changed; a Spoolman address that reaches anything besides the Spoolman API, does more there than its account may (such as using a spool shared with it to view only), or still works after its last day, after it was deleted or after the account's password was changed; an AI assistant that changes something while **Allow changes** is off for the account, or with a read-only token.
- **Rollcall Connectors** (`/api/connector/pair`, `/api/connector/tunnel`): pairing a Rollcall Connector without its pairing code, or with one that was used or has run out; learning a pairing code or a Rollcall Connector's key from what Rollcall stores, sends or logs; a Rollcall Connector's key that does anything besides open that Rollcall Connector's own connection to Rollcall, or that still works after the Rollcall Connector was removed; Rollcall asking a Rollcall Connector for an address that isn't on that Rollcall Connector's list; an account that may not use Rollcall Connectors (a view-only account, or a member while only admins may) connecting a printer through one; or a connection that is saved to go through a Rollcall Connector and reaches its printer another way, such as directly after its Rollcall Connector was removed.
- **The Rollcall Connector** (the `rollcall-connector` program and its page, port 8443): the Rollcall Connector connecting to an address or port that isn't on its list, besides a Bambu Lab printer's file connection while that printer's port 990 is open through it; a printer going on the list, or moving to a new address, without someone approving it in the page; Rollcall, or anything at its address, adding to the list or starting a scan; the Rollcall Connector connecting to Rollcall without HTTPS or with less than TLS 1.3, or taking a certificate that is neither from a public authority nor the one given in its page; signing in to the page without its password, setting the password without the setup code, getting past the limit on wrong tries, or a page on another site changing something there; or learning the Rollcall Connector's key, a pairing code, the page's password or what it relays from what the Rollcall Connector stores, logs or sends.
- **The link parser and other connections the server makes:** a link or a product page that makes the server fetch an address on your own network (the parser refuses private, loopback and link-local addresses unless `SCRAPER_ALLOW_PRIVATE_HOSTS` is on), read a local file, use too much memory or time, or run code; a printer connection or notification channel that reaches a local address after an admin has turned those off for everyone else; or, on a Rollcall started with `ROLLCALL_HOSTED=true`, any connection that an account (admins included) can make the server open to a private, loopback or link-local address, to the machine it runs on, or to a printer directly, or a reply that tells an admin something about what is on the hosting service's network. A page that returns wrong or missing data is a bug, not a vulnerability.
- **The API and the web interface:** SQL injection, script injection through stored data (brand, color or product names, notes, image links) or through an uploaded photo or model file, a file written or read outside the upload and backup folders, anything that reveals or changes data in a way the interface doesn't offer, or a saved password or token (a printer's access code, a notification token, the mail password) that Rollcall sends back or that can be read from the database or a backup without its key.
- **The Docker images:** a known vulnerability, with a fix available, in a package in the current `latest` image of Rollcall or the Rollcall Connector. The images are rebuilt every week and scanned with [Trivy](https://trivy.dev) before they're published, and again midweek, so check that the fix has been out for more than a few days.
- **The repository's workflows:** anything that could expose its secrets, or let someone else's code run with its permissions.

Out of scope:

- vulnerabilities in PostgreSQL, SQLite, MySQL, MariaDB, Rust, Node.js or the base images themselves; please report those to their own projects;
- anything that needs an attacker who can already change the server's configuration or database, or read its backups, except reading the saved passwords and tokens in them without the key;
- anything that needs an attacker who can already read the Rollcall Connector's log or its volume, or run commands on the computer it runs on: the log has the setup code until a password is set, and the volume has the Rollcall Connector's key;
- what an admin can do: an admin is trusted with every account, and a backup holds all of them (on a hosted Rollcall, reaching the hosting service's network is the exception, and in scope);
- what someone can do with a password or an API token they were given, within what that account and that token's scope allow;
- settings working as documented: new accounts while an admin has turned on **Let people create their own accounts**, and connections to local addresses while an admin has turned on **Let everyone connect to addresses on the local network** (off on a new install; an install from before 0.8.0 keeps the setting it had, on unless an admin turned it off); and saved passwords and tokens kept as typed on an install with no key (`SECRET_KEY` or `SECRET_KEY_AUTO`);
- connections to public addresses on a hosted Rollcall, including a public address of the hosting service's own: `ROLLCALL_HOSTED` limits Rollcall by address, and isn't a firewall;
- sign-ins read off the network because Rollcall is used over plain HTTP. Put it behind a [reverse proxy](../docs/reverse-proxy.md) with HTTPS before it leaves your home network.

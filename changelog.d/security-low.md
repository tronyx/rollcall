### Security

- **Sign-in cookie on HTTPS**: at the root of an HTTPS site the sign-in cookie is now `__Host-rollcall_session`. Browsers take a `__Host-` cookie only from Rollcall's own host, so another site under the same domain can't plant one that signs you into its account. Sign-ins from before keep working, and signing in again switches to the new cookie.
- **Docker start-up**: when the container drops root it also clears the capabilities a program could inherit and sets `no_new_privs`, and, unless the container's capabilities were already cut down, empties the bounding set. Rollcall already ran with no capabilities. These flags also keep a program run by Rollcall from gaining any.

### Added

- **Spoolman addresses that expire**: **It lasts** under **Settings › Apps and printers** makes an address that stops working after 7, 30 or 90 days or a year, as API tokens can. The list marks one past its last day **Expired**.

- **Docs**: the Spoolman API section shows an nginx access log that leaves out an address's secret, the reverse proxy guide shows how to add `Strict-Transport-Security` in nginx and Caddy, and troubleshooting says the sign-in limits are counted in memory, by each copy of Rollcall.

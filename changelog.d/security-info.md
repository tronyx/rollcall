### Security

- **A setup code for a new install**: while there is no account, Rollcall writes a one-time setup code to its log when it starts, and creating the first account asks for it. Someone else who reaches a new install first can no longer make themselves its admin. Read it with `docker compose logs rollcall`, or `journalctl -u rollcall` for a native install.
- **Passwords of 12 characters or more**: new and changed passwords need at least 12 characters, up from 8. Passwords set before keep working.
- **ZIP uploads and the storage limit**: a ZIP of model files stops unpacking as soon as it passes the storage left for the account, instead of unpacking up to 8 GB and being turned away after.

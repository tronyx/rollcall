### Security

- Saved passwords and tokens (printer access codes, notification tokens, the AI, mail and MQTT passwords, Etsy) are encrypted by default. Without `SECRET_KEY`, Rollcall makes a key of its own in `/app/data/secret.key` (`SECRET_KEY_AUTO`) and encrypts them at the next start, and backups then carry them encrypted. Keep `secret.key` with your backups. A `SECRET_KEY` kept elsewhere protects more and takes over from the made key by itself. **Settings › Email** says which key is in use.

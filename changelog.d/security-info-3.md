### Security

- **Notification channel addresses are encrypted**: a channel's address is now stored encrypted like its token, since for Slack, Discord and webhooks the address is the secret. Saved ones are encrypted the next time Rollcall starts, and backups carry them encrypted too. A backup made before this keeps working: restoring it brings the addresses back.
- **A ZIP of models can't fill the disk**: when the admin set a storage limit, an uploaded ZIP stops at twice the room the account has left (100 MB at least), instead of being written in full before Rollcall finds its models don't fit.
- **The setup code can't be guessed**: a wrong setup code for the first account counts toward the limit of 10 new accounts an address gets an hour. With a log level that hides warnings, Rollcall still prints the code at start-up.
- **Sign-in timing**: signing in takes the same steps whether or not the username has an account.

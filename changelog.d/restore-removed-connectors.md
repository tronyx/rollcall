### Security

- **Backups**: Restoring a backup made before a Rollcall Connector was removed no longer brings that Rollcall Connector back. Rollcall remembers the keys of removed Rollcall Connectors apart from its backups, and a restore leaves out any Rollcall Connector whose key was removed, turning off the printer connections that went through it as removing it does. Pair that Rollcall Connector again to use it.

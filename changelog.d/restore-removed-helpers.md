### Security

- **Backups**: Restoring a backup made before a helper was removed no longer brings that helper back. Rollcall remembers the keys of removed helpers apart from its backups, and a restore leaves out any helper whose key was removed, turning off the printer connections that went through it as removing it does. Pair that helper again to use it.

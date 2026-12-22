### Changed

- **Restoring a backup uses far less memory**: a backup made by 0.8.0 or later is read a row at a time and put back as it's read, instead of being read into memory whole, so a large backup restores on a small server. Its data is no longer limited to 512 MB, only each row, to 64 MB. It's read twice, checked in full the first time, and still goes back as one transaction, so a backup that fails part way changes nothing. **Check** on a backup works the same way. A backup from before 0.8.0 is read whole, as before.

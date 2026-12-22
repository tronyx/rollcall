### Changed

- **Notifications keep up while a channel is slow**: the checks that send notifications run in their own task. A channel that takes a long time to answer delays the next check, but no longer stops Rollcall from hearing about changes, which could make it miss some and check every account again.

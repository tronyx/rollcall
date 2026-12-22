### Changed

- **Faster lists on shared servers**: spool lists, the dashboard numbers, brand lists, tag and scale lookups and the Spoolman API now find the spools you can see through indexes, instead of reading every account's spools each time.
- **Faster Prints page**: prints are kept in the order they were printed by an index (a new `printed_at` column the database works out), so a page no longer sorts all of an account's prints.
- **Lighter wear checks**: with wear limits set, the notification check reads only the prints since your parts went on or were last reset, not every print the account ever logged. During a print it ran every few seconds.
- **Lighter print queue**: the queue reads its models' thumbnails and sliced plates in two queries for the whole queue instead of several for each model, and showing it no longer writes to the database. What a 3MF's plates take is kept when you add the model to the queue.

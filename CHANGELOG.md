# 📜 Changelog

The notable changes to Rollcall, newest first.

Rollcall uses [semantic versioning](https://semver.org). Each release is a merge of `develop` into `main`, with its own [GitHub release](https://github.com/tronyx/rollcall/releases) and Docker image tag (such as `:0.1.0`). Versions before 1.0 are betas: things can still change between them. Changes waiting on `develop` are in [changelog.d/](changelog.d/), one file each, until the next release lists them here.

## 0.9.3 (beta), 2026-12-24

### Fixed

- **Drying**: the Dry dialog has an **Until I stop it** box, for one spool or several, to dry with no time set even when the filament has a drying time. Before, the filament's time was used anyway. The API (`until_stopped`) and the AI assistants' `start_drying` can ask for this too.
- **Dryers**: the time left on the Printers page, the wall view and a spool's page follows the server's clock, so a tablet or phone whose own clock is wrong still counts down right and shows **Done** at the right moment.

## 0.9.2 (beta), 2026-12-24

### Added

- **Wall view**: your dryers show after the printers, each slot with its spool's color, name and grams left. A dryer shows the temperature, how long it has been drying and the time left, with a progress bar, or **Until stopped** for a dry with no planned time. A dry whose time is up says **Done** until it ends.
- **Home Assistant**: each dryer gets sensors on the account's device: whether it's drying, the spools in it, the temperature, when the dry started and ends, and the minutes left. The same values are on `rollcall/<account id>/dryer/<dryer id>` as JSON.
- **AI assistants**: an assistant can list your dryers, with the spool in each slot, the temperature and the time left. With **Allow changes** on, it can also start drying spools in a dryer and take a spool, or a whole dryer, out again.

## 0.9.1 (beta), 2026-12-24

### Changed

- **Stats**: the Slicer accuracy card reads each spool's weight history only from shortly before the months shown, not all of it, so it loads faster when you have years of history. It shows the same pairs as before.
- **Data kept**: after the first clean-up, the daily thinning of humidity readings only reads the days with new readings, instead of every old reading each day. It keeps the same readings as before.
- **Stats**: the Slicer accuracy card no longer reads the weight logs of spools not weighed in the months shown, so it loads faster for accounts that log prints but rarely weigh.

### Fixed

- **Stats**: cost totals added up in your default currency are converted from the exact amounts and rounded once at the end. Before, each currency was rounded to the cent before it was converted, so a converted total could be slightly off.
- **Printers**: the "items running low" notice above the equipment list counts only what the tab, printer and other filters would show, so **Show only these** shows that many. A link to the page without the low-only filter, such as **Printers** in the menu, now shows everything again instead of keeping it on.
- **Prints**: the **Mixed lots** badge on a folded print opens the print, which says which filament and lots, so it works on a touch screen. Screen readers read the lots with the badge.
- **Prints**: a sliced print waiting for its printer says which lots are mixed when you open it.
- **Locations**: a renamed Shelf is marked "(the Shelf)" in location pickers and filters, and tagged in **Settings › Locations**, so you can still tell which location can't be deleted.
- **Data kept**: the daily clean-up waits while a backup or restore is running, so it can't delete readings a restore is putting back.
- **Data kept**: merging spools while the daily clean-up is running no longer loses the merge's note to go through all humidity readings again, so the merged spool's readings are still thinned the next day.
- **Settings**: under **General**, the hint for **Flag spools not checked** takes the whole width, and **Save** sits below it instead of beside it.

## 0.9.0 (beta), 2026-12-24

### Added

- **Orders**: each order has a **Delivery** method: Ship, Pickup or Delivery, for one you drop off. A ready order shows the one button its method takes: **Mark Shipped**, **Ready for Pickup** or **Ready for Delivery**. The new **Pending delivery** status leads to **Mark Delivered**, and shows as late once its due date has passed. Carrier and tracking show only for orders that ship, and existing orders waiting for pickup, or with Pickup as their carrier, are set to Pickup. The API has `delivery_method` and the `delivery` status.
- **Spools**: the **Location** filter has **None**, for spools in no location and not loaded in a printer. The API takes `no_location`.
- **Spools**: **2 spools without a price**, under the Value, is a link that lists only those spools, so you can add their prices. **Show all spools** goes back. The API takes `no_price`.
- **Settings**: admins can pick how long Rollcall keeps the activity feed and humidity readings under **Settings › Data kept**: 3, 6, 12 or 24 months, 5 years, or everything (the default). Older activity is deleted, but each spool keeps its newest entry. Older humidity readings are thinned to the last one of each day for each spool and location. A clean-up runs once a day. The API has `/api/admin/retention`.
- **Printers**: give a nozzle, a plate or another spare a **Keep at least**. With fewer than that, its card shows **Running low** and "2 left, keep 3", and a notice above the list counts the items running low and can show only those. A card with a minimum has a **Used one** button that takes one off the quantity. The new **Nozzles, plates or other spares running low** notification tells you once when an item goes under its minimum. The API has `keep_at_least`, `running_low`, `POST /api/equipment/{id}/use` and the `equipment_low` event.
- **Printers**: a **Maintenance** section for each printer. Add tasks like "Lubricate the Z rods every 200 h or 90 days": each shows the print hours and days since it was last done, and is **Due soon** at 90% and **Due** at whichever interval comes first. **Done** starts it again. The printer's log lists tasks done, parts replaced (resetting an item's wear now writes an entry) and anything you add yourself, like "Replaced the belt". A printer card shows how many tasks are due, and the **Maintenance due** notification (until now only for parts due for replacement) tells you once when a task comes due. The API has `/api/printers/{id}/maintenance/tasks`, `/api/printers/{id}/maintenance/log`, `GET /api/maintenance/tasks` and `POST /api/maintenance/tasks/{id}/done`.
- **Prints**: a warning when a print takes one filament from spools of different lots, whose color may differ. It shows while you pick the spools for a print or log one by hand, and the folded print shows **Mixed lots**. Spools with no lot number never count. Prints in the API have `mixed_lots` and `mixed_lot_filaments`, and a filament's `spool` has `filament_id` and `lot_number`.
- **Spool page**: a **Prices paid** section shows what you paid for the filament before, from your own spools of it, used up and archived ones too. Spools priced 0 and gifts are left out. A table lists each purchase's price per kg, what you paid and whether it was discounted, with the lowest marked. An entry of several spools counts as one purchase, even after you open its spools one by one. Each currency gets a small chart with its lowest, average (by weight) and latest price per kg. Currencies are never converted. The API has `GET /api/filaments/{id}/prices`.
- **Stats**: a **Slicer accuracy** card, which shows how far the slicer's grams are from what your scale sees, by filament and printer. It compares two weigh-ins of a spool with only prints between them. It leaves out pairs under 20 g and readings that can't be right, and says how many it skipped. The API has `GET /api/stats/slicer-accuracy`.
- **Spools**: **Stocktake** checks that your spools are where Rollcall says. Pick a location, then scan each spool's NFC tag or QR label, or tap it, to mark it seen; a weight is optional. A spool you scan that Rollcall keeps elsewhere offers **Move it here**. At the end, the spools you didn't see are listed with **Move**, **Mark empty** and **Archive**, and nothing changes until you tap one. Start it from the Spools page or from a location under **Settings › Locations**.
- **Spools**: a spool not checked for 6 months shows **Not checked since** on its page, and **Not checked in 6 months** above the list finds them. Weighing a spool counts as a check. Set 3, 6 or 12 months, or never, under **Settings › General**. The API has `POST /api/spools/{id}/checked`, the `not_checked` filter, `last_checked_at` on spools and `stocktake_flag_months` in the settings.
- **Exchange rates**: totals with prices in more than one currency now add up in your default currency. The **Value** tile on the Spools page shows one amount and **Includes 2 converted**, with the rates' date when you point at it. The Stats page's cost tiles add up the same way. A currency with no rate is still listed apart, and the prices you entered never change.
- **Merge**: entries priced in different currencies can now be merged. The prices are converted to the kept entry's currency at the latest rates, and the dialog and the history say so.
- **Settings**: admins get **Settings › Exchange rates**. Rollcall fetches the European Central Bank's rates once a day from Frankfurter (api.frankfurter.dev), with a plain request that sends nothing about you. **Fetch now** fetches them at once, and a failed fetch is tried again an hour later. Turn the fetch off there: the rates fetched so far stay in use, with their date shown. Type your own rate for any currency, and it wins over the bank's. `EXCHANGE_RATES_URL` sets where the rates come from. The API has `/api/exchange-rates` and `/api/admin/exchange-rates/fetch`.

### Changed

- **Docs**: the reverse proxy examples pass on the Spoolman API's WebSocket. The API page adds the Spoolman addresses, the shelf, adding and removing a print's filament, Etsy, logging, the setup code, failure reasons and the records on Stats. Installing without Docker explains `secret.key` and log files, troubleshooting explains the first account's setup code, and the security policy covers the setup code and Spoolman addresses.
- **Orders**: the buttons that move an order on use Title Case, such as **Confirm Order** and **Start Printing**.
- **Locations**: every account has its **Shelf**, made with the account, and accounts from before get theirs when Rollcall starts. An account that already had a top-level location of the shelf kind, or one named "Shelf", keeps it. Every move picker offers the Shelf, and a loaded spool with no location shows it under **Goes back to**. You can rename the Shelf, but not delete it, put it inside another location or change its kind, and no other location can take its place. Locations in the API have `is_shelf`.
- **Spools**: a spool taken out of an entry of several, such as when you open one, keeps the day the entry was added, instead of the day it was taken out.
- **Prices paid**: each currency's chart has a dot for every purchase, the lowest in green. Point at a dot or tap it to see its date and price per kg; with a keyboard, Tab to the chart and use the arrow keys.

### Fixed

- **Prints**: a print's order menu, and **For your orders** on the queue, list every open order, including ones being assembled or waiting for pickup or delivery. The Sales report's **Open now** says the same.
- **Spools**: turning off the last filter clears it from the address too, so reloading or sharing the page no longer brings it back.
- **Spool pickers**: rolls of one pack, added the same day, show the end of their ids (`id a1b2`), in the list and in the field once picked, so you can tell them apart.
- **Stocktake**: with the camera kept open, what the last scan found (seen, seen already, kept elsewhere, or an error in red) shows under the camera's view instead of behind it.
- **Scale**: a reading the same as the last one still marks the spool checked.

## 0.8.9 (beta), 2026-12-23

### Changed

- **Stats**: new tests check that a printer's electricity uses your account's currency when its prints were priced in more than one, and that prints from before the chosen range don't count toward it or the records. The page's ranking cards name their options in the code. Nothing looks different.

### Fixed

- **Printers**: the help beside a printer's access code, PrusaLink password and OctoPrint key says it's kept encrypted and comes back with a backup on a server with the same secret key. It used to say it wasn't in backups.
- **API tokens**: an expired token's message points to **Settings › Your account**, where tokens are made.
- **Docs**: brought up to date with the last releases, with new screenshots of Stats, the spool page, Add spool, Read a label and several Settings pages.

## 0.8.8 (beta), 2026-12-22

### Changed

- **Spools filter**: your printers come first in the Location list, above your locations.
- **A spool in a printer**: its page names the printer slot as its location, and its own location becomes **Goes back to**, where Back to shelf puts it (the Shelf when it has none). Before, it showed the old location and the printer side by side.

### Fixed

- **Stats records**: when two filaments tie exactly for favorite filament, the same one wins every time, and its name and color come from its newest print. Prints under a minute show in seconds ("20 s") instead of "0 min", here and on the Prints page.

## 0.8.7 (beta), 2026-12-22

### Added

- **Records and electricity by printer on Stats**: the most printed model, favorite filament, longest and shortest print, and the prints that took the most and least filament, from your successful prints; each printer's row also shows its kWh and what the electricity cost.

## 0.8.6 (beta), 2026-12-22

### Changed

- **Maker themes recolor only the accent**: a theme now changes the accent's own colors and leaves orange as orange, so anything meant to be orange stays orange in the Bambu Lab, Prusa and other themes. Nothing looks different: no page uses orange other than as the accent.

## 0.8.5 (beta), 2026-12-22

### Changed

- **The accent color has its own name in the code**: pages and buttons now ask for the theme's accent rather than orange, so a maker theme can recolor the accent alone and leave orange as orange. Nothing looks different yet.

## 0.8.4 (beta), 2026-12-22

### Changed

- **Restoring a backup uses far less memory**: a backup made by 0.8.0 or later is read a row at a time and put back as it's read, instead of being read into memory whole, so a large backup restores on a small server. Its data is no longer limited to 512 MB, only each row, to 64 MB. It's read twice, checked in full the first time, and still goes back as one transaction, so a backup that fails part way changes nothing. **Check** on a backup works the same way. A backup from before 0.8.0 is read whole, as before.

## 0.8.3 (beta), 2026-12-22

### Fixed

- **Weight changes on PostgreSQL and MySQL**: a spool unshared or taken out of its printer while its weight is being changed now waits for that change, as on SQLite, instead of slipping in between the check and the save.
- **Brand filter on a large server**: the list of brands in use is worked out from the spools you can see, not from every account's filaments.
- **Only this spool**: when the spool got its filament but reading the new filament back failed, the form said "Could not save the filament". It now closes on what you saved and the page loads the filament again.
- **Merging entries**: a merge waiting for you to confirm it is taken back when one of the picked spools changes (opened on another device, say), so you never confirm something it would no longer do.
- **Workshop mode** stops decorative movement too: new Activity lines don't slide in, and loading outlines and live dots don't pulse. A progress bar without a percentage still pulses to show the work is going on.
- **Dark mode**: the spool picker's list and the NFC tag menu use the same surface as the other menus.
- **Slicing the next plate while one prints** no longer replaces the slice that's printing. A project's plates can arrive from the slicer script under the same name, and a new slice replaced a waiting one of its name, so the print that was running lost its slice, and could take the new plate's grams when it ended. When a Bambu Lab, OctoPrint or PrusaLink printer starts a print, Rollcall now marks the slice it matches as printing there: a new slice doesn't replace it, the print takes it when it ends, and a printer starting something else lets it go. A slice under a temporary name that's printing is also kept past a day.
- A print a printer logs from its own file (Klipper, or a Bambu Lab printer that shares it) no longer removes a waiting slice of the same name whose grams and time are clearly another plate's. A Klipper printer took the next plate's slice off the waiting list when the plate before it was logged.

### Security

- **Notification channel addresses are encrypted**: a channel's address is now stored encrypted like its token, since for Slack, Discord and webhooks the address is the secret. Saved ones are encrypted the next time Rollcall starts, and backups carry them encrypted too. A backup made before this keeps working: restoring it brings the addresses back.
- **A ZIP of models can't fill the disk**: when the admin set a storage limit, an uploaded ZIP stops at twice the room the account has left (100 MB at least), instead of being written in full before Rollcall finds its models don't fit.
- **The setup code can't be guessed**: a wrong setup code for the first account counts toward the limit of 10 new accounts an address gets an hour. With a log level that hides warnings, Rollcall still prints the code at start-up.
- **Sign-in timing**: signing in takes the same steps whether or not the username has an account.

## 0.8.2 (beta), 2026-12-22

### Fixed

- **A planted sign-in cookie no longer signs you in on HTTPS**: at the site's root, Rollcall refuses a plain sign-in cookie, so another site under the same domain can't sign your browser into someone else's account. Sign-ins from before this version still work with theirs, and get the `__Host-` cookie the next time you use them. A later version will refuse those too; sign-ins last 90 days at most.
- **A new password forgets the other browsers you signed in on**: they no longer skip the account's limit on failed sign-ins. The browser you changed it in stays known.
- **Every account signed in on a browser keeps it known**: each account now has its own `rollcall_device_…` cookie, so signing in as a second account no longer failed to remember the browser for it. Registering marks the browser too, and so does opening Rollcall with a sign-in from before this cookie. A failure to remember a browser no longer fails the sign-in.
- **Only this spool keeps the filament's settings**: the spool's new filament keeps the reorder level and tuned settings of the one it had. Photos, barcodes, the product page and remembered slicer presets stay with the other spools' filament, and the dialog says so.
- **A product page shared by two finishes**: a new spool with the page joins the filament of its own finish, instead of either one, or failing with "already exists".
- **A failed plate of a Slice all takes its own slice**: a print that stopped part way or had objects skipped is matched by its whole plate's grams and time, as the printer's file has them, and the plates before it stay waiting. Before, it took the first plate's slice, and each plate after it took the next one's.
- **The print queue reads a sliced 3MF once**: what a 3MF added to a queued model takes to print is kept the first time the queue reads it, instead of on every visit until the model's page was opened.
- **Very long search words**: only the first 100 characters of a search word count, so a pasted wall of text no longer slows a SQLite search or fails it.
- **The installed app opens on its own files after an update**: installing a new version now keeps everything every page starts with, not only the first few files, so the first open after an update doesn't wait for them.
- **A full disk or a sign-in page can't break a page's files**: a file the app keeps for later is stored after the page has it, so a full disk no longer fails it. A page put in its place by something in front of Rollcall (a proxy's sign-in page) is never kept as that file.
- **Add spool ignores a late answer**: a product page or label that finishes reading after the dialog was closed, or after you moved on to typing it in, no longer fills in the form.
- **Keyboard focus after choosing a shop or slicer**: the focus goes back to the button instead of the top of the page.
- **Workshop mode**: a model's tag chips and the Download button in **Settings › Backups** are no longer underlined.

## 0.8.1 (beta), 2026-12-22

### Fixed

- **After an update**: on a page that was open when Rollcall was updated, Add spool, the order and file imports, Log print for several spools, and the Settings sections no longer fail without a word. A notice at the bottom says Rollcall was updated and offers Reload, and the button works again.
- **Button borders in light mode**: buttons, chips and toggles with an outline now have the same darker line as fields, instead of a pale grey that was hard to see. In workshop mode their line is 2 px, like the other controls.
- **Slice all**: plates still waiting for their prints are no longer dropped when something else is sliced (or one plate is sliced again) more than 15 minutes later. A new slice replaces only a waiting slice of the same name. A print takes the plate whose grams and time it matches, from any run of the slicer. A print the printer read from its own file never takes a slice that clearly isn't it, and a print started again from the printer doesn't take a slice it passed over last time. Slices under the slicer's temporary names that nothing takes go after a day.
- **Saved passwords and tokens survive a lost key file**: if the key Rollcall made (`/app/data/secret.key`) is missing while secrets saved with it are in the database, Rollcall no longer makes a new key, which made them unreadable for good. The log and **Settings › Email** name the missing file. Put it back and restart, or set what was in it as `SECRET_KEY_OLD`, and they read again. This could happen with a PostgreSQL or MariaDB compose file from an older version of the guide, where `/app/data` had no volume of its own: **give it one** (see **Upgrading from an older compose file** in the installation guide).

## 0.8.0 (beta), 2026-12-21

### Added

- **A filament for one spool**: editing a filament that other entries share asks whether the change is for **All N spools** or **Only this spool**. Only this spool gives it a filament of its own, such as the one roll that's matte, or moves it to one of yours that already matches; the others keep theirs. `PUT /api/spools/{id}/filament` is new.
- **Merge from Select mode**: on the Spools page, select two or more sealed entries of the same filament, then **Merge…**. They go into the oldest one, as **Merge into this one** on a spool's page does, after a word saying what that does and what spools with no price count at.
- **Spoolman addresses that expire**: **It lasts** under **Settings › Apps and printers** makes an address that stops working after 7, 30 or 90 days or a year, as API tokens can. The list marks one past its last day **Expired**.
- **Docs**: the Spoolman API section shows an nginx access log that leaves out an address's secret, the reverse proxy guide shows how to add `Strict-Transport-Security` in nginx and Caddy, and troubleshooting says the sign-in limits are counted in memory, by each copy of Rollcall.
- **`DATABASE_MAX_CONNECTIONS`**: sets how many database connections Rollcall keeps open. The default stays 10, or 5 on SQLite.

### Changed

- **Contributing**: a pull request adds its changelog lines in a file of its own in `changelog.d/`, and a release moves them into `CHANGELOG.md` with `scripts/changelog.py`, so pull requests no longer conflict over the changelog.
- **Filaments**: the finish is part of what makes a filament one, so a matte and a Standard spool of the same product are two filaments. Adding a spool, importing and the catalog match a filament with the same finish, where before a matte spool joined the Standard filament (as a Spoolman import with both did). A filament with no finish set now says **Standard** instead of **Not set**.
- **Spools**: sorting by **Brand and material** (the usual order) lists spools by brand, then material and color, whatever their status. Before, open spools came first, then drying, sealed and used-up ones, each sorted by brand. The status now decides only between spools of the same filament.
- **Spool names** in pickers and lists put the material right after the brand every time: a product line that doesn't name it reads "Snapmaker PLA SnapSpeed · Black" where it was "Snapmaker SnapSpeed (PLA) · Black", like "Deeplee PLA · Galaxy Black" beside it.
- **Faster lists on shared servers**: spool lists, the dashboard numbers, brand lists, tag and scale lookups and the Spoolman API now find the spools you can see through indexes, instead of reading every account's spools each time.
- **Faster Prints page**: prints are kept in the order they were printed by an index (a new `printed_at` column the database works out), so a page no longer sorts all of an account's prints.
- **Lighter wear checks**: with wear limits set, the notification check reads only the prints since your parts went on or were last reset, not every print the account ever logged. During a print it ran every few seconds.
- **Lighter print queue**: the queue reads its models' thumbnails and sliced plates in two queries for the whole queue instead of several for each model, and showing it no longer writes to the database. What a 3MF's plates take is kept when you add the model to the queue.
- **Easier to see controls on light pages**: the edges of outline buttons, pill tabs and the −10 g buttons are darker, at 3:1 against a card, as WCAG asks. They were 1.5:1.
- **Lighter app install**: installing or updating the app fetches the 11 files that start it, about 350 KiB, instead of all 3.5 MiB. The 3D viewer, the camera scanner, invoices and the other pages are kept the first time you open them.
- **Faster Spools page**: the add-spool, order import, file import and log-print dialogs load the first time you open one instead of with the page.
- **Backups use less memory**: a backup is written one table at a time instead of reading the whole database into memory first. The file is the same as before, and an encrypted backup still never writes the plain data to disk.
- **Faster lists on large databases**: the foreign keys that had no index now have one on SQLite and PostgreSQL. The Spoolman `GET /spool` list leaves out used-up and archived spools in the database query, and builds only the page asked for when sorted by number, which is what Spoolman clients ask for.
- **Dark mode surfaces**: cards stand a little further off the page, and raised surfaces off cards. Grey text on a raised surface such as a field now reads at 4.7:1, above the 4.5:1 WCAG asks for. Menus and popovers have their own surface, a step above the card they open over.
- **Fields look the same everywhere**: the last seven fields with their own styling, in backup settings, the sort menu, the print weight, the "keep" count and the spool picker, now use the shared field style. The sort menu no longer disappears into the card in dark mode.
- **Light-mode icons**: the drag handle in Locations and the chevron on print cards are darker, at 3:1 or better against white.
- **Notifications keep up while a channel is slow**: the checks that send notifications run in their own task. A channel that takes a long time to answer delays the next check, but no longer stops Rollcall from hearing about changes, which could make it miss some and check every account again.
- **Workshop mode borders**: fields, outline buttons and tabs get a 2 px line instead of 1 px, so they stand out in bright light, and a field you're typing in gets a 3 px one. Cards keep their thin line.
- **Workshop mode, easier at the printer**: every link in the text is underlined, not only some. The focus outline sits 3 px off the control it marks. Nothing fades or slides, so what changed shows at once. On light pages the bar of what's left on a spool is darker, at 4.9:1 or better against its track. On dark pages the main buttons are brighter in each theme, standing out from the near-black cards at 4.3:1 or better, with their white text still at 4.6:1.

### Fixed

- **Brand filter**: the Spools page lists only the brands you have a spool of. A brand whose last spool you changed to another brand drops out (it stays while it's ticked, so you can clear it), and brands that only other accounts on the server use aren't listed. `GET /api/brands` takes `used=true` for this.
- **Merging spools** with and without a price no longer spreads the known prices over every spool, which made each look cheaper: a spool with no price now counts at the priced ones' average per gram. Entries priced in different currencies can no longer be merged, where before their amounts were added as if in one currency.
- **What's new** and the changelog under **Settings › About** show the unreleased changes again on a develop build. Since they moved into `changelog.d/`, the app only showed released versions.
- **Slice all** in Bambu Studio and OrcaSlicer: every plate the slicer script sends now waits for its print. Before, each plate replaced the one before it, and only the last plate was recorded. Each print a printer reports takes the plate it matches by grams and print time, else the first plate still waiting. A plate only sliced to look at, and passed over for a later plate, is removed once the printer's own file shows which plate it printed.
- The slicer script's help and the docs say when the slicer runs it: Bambu Studio, and OrcaSlicer for a Bambu Lab printer, run it on every slice, including one you only look at. They said it ran only on export. They now also warn against `--printed` with a Bambu Lab printer.
- **View-only accounts**: pages no longer tell a view-only account how to add things it can't add. The Models page's drop zone, the slicer script panel on Prints, and the "add" hints on empty Prints, Queue, Equipment, Orders, Customers and Wall pages are hidden for it, and the Orders notice no longer points it to a Settings section it can't open.
- **Searching on SQLite ignores case for every letter**: "écru" now finds a color named "ÉCRU". Before, SQLite matched case only for A to Z. The designer, license and printer filters in the model library also find names that start with a letter like "É".
- **Weight changes check access inside their transaction**: a spool unshared or unloaded from a printer while its weight was being changed is no longer changed.
- **Find it and slicer menus and the keyboard**: Escape closes them and puts the focus back on their button, instead of losing it. Screen readers no longer announce them as menus, since they are lists of links and buttons.
- **Add spool, opened again quickly**: closing the dialog cancels what it was loading, so an answer from an earlier opening can't fill in the location of the next.
- **Installed app and Python leftovers**: a `__pycache__` folder left in `frontend/static` by running the slicer script from there is no longer downloaded by the installed app. The Docker image already left it out.

### Security

- Saved passwords and tokens (printer access codes, notification tokens, the AI, mail and MQTT passwords, Etsy) are encrypted by default. Without `SECRET_KEY`, Rollcall makes a key of its own in `/app/data/secret.key` (`SECRET_KEY_AUTO`) and encrypts them at the next start, and backups then carry them encrypted. Keep `secret.key` with your backups. A `SECRET_KEY` kept elsewhere protects more and takes over from the made key by itself. **Settings › Email** says which key is in use.
- **Local network addresses**: on a new install, accounts that aren't admins can't point printer connections or notification channels at addresses on your network until an admin turns on **Let everyone connect to addresses on the local network** in **Settings › Accounts**. This stops a member of a server with open registration from making Rollcall reach your router or NAS. Installs already in use keep the setting they have. The message a member sees now says where it's turned on.
- **Sign-in cookie on HTTPS**: at the root of an HTTPS site the sign-in cookie is now `__Host-rollcall_session`. Browsers take a `__Host-` cookie only from Rollcall's own host, so another site under the same domain can't plant one that signs you into its account. Sign-ins from before keep working, and signing in again switches to the new cookie.
- **Docker start-up**: when the container drops root it also clears the capabilities a program could inherit and sets `no_new_privs`, and, unless the container's capabilities were already cut down, empties the bounding set. Rollcall already ran with no capabilities. These flags also keep a program run by Rollcall from gaining any.
- **Your own browser gets past the per-account sign-in limit**: after 30 wrong passwords for one account in 15 minutes, signing in to it waits, so a password can't be guessed from many addresses. Until now, only an address the account had signed in from since Rollcall started was exempt, so after a restart someone who knew a username could keep its owner out. A sign-in that works now also sets a `rollcall_device` cookie (`__Host-rollcall_device` at the root of an HTTPS site), remembered in the database for 400 days, and a browser that has one for the account isn't held up. The per-address limit still applies to it, and each account keeps at most 20 browsers.
- **A setup code for a new install**: while there is no account, Rollcall writes a one-time setup code to its log when it starts, and creating the first account asks for it. Someone else who reaches a new install first can no longer make themselves its admin. Read it with `docker compose logs rollcall`, or `journalctl -u rollcall` for a native install.
- **Passwords of 12 characters or more**: new and changed passwords need at least 12 characters, up from 8. Passwords set before keep working.
- **ZIP uploads and the storage limit**: a ZIP of model files stops unpacking as soon as it passes the storage left for the account, instead of unpacking up to 8 GB and being turned away after.

## 0.7.4 (beta), 2026-12-20

### Added

- **Logging settings**: **Settings › Logging** (admins only) picks how much goes in the log (Normal, Debug or Verbose, for a day at a time), how often a new log file starts (every hour, day or week), how many files are kept, and downloads them in one ZIP. The new `LOG_LEVEL`, `LOG_ROTATION` and `LOG_KEEP` environment variables set the defaults. `RUST_LOG` still works and wins when it's set, and the Docker image no longer sets it. A `RUST_LOG` left in your compose file or `.env` (the old `.env.example` had `RUST_LOG=rollcall=debug,tower_http=info`) fixes the level and turns the picker off: remove it to pick the level in Settings › Logging. Debug adds the steps of printer connections, Spoolman API requests, the link parser, notifications and backups; Verbose adds what printers and other services send, with passwords, tokens and access codes shown as `***`. See [logging](docs/settings.md#-logging).
- **Spoolman API**: `GET /filament`, `/filament/{id}`, `/vendor` and `/vendor/{id}` list your filaments and those of the spools shared with you, with their brands, so the [SpoolPainter](https://github.com/ni4223/SpoolPainter) Android app can sync with Rollcall and write NFC tags for your spools ([#354](https://github.com/tronyx/rollcall/issues/354)). Adding, changing or deleting brands, filaments and spools through the API now gets a message saying to do it in Rollcall.
- **SpoolSense and native NFC tags**: [SpoolSense](https://github.com/SpoolSense) (its iPhone app, NFC scanner and middleware) can use Rollcall as its Spoolman server. Spools carry SpoolSense's `nfc_id` and Spoolman 0.27's native `tags`, and `POST /spool/{id}/tag` and `DELETE /spool/{id}/tag/{uid}` link and unlink a tag, so the Snapmaker U1's native tag store works too; the Spoolman API now says it's Spoolman 0.27.1. **Settings › Spoolman API** is now **Settings › Apps and printers**: you pick which printer or app an address is for, and it shows that one's setup steps, then and later under **Setup steps**.

### Changed

- **A spool in a printer slot is at that printer**: picking the spool a print used, and the other lists that say where a spool is, show the printer and slot (`X1C slot 2`) instead of its location. Search finds a spool by the name of the printer it's loaded in. The dashboard's **Location** filter lists your printers too, and a location there shows only the spools that aren't loaded in a printer; the location counts in **Settings › Locations** leave them out the same way and say **+N in printers** beside them. Since a loaded spool takes no room, the notes on how many spools fit (in the move dialog, when moving several spools, and " · N free" in location pickers) leave out loaded spools too. A spool's location is still where it goes back to when it comes out, and labels and exports still show it. `GET /api/spools` takes `printer_id`, and `location_id` now leaves out loaded spools; locations have `spools_in_printers`.

### Fixed

- **Humidity** leaves out spools loaded in a printer: a location is warned about only for the spools still kept there, a loaded spool's own reading (such as an AMS's) says the printer slot it's in, and a loaded spool's page no longer shows its location's readings.

## 0.7.3 (beta), 2026-12-19

### Added

- **Printer and dryer pictures**: each printer and dryer card shows a drawing of its model, and the selected dryer shows a larger one. Rollcall has its own drawings of current Bambu Lab, Prusa, Creality, Elegoo, Anycubic, Flashforge, QIDI, Sovol and Snapmaker printers, and of Sunlu, Creality, Comgrow, Elegoo, Flashforge, Sovol, Polymaker and eSUN dryers; a model it doesn't know gets a general drawing. **Model** offers the models it has drawings for. To use your own picture, edit the printer or dryer and choose **Upload**, or **From a link** with a link to a picture or a product page. **Remove** brings the drawing back. A printer or dryer has one picture, and a new one replaces it. Printers and dryers have `photo_url` in the API, `POST /api/photos` takes `printer_id` and `dryer_id`, and `POST /api/photos/from-url` is new.

### Changed

- **Settings › About** looks for updates as soon as an admin opens it, and says **Checking for updates…** meanwhile. **Check for updates** still looks again. Rollcall asks GitHub at most once a minute however often About opens.
- **Dryer cards** list the spools drying in them, with their colours, as printer cards list what's loaded.
- **Dryers** and **Printers**: a click beside the cards puts the selected dryer or printer away.

## 0.7.2 (beta), 2026-12-17

### Added

- **Add spool**: a new spool can go straight into a dryer or a printer. Choosing **Drying** under **Status** asks for the dryer and slot, and drying starts once the spool is saved, at the drying temperature and time in the form (the filament's, or its material's, where those are empty). A dryer with no free slot is caught before saving. **Printer slot** loads it into one of your printers' slots and sets it to **Open**, saying which spool a taken slot holds. Both are offered when you add one spool. Dry boxes and other places are still picked under **Location**. The status list now says **Open**, as elsewhere, instead of **Active**.

## 0.7.1 (beta), 2026-12-17

### Fixed

- **Layout**: on a phone, the spools an OpenSpool tag could be on show each spool's whole label code, and the name is shortened instead. On the Prints page, a print's project, model and order lists are wide enough to read a longer name before the row wraps, and the **sliced, not printed yet** and **failed** badges stay on one line. **Settings › Spoolman API** has a **?** beside the name of a new address.
- **Drying**: a spool set to **Drying** without the Dry dialog (adding or changing a spool through the API, setting the status of selected spools through the API, a CSV import, or a restored backup) now gets a drying run in no dryer, with the temperature and time its filament (or its material) says, as the Dry dialog starts from. The timer ends it and **Drying finished** tells you, as for any run; with no drying time it goes on until you end it. Before, it was counted as drying with no run, no history and no end, and only a notification said when its time was up. Upgrading gives each spool drying without a run one, started when the activity feed says it went to Drying (else when notifications first saw it drying, else at its last change). A run whose time was already up ends then, the spool goes back to **Active**, and nothing is sent for it.
- **Spools**: merging two entries that were both drying no longer fails. The run of the entry merged in ends and stays in the history. Taking a spool out of a drying entry now takes its drying run along, where before the run ended and the new entry dried with none.

## 0.7.0 (beta), 2026-12-17

### Added

- **Dryers**: a **Dryers** section on the Printers page, after the printers. **+ Add dryer** takes a name, a model, a number of slots (1 to 32) and notes. Select a dryer there to see **What's drying**, slot by slot, with the spool, the temperature, a live countdown and **End now**, and **Dry a spool here** on an empty slot. The Dry dialog gives each spool the next free slot of the dryer you pick, which you can change. A dryer's slots can't go below a slot in use, and a dryer can't be deleted while spools are drying in it. The history names the dryer and slot, and says when a run was ended early or stopped when the status changed. `GET`, `POST /api/dryers` and `PUT`, `DELETE /api/dryers/{id}` are new, `POST /api/spools/drying` takes `slots`, drying runs have `slot`, and `ended_by` can be `other`. Not in the wall view, Home Assistant or the MCP tools yet.
- **Pieces on the plate**: a print says how many pieces it made, and an order counted toward some of them is charged only its share of the print's filament and electricity. Two earrings from a plate of 28 are 1/14 of it, where before the order was charged the whole plate. You set the pieces under the print. Rollcall offers the objects it finds on the plate (from the 3MF of a Bambu Lab printer that shares the print's file, from Klipper's objects, or a library model with one sliced plate), with **Use as pieces**; they count only once you set them, as a pair of earrings is two objects. A G-code upload has no count. An order's linked print shows its pieces of the plate and the grams charged, as in **2 of 28 pieces · 3.1 g**, or the objects found when the pieces aren't set. Prints have `pieces` (set it with `PUT /api/prints/{id}`) and `objects` in the API, and an order's linked prints have `plate_pieces`, `plate_objects` and `share_grams`.
- **Skipped objects**: an object skipped on a Bambu Lab printer, or excluded on a Klipper printer, lowers the objects Rollcall found on its plate (not pieces you set). Bambu Lab printers don't say what a skipped object would have used, so Rollcall estimates it from the percent it was skipped at, when it knows the objects on the plate (from the printer's file, or a library model's one plate); the print says so, as in **1 object skipped at 12%, about 0.4 g less**. On Klipper, a finished print says how much less it used than sliced. Prints have `objects_skipped`, `skipped_grams` and `skipped_at` in the API.
- **Help in the app**: a **?** beside settings (locations, materials, backups and more), printer, connection, equipment and dryer, spool, print, queue, order and price calculator fields that need explaining opens a short explanation, with a link to the docs section. Point at it to read it, or click or tap it to keep it open; Escape or a click elsewhere closes it.

### Changed

- **Drying**: every equipment item that a drying run used becomes a dryer on upgrade, with the same name, model and notes and as many slots as spools drying in it (at least 1), and the equipment item is deleted: its price, purchase details and photos aren't kept. Restoring a backup made before this version does the same. "Filament dryer" is no longer a suggested kind of equipment.
- **Drying**: choosing **Drying** in a spool's status list, or in the list for selected spools, opens the Dry dialog instead of only changing the status. The form for a new spool no longer offers **Drying**, and the edit form offers it only for a spool that is drying.
- **Klipper**: a finished print now takes the slicer's grams in the share Moonraker says was really pushed through, as a cancelled one did already (never more than 125% of the slicer's).

### Fixed

- **Spoolman API**: once an address is made, the address has its own **Copy address** button, with the Snapmaker U1's steps right under it. The Klipper lines for `moonraker.conf` come after, with **Copy the lines**. Before, the U1's steps came after the Klipper lines and both buttons said **Copy**, so the U1 could be given the Klipper lines instead of the address.

## 0.6.0 (beta), 2026-12-16

### Added

- **Orders**: an **Assembling** status, between Printing and Ready, for an order printed in parts that you put together. A printing order has a **Start assembling** button beside **Mark ready**, and once everything is printed the page offers both. An assembling order counts as open, can be late, and moves on to Shipped when Etsy says it shipped. The API's order `status` can be `assembling`.
- **Read a label without AI**: **Read a label** in **Add spool** now reads the text on the photos on your own server, with the [ocrs](https://github.com/robertknight/ocrs) text reader, so it works without an AI step and costs nothing. With an AI step, the model fills in only what the text leaves out, from the text rather than the photos, and reads the photos as before when the text isn't enough. The reader's files (about 12 MB) are downloaded the first time a label is read; `OCR_MODELS_URL` and `OCR_MODELS_DIR` set where from and where they're kept. Fields read from the text are marked **check**, and a photo that can't be opened now gets a plain error.
- **Scan tag** on an OpenSpool tag another app wrote lists your spools that fit it, closest color first, or adds it as a new spool filled in from the tag. Before, it only said Rollcall didn't write the tag.
- **Scan color** next to a filament's colors picks a color with the camera: the average of a small square in the middle of the view replaces the color (the first, when there are several). It's approximate, as the light changes it.
- **NFC tags by serial number**: a spool can have several NFC tags, found by each tag's own serial number. Rollcall links a tag it writes to its spool, **Link a tag** on a spool's page links any tag (asking before it moves one from another spool), and **Scan tag** opens the spool a tag is linked to even when the tag holds nothing Rollcall wrote. The scale's `tag_uid` uses the same links. Spools have `tag_uids` in the API, with `POST /api/spools/{id}/tags`, `DELETE /api/spools/{id}/tags/{uid}` and `GET /api/spools/by-tag/{uid}`.
- **Spoolman API**: Klipper printers (through Moonraker) and the Snapmaker U1 Extended Firmware can use Rollcall as their Spoolman server, at an address made under **Settings › Spoolman API**. The filament a print uses comes off the spool picked in Mainsail or Fluidd, and the U1 links its NFC cards to your spools. A spool in a printer Rollcall is connected to is charged from Rollcall's own print log only. See [Spoolman API](docs/printers.md#-spoolman-api).

### Changed

- **OpenSpool tags** also hold the filament's bed temperatures (`bed_min_temp`, `bed_max_temp`) and its finish as `subtype`, which the community Snapmaker U1 Extended Firmware reads. Very long brand names are cut to 64 characters, and shorter still if needed, so the tag still fits an NTAG215.
- **Orders**: an item can say how many **Plates** one piece is printed on, for a model sliced into several plates printed one at a time. Each print counted toward the item is then a plate, and the item counts as printed only once all its plates are, where before the first plate's print marked it printed. Picking a library model with a sliced 3MF fills the plates in. Order items have `plates` and `plates_printed` in the API.

### Fixed

- **Spools**: a spool added with **Add spool**, or from a scan, an order or a refill, showed at the top of the list whatever the sort, until the sort was changed. It now lands where the sort and filters put it, in Cards and List.

## 0.5.1 (beta), 2026-12-15

### Fixed

- **The filament catalog**: AzureFilm's ABS Plus showed twice in each of its 10 colors, once from the Open Filament Database and once from SpoolmanDB, which names them "Plus BLACK" and so on under ABS. A "Plus" in front of a SpoolmanDB color now also counts as part of the material, so each color shows once with both sources' details.
- **Share this filament**: GitHub doesn't fill in an issue form's drop-down lists from a link, so the finish, whether the filament is abrasive and its multi-color type were left blank. The form now lists them under **Where the values came from**, for you to pick.

## 0.5.0 (beta), 2026-12-14

### Added

- **Box barcodes from the catalog**: scanning a box Rollcall doesn't know looks its barcode up in the community catalog (the Open Filament Database has about 6,600), and **Add spool** opens filled in from the filament and size it finds. A spool added from the catalog links its box's barcode, so scanning it later finds the filament. Rollcall now loads the catalog when it starts, rather than at the first search, so the first scan can find a box in it. `GET /api/barcodes/{code}` answers `catalog`, `POST /api/spools` takes `barcodes`, and a catalog size lists its `barcodes`.
- **What's new**: after an update, a window shows the changes this browser hasn't seen yet, from the changelog built into Rollcall (on a develop build, everything since the build you last saw). **Changelog** under Settings › About Rollcall opens the whole changelog in the same window instead of on GitHub.
- **Share this filament**: a filament's page offers **Share this filament** when the catalog doesn't have it, or **Suggest a correction** when the catalog has it with other values. Each opens a form on GitHub for the [Rollcall Filament Database](https://github.com/tronyx/rollcalldb), filled in from the filament; nothing is sent until you submit it. What you paid, your notes, lot numbers and the vendor are never filled in; the filament's source link is, so remove it on the form if it points to the shop you bought from. Turn it off under Settings › General. New setting `ROLLCALLDB_SHARE_REPO`; `GET /api/catalog` answers `share_url` and `/api/settings` has `share_filaments`.
- **The Rollcall Filament Database**: **Search the community catalog** now also searches a third source, the [Rollcall Filament Database](https://github.com/tronyx/rollcalldb). It adds filaments the Open Filament Database and SpoolmanDB don't have, and fixes their records where they're wrong, such as temperatures, empty spool weights or a color's name. A color in more than one source still shows once, and results from it are marked **Rollcall**. Another product line in the same color, such as a matte black where the catalog has only the silk one, is a filament of its own. New settings `ROLLCALLDB_URLS` and `ROLLCALLDB_CACHE`; `GET /api/catalog` can answer `rollcall` as a result's `source`, and a size filled in from another source names the record it came from (`from_id`). See [Configuration](docs/configuration.md#-the-filament-catalog).
- **Spools**: add spools from another app's export. **Import a file** under **+ Add spool** reads Spoolman exports (CSV or JSON), OctoPrint SpoolManager's CSV, and any other CSV or JSON file with its columns matched by hand, with a preview before anything is added. With no spools yet, the Spools page offers it next to **+ Add spool**. See [from another app](docs/spools.md#-from-another-app).
- **What a 3MF is set up for**: a 3MF from Bambu Studio, OrcaSlicer or PrusaSlicer shows the printer, nozzle, layer height and build plate it was set up for, and the Models page filters by printer and nozzle. 3MFs you already have are read once when Rollcall starts.
- **Print queue**: **Queue** on the Prints page lists models to print next, in your order, with copies, plate, printer and a note. Prints of a model tick its copies off, and each entry says whether your spools cover the filament its sliced 3MF takes. Open order items can be queued from there, and models from their own page.
- **Printers**: the Snapmaker U1, over its Klipper connection. Rollcall shows what's in each of its four toolheads, links Snapmaker spool tags to spools as it does for Bambu Lab, and logs each filament's grams on the toolhead the printer mapped it to. Klipper prints sliced for the U1 (`filament_weight`, `filament_colour`) now have their grams per filament on any Klipper printer.
- **Photos of a print**: under a print on the Prints page, **Add photos** keeps pictures of how it came out, with captions. The button shows how many it has.
- **Model size, and which printers it fits**: a model's page shows how big it is, from its STL, OBJ and 3MF files, and with a **Build volume** set on your printers, which ones it fits on. Files you already have are measured once when Rollcall starts.
- **Open in your slicer**: a model file's **Open in** button opens the slicer you used last, and its menu adds UltiMaker Cura, ElegooSlicer, Snapmaker Orca, Creality Print, QIDI Studio and a download for PrusaSlicer. Bambu Studio now opens on a Mac too.
- **Plate pictures**: a 3MF from Bambu Studio or OrcaSlicer shows the picture the slicer saved of each plate, under the file on the model's page.
- **Why a print failed**: under a failed print on the Prints page, pick a reason (it came off the bed, spaghetti, a clog, a layer shift, warping, the filament, power or the connection, or something else) and add a note. The Stats page counts failed prints by reason and shows each printer's success rate.
- Links to Rollcall's new website, [rollcallapp.dev](https://rollcallapp.dev): in Settings › About Rollcall, the README, the docs site and the image's labels.
- The AI step's **OpenAI-compatible (local or hosted)** choice (it was "A model on your own server") also takes a hosted GPU such as RunPod's Serverless vLLM, with its API key. [Running your own AI model](docs/local-ai.md#-a-hosted-gpu-runpod) shows how.
- **Etsy**: your Etsy shop's orders come in by themselves every 15 minutes (or on **Read orders now**). A paid order becomes a confirmed, paid order with its buyer as a customer, their address, its items with their options and SKU, and Etsy's discount, shipping and tax; orders shipped or cancelled on Etsy move on here, with the tracking number. Set it up under Settings › Shop › Etsy with your own Etsy app; Rollcall only reads your shop. See [Etsy](docs/orders.md#-etsy).
- **Unsaved changes**: leaving a page, switching settings sections, or closing or reloading the tab while a form has changes you haven't saved asks first, naming what would be lost. See [unsaved changes](docs/settings.md#-unsaved-changes).

### Changed

- **Activity**: a thin line between entries, so they don't run together.
- **Settings › Spreadsheet** is now **Settings › Export spools**, with the spools and HueForge downloads. Adding spools from a file moved to **+ Add spool › Import a file**, and links to the old section still open the new one.
- **Docs**: the documentation site moves to <https://docs.rollcallapp.dev/>. Links in the app, the README, the packages and the release notes point there; the old `tronyx.github.io/rollcall/` address forwards to it.
- **Orders**: an order still owed money stays on the **Open** tab, marked **Unpaid** (or **Part paid**), even once it's shipped or completed, until it's paid. Quotes and cancelled orders keep their own tabs.
- The FreeBSD build, which takes far longer than the rest of the tests, runs only for releases: pull requests into `main`, pushes to `main`, the weekly run and runs started by hand. The `develop-build` downloads no longer include FreeBSD.
- **License**: Rollcall is now under the GNU AGPL v3 or later instead of MIT. You can still use, change and share it freely, but a changed version you share, or run as a service for other people, has to make its changes available under the same license. Releases up to 0.4.0 stay MIT. The Rollcall name and logo aren't covered by the license.
- **Activity** is a live console, like the one on the website: dark in every mode, with the time of each change, the grams a print took, new changes sliding in as they happen, and whether live updates are connected.
- **Sign in** shows the website's headline beside the form.
- **Shop**: Orders is now the Shop, with its own menu on the left (Orders, Customers, Sales report, Price calculator, Shop settings) instead of buttons and back links. Its pages moved to `/shop/…`; old links and bookmarks still lead to them. The price calculator moved into the Shop, and Settings › Orders is now Settings › Shop.
- **Activity** lines up every row, shows each kind of change in its own color (prints green, as on the website) and a swatch of the spool's color. Activity entries in the API carry the spool's `color_hex`.
- **A bolder look** for Orders (number tiles and order cards with a progress bar), Customers (cards), Printers, Models and a model's page, the Price calculator (the price split as a bar), Labels and Settings.
- **Every other page** has the website's look too: a small label over each page's title, pill-shaped filters, number tiles on Sales, and monospace totals on Pricing and a model's page. Invoices keep their plain printed look, and the wall view is unchanged.
- **A new look**, matching the [Rollcall website](https://rollcallapp.dev): the Inter and JetBrains Mono fonts (part of Rollcall, so nothing is loaded from elsewhere), rounder buttons and fields, a header that stays at the top as you scroll, and new number tiles on the spools page. Every theme, light and dark, and workshop mode keep their colors.
- The docs' headings use one-character emojis, so links to them no longer end in `%EF%B8%8F`, the emoji variation selector.
- The docs' screenshots show the new look: the Shop, the folded prints, and every page's new headings and fonts.
- **Back to shelf** puts a spool back where it lives, such as its dry box, instead of on the bare Shelf. A spool without a place of its own still goes to the Shelf.
- The Price calculator's bar turns red and striped when fees and profit add up to 100% or more, instead of showing a split no price can meet. Its colors are darker on light themes, so each one is easy to see against the card.
- A library scan keeps a model whose folder you renamed or moved, and a file you renamed: before, the scan dropped the model and added it again, losing its tags, notes, picture and print links. Rollcall finds them by their contents.
- Prints on the Prints page fold to one line (colors, date, printer, time, grams, cost and order) so the list is quick to scan; select a print's name to open it. Prints that aren't printed yet or need a spool start open, and **Expand all** and **Collapse all** open or fold them all.
- An order's discount can be as much as the whole order, shipping and tax included, so an order can be free. Before, it stopped at what the items came to. The order page says so beside **Discount** when it's more than the order, before saving.
- A print counted toward an order keeps showing that order on the Prints page once the order is shipped, picked up or completed; before, its menu went back to "Not for an order" though the order still counted it. Prints in the API carry the `orders` they count toward.
- An order's page no longer offers **New customer** and **New address** once the order exists; they're only there while making a new order. Customers and their addresses are kept under Shop › Customers.
- Docs and the printer card no longer say a connected printer needs no slicer script. Bambu Lab printers mostly don't share a print's grams, so the script is recommended for them; a table in the prints docs shows what Rollcall does by itself and what the script adds, and Klipper, Prusa and OctoPrint connections are marked as not yet tested on real printers.
- The "Taking longer than usual" note no longer blames a weak connection: it says Rollcall hasn't answered yet. While the AI model reads a label or answers Test, it says **Still working…** and that a sleeping model can take a minute or two to start.

### Fixed

- A build made on Windows no longer has one of its page's scripts blocked by its own security policy. The policy's script hashes now treat Windows line endings the way the browser does.
- The print queue's **For your orders** now shows when the page is opened from its address or reloaded, and keeps up as orders change.
- Photos of a print now count toward the account's storage and its storage limit, as other photos do.
- **Search the community catalog** no longer treats a PLA and a PLA+ of the same color as one filament (or an ABS and an ABS+, and so on), so a silk PLA isn't offered a PLA+'s values and can be shared. "PLA Plus" counts as PLA+, as does a filament whose product name says PLA+ when its material is PLA.

## 0.4.0 (beta), 2026-12-11

### Added

- **Load into printer** on a spool card that isn't in a printer, in place of the −10g, −50g and Log print buttons that only work on a loaded spool, with **Weigh** beside it. It picks the printer and slot, and says which spool a taken slot already holds before swapping.
- Printers have a number of **Filament slots** (4 for an AMS), for loading spools into a printer Rollcall isn't connected to; before, such a printer had one slot, so loading a second spool quietly took out the first. The Printers page lists the spools loaded in each printer and shows **What's loaded**, slot by slot, for the printer you select.

- **Email** an order's invoice or quote to the customer as a PDF file, from a pop-up on the order page with the customer's address, a subject and a message filled in. It's noted in the order's history. Under Settings › Orders, **Invoice emails** sets where replies go and the subject and message each email starts with. The invoice page also has **Download PDF**.
- **Send a test email** under Settings › Email.
- **Support Rollcall** under Settings › About Rollcall, with links to GitHub Sponsors and Ko-fi. The documentation site has them at the bottom of each page.

### Changed

- On SQLite, an order's status is checked by Rollcall rather than the database, so a new status no longer means rebuilding the orders table (a rebuild like the one for Pending pickup would now have deleted every payment). New indexes make deleting an address, model or filament quick with many orders.
- An account that isn't an admin emails an invoice only to the order's customer, at most 20 an hour, with Orders turned on, and isn't shown the mail server's details when it fails (admins still are, and can send anywhere).
- On a tablet or a window narrower than 1,280 pixels, the top bar shows Spools, Printers, Prints and Models with **More** for the rest, as on a phone. With Orders on it no longer fit between 640 and 1,136 pixels: the logo was covered, and in workshop mode Spools was pushed off the screen.
- The **Pending pickup** order status is fuchsia: every maker theme turned its orange into the theme's color, so it looked like Completed, Shipped or Ready. **Part paid** has a ◐ mark, so it isn't told from Printing by color alone.
- Small grey text on light pages is a step darker, a disabled text button stays readable, and in workshop mode's dark pages the picked Cards or List toggle has black text (it was 3.1:1).
- **Email and Home Assistant** in Settings is now two sections, **Email** and **Home Assistant**.
- **Send from** takes a name with commas, such as `Sam's Prints, LLC <orders@example.com>`.
- When an email can't be sent, Rollcall says why in plain words: the mail server turned down the password (and that Fastmail and Gmail need an app password), it won't send from that address, it couldn't be reached or didn't answer, or the secure connection failed.

### Fixed

- Changes to one order at the same moment (two tabs, a double tap, an assistant and the page) no longer lose payments or fail with "database is locked": they now take turns. New orders made at the same moment each get their own number, and **Paid** pressed twice pays the balance once.
- An invoice PDF over about 1.5 MB couldn't be emailed; up to 5 MB now goes.
- **Email** and **Invoice** on an order used the order as last saved, not what was on screen: they now save your changes first. The order page says when there are **Unsaved changes**, in a bar that stays in view, and asks before you leave with them. An item's quantity of 0 is refused rather than saved as 1.
- Opening or changing a customer no longer reads your whole order book: their order count and spending come from their own orders' totals, and an order reads only its own address.
- An order's discount can't be more than its items come to. Through the API, `"paid": true` takes a `paid_on` date, so a payment recorded in the evening isn't dated tomorrow by UTC.
- The Rollcall name next to the logo shows again on screens 1280 px and wider; only Workshop mode, with its larger text, hides it there.
- Fitting a hardened steel nozzle item on a printer didn't change the printer's **Hardened nozzle**, so the abrasive warning still showed. A nozzle item now says whether it's **Hardened**, and the nozzle on the printer sets the printer's nozzle size and Hardened nozzle.
- On a phone, button-style links have the same large tap area as buttons, and the **← Orders** back links are easier to tap. Workshop mode no longer widens the bars of the charts.
- A **Skip to content** link comes first for keyboard users, and the page content is in a main landmark.
- The app downloads less: the PDF library no longer brings along HTML-rendering code that invoices don't use.
- A print counted toward items of two orders charged its whole filament and power cost to both; each order now gets its share by pieces, and its grams likewise. An order with a print costed in another currency shows no cost or profit, rather than leaving that print out.
- When **Download PDF** fails, the invoice page keeps showing the invoice, with the error above it.
- Fewer steps for an order: a new one can start as **A confirmed order** rather than a quote, **Mark shipped** asks for the carrier and tracking number on the spot, the page offers **Mark it ready** once everything is printed, and shipping or completing an order with pieces not printed says so first.
- A print can be counted toward an order from the Prints page: each print has an order menu listing the items of your open orders, with **View order**. Before, it could only be done from the order page, among the newest 100 prints.
- **Sales** counts "Dice towers" and "dice tower" as one best seller, and the **Made** tile is now **Profit**, saying how many of the orders it covers ("on 1 of 11 orders"). An order's item description suggests items from earlier orders, with their last price.
- Settings opens faster: each section's code loads when you open it, instead of all 21 up front.
- A model's 3D view draws only while it moves, instead of every frame, so a page left open doesn't run down a laptop or phone battery.
- A server that stops halfway through an answer no longer leaves the page waiting: the time limit covers the whole answer.
- The **Write NFC tag** menu works from the keyboard: the arrow keys, Home and End move between its choices and Escape closes it.
- The **Status** drop-downs on a spool's page start with a capital letter, and say **Open** for an opened spool, like the Status filter.
- **Change password** allows 10 wrong current passwords in 15 minutes, like signing in.
- Rollcall's log says once when a reverse proxy that isn't in `TRUSTED_PROXIES` sends `X-Forwarded-For`, since then everyone shares the proxy's address for the sign-in limit.
- The development `docker-compose.yml` publishes the app on this computer only (`127.0.0.1:8080`), as it already did the databases. The GitHub Actions in CI are pinned to commits.
- Invoice PDFs print names like Łukasz Dvořák without the accent their fonts lack ("Lukasz Dvorák") rather than "?", and amounts in a currency whose symbol they lack (₹, ₩, ₪, ₱, ₺, ₴, zł, Kč) with its code, such as INR.
- When Orders can't load, the page says so with **Try again**, instead of also saying Orders is turned off. Its link goes to Settings › Orders.
- The invoice page keeps its dark grey text on the white sheet in dark mode and workshop mode.
- A late order says **Late** with a ⚠ mark, not by red text alone.

## 0.3.1 (beta), 2026-12-10

### Added

- Orders has its own section in **Settings**, with turning it on, what invoices carry and the payment methods.
- Invoices and quotes carry your business: a **logo**, the **business name** and details under it, and a **note at the bottom** such as "We appreciate your business!", set under Settings › Orders. An order can have a **Note on the invoice** of its own.
- Orders take **payments**: each with an amount, how and when it was paid, and a note. An order shows what's paid and the **balance due**, and invoices list each payment after the total, then the balance, even when it's nothing. Orders marked paid before became one payment of their total.
- **Payment methods** under Settings › Orders: how customers can pay you, with details, an optional surcharge (a percent, a fixed amount or both), and which ones you recommend. Invoices and quotes list them under **Ways to pay**, with what each surcharge adds.
- A **Pending pickup** order status for orders the customer collects when it suits them. **Ready for pickup** on a ready order sets it, **Mark picked up** completes it, and an order waiting for pickup is never counted as late.
- Order items can be ticked off as **Printed**, or marked with how many are done (4 of 6), without counting a print toward them.
- Customers have several **addresses**, each with a name such as Home or Work and a field for each part, added in a pop-up from the customer's Edit window. The Customers list stays plain: click a customer to see their details and addresses in a pop-up. An order picks the one it **ships to**, and its invoice shows it. A customer's old single address became their first one, named Address.
- A **Sales** page for orders: sold, made, pieces, average order, open orders and quotes, sold by month, best sellers, top customers and where it sold, over 3 to 24 months or all time.
- **Orders**, for selling what you print, off until you turn it on in Settings › General: customers, orders with items, prices, discount, shipping and tax, a status from quote to completed with its history, prints counted toward an order with their cost and what you made, and a quote or invoice page to print or save as a PDF. See [orders](docs/orders.md). API: `/api/orders`, `/api/customers`.
- A **Status** filter on the Spools page (sealed, open, drying, empty, archived).
- The Spools page's **Material**, **Brand**, **Location**, **Status** and **Finish** filters each pick several values, such as Bambu Lab and Elegoo spools that are open or drying. `GET /api/spools` takes comma-separated values for `material`, `material_family`, `brand_id`, `location_id`, `status` and `finish`.

### Changed

- A spool counts as low stock only when everything you have left of its filament is under your low-stock weight, so a spool taken out of a group, or one with other spools of the same filament, isn't low while they make up the weight. This covers the Low stock tile and filter, the card's **low** tag, notifications, Home Assistant and metrics.
- The Spools page's sort moved beside the Cards and List switch (on a phone it stays under **Filters**).
- **Locations** are put in order by dragging them by their handle in Settings › Locations (or with the arrow keys on the handle), instead of typing an order number. The Order box is gone, and a new location goes at the end of the ones beside it (`PUT /api/locations/order`).

## 0.3.0 (beta), 2026-12-09

### Added

- **Product page** in Add spool's review step, so a spool picked from the catalog or read from a label can get its store link before saving. A link given for a filament you already have is kept when it had none.
- **Find it** on a spool's page and under **Time to reorder**: shop for more of a filament on its product page, Amazon (pick your country's in Settings › General), the maker's own store, the store you bought it from, or Google Shopping. Plain search links, no affiliate tags.
- **From** (where a spool or an equipment item came from) suggests the stores you've used before, then a list of popular places to buy filament, from Amazon, Micro Center and Costco to Bambu Lab, eSun, Hatchbox and MatterHackers. Any other name can still be typed, and is suggested from then on (`GET /api/stats/stores`).
- A **Value** tile on the Spools page: what the filament left on your spools in stock is worth, from what you paid for the share left on each. Other currencies show under it, and spools without a price are counted. `GET /api/stats` adds `value_left` (per currency) and `unpriced_spools`.
- **Price calculator** (Pricing in the menu, and **Price it** on a model's page): pick a model for its filament, grams and print time, then add electricity, printer wear, your time, failed prints, extras, marketplace fees, profit and tax for what to charge per order and per piece. Rates are kept in the browser.
- **The shelf and the printers**: filament only comes off a spool that's in a printer slot; everything else is on the shelf. **Add spool** puts new spools on a **Shelf** location, made the first time (`POST /api/locations/shelf`). A spool's page has **Put in printer** (one spool of an entry goes in as its own entry) and **Back to shelf** (`POST /api/spools/{id}/shelf`), and spools show the printer slots they're in (`in_printers`).

### Changed

- The account is a profile icon at the far right of the bar, set apart from the pages; your name is in its menu and tooltip, so a long one no longer gets cut off. Between 1024 and 1280 pixels wide the bar shows the logo without the word Rollcall, so it doesn't run into Spools.
- With more than one spool, the price field says it's for all of them (**Price, all 3**) in Add spool and Edit, as Add spool(s) already did.
- **Buy again** is now **Add spool(s)** (and **Buy it again instead** is **Add spool(s) to it instead**). It and **Refill** add the new spools to your sealed entry of that filament without asking whether to merge.
- Quick deducts and **Log print** on a spool that isn't in a printer slot ask you to put it in one first, when you have printers. **Weigh** and **Set remaining** still work anywhere.
- A print from the slicer script takes only from spools in a printer slot, that printer's when it's known. When the filament is only on the shelf, the print waits for a spool, and its notification says which filament to check out and which printer to put it in.
- Starting Rollcall splits up an entry of several spools left in a printer slot, once, so each slot holds one spool, and moves the rest of an entry at a printer's location to the Shelf.

### Fixed

- A spool added while the list was searched or filtered showed up in it even when it didn't match. The list now asks again, so it only shows what matches.
- Clicking the empty space beside a checkbox's words (such as **Bought at a discount**) ticked it. A checkbox's label now ends where its words do.
- The barcode **Scan** button's icon sat off-center on phones; its bars are evenly spaced now too.
- **Add spool** put new spools on the Shelf only when you typed everything in: filling the form from a link, the catalog or a label left the location empty.
- The filament fields in the price calculator were plain text boxes. They're spool pickers you can search now, and picking a spool fills in its price per kg.
- A spool in a printer slot showed its location (such as Shelf) on its card and in the list. It shows the printer now, with the slot in its tooltip.
- From 1280 pixels wide, the word Rollcall in the bar ran into Spools. The bar's items no longer widen there.
- The README and documentation screenshots show the current app: the Pricing page, the profile icon, the Shelf, and the Page width setting.
- A printer's slots showed an empty heading above each AMS HT, which holds one spool. Its slot is named once now, with the unit's humidity in its row.

## 0.2.2 (beta), 2026-12-07

Reading a spool's label with AI, a page width setting, the documentation as its own site, and fixes for Bambu Lab prints that follow one another or are printed again. There are no database changes, so upgrading is a pull and a restart, and going back to 0.2.1 works too.

### Added

- **Read a label** in **Add spool**: take or pick up to three photos of a spool's label, box or bag, and the AI step reads the brand, material, product line, color, temperatures, drying, weight, diameter and lot number into the form for you to check. It shows only when an admin has set up the AI step; a model on your own server has to take pictures (such as `qwen2.5vl`, `llama3.2-vision` or `gemma3`). The page shrinks photos before sending them, and none are kept (`POST /api/filaments/read-label`, `GET /api/ai`).
- **Read a label** looks for what it read in the community catalog: **Is it one of these?** offers the records that match the brand, material and color, and the one you pick fills the form with the label's lot number. When nothing matches, the label's details are added as a new filament.
- **Page width** under **Settings › Appearance**: **Standard**, **Wide** (three quarters of the screen) or **Full**, for big screens, with more spool cards to a row. It's kept in the browser.

### Changed

- The documentation is now a site, <https://tronyx.github.io/rollcall/>, with a [tour of the app](docs/tour.md) and the [full feature list](docs/features.md); its home page is the README. **Settings › About** links to it, and the wiki is no longer updated.

### Fixed

- **Set remaining** to 0 left 0.03 g on a spool: the change was rounded to a tenth of a gram. It's kept to the hundredth now, as weights are. Setting a spool's status to **Empty**, on its own or for several at once, also sets what's left to 0, logged as a correction.
- On a phone, Add spool's remove-color × no longer grows into a big circle over the color, the page behind a dialog no longer scrolls, and the review step no longer slides sideways.
- A Bambu Lab print that followed another one wasn't logged when it ended, only after Rollcall restarted. The next job's name arrives while the printer still says the last one finished, and that was taken as the new job's end, so its real end looked already reported. Only a print seen running ends now, besides one that finished while Rollcall was down.
- **Print again** on a Bambu Lab printer wasn't logged: the reprint has the same task and name as the print it repeats, so its end looked already logged. Each run is now a print of its own, and when the printer doesn't share the file, a reprint takes the grams of the last run that printed to the end, once those are known.
- serde_json 1.0.157, for [RUSTSEC-2026-0649](https://rustsec.org/advisories/RUSTSEC-2026-0649) and [RUSTSEC-2026-0650](https://rustsec.org/advisories/RUSTSEC-2026-0650) (deeply nested or malformed JSON from a client or a printer).
- A Bambu Lab print you printed again still asked for its grams when the printer doesn't share the file: started again from the printer's list or sent again from the slicer, it's a new job to the printer (a new task, or a new start time), so it wasn't linked to the earlier runs. A print of the same name on the same printer now takes the grams of the last run that printed to the end, unless the slicer script sent that print.

## 0.2.1 (beta), 2026-12-06

A small release: an About page, adding spools by barcode, and dependency updates. There are no database changes, so upgrading is a pull and a restart, and going back to 0.2.0 works too.

### Added

- **Settings › About Rollcall**, for every account: the version, the build's commit, the channel and its Docker tags, and links to the repository, changelog and documentation. Admins also see the newest release, when updates were last checked, a **Check for updates** button, how Rollcall is installed, the platform, the database and its version, and the versions of Rust, the main libraries and the web app's own (`GET /api/about`, `POST /api/update/check`).
- Adding spools by barcode: scanning a barcode Rollcall doesn't know offers **Add a new spool**, which links the barcode to the new spool's filament when you save. Scanning a linked barcode offers **Add another**, which opens **Buy again** for that filament, even when none of it is left. The scan result has a new `restock_from` field.
- The update check also looks up the newest release by version number, and the notice shows when a release is newer than this build.

### Fixed

- Two Bambu Studio windows sending to two printers at once crossed their prints. Each slice has a temporary name, so the second slice replaced the first, and the first printer to report took the newest slice: one printer's job name with the other printer's filament. Now a temporary-named slice only replaces one for the same printer preset, and a printer takes the slice whose preset names it (by the printer's name or model), never one that names another of your printers.

- A Bambu Lab printer could skip the next plate of a project as "already logged": its reports don't always repeat the task id, so the new print carried the last one's and looked like the same job. A job is now told apart by its task id and its name.

- The spool list in **Log print** (and the other spool pickers) was cut off by the dialog after two spools. It now floats over the page, opens upward when there's more room above, and shows up to about ten spools.

- Two changes merged a few seconds apart could leave the older build on `:develop`, because the older run finished publishing last. A run now publishes images and downloads only while its commit is still the newest on the branch.

### Changed

- The README's opening says what Rollcall does now: printers, prints, models and more, not just spools.
- Dependency updates: uuid 1.29.3, zip 9.9.0, rustls 0.23.47 and lettre 0.11.25 (backend); Svelte 5.60.0, svelte-check 4.7.9 and Vite 8.4.1 (web app).

## 0.2.0 (beta), 2026-12-06

A large release that follows a full review of the app and its code: fixes for what the review found, and the features on its list.

**Before you upgrade:**

- Behind a reverse proxy, set `TRUSTED_PROXIES` to the proxy's address. Without it every visitor shares the proxy's address for the sign-in limit.
- With the PostgreSQL or MariaDB compose examples from before this release, backups and logs sat in an unnamed volume. **Upgrading from an older compose file** in the installation guide shows how to move them.
- `POST /api/models/scan` now answers 202 with a job, and new API tokens are **Read and write** unless you choose otherwise. Tokens made earlier keep full access.
- The database is migrated when the new version first starts. Make a backup first; a database opened by 0.2.0 can't go back to 0.1.1.

**Not yet tried on real hardware or services:** the AMS details of a Bambu Lab printer (humidity, estimates, problems), OctoPrint, Klipper over Moonraker's WebSocket, PrusaLink, copying backups to a real S3 provider, and installing the app on real phones and in Safari and Firefox. They were built against simulators; please report what doesn't match your setup.

### Added

- Your own materials: pick **Add a material…** in any material list, or let a catalog entry, product link or CSV file name one. Admins add, rename and remove materials under **Settings › Materials** (`POST /api/materials`, `DELETE /api/materials/{id}`, `code` and `family` on `PUT`). 24 more materials come out of the box, including PCTG, PET, PA6, PA12, PC-ABS, PP, PPS, PVB and TPE.
- A **Finish** for each filament (glossy, matte, silk, translucent, sparkle, glow in the dark, marble, wood, carbon fiber), filled in from the catalog or the name and shown on the swatch, with a finish filter on the dashboard (`finish` on filaments and spools, `GET /api/spools?finish=`, and in the MCP `search_spools` tool).
- Up to eight **Colors** per filament, side by side or changing along the spool (`color_hexes`, `multi_color`). The spool CSV has `finish`, `color_hexes` and `multi_color` columns.
- **Lot number**, colors and finish in the **Add spool** form.
- **Buy again** (or **Refill**) on a used-up spool's card, on a spool's page and in **Time to reorder** adds sealed spools of the same filament, asking only how many, the weight, price, date and lot number. **Add spool** says when the filament you typed is one you already have, and offers **Buy it again instead**.
- Moving a spool into a single-spool location that's taken offers **Swap them** or **Move it out to** another location in one step (`POST /api/spools/{id}/move`).
- **Log by hand** on the Prints page, and **More than one filament? Log them together** under **Log print**, log a print of several filaments as one entry (`POST /api/prints/by-hand`).
- The two quick-deduct buttons can be set per account under **Settings › General**, and `−…` on a spool takes any amount (`quick_deduct_1_g`, `quick_deduct_2_g` on `/api/settings`).
- Equipment has a **Nozzle size**, a **Plate surface** and whether it is on the printer now, and each printer lists what is on it (`nozzle_diameter_mm`, `plate_surface`, `installed`).
- Your username shows in the bar, with **Your account** and **Sign out**. The dashboard lists **Your spools** apart from spools shared with you, with a filter for either (`shared_spools_in_stock`, `shared_remaining_kg` on `/api/stats`).
- Search finds spools by several words at once, such as "red petg", and looks in the brand, material, color, product, label code, lot number, notes and location name.
- **Last dried** is set by itself when a spool leaves **Drying**.
- Notifications for more events, picked per channel under **Settings › Notifications**: **Print finished**, **Print failed or stopped**, **Printer offline, and back**, **Printer error**, **Humidity over your limit**, **Spool used up**, **Drying finished**, and for admins **Automatic backup failed**, **Backup made** and **Newer Rollcall is out** (`events` on `/api/notifications/channels`). **Humidity alert above (%)** is under **Settings › General** (`humidity_alert_pct` on `/api/settings`).
- Webhook channels can sign their body: pick **Sign the body (HMAC-SHA256)** and check the `X-Rollcall-Signature` header (`"target": "hmac"`). The body now also has `items[].kind` and `sent_at`.
- **Sensors over MQTT** under **Settings › Notifications**: humidity sensors and scales are read from MQTT topics (`/api/mqtt-inputs`).
- **Encryption (TLS)** for the MQTT broker under **Settings › Email and Home Assistant**, with an optional certificate authority (`mqtt_tls`, `mqtt_ca` on `/api/admin/integrations`). Home Assistant sensors turn unavailable while Rollcall is away (`rollcall/status`, MQTT last will), and are announced again on every connect.
- Prometheus metrics at `GET /metrics`, turned on with `METRICS_TOKEN`.
- An admin can limit the storage each account's photos and uploaded model files take, with **Storage for each account (MB)** in **Settings › Accounts**. **Settings › Your account** shows what you use (`GET /api/storage`, `storage_quota_mb` in `/api/admin/settings`).
- Prints keep when they finished and, when a printer measured it, when they started (`finished_at`, `started_at`).
- A `TRUSTED_PROXIES` setting that lists the reverse proxies Rollcall believes `X-Forwarded-For`, `X-Forwarded-Proto` and `X-Forwarded-Host` from. Set it when Rollcall runs behind a proxy, so the sign-in limit counts each visitor on their own.
- On a phone, **More** in the top bar opens **Stats**, **Activity**, **Labels** and **Settings**, and **Models** is always in the bar.
- The list view on the dashboard has column headers and shows each spool's status, percent left and metres where there's room.
- A friendly "not here" page for a spool that doesn't exist and for an unknown address, a loading placeholder on the main lists, and a note that says **Taking longer than usual** when a request is slow, with **Retry** or **Stop waiting**.
- **Settings › Backups** shows why the automatic backup is failing.
- Every response has an `X-Request-Id` header, and the log lines of that request carry it. Pages are sent with a `Permissions-Policy` header that allows only the camera, for scanning.
- PostgreSQL older than 18 can run Rollcall: it adds the `uuidv7()` function it needs (tried on PostgreSQL 16).
- **View only** accounts: a third account role that can see everything a member could but cannot change anything. Admins pick the role (Admin, Member, View only) in **Settings › Accounts** (`role` on `POST /api/users` and `PUT /api/users/{id}`; refused changes answer 403 with code `view_only`). A **View only** marker shows under the top bar, and add, edit and delete controls are hidden for those accounts.
- API tokens can be limited to **Read only**, **Read and write** or **Full access**, and can be given an expiry, in **Settings › Your account**. The list shows each token's access, when it was last used and when it expires (`scope` and `expires_in_days` on `POST /api/account/tokens`).
- **Share all your locations at once** in **Settings › Locations**, to give another account your whole inventory in one step (`PUT /api/locations/shares`, `DELETE /api/locations/shares/{user}`).
- Stats count filament that left a spool without a logged print (a weigh-in, a quick deduct, a new remaining weight or a scale reading) as **Other use**, next to what your prints took and never counted twice (`other_grams` and `other_costs` in `GET /api/stats/usage`).
- The dashboard and the **Prints** page load a page at a time and fetch more as you scroll or select **Load more**, so large inventories and long print histories open quickly. Prints older than the newest 500 can now be reached.
- Long API lists page with `limit` and `cursor`; the answer is still an array, with `X-Next-Cursor` and `X-Total-Count` headers. `GET /api/spools` takes `sort`, `hue`, `needs_drying`, `owner` and `filament_id`, and `GET /api/spools/summary` gives the counts.
- A spool's humidity readings load 200 at a time, with **Load older readings**.
- **Time to reorder** also lists filaments that run out soon at the pace you use them, with the reason on each line, such as "about 9 days left at 32 g a day". Set **Warn me this many days ahead** under **Settings › General** (14 days to start with, 0 to go by the spool count only), and take a filament off with **Not this one** (`GET /api/reorder` gains `reasons`, `reason`, `grams_left`, `grams_per_day`, `days_left`; new `GET /api/reorder/outlook`, `PUT /api/reorder/settings`, `PUT /api/reorder/skip/{id}`).
- Wear counters for equipment: an item that is on a printer counts the print hours and grams it has been through, with abrasive filament counted on its own. Set **Replace after** limits to get a **Due for replacement** badge and a notification, and **Replaced it: reset counters** when you fit a new one (`GET /api/equipment/wear`, `PUT /api/equipment/{id}/wear`, `POST /api/equipment/{id}/wear/reset`; new notification event `maintenance_due`).
- Humidity for a location: log a reading for a dry box or shelf under **Settings › Locations**, and it goes for every spool kept there. Each location shows its newest reading and trend (`GET /api/locations/humidity`, `GET`, `POST /api/locations/{id}/humidity`).
- Drying runs: **Dry it…** on a spool, or **Dry…** for several selected spools, starts a run with temperature, hours and dryer. When the time is up the spool goes back to **Active** and **Last dried** is set. Each spool keeps its drying history (`GET`, `POST /api/spools/drying`, `POST /api/spools/drying/{id}/end`, `DELETE /api/spools/drying/{id}`, `GET /api/spools/{id}/drying`).
- **Tuned settings** can be for one **Nozzle size**, so a printer can have a set for each. The size goes into the exported slicer preset's name and notes.
- AI assistants can read your reorder list and how long each filament lasts (MCP tool `reorder_list`), and see each location's newest humidity.
- Rollcall connects to printers run by **OctoPrint**: pick **OctoPrint** under **+ Connect this printer** and enter the address and an application key. Grams come from OctoPrint's analysis of the file and the spool on each tool.
- A Bambu Lab print that waits with a **needs grams** tag comes with an **estimate** from the AMS, worked out from the percent each spool lost. Nothing is taken until you choose **Take**.
- The printer's card shows each AMS unit with its humidity and temperature, the percent the AMS counts for a spool, and the problems the printer reports.
- AMS humidity is added as humidity readings to the spools in that unit, once an hour or when it changes by 10 points.
- **Printer error** notifications tell you about a Bambu Lab printer's HMS messages and print errors, once for each code.
- A Klipper macro can tell Rollcall which spool is on a tool, through the `rollcall_set_spool` remote method.
- A printer can have a nozzle for each tool: **+ Add a nozzle for a second tool** in the printer editor (`extra_nozzles` on `/api/printers`).
- **Workshop mode** under **Settings › Appearance**: bigger text and buttons and stronger contrast for the phone at the printer. It is kept per browser.
- Rollcall can be **installed as an app** on Android, iPhone, iPad and desktop (needs HTTPS or `localhost`). It keeps only its own files on the device, says **Can't reach Rollcall** when the server is down, and offers **Reload** when the server has been updated.
- Long work runs in the background with a progress bar and **Cancel**: **Scan library folder**, **Back up now** and checking a backup. A job cut off by a restart says so (`GET /api/jobs`, `GET /api/jobs/{id}`, `POST /api/jobs/{id}/cancel`).
- Every backup is checked after it is made: it is read back and restored into an empty database on the side. **Check** does the same for any backup, and **Check each backup after it is made** turns it off (`POST /api/admin/backups/{name}/check`, `check_after`).
- Backups can be copied to S3-compatible storage (Amazon S3, Backblaze B2, Cloudflare R2, Wasabi, MinIO) under **Settings › Backups › A copy somewhere else**, keeping as many there as on the server, with **Save and try it** (`PUT /api/admin/backups/remote`, `POST /api/admin/backups/remote/test`).
- Backups can be protected with a password (`.zip.enc`, Argon2id and ChaCha20-Poly1305). Restoring asks for it, or use `rollcall restore FILE --password-file FILE`. A lost password can't be recovered (`PUT /api/admin/backups/password`, header `X-Backup-Password`).
- The API describes itself: an OpenAPI 3.1 document with every address, what it takes, what it answers and who may call it. Signed-in accounts and API tokens read it at `GET /api/openapi.json`, `rollcall openapi` prints it without starting the server, and the copy for each version is `docs/openapi.json`. Any OpenAPI viewer or client generator can open it.
- `/?add` opens the add-spool dialog and `/?scan` the scanner, and the installed app has shortcuts for **Add a spool**, **Scan a label**, **Prints** and **Printers**.
- The web interface is checked with ESLint, component tests and an end-to-end test (see `docs/testing.md`).

### Changed

- Taking more filament than a spool has left asks before it marks the spool used up (API: `allow_empty`, answer `409` with code `would_empty`; requests without it work as before). **Weigh** shows what the scale should read and warns when the reading is below the empty spool's weight.
- Spool pickers show the material, location, status and grams left on every row.
- **Labels** opens with no spool chosen, with **Select all in stock**, **Select shown** and **Select none**.
- Equipment is added and edited in a dialog, and "For printer" now says whether the item is on the printer or a spare.
- The dashboard's numbers count your own spools and say how many more are shared with you. A spool shared with you to view says so, instead of offering buttons that don't work.
- Swatches show the finish and every color, with a rim that keeps white visible on white cards and black on dark ones. Natural and clear filament get their own look instead of the "no color" checker.
- A material Rollcall doesn't know is added instead of being refused or saved as PLA, and the AI step is told your materials list instead of a fixed one.
- Field outlines, the keyboard focus ring, level bars, the favorite star, placeholders and muted text have more contrast in every theme, light and dark. Primary buttons in the dark brand themes use a darker fill so they stand out from the card.
- On a desktop, **Custom fields**, **Humidity** and **Photos** on a spool's page sit in the left column, so the two columns are closer in length.
- In the add-spool review step, optional details that weren't found are marked "not found, optional" and no longer look like errors.
- Emoji icons are replaced with line icons, and **Settings** uses one style for its Add buttons. The browser's bar color follows the page background in every theme, and animations are reduced when your device asks for reduced motion.
- A CSV import adds every row or none: a problem on any line, or a label code used twice, stops the import and says which line.
- The Stats page counts a print in the month it finished, on your device's clock instead of UTC (`tz` on `GET /api/stats/usage`). The date of a print is when it finished, not when it was sliced.
- The health check includes the database: `GET /api/health` answers 503 when the database doesn't reply.
- Rollcall stops within a few seconds on `docker stop` (it now handles SIGTERM, and open pages no longer keep it running).
- A session now ends 90 days after signing in, however much it is used. The session cookie is limited to `BASE_PATH`, and whether it is marked `Secure` no longer depends on a header anyone can send.
- Changing a printer connection's address needs its access code, API key or password entered again.
- A filament's product link must be an `http://` or `https://` address (`source_url`, 400 otherwise).
- Every refusal under `/api` is in the JSON error shape, including malformed requests, wrong methods and unknown paths, and API responses are sent with `Cache-Control: no-store`. When the database refuses a value, the message says why in plain words (409 and 422, codes unchanged).
- The filament catalog search answers normally when the catalog is turned off (`GET /api/catalog` returns 200 with `enabled: false` instead of 404).
- A sliced 3MF fetched from a Bambu Lab printer can be up to 256 MB (was 512 MB).
- Searching spools, listing printer connections and matching RFID tags ask the database fewer times, and PostgreSQL and SQLite have indexes they lacked.
- Printer and print notifications link to their pages when `PUBLIC_URL` is set.
- The image's health check now runs as Rollcall's user instead of root (`PUID` and `PGID` work as before), and the Docker image's base images are pinned to exact versions, which Dependabot updates each week.
- Native installs: the systemd service runs in a tighter sandbox (no capabilities, network sockets only, a limited set of system calls), and files Rollcall saves are readable by its own user only. To listen on a port below 1024, see the comment in `rollcall.service`.
- New API tokens are **Read and write** unless you choose otherwise. Tokens made before this release keep full access; replace them to narrow it.
- Accounts have a `role`; `is_admin` is still sent for older clients and backups.
- A print keeps what its filament and electricity cost when it was logged. Changing a spool's price, your rate per kWh or a printer's watts later no longer changes past prints, projects or stats. Costs that could not be known at the time are filled in the first time you enter the price, rate or watts. Existing prints are filled once from today's values when the server starts after the update.
- Your own spools always come first in the spool list, then the ones each other person shares with you.
- `GET /api/spools/{id}/humidity` returns the newest 200 readings unless you ask for more (up to 1000); `GET /api/spools` and `GET /api/models` return at most 5000 rows per answer.
- **Needs a spool** no longer lists slices that are still waiting to be printed.
- A humidity sensor read over MQTT that sits in a location stores one reading for the location, not a copy for every spool there. **Humidity over your limit** is told once for a location.
- **Drying finished** is also told when a drying run reaches its planned time.
- Rollcall follows a Klipper printer over Moonraker's WebSocket, so prints and progress show right away. When the WebSocket can't open it asks every few seconds, as before.
- AMS slots read "AMS 2 · slot 3", and with more than one AMS they are listed under their unit.
- Every printer connection reconnects the same way, waiting 5 seconds to 2 minutes between tries with a little randomness.
- Dark mode in every theme uses neutral greys in three steps, with visible edges around cards, buttons and fields. **Log print** on spool cards is no longer white in dark mode.
- Notice icons are filled and keep the same color per kind in every theme: amber for a warning, red for an error, green for success.
- The theme picker shows each theme's color with a tick on the one in use.
- `POST /api/models/scan` answers 202 with a job instead of waiting for the scan, so a script that reads its answer needs updating. `POST /api/admin/backups?background=true` does the same.
- **Automatic backup failed** also covers a failed check or a failed copy to remote storage, and **Backup made** is sent only when everything worked. Backups carry a `manifest.json`.
- Pages reload less when something changes elsewhere: a spool's page asks the server 5 times or fewer for each change instead of 15, and the dashboard 6 or fewer instead of 10. Locations, materials and brands are fetched once and shared, and the wall view reads only the spools loaded in printers.
- In dark mode the picked **Cards** or **List** toggle is a soft grey.
- An OctoPrint error is told also when OctoPrint has already dropped the printer.
- The web interface's API types are generated from the OpenAPI document instead of written by hand, so they can't fall behind the server (`npm run gen:api`; `npm run lint` fails when they are out of date).
- Building from source needs Rust 1.94. The database library (sqlx) is updated to 0.9; databases from earlier versions open as they are.
- The largest backend files and the API tests are split into modules by area (see `docs/testing.md` for where a new test goes).

### Fixed

- Logging or undoing a print's filament twice at the same moment took the grams off the spool, or gave them back, twice. The second request now gets a conflict (409). The same G-code upload arriving twice at the same moment is logged once.
- A print logged from a spool that was already empty couldn't be undone or deleted.
- Opening one spool of several could leave the spool split off when the change itself was refused.
- An amount of more than a spool ever held (such as `2500` for `25.00`) is refused instead of emptying the spool.
- Pages no longer scroll sideways by a few pixels on phones, and the floating **+ Add spool** button no longer sits under the favorite stars or covers the last card's buttons.
- When the spool list can't be loaded, Rollcall says so, keeps the last list and offers **Retry**. It no longer shows "No spools yet". Server errors show a plain message, not the server's text.
- A request that gets no answer no longer leaves a button spinning: it stops after 20 seconds with an error. Searching while typing can't show the answer to an earlier search, and moving between spool pages can't show the previous spool. A server answer that isn't JSON is reported as an error instead of being treated as success.
- Checkboxes, radio buttons, sliders and color pickers are no longer stretched on touch screens; small buttons and action links are easier to tap. Selects, the "not connected" pill and the "From" placeholder no longer cut off on phones.
- Screen readers announce NFC messages, the unlabelled fields in the filament form have labels, and activity entries and the stats legend no longer rely on color alone.
- The second color and lot number could not be set while adding a spool.
- A notification was lost when no channel could deliver it. It's now kept and sent when a channel works again.
- A print from a connected printer was lost when its file couldn't be read at the first try or the database was busy. It's tried three times before the printer's card says why.
- A PostgreSQL backup could read tables at different moments; a backup is now one snapshot on every database.
- The print list failed when an account had two default printers, and two printers saved as the default at the same moment no longer both stay the default on MySQL and MariaDB.
- MariaDB again refuses weights below zero and similar values; earlier migrations had dropped those rules.
- PostgreSQL searches can use their trigram indexes. A decimal value SQLite can't keep is an error instead of being saved as 0. A setting such as `SCRAPER_TIMEOUT_SECS` that isn't a number is warned about at startup.
- A request that hits a bug in Rollcall gets the usual error answer (500) instead of a dropped connection.
- The PostgreSQL and MariaDB examples in the installation guide now mount `/app/data`, where backups and logs are kept. With the old examples they were in an unnamed volume that `docker compose down -v` removes. **Upgrading from an older compose file** in the guide shows how to move them.
- Deleting a spool no longer removes what its prints cost from the stats and project totals, and its prints still show which filament they used.
- Starred-only and location filters work across the whole spool list rather than after it was loaded.
- Picking spools in select mode stays quick with thousands of spools.
- A warning in the Bambu Lab theme no longer looks like a success.
- The browser bar's first color in dark mode matches the page.
- A print keeps at least one filament when two are removed at the same moment (409 for the last one).
- Leftover `.partial` backup files are removed at the next backup.
- The top bar no longer runs off the screen at tablet and small-laptop widths.
- A view-only account is no longer offered linking a scanned barcode, designing label templates, or editing or deleting a model.
- Another background job of the same kind can start as soon as the last one shows as ended, instead of being refused as already running for a moment.
- The catalog search no longer breaks the page when a catalog source lists the same filament id twice.

### Security

- An account with a share on one location could change spools in other locations and other accounts' inventories by their id, at that share's level. A share now reaches only its own location.
- The sign-in limit could be sidestepped on a local network by sending an `X-Forwarded-For` header. Forwarded headers are now believed only from `TRUSTED_PROXIES`, and wrong passwords are also counted per account (30 in 15 minutes). **If Rollcall is behind a reverse proxy, set `TRUSTED_PROXIES`**; without it every visitor shares the proxy's address for the limit.
- Changes sent from another site's page are refused (403), unless that site is `PUBLIC_URL` or `CORS_ORIGIN`. Requests with an API token are not affected.
- Answers from printers, print files, 3MF and ZIP archives, G-code uploads and restored backups are read up to a limit, so a large or hostile file can't use up the server's memory. A backup uploaded for restore is kept in a file only Rollcall's user can read.
- Saved passwords and tokens (printer access codes, notification tokens, AI, mail and MQTT passwords) can be encrypted in the database with `SECRET_KEY` or `SECRET_KEY_FILE`. Backups then carry them encrypted, and restoring needs the same key (`rollcall restore FILE --without-secrets`, `?without_secrets=true` to restore without them).
- Accounts that aren't admins can no longer point a notification channel or printer connection at the machine Rollcall runs on (`localhost`, `127.0.0.1`) or a link-local address, even when **local network for everyone** is on.
- A spool shared with you to view no longer shows what its owner paid (`purchase_price`, `discounted` and `discount_note` are empty for view-only access).
- A failed notification no longer shows the address it was sent to, which for Telegram contains the bot token. A failed sign-in logs the address it came from, not the username typed.
- Text in the spool and HueForge CSV exports that a spreadsheet would run as a formula is written as text. Importing the file back gives the same values.
- The link parser, and notifications and printer connections of non-admin accounts, no longer go through `HTTP_PROXY` / `HTTPS_PROXY`, so the address check can't be bypassed by a proxy. A filament's product page is shown as a link only when it is an http or https address.
- **Settings › Email and Home Assistant** warns when the mail server's security is **None**, and when MQTT encryption is on without checking the certificate.
- The installation guide keeps the database password out of `docker-compose.yml` (Docker secrets, `DATABASE_URL_FILE`), and has a new **Hardening** section: a read-only container, dropped capabilities, memory, process and log limits, publishing the port to one address, and pinning a version. A local `backend/.env` is no longer sent to the Docker build.
- Rollcall's crates and npm packages are checked for known vulnerabilities every week, and the security policy describes what is in scope now that Rollcall has accounts, shared locations and API tokens.
- A token can never do more than its owner, and an admin's read or read-and-write token cannot reach backups, accounts or server settings (403 with code `token_scope`).
- View only accounts and read-only tokens are refused on the server for every change, including assistant (MCP) tools, the scale API, uploads and printer connections.
- Expired tokens are refused with a clear message (401).
- The Moonraker WebSocket and OctoPrint connections follow the same address rules as other printer connections.
- The bundled SQLite and the MySQL client's RSA code are updated (RUSTSEC-2026-0459, RUSTSEC-2023-0071), and the dependency check now fails a pull request that brings in a known vulnerability.
- A Bambu Lab printer connection of an account that isn't an admin can no longer be pointed at the machine Rollcall runs on or a link-local address.
- The backup password and the remote storage's secret key are saved secrets: encrypted with `SECRET_KEY`, never returned or logged. If the password can't be read, backups stop instead of being written unprotected.

## 0.1.1 (beta), 2026-12-05

### Added

- **What it takes** on a model's page adds the electricity (kWh over the slicer's time at a printer's watts, with a printer picker) and the total cost next to the filament. Sliced 3MFs from Bambu Studio now give the slicer's time for each plate.
- **What it takes** reads 3MF projects saved without slicing, such as MakerWorld downloads: the filaments and colors each plate is set to print with (painted colors too) and whether you have them, without grams or cost until it's sliced (`sliced` on a model file's plates).
- Marswork's reusable spool (203 g empty) is on the starting list of reusable spools. It's skipped when your list already has a Marswork spool.

### Changed

- The Stats page shows **Filament cost**, **Electricity cost** and **Total cost** in their own tiles, and the hours printed under **Prints**. Each print on the Prints page shows its filament, power and total cost.
- Slices wait until they're printed: a print from the slicer script takes no filament until a connected printer reports it (which also gives a Bambu Lab printer without file access its grams) or you tap **Printed it**. Slicing the same model again replaces the waiting slice, and one never printed goes after 7 days. `--printed` on the script, or `printed=true` on `POST /api/prints`, takes the filament straight away as before (`POST /api/prints/{id}/printed`, `awaiting_print` on prints).

### Fixed

- The grams field on a print's filament, and the **Read it from** picker on a model's page, have room on the left side.
- **Remove connection…** on a printer's connection is a red button instead of a grey link.
- A waiting slice is confirmed only once, so a printer's report and a tap on **Printed it** at the same moment can't both take the filament.
- A slice that Bambu Studio sends straight to the printer arrives under a temporary file name (such as `.46884.0`), so it never matched the printer's job and the print showed up twice: once as the waiting slice and once as a print needing grams. The next print a connected printer reports within a day is now taken as that slice, under the printer's job name, and a newer temp-named slice replaces an older one.

## 0.1.0 (beta), 2026-12-05

The first release.

### Added

- Duplicate check on model uploads: an upload with a file you already have, or a model's name, asks whether to **Add as new model** under a free name, **Replace** that model's files (keeping its details, tags and prints), or **Cancel this upload** (`duplicates` and `replace` fields on `POST /api/models`).
- **What it takes** on a model's page: the filament it needs by material and color with the grams, from a sliced 3MF (all plates or one) or its last print, whether you have each in stock (and which spool), and what it costs from your spools' prices.
- **+ Add filament** on a print adds a filament it used that the slicer or printer didn't list, to enter the grams and spool for, and **Remove** takes one off before it's logged (`POST /api/prints/{id}/slots`, `DELETE /api/prints/{id}/slots/{slot}`).
- Prints of a model: a print is linked to the model of the same name, or picked on the Prints page (`PUT /api/prints/{id}/model`, `model_id` on prints and `?model_id=`), and a model's page counts and lists its prints. A sliced 3MF shows each plate's grams, time and materials. **Open in Bambu Studio** and **Open in OrcaSlicer** send a file to the slicer through a 15-minute link (`POST /api/model-files/{id}/open-link`, `/api/open/{token}/{name}`). **Surprise me** opens a random model.
- Model library: a **Models** page for your STL, 3MF, OBJ and STEP files. Upload files or a ZIP of parts, or let an admin **Scan library folder** (`LIBRARY_DIR`) to add the models in it where they are. Each model has a 3D view, a picture (from the 3MF, the ZIP, the 3D view, or one you upload), designer, source link, license, tags, notes and the model it's part of, and downloads one file or all of them as a ZIP. Search, filter by tag, designer, license or file type, find duplicate files, and change many models at once. Uploaded files are in backups; the library folder's aren't (`/api/models`, `/api/model-files`, `models`, `model_tags` and `model_files` tables).

- Barcode scanning: a USB or Bluetooth barcode scanner works on any page, and **Scan** on the Spools page uses a phone's or tablet's camera. A Rollcall QR label or a spool's label code opens the spool. A barcode on a box is linked to one of your filaments the first time, then lists your spools of it (`/api/barcodes/{code}`, `filament_barcodes` table).
- Add spools from an order email: **Paste the order email** under **+ Add spool** reads each filament in it, with brand, color, weight, quantity (counting packs) and price, to check and add as sealed spools in one go (`POST /api/orders/parse`).
- NFC tags for locations: write one from **Settings › Locations**. Tapping or scanning it shows the spools there, and **Move with a tag** on a spool's page puts the spool in the location you scan.
- Power costs: printers get **Power while printing (W)** and Settings an **Electricity per kWh** rate, and each print shows how long it ran and what it cost in power, added up for projects and on the Stats page. The time comes from a connected printer, the slicer's estimate in the G-code, or by hand (**Change time**). Prints get `duration_s`, `power_cost` and `power_currency`.
- Planned filament for projects: plan the grams of each filament a project needs, and see what's used, what's in stock and how much you're short (`GET`, `PUT /api/projects/{id}/filaments`).
- Colors that go with it: a spool's page suggests your spools in stock whose colors pair with it by the color wheel, of a material that prints with it, and holiday colors when one is near.
- HueForge export: **Settings › Spreadsheet › Download for HueForge** writes your filaments with a TD value in HueForge's filament library layout (`GET /api/filaments/hueforge.csv`).
- Share images: **Share image** on a spool's page and **Share your stock** on the Stats page make a picture to post or send.
- Stars: star the spools you use most on their card or page, and filter by **Starred only** (`PUT /api/spools/{id}/favorite`, `favorite=true`).
- Change several spools at once: **Select** on the Spools page picks spools to move to a location, set the status of, star or delete together (`POST /api/spools/batch`).
- Add many locations at once: **How many** in **Settings › Locations** adds "Dry box 1" to "Dry box 36" in one go, alike otherwise, with **Start at** to add more later (`POST /api/locations/batch`).
- **Needs grams**: when a Bambu Lab printer doesn't share a print's file, the print is still logged, with its printer, the AMS slots and spools it used and how it ended, and waits on the Prints page under a **needs grams** tag until you enter the grams it used. A print the slicer script already logged isn't added again. `print_slots.grams` can be empty, and `PUT /api/prints/{id}/slots/{slot}` takes `grams`.
- **Take one out**: an entry of several spools can give one spool an entry of its own, for the same filament, to open, dry, move, weigh or put on a reusable spool by itself (`POST /api/spools/{id}/split`). The spool in use goes, with what's left of it, and the rest stay sealed. Opening or drying one spool of a sealed entry, or picking an entry of several for a printer slot, does it by itself. The spool page lists your other entries of the same filament, and merging is only offered between sealed entries.
- Reusable spools: admins keep a list of the reusable spools refills go on and what each weighs empty, under **Settings › Reusable spools** (`/api/reusable-spools`). Adding or editing a refill offers **Reusable spool it goes on**, which fills in the spool weight. The list starts with Bambu Lab's (255 g, with its cardboard core) and Sunlu's (180 g) reusable spools, with a note that makers can change their spools, so it's worth weighing one.
- Empty spool weights for regular spools: adding or editing a spool that isn't a refill suggests the empty weights measured for that brand's spools, and a tap fills one in. The weights come built in from [spoolz](https://github.com/jtrmal/spoolz) (public domain), served at `/api/spool-weights`; `scripts/spoolz.py` rebuilds the list from a spoolz checkout.
- A log file in the data volume: with `LOG_DIR` set (the image uses `/app/data/logs`), Rollcall writes its log to one file a day and keeps the last 14, so it survives updating the container.
- Searchable spool pickers: the spool for a printer's slot, and for a print that needs a spool, is picked from a field you can type in. Each word narrows the list by brand, material, color, label or location, and the arrow keys and Enter pick one. A slot lists the spools in name order.
- An entry of several spools can be in as many printer slots as it has spools, on any of your printers, rather than leaving one slot when you pick it for another. A single spool still moves.
- Themes: **Settings › Appearance** picks a color theme (Rollcall's orange, or the colors of Bambu Lab, Prusa, Snapmaker, Elegoo, Creality or Anycubic) and Light, Dark or Match device. It's saved in the browser and applied before the page shows.
- Drying reminders: each material has a number of days an open spool stays dry (PLA 60, PETG 30, nylon 3, PVA 2 and so on). An open spool past that since it was opened or last dried gets a **needs drying** tag, the dashboard says how many are due, and **Dried it today** on the spool page resets it. Spools get `dry_by` and `needs_drying` in the API.
- Abrasive filament: carbon and glass fibre materials are marked abrasive, a filament can say otherwise, and printers get **Hardened nozzle**. Cards show an **abrasive** tag, and putting an abrasive spool in a printer without a hardened nozzle shows a warning. Filaments get `is_abrasive` (null: as the material), spools the result, printers `hardened_nozzle`.
- Material defaults: materials have default nozzle and bed temperatures as well as drying and density, and a new filament takes them where its product page or form leaves them empty. Admins change them under **Settings › Materials** (`PUT /api/materials/{id}`).
- Metres left on cards and the spool page, from the density and diameter (`remaining_length_m`).
- **Stats** page: prints, filament used, cost and failed-print waste over the last 3 to 24 months, filament by month, and the totals by material, brand, printer and project (`GET /api/stats/usage?months=12`). `g u` goes there.
- Projects: put prints in a project on the Prints page to see what it took and cost; filter the prints by project, and rename, archive or delete one there (`/api/projects`, `PUT /api/prints/{id}` with `project_id`).
- Failed prints: **Mark failed** on a print. Its filament still counts as used, and Stats shows how much went to waste. A connected printer's print that stopped early is marked failed by itself. Prints get `outcome` (`success` or `failed`).
- Notifications through ntfy, Home Assistant, email, Slack, Discord, Telegram, Pushover, Gotify or a webhook when a spool runs low, a print needs a spool picked, or an open spool is due for drying, each told once (**Settings › Notifications**, `/api/notifications/channels`). Admins set the mail server under **Settings › Email and Home Assistant**. `PUBLIC_URL` makes them link to the spool or page.
- Home Assistant sensors over MQTT with discovery: each account's spools, kilograms left, low spools, prints needing a spool and spools due for drying, and a sensor for each open spool's grams left.
- A scale endpoint, `POST /api/spools/scale`: a scale sends its reading with what the spool's NFC tag holds (or, once it's linked, the tag's serial number), and Rollcall logs a weigh-in.
- **Wall view** (`/wall`, from the Printers page): a full-screen page for a screen by the printers, with each connected printer's state and progress and the spool in each slot, its grams left and tags. Refreshes by itself and keeps the screen awake.
- An MCP server at `/api/mcp`, so AI assistants such as Claude can search spools and read prints, usage and printers with an API token. Logging prints, setting what's left and picking a print's spool need **Allow changes** under **Settings › AI assistants**, which is off by default.
- Reorder alerts: set **Reorder** on a spool's page to the fewest spools of a filament you keep. With fewer left, the dashboard lists it under **Time to reorder** and the low stock notification tells you (`PUT /api/filaments/{id}/reorder`, `GET /api/reorder`, webhook event `reorder`).
- **Print again** on the Prints page logs a print once more from the same spools (`POST /api/prints/{id}/again`).
- An update notice: admins see when a newer build of the image or download they run is out, with the number of changes and a link to them. The server asks GitHub once a day (`UPDATE_CHECK=false` turns it off, `GET /api/update`), and `rollcall --version` names the branch and commit.
- Nested locations with capacity: put a location inside another (a dry box on a shelf) and say how many spools it holds. Pickers show the path and the free spots, and filtering by a location includes what's inside it (`parent_id`, `capacity`, `spools_here`).
- An **Activity** page: who added, changed, moved, weighed, printed with or deleted what, in your inventory and the locations shared with you (`GET /api/activity`, `g a`).
- A migration for each database adds the columns, and backups include them.
- Bambu Lab RFID: a Bambu spool's RFID tag, read by the AMS, is linked to its Rollcall spool the first time you pick it for the slot. After that, loading it into any AMS slot puts it there by itself, and loading another spool in its place empties the slot for a pick. The spool page shows the link, with **Forget tag** (`DELETE /api/spools/{id}/printer-tag`); spools get `printer_tag`, and printer trays `tag`.
- [Reverse proxy](docs/reverse-proxy.md) docs: tested setups for nginx, Nginx Proxy Manager, Apache, Caddy, Traefik and HAProxy, notes for Cloudflare Tunnel, and each under a sub-path.
- A [sponsoring page](.github/SPONSORS.md), linked from the README: GitHub Sponsors, where the money goes, and other ways to help.

- Color chips on the dashboard narrow the list to a color family, and are kept in the address (`hue=`).
- A **List** view on the dashboard: one dense row per spool, for long inventories. The browser remembers it.
- What filament is worth: a spool with a purchase price shows the value of what's left on its card, list row and page, and the prints page shows what each logged filament and print cost. Print slots' `spool` gets `cost` and `currency` in the API.
- Keyboard shortcuts: `?` lists them. `/` searches, `g` then a letter goes to a page, `n` adds a spool, `v` switches the dashboard view, and `w`, `p`, `r` weigh, log a print and set remaining on a spool's page.
- **Take all** on the prints page takes every waiting filament of a print from the spools shown for them.
- Section links at the top of Settings.

- Logging prints straight from a Prusa printer: pick **Prusa (PrusaLink)** when connecting a printer, with its IP address and PrusaLink user name and password (or an older PrusaLink's API key), and pick the spool on each tool. Rollcall polls PrusaLink's state and job, takes the grams per tool from the print file's metadata or the file itself (binary G-code included), and logs each print that ends, or its share for a stopped one. See [Usage](docs/usage.md#-straight-from-a-prusa-printer).
- Logging prints straight from a Klipper printer: pick **Klipper (Moonraker)** when connecting a printer, with its address and, if Moonraker asks for one, its API key, and pick the spool on each tool. Rollcall polls Moonraker's state and print history, takes the grams per tool from the G-code metadata Moonraker keeps (or the G-code itself), and logs each print that ends, or its share for a cancelled one, including prints that ended while Rollcall was down. A saved access code or API key no longer carries over when a connection changes kind. See [Usage](docs/usage.md#-straight-from-a-klipper-printer).
- Logging prints straight from a Bambu Lab printer: connect the printer on **Printers and equipment** with its IP address, serial number and LAN access code, and pick the spool in each AMS slot. Rollcall follows the printer over its local MQTT connection, reads each print's grams per filament from its 3MF on the printer (over FTPS), and takes them off the spool in the slot it used, or its share for a print stopped partway. The slicer script stays for other printers. New endpoints `GET /api/printer-connections`, `PUT`/`DELETE /api/printers/{id}/connection` and `PUT /api/printers/{id}/slots/{slot}`; prints get `printer_id` and `printer_name`. A migration for each database adds the tables, and backups include them without the access code. See [Usage](docs/usage.md#-straight-from-a-bambu-lab-printer).
- Installing without Docker: downloads for Linux (x86_64 and aarch64, a static server that runs on any distribution) and FreeBSD (x86_64), on the rolling `develop-build` and `latest` releases. Each has an `install.sh` that adds a `rollcall` user, a settings file, and a systemd or rc.d service, and upgrades or uninstalls. A `rollcall` command runs `reset-password`, `backup` and `restore` with the service's settings, and `rollcall --version` is new. CI installs each download and checks it on Debian, Ubuntu, Rocky Linux, Oracle Linux and FreeBSD before publishing. See [Installing without Docker](docs/native-install.md).
- SpoolmanDB as a second source for the community catalog: **Search the community catalog** now also finds [SpoolmanDB](https://github.com/Donkie/SpoolmanDB)'s colors (only its data file; Rollcall doesn't use Spoolman). A color in both shows once, with gaps such as spool sizes, empty spool weights and the HueForge TD filled in from SpoolmanDB. New settings `SPOOLMANDB_URLS` and `SPOOLMANDB_CACHE`; `GET /api/catalog` results get `source` and `td_value`, and the answer lists every source under `sources`. See [Configuration](docs/configuration.md#-the-filament-catalog).
- Duplicate spools: saving a spool you already have offers to add it to the existing entry, and a spool's page lists your other entries of the same filament and spool size with **Merge into this one**. Merging adds up the spools, weights and prices and moves photos, humidity readings, custom values and prints over. New endpoints `GET /api/spools/{id}/duplicates` and `POST /api/spools/{id}/merge`. See [Usage](docs/usage.md#-duplicates).
- Several spools in one entry: **How many spools** when adding a spool, and **Spools** when editing it. Enter one spool's net weight; the card shows `2 × 1,000 g`, the weight left across all of them, and how many spools are left once some are used up. A weigh-in counts the unopened spools as full, changing the count adds or takes off full spools (logged in the history), and the dashboard counts each spool. Spools get `spool_count`, plus `spool_weight_g` and `spools_left` in the API (`initial_weight_g` and `remaining_weight_g` are totals), and spreadsheets get a `spool_count` column. A migration for each database adds it, and backups include it. See [Usage](docs/usage.md#-adding-a-spool).
- Spool or refill: **+ Add spool** and the spool page ask whether it **comes as** a spool or a refill (filament without a spool of its own). A refill shows a tag on its card, its empty spool weight is for the reusable spool it goes on, and the catalog's spool weight isn't filled in for it. New `is_refill` field on spools and a `refill` column in spreadsheets; a migration for each database adds it, and backups include it.
- Pick the AI step in **Settings › AI**: none, a model on your own server through an OpenAI-compatible API (Ollama, llama.cpp, LM Studio, vLLM), or Claude with an API key. It reads product pages the parser can't finish, and **Test** checks it with a short sample. The key is never shown again and backups leave it out. New endpoints `/api/admin/ai` and `POST /api/admin/ai/test`; a migration for each database adds the settings. See [Configuration](docs/configuration.md#-the-ai-step).
- **Upgrading:** nothing changes until an admin picks something: `ANTHROPIC_API_KEY` still turns Claude on.
- Community filament catalog: **+ Add spool** can search the [Open Filament Database](https://openfilamentdatabase.org/) and fill in the form from the color you pick, including its size and empty spool weight. Rollcall downloads the catalog when first searched, keeps a copy, refreshes it daily, and falls back to the copy on the database's GitHub releases. New settings `CATALOG_URLS` and `CATALOG_CACHE`, and endpoint `GET /api/catalog`. See [Usage](docs/usage.md#-adding-a-spool).
- Label designer: design your own labels on the labels page (size, QR code position, up to 8 lines from the spool's details, custom fields or your own text, and a corner field) and save them with your account. New endpoints: `/api/label-templates`. A migration for each database adds the table, and backups include it. See [Usage](docs/usage.md#-designing-labels).
- NFC tags: write a spool to an NFC sticker from its page, as one of two kinds. An [OpenSpool](https://openspool.io/) tag (NTAG215 or NTAG216) lets an OpenSpool reader set the filament's type, color, brand and temperatures on your printer, and carries the spool's id (`rollcall_id`). A link tag holds the spool page's address, so tapping it with any phone opens the spool. **Scan tag** on the dashboard opens the spool from either kind. Uses Web NFC (Chrome on Android, over HTTPS). See [Usage](docs/usage.md#-nfc-tags).
- Live updates: the dashboard, spool page and prints page reload by themselves when you change something in another tab or device, or someone you share a location with does. New endpoint: `GET /api/events` (server-sent events). See [Usage](docs/usage.md#-live-updates).
- Custom fields: add your own fields to spools in **Settings › Custom fields** (text, number, yes or no, date, or a list of choices), fill them in on the spool page, see them on the cards, and filter the spool list by one. New endpoints: `/api/custom-fields` and `PUT /api/spools/{id}/custom`, and `field.<id>=value` on `GET /api/spools`. A migration for each database adds the tables, and backups include them. See [Usage](docs/usage.md#-custom-fields).

- Spreadsheets: download your spools as a CSV file, or add spools from one, in **Settings › Spreadsheet**. An import checks every row first and adds nothing if any has a problem. New endpoints: `GET /api/spools/export.csv` and `POST /api/spools/import`. See [Usage](docs/usage.md#-spreadsheets).

- Backups: every account, spool, setting and photo in one zip file, made once a day by default and kept for the last 7, in the new `BACKUP_DIR` (`/app/data/backups` in the image). Admins set the schedule, back up now, and download, restore or delete backups in **Settings › Backups**, or run `rollcall backup` and `rollcall restore FILE`. A backup restores on any of the three databases, so it also moves Rollcall from one to another. New endpoints under `/api/admin/backups` and `/api/admin/restore`. See [Docker](docs/docker.md#-backups).
- **Upgrading:** a new migration adds the backup settings, on every database. The first automatic backup is made a minute after Rollcall starts.

- Deployment options: `BASE_PATH` serves Rollcall under a sub-path such as `/rollcall` behind a reverse proxy; `PUID` and `PGID` pick the user the image runs as, and the image hands its folders to that user; and every variable can be read from a file with `NAME_FILE`, for Docker secrets. See [Configuration](docs/configuration.md#-a-sub-path) and [Docker](docs/docker.md#-the-container).
- **Upgrading:** the image now starts as root and drops to UID 10001 (or `PUID`) before Rollcall starts, so nothing changes for existing volumes. If you run it with `user:` set, it keeps running as that user.

- SQLite and MySQL/MariaDB support, next to PostgreSQL. The start of `DATABASE_URL` picks the database: `postgres://`, `sqlite://` (one file, no database server; use the new `/app/data` volume in the image), or `mysql://` / `mariadb://`. The same queries and tests run on all of them. See [Configuration](docs/configuration.md#-the-database) and the [Compose examples](docs/installation.md#-other-databases).
- **Upgrading on PostgreSQL:** a new migration runs by itself at startup and keeps all data. It turns the enum columns into text with a check, and drops the database functions and triggers that moved into Rollcall. Nothing to do by hand, and no new variables. Data doesn't move between databases: switching `DATABASE_URL` to SQLite or MySQL starts empty.
- Each account has its own inventory: spools, filaments, locations, printers, equipment, prints, slicer presets, and settings. Everything from before goes to the first admin account. Share a location from **Settings › Locations** with another account by username, so they can view its spools, or edit them and add spools there (the spools stay yours). Brands and materials are still one shared list. New endpoints: `/api/locations/{id}/shares`. See [Usage](docs/usage.md#-your-inventory-and-sharing).
- Sign-in. Every page and API call now needs an account, except `/api/health`. The first account you create is the admin. Registration is off until the admin turns it on in **Settings › Accounts**, and the admin can add accounts, make other admins, reset passwords, and remove accounts. Each account can create API tokens for scripts. Forgot the password? Run `rollcall reset-password USERNAME` in the container. See [Usage](docs/usage.md#-accounts-and-signing-in).
- **Upgrading:** the first person to open Rollcall after this update creates the admin account, so open it right away. Existing data stays as it is. The slicer print script now needs `--token` with an API token from **Settings**.
- A Rollcall logo: the full logo (`logo.svg`), an icon-only mark (`logo-mark.svg`) in the app header, and a new favicon.
- Print logging from OrcaSlicer and Bambu Studio: a post-processing script (`rollcall-print.py`) sends the grams of each filament, and Rollcall takes them from the spool of the preset's filament, or asks on the new **Prints** page. Exported presets are recognized, and so is a preset after you pick its spool once. Undo, skip, and delete put the filament back. New endpoints: `/api/prints` and `/api/slicer-profiles`. See [Usage](docs/usage.md#-prints-from-your-slicer).
- Export tuned settings as an OrcaSlicer or Bambu Studio filament preset, based on the slicer's generic preset for the material and printer, to import with **Import Configs**. See [Usage](docs/usage.md#-export-to-your-slicer).
- Your own photos for spools, filaments, and equipment and accessories, with captions and a viewer. The first photo of an item shows on its card. Photos are files in the new `UPLOAD_DIR` folder (`/app/uploads`, a volume, in the image). New endpoints: `/api/photos` and `/api/photos/{id}`. See [Usage](docs/usage.md#-photos).
- Equipment and accessories at `/equipment`: kind, name, brand, model, printer, quantity, how you got it, and notes, with tabs and brand and printer filters, and a link from each printer in Settings. Retired items are hidden by default. New endpoints: `/api/equipment` and `/api/equipment/{id}`. See [Usage](docs/usage.md#-printers-and-equipment).
- Humidity readings for each spool (time, humidity, optional temperature and note), with a dry, OK, or humid tag and a trend line on the spool page. New endpoints: `/api/spools/{id}/humidity` and `DELETE /api/humidity/{id}`. See [Usage](docs/usage.md#-humidity).
- How you got each spool: bought, a gift, or other; the date; where or who it came from; the price, if known; and whether it was discounted, with a note about the deal. Adding a spool from a link fills in the store. See [Usage](docs/usage.md#-how-you-got-a-spool).
- Tuned settings on the spool page: the temperatures, speeds, flow ratio, pressure advance, retraction, fan, and drying that work for a filament, per printer or for any printer, marked as tested when you've printed with them. New endpoints: `/api/filaments/{id}/tuned` and `DELETE /api/tuned/{id}`. See [Usage](docs/usage.md#-tuned-settings).
- QR labels for spools, from the spool page or for many spools at once at `/labels`, in four sizes for label printers or as a sheet on paper. Scanning a label opens the spool's page. See [Usage](docs/labels-and-tags.md#-qr-labels).
- A settings page: the low-stock threshold, the default currency, storage locations (add, rename, reorder, delete), and printers with a default. New endpoints: `PUT /api/locations/{id}`, `/api/printers`, and `/api/settings`. See [Usage](docs/settings.md#-settings).
- A page for each spool, opened from its card. It shows the full weight history and can weigh the spool, set the remaining weight, edit the spool and its filament, and delete the spool. `PUT /api/filaments/{id}` changes a filament's details. See [Usage](docs/usage.md#-the-spool-page).
- The first version of Rollcall: a spool inventory with brands, materials, colors, weights, prices, locations, and statuses, backed by PostgreSQL 18.
- Quick weight updates (`−10g`, `−50g`, **Log print**) with undo, scale weigh-ins, and a history of every change.
- The link parser, which fills in the add-spool form from Shopify stores, schema.org data, Amazon pages, spec tables, page text, the link itself, and an optional LLM step.
- A dashboard with the spool count, kilograms left, low-stock alerts, and search and filters.
- A Docker image for `amd64` and `arm64`, published to `ghcr.io/tronyx/rollcall` as `develop`.

### Changed

- Notices, warnings and errors match your theme: a tint of its color with an icon for the kind of message (warning, error, information or done), instead of fixed amber, red, green and blue.
- Slicer presets are remembered per color. One preset used for many colors, such as `Bambu PLA Basic`, now takes each print from the spool of that print's color, and a color it hasn't seen waits on the Prints page instead of coming off the wrong spool. A preset exported from Rollcall still counts for any color, but only takes from a spool of the print's color. `slicer_profiles` gets `color_hex`.
- Using a session or API token writes to the database at most once an hour (sessions) or every 5 minutes (tokens' last use), rather than on every request.
- The image has a `HEALTHCHECK` (`rollcall health`), and local image builds keep the Rust build between runs.
- `docker-compose.yml` keeps `/app/data` (backups, logs, the catalog cache) in a volume for the `full` profile, and publishes the development databases on `127.0.0.1` only.
- Grams are kept to two decimals, as slicers show them: **Log print** takes 12.34 g, and spool weights and their history keep the hundredths (a migration widens the columns on PostgreSQL and MySQL/MariaDB). Under 100 g, weights show up to two decimals.
- **Settings** has a menu on the left, in two groups (your settings, and the server's for admins), and shows one section at a time instead of a row of tabs that scrolled sideways. The top bar and the Settings menu use line icons instead of emoji. On a phone, a **Section** picker replaces the menu. Links such as `/settings#notifications` still open that section.
- A round of fixes from a review of the app as a new user, on a phone, for accessibility, and for someone with a lot of spools:
  - **Weigh** comes first on the spool page and always works: without an empty-spool weight it asks for one and saves it. The weight forms are labeled, focus their field, show what will be left, and close with Escape.
  - Status and location save straight from the spool page, without opening the edit form. Delete offers **Archive instead**.
  - A bar on every page links to Spools, Printers, Prints, Labels and Settings, with words under the icons, in place of the dashboard button.
  - The dashboard can sort (least left first, recently changed, color), shows how many entries match, keeps filters and sort in the address, folds the filters on a phone, and explains the first steps when you have no spools.
  - The cards' **Log print** has labeled fields on their own row, the cards and spool page mark low stock with a "low" tag as well as red, and Undo says when a sealed spool was marked opened.
  - The prints page leads with connecting a printer and folds the script guide; its spool picker fills the row, and suggests the spool with enough left, the brand the preset names, and the closest color, before preferring an open spool.
  - Printers show **connected**, **offline** or **not connected**, and a new printer is selected so you can connect it. Equipment kinds show as words (`BUILD_PLATE` as Build plate).
  - Prints logged by hand with **Log print** on a card or spool page show on the **Prints** page, and Undo removes them there too. Undoing a slicer's or printer's print from a spool's history puts it back under **Needs a spool**. Weight corrections take an optional `undoes` with the id of the event they undo.
  - Every "are you sure" in place looks and works the same: what happens, a red button that's focused, and a way back.
  - Adding a spool explains what went wrong in plain words with what to do next, and keeps what you entered when saving fails.
  - Deleting a humidity reading asks first, and delete confirmations put focus on the button.
  - Stronger contrast for orange buttons and grey text in dark mode, a visible focus outline, larger tap targets on touch screens, no zooming when a field is tapped on iPhone, and number keyboards for number fields.

- Printers moved from **Settings** to the equipment page, now **Printers and equipment**. Add, edit and delete printers there, see how many items each has, and select one to see and add its items; **All printers** or **× Show all** shows everything again. See [Usage](docs/usage.md#-printers-and-equipment).
- New logo and icon: the app header, sign-in page, browser tab and README use them, and PNG icons (32, 64, 256 and 512 px, plus `logo.png`) are in `frontend/static`. Phones that save Rollcall to the home screen get the 256 px icon.
- The link back to the dashboard on the spool, settings, labels and equipment pages is now a **← Dashboard** button instead of "← All spools".

### Removed

- Phone scanning (**Scan barcode**, **Photo of label** and `/api/scan`), to keep Rollcall simple. **Upgrading from `develop`:** a migration for each database drops the `barcodes` table. Print logging and the **Log print** button were taken out for a day and are back: if you ran `develop` in between, the print tables were dropped and a new migration creates them again, empty. Spool weights that logged prints took off, and each spool's weight history, stayed as they were. The AI step in **Settings › AI** still reads product pages.

### Fixed

- A Bambu Lab print logged without its file (**needs grams**) no longer leaves a message on the printer's card that never goes away, and a print that goes through clears an earlier print's message.
- **Electricity per kWh** keeps five decimal places (0.10263) instead of rounding to four.
- A model's files show **Show in 3D** only when there's more than one to choose between, and say **In the 3D view** for the one showing, instead of a **Showing** link that did nothing.
- Bambu Lab printers that require FTPS data connections to reuse the control connection's TLS session (seen on the X2D and P3C) often answered `522 SSL connection failed: session reuse required`, so a finished print's filament wasn't read. Each data connection now resumes the control connection's own session, and Rollcall signs in again when that session's tickets run out. Printers with internal storage are searched one folder deeper, listings fall back to `LIST` when `NLST` is refused, and when no print file is found the log shows what each folder holds.
- Bambu Lab prints with a short name, like "Max", weren't matched to their file by name, so Rollcall fell back to the newest file and could miss the filament. A short name now matches a file that starts with the same word ("Max_PLA_1h2m.gcode.3mf"). The newest-file fallback looks in the SD card's root as well as `cache/`, and the log says which file was read and, when it has no filament amounts, what's in it.
- Bambu Lab prints sent from MakerWorld or Bambu Handy weren't logged: their job name isn't the file's name, so Rollcall couldn't find the file to read the filament. It now tries the path the printer reports, then the file with the closest name, then the newest print file in `cache/`. A print that ends without being logged now says why on the printer card or in the log.
- The pointer turns into a hand over everything you can click (buttons, menus, checkboxes, pickers), and back to an arrow over a control that's turned off.
- Lowering an entry's spool count, such as after adding a second spool by mistake, failed with `invalid value (spools_remaining_le_initial_ck)`. It now takes the extra spools off what's left and keeps a sealed entry sealed, and a smaller net weight cuts what's left down to it.
- The browser tab says Rollcall again on the dashboard, instead of keeping the name of the last page you opened, like Equipment.

### Security

- The product-page parser checks every address it connects to, redirects included, through its own DNS resolver, so a redirect to a name on your network or a name that answers differently the second time (DNS rebinding) can't reach it. NAT64, 6to4, Teredo and other ranges that lead to private addresses count as private too.
- Changing or resetting a password, including `rollcall reset-password`, now revokes the account's API tokens as well as signing it out.
- Failed sign-ins are limited to 10 per address in 15 minutes, and new accounts to 10 per address an hour (`429` with `Retry-After`). Only a few password hashes run at once, and a closed registration is refused before hashing.
- **Let everyone connect to addresses on the local network** in **Settings › Accounts** (on by default): turned off, only admins can point printer connections and notification channels at local network addresses (`local_network_for_all` in `/api/admin/settings`).
- Security headers on every response: `X-Content-Type-Options`, `Referrer-Policy`, and a `Content-Security-Policy` whose `frame-ancestors` comes from the new `FRAME_ANCESTORS` setting (`'self'` unless set). The web interface's pages allow only Rollcall's own scripts.
- Backup files are readable by Rollcall's user only, and the docs say what they hold.
- The Docker image is now built on Debian 13 (trixie) instead of Debian 12, which clears the 8 PAM vulnerabilities (CVE-2025-6020, CVE-2024-22365) that Trivy reported in the Debian 12 base.
- The Docker image installs Debian's latest security updates when it's built, so fixes released after the base image (such as those for zstd and shadow) ship in the next build.

### Project

- The frontend now uses SvelteKit 3, Vite 8, vite-plugin-svelte 7, TypeScript 6, Vitest 5 and Node.js 26. The SvelteKit settings moved from `svelte.config.js` into `vite.config.ts`, and `$lib` imports became `#lib` (a `package.json` subpath import), as SvelteKit 3 requires. Dependabot skips TypeScript 7 for now, since svelte-check can't use it yet.

- The license is now MIT, like the author's other projects.
- Added a code of conduct, a contributing guide, a security policy, issue forms, a pull request template, and GitHub Sponsors.
- One `tests.yml` workflow lints the workflows, the Dockerfile, and the documentation, tests the backend and the frontend, builds and smoke-tests the image on both architectures, scans it with Trivy, and publishes it. A midweek scan checks the published images again.
- Dependabot keeps the actions, the base images, the crates, and the npm packages up to date, with pull requests into `develop`.
- `docs/` is copied to the wiki on each release, and `develop` is fast-forwarded after each merge into `main`.

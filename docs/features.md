# ✨ Features

[← All documentation](README.md)

Everything Rollcall does, in one list. The [README](../README.md) has the highlights, the [tour of the app](tour.md) shows each page, and [Usage](usage.md) explains how each part works.

## Your inventory

- **Spools**: brand, material, color, weights, spool or refill, location, status (sealed, open, drying, empty, archived), how you got it (bought or gifted, when, where from, price, discount), photos, notes and your own custom fields.
- **Several spools, one entry**: `3 × 1 kg` of the same filament is one entry with the combined weight left. **Take one out** gives a spool its own entry when you open or dry it, and duplicates are spotted and merged, one at a time or several from **Select**.
- **Weights**: `−10g`, `−50g`, **Log print**, scale weigh-ins and **Set remaining**, with undo and the full history. Empty spool weights for common brands and your reusable spools are built in, and metres left come from the density.
- **Dashboard**: card or list view, search, filters by material, brand, location or printer, status, color, finish and your fields (several of each at once), starred spools, low-stock alerts, a reorder list that also knows which filaments run out soon at the pace you use them, **Find it** links to shop for more (the product page, Amazon, the maker's store, where you bought it), and bulk changes to many spools at once. The **Location** filter has **None** for spools in no location, and a link under the Value lists the spools without a price.
- **Locations**: dry boxes, shelves and AMS slots, nested inside each other with how many spools each holds. Add many at once, and share one with other accounts to view or edit.
- **Stocktake**: pick a location and scan or tap each spool you see there. A spool kept somewhere else can be moved here, and at the end the ones you didn't see can be moved, marked empty or archived. A spool not checked for 6 months (or 3 or 12) says so, and the dashboard can list them. See [Stocktake](spools.md#-stocktake).
- **Prices paid**: a spool's page lists what you paid for its filament before, with a chart per currency and the lowest, average and latest price per kg.
- **Several currencies**: totals with prices in more than one currency add up in yours, at the European Central Bank's rates fetched once a day, or at rates you type. See [exchange rates](settings.md#-exchange-rates).
- **The shelf and the printers**: new spools go on the Shelf, and you put one in a printer slot to use it. Filament only comes off a spool in a printer, and a print that needs one from the shelf tells you what to check out and where. See [The shelf and the printers](spools.md#-the-shelf-and-the-printers).
- **Drying and humidity**: each material says how long an open spool stays dry, and a spool past it gets a **needs drying** tag. Log hygrometer readings with a trend line, for a spool or for a whole dry box, and dry spools in your dryers, slot by slot, with a timer that puts each spool back when it's done.
- **Filament details**: the maker's temperatures, abrasive materials flagged against printers without a hardened nozzle, the HueForge TD value, and colors from your stock that go with a spool. Add your own materials next to the ones Rollcall comes with, and give a filament a finish (silk, matte, translucent, sparkle and more) and up to eight colors, which its swatch shows. A change to a filament goes to all its spools, or with **Only this spool** to one, such as the one roll that's matte. **Scan color** picks a color with the camera.

## Adding spools

- **Paste a link**: Rollcall reads the product page (Shopify stores, schema.org data, Amazon pages, spec tables) and fills in the form. An optional AI step, an OpenAI-compatible model (your own or hosted, such as RunPod) or Claude, fills the gaps. See [Link parser](link-parser.md).
- **Community catalog**: search the [Open Filament Database](https://openfilamentdatabase.org/), [SpoolmanDB](https://github.com/Donkie/SpoolmanDB) and the [Rollcall Filament Database](https://github.com/tronyx/rollcalldb), over 20,000 colors together. A filament the catalog lacks, or has wrong, can be sent to the Rollcall Filament Database from its page. See [Sharing a filament](spools.md#-sharing-a-filament).
- **Read a label**: take a photo of a spool's label or box, and Rollcall reads the brand, material, color, temperatures and lot number from its text, on your own server and at no cost. If an AI step is set up (Claude, or a model on your own server or a hosted one), it fills in what the text leaves out. Rollcall offers the matching catalog records first, and adds a new filament from the label when none fits. See [Reading a label](spools.md#-reading-a-label).
- **Order emails**: paste an order confirmation and add everything in it at once, with quantities and prices.
- **Barcodes**: a USB or Bluetooth scanner, or a phone's camera. Scan a new box to add its spool, and the barcode is linked to that filament, so the next box of it is a scan and a save.
- **From another app**: add spools from a CSV or JSON file in **+ Add spool** (Spoolman and OctoPrint SpoolManager exports among them). **Settings › Export spools** saves your spools as CSV, and your filaments as a HueForge filament library.

## Labels and tags

- **QR labels**: one spool or a whole sheet, for label printers or paper, in the standard design or your own from the label designer. Scanning one opens the spool.
- **NFC tags**: write a spool to a sticker in the [OpenSpool](https://openspool.io/) format for a printer's reader, or as a link a phone opens with a tap. A spool can have several tags, found by each tag's serial number, so **Link a tag** works with tags you already have. **Scan tag** on an OpenSpool tag another app wrote lists your spools that fit it. A tag on a location shows what's there and moves a spool into it.

## Printing

- **Prints from your printers**: Rollcall connects to Bambu Lab (over MQTT, with AMS RFID tags, humidity and faults), Klipper (Moonraker, the Snapmaker U1 with its toolheads and spool tags among them), Prusa (PrusaLink) and OctoPrint printers on your network and logs each print from the spool in the slot it used. The connection form can [find the printers](prints.md#-finding-printers) on your network and fill in the address. Bambu Lab printers mostly don't share the print's file, so their grams come from the slicer script, or you enter them (with an estimate from the AMS when it has one). Klipper, Prusa and OctoPrint connections read the grams themselves, but aren't tested on real printers yet.
- **Spoolman API**: Klipper printers (through Moonraker) and the Snapmaker U1 Extended Firmware can use Rollcall as their Spoolman server. The filament a print uses comes off the spool picked in Mainsail or Fluidd, and the U1 links its NFC cards to your spools. The [SpoolPainter](https://github.com/ni4223/SpoolPainter) Android app writes NFC tags for your spools through it, and [SpoolSense](https://github.com/SpoolSense) finds your spools by their tags. Each printer or app gets its own address, which you can delete, or set to stop working after 7 days to a year. See [Spoolman API](printers.md#-spoolman-api).
- **Prints from your slicer**: OrcaSlicer and Bambu Studio send each print's grams through a small script, and Rollcall remembers which spool each slicer preset means, per color.
- **The Prints page**: pick spools (with a warning when one filament comes from spools of different lots), add or remove filaments, mark failed prints and say why, set how many pieces a plate made, keep photos of how a print came out, print again, and group prints into projects with planned filament and how much you're short.
- **Print queue**: the models to print next, in your order, with copies, a plate and a printer. Prints tick off their copies as they finish, each entry says whether your spools cover its filament, and open order items can be queued with the pieces they still need.
- **Costs**: what each print cost in filament and in power, from your spools' prices, each printer's watts and your electricity rate.
- **Tuned settings**: the temperatures, flow ratio, pressure advance, retraction and more that work for each filament on each printer, exported as OrcaSlicer or Bambu Studio presets.
- **Printers and equipment**: your printers, each with a picture of its model, and the nozzles, AMS units, build plates, tools and spares for each, and your dryers in their own section, each with a picture too, with print hours and grams counted for what's on a printer and a badge when it's due for replacement, plus a full-screen wall view of the printers and dryers and their spools.
- **Maintenance**: jobs for each printer that come round every so many print hours or days, marked **Due soon** and **Due**, with a log of what was done and parts replaced. See [Maintenance](printers.md#-maintenance).
- **Spares running low**: give a nozzle, a plate or another spare a **Keep at least**, and Rollcall warns when you have fewer, with **Used one** to count one off. See [Running low](printers.md#-running-low).

## Models

- **Model library**: STL, 3MF, OBJ and STEP files with a 3D view, pictures, designer, license, tags and parts, from uploads or a folder Rollcall scans, with search, filters by tag, designer, license, file type, printer and nozzle, duplicate finding and ZIP downloads. A model's page says how big it is and which of your printers it fits on.
- **Ready to print**: a model's page lists the filament it needs from its sliced 3MF, whether you have each one in stock, and what it costs, shows the slicer's picture of each plate and what each 3MF was set up for, puts the model on the print queue, and opens the file in your slicer: Bambu Studio, OrcaSlicer, Cura, ElegooSlicer, Snapmaker Orca, Creality Print or QIDI Studio. Prints link to their model by name.
- **Shop**: if you sell prints, turn on the Shop for orders and customers (with named addresses such as Home and Work), with items, prices, discounts, shipping and tax, a delivery method (ship, pickup or delivery) and a status from quote to completed with its history (with **Assembling** for an order printed in parts), items ticked off as printed or prints counted toward them with what they cost and what you made (an order is charged only its pieces of a plate, and an item can take several plates), tax worked out from rates you keep (with exempt customers, credit notes and numbered invoices), quotes and invoices to print or save as PDF, and a Sales page with what you sold, made and sold most, and a tax report for each period. Etsy orders come in by themselves, with the buyer, address, items and fees.
- **Price calculator**: what a print costs to make and what to charge, from a model's filament, grams and print time, with electricity, printer wear, your time, failed prints, extras, marketplace fees, profit and tax.

## Keeping track

- **Stats**: prints, filament used, cost and failed-print waste by month, material, brand, printer and project, each printer's electricity, your records (most printed model, favorite filament, longest print and more), how far the slicer's grams are from what your scale sees, and a share image of your stock.
- **Activity**: a live console of who added, changed, moved, weighed or printed with what, and the grams each print took.
- **Notifications**: low stock, prints that finished, failed or wait for a spool, printers that go offline or report an error, damp filament, drying, failed backups and more, picked per channel, through ntfy, Home Assistant, email, Slack, Discord, Telegram, Pushover, Gotify or a signed webhook.
- **Home Assistant and AI assistants**: sensors for your stock, each open spool and each dryer, over MQTT with discovery (TLS too), humidity sensors and scales read from MQTT topics, a scale endpoint, Prometheus metrics, and an MCP server so an assistant such as Claude can answer questions about your inventory.
- **Live updates**: open pages update themselves when something changes in another tab, on your phone, or in a shared location.

## Running it

- **Accounts**: each account has its own inventory. The first account is the admin, made with a one-time setup code from Rollcall's log, who decides whether people can register and what each account may do: admin, member, or view only. Passwords have at least 12 characters, and the passwords and tokens Rollcall saves for printers and services are encrypted by default. API tokens let scripts sign in, each limited to reading, to reading and writing, or to everything its account can do, and with a last day if you want one.
- **Data kept**: an admin can have the activity feed and humidity readings kept for 3 months to 5 years, or for good. See [data kept](settings.md#-data-kept).
- **Backups**: scheduled and on-demand, of everything including photos and uploaded models, restorable on any supported database. Each one is checked by restoring it on the side, and can be encrypted with a password and copied to S3-compatible storage.
- **Logging**: an admin picks how much goes in the log (Normal, or Debug or Verbose for a day, to find out why something doesn't work), how often a new log file starts and how many are kept, and downloads them all in one ZIP under **Settings › Logging**. Passwords, tokens and keys show as `***`. See [logging](settings.md#-logging).
- **One container, or none**: one image for `amd64` and `arm64`, or a service on Linux or FreeBSD [without Docker](native-install.md). Serve it under a sub-path, run it as your own user with `PUID` and `PGID`, and read passwords from Docker secrets.
- **Your choice of database**: PostgreSQL, MySQL or MariaDB, or SQLite with no database server at all. See [the database](configuration.md#-the-database).
- **Themes and shortcuts**: Rollcall's orange or a printer maker's colors, light or dark, a standard, wide or full page width, workshop mode with bigger text and buttons for the phone at the printer, and keyboard shortcuts (`?` lists them). Leaving a form with changes you haven't saved asks first.
- **Help in the app**: a **?** beside a field that needs explaining opens a short explanation, with a link to the docs.
- **Updates**: admins are told when a newer release or preview is out, and **Settings › About Rollcall** shows the version, build, Docker tags and the software it is built with.

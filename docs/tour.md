# 🧭 Tour of the app

[← All documentation](README.md)

A walk through Rollcall, page by page: what each one shows and what you do there. Each stop links to the part of [Usage](usage.md) that explains it in full, and the [feature list](features.md) has everything in one place.

The bar at the top of every page leads to **Spools**, **Printers**, **Prints**, **Models**, **Stats**, **Activity**, **Labels** and **Settings**. On a phone, a tablet or a window narrower than 1,280 pixels it shows the first four, and **More** opens the rest. Press `?` on any page for the keyboard shortcuts.

## 🔐 Signing in

The first account you create is the admin; it asks for the setup code Rollcall writes to its log. The admin decides whether others can register, and whether each account is an admin, a member, or view only. Each account has its own inventory, and you can share a location, such as a dry box, with other accounts.

![The sign-in page](images/login.png)

More: [accounts and signing in](accounts.md#-accounts-and-signing-in), [your inventory and sharing](accounts.md#-your-inventory-and-sharing).

## 🧵 Spools: the dashboard

The home page is your filament. Each card shows a spool's color, brand, material and product line, its status and tags (such as **abrasive** or **needs drying**), where it is, its label code, and what the filament left on it is worth. A bar shows how much is left, in grams, metres and percent. The tiles at the top count your spools, the filament left, what that filament is worth (from what you paid, for the share left on each spool; spools without a price aren't in it), and the spools under your low-stock weight (counting the other spools of the same filament). A notice says when prints need a spool picked, and **Time to reorder** is your shopping list.

Search finds spools by any word. The color chips and filters narrow the list by material, brand, location, status, color and finish, and each drop-down can pick several at once. Switch between cards and a list, star the spools you reach for, and **Select** several to move, dry or change them at once. On each card, `−10g`, `−50g`, the menu for weighing or setting what's left, and **Log print** update the weight in a tap. **Scan** reads a QR label or a barcode, **Stocktake** checks that the spools in a location are where Rollcall says, and **Add spool** adds one.

![The dashboard: the Scan, Stocktake and Add spool buttons, the tiles with the Value and Includes 2 converted, the filters with Not checked in 6 months, and spool cards](images/dashboard.png)

Several spools of the same filament are one entry, such as `2 × 1,000 g`, with the weight left across them:

![A spool card for an entry with two 1 kg spools](images/card-several-spools.png)

On a phone, the same page:

<img src="images/phone-dashboard.png" alt="The dashboard on a phone" width="300">

More: [the dashboard](spools.md#-dashboard), [updating the weight](spools.md#-updating-the-weight), [locations and status](spools.md#-locations-and-status), [time to reorder](spools.md#-time-to-reorder).

## ➕ Adding a spool

**Add spool** gives you several ways in:

- **Search the community catalog**: the Open Filament Database, SpoolmanDB and the Rollcall Filament Database, over 20,000 colors. Pick one and the form is filled in.
- **Read a label**: take a photo of the label or the box. Rollcall reads it, looks for the filament in the catalog, and fills in the form.
- **Paste a product link**: Rollcall reads the store page.
- **Enter it by hand.**

Every way ends on **Review and save**. There you check the details, set how many spools, the weights, where it goes and what you paid.

![The Add spool form, filled in from the community catalog](images/add-spool.png)

![Add spool with Read a label between the catalog search and the product link](images/read-a-label.png)

When you already have the filament, the form says so and offers **Add spool(s) to it instead**. After saving, a spool that matches another entry can be merged into it.

![A spool's page listing another entry of the same filament, with Merge into this one](images/duplicates.png)

Scanning a barcode Rollcall doesn't know offers to add it. Once the barcode is linked, the next box of the same filament takes just a scan and a save.

![A scan of a barcode Rollcall doesn't know yet, offering Add a new spool or a filament to link it to](images/scan-unknown.png)

More: [adding a spool](spools.md#-adding-a-spool), [reading a label](spools.md#-reading-a-label), [barcode scanning](labels-and-tags.md#-barcode-scanning), [from an order email](spools.md#-from-an-order-email).

## 🔎 A spool's page

Everything about one spool: the filament, the maker's temperatures and drying, the weight history, photos, the printer slot it's in (a loaded spool's **Location**, with **Goes back to** for where it lives), colors from your stock that go with it, and **Prices paid**, what you paid for the filament before. From here you weigh it, set what's left, log a print, move it, dry it, take one spool out of an entry, write an NFC tag, or print its label.

![A spool's page: its weight and buttons, Status and Goes back to for a spool in a printer, and This spool with Last checked](images/spool-page.png)

**Tuned settings** keeps what prints well for this filament on each printer, and exports it as an OrcaSlicer or Bambu Studio preset:

![Tuned settings for a filament on two printers](images/tuned-settings.png)

Hygrometer readings, for a spool or a whole dry box, get a trend line:

![Humidity readings with a trend line](images/humidity.png)

More: [the spool page](spools.md#-the-spool-page), [tuned settings](filament-care.md#-tuned-settings), [humidity](filament-care.md#-humidity), [drying](filament-care.md#-drying), [NFC tags](labels-and-tags.md#-nfc-tags).

## 🧰 Printers and equipment

Your printers, and for each one its nozzles, AMS units, build plates, tools and spares. Your dryers have their own section after the printers, with what's drying in each slot and how long is left. Connect a Bambu Lab, Klipper (a Snapmaker U1 among them), Prusa or OctoPrint printer here, and Rollcall logs its prints by itself. Print hours and grams are counted for what's on a printer, and a badge says when something is due for replacement. Each printer has its maintenance jobs and their log, and a spare with a **Keep at least** shows **Running low** when you have fewer.

![The printers and equipment page: a printer printing at 64% with 1 task due, a second printing at 23%, a third showing its last print finished, the dryers, a notice that 1 item is running low, and a nozzle marked Running low with 1 left, keep 3 and Used one](images/equipment.png)

Klipper printers, the Snapmaker U1, SpoolPainter and SpoolSense can also use Rollcall as their Spoolman server, with an address you make under **Settings › Apps and printers**.

The **wall view** shows your connected printers and your dryers, with the spool in each slot and how long each dry has left, full screen, for a tablet on the workshop wall.

More: [printers and equipment](printers.md#-printers-and-equipment), [connecting a Bambu Lab printer](prints.md#-straight-from-a-bambu-lab-printer), [a Klipper printer or Snapmaker U1](prints.md#-straight-from-a-klipper-printer), [wear](printers.md#-wear-and-when-to-replace), [wall view](printers.md#-wall-view), [dryers](printers.md#-dryers), [Spoolman API](printers.md#-spoolman-api).

## 🧾 Prints

Every print, newest first: where it came from, which spools it took from and how much, and what it cost in filament and power. Prints from a connected printer show up by themselves, with their grams from the printer or the slicer script. Prints from the slicer script wait as **sliced, not printed yet** until a printer reports them. A print that needs you, to pick a spool or enter its grams, is under **Needs a spool**.

A print that took one filament from spools of different lots is marked **Mixed lots**, since their color may differ. On each print you can pick or change a spool, add a filament, set how many pieces it made, mark it failed, **Print again**, link it to a model, put it in a project, keep photos of how it came out, or undo it.

**Queue** at the top lists what to print next, in your order. Prints tick off its copies as they finish, and each entry says whether your spools have the filament for it.

![The print queue: an entry for two orders of a dice tower that spools cover, one short of filament with a note, and two orders of cable clips to queue together under For your orders](images/print-queue.png)

![The Prints page: Queue at the top, each print folded to one line with its colors, date, printer, time, grams, cost and order, one marked Mixed lots, a slice waiting to be printed, and one print open with its spool](images/prints.png)

More: [prints from your slicer](prints.md#-prints-from-your-slicer), [how Rollcall picks the spool](prints.md#-how-rollcall-picks-the-spool), [projects and failed prints](prints.md#-projects-and-failed-prints), [the print queue](prints.md#-the-print-queue), [power costs](prints.md#-power-costs).

## 🧊 Models

Your model library: STL, 3MF, OBJ and STEP files you upload or keep in a folder Rollcall scans. Search, filter by tag, designer, license, file type, printer or nozzle, find duplicates, or let **Surprise me** pick something to print.

![The Models page, with filters by tag, file type, printer and nozzle over a grid of model pictures](images/models.png)

A model's page shows its files in 3D. It also has **What it takes**: each filament the model needs, the spool in your stock that matches, and what a print costs in filament and electricity. It says how big the model is and, with a **Build volume** set on your printers, which ones it fits on. A 3MF shows a picture of each plate and the printer, nozzle and layer height it was set up for. **Open in** hands a file to your slicer: the one you used last, or another from the arrow beside it. **Add to queue** puts the model on the print queue.

![A model's page: its file in 3D; its size and the printers it fits; a 3MF's print setup, plate pictures and Open in button; Add to queue; and What it takes with the spool for each color and what a print costs](images/model-page.png)

More: [model library](models.md#-model-library).

## 🛒 Shop

Off until you turn it on in Settings. Its menu on the left has Orders, Customers, Products, the Sales report and the Price calculator. Orders are sorted into tabs by the work they need: to print, printing, to send and unpaid, each order with what is printed, when it is due, its total and a button for its next step. An order's page holds its customer, items and prices, moves it from quote to completed (through **Assembling**, for one printed in parts), goes out by **Ship**, **Pickup** or **Delivery**, counts prints toward it, charges it only its pieces of a plate, takes off fees, postage and your other costs, and shows what you made. **Products** keeps what you sell, with its colors, SKUs, prices and stock, to fill in an order's items. **Invoice** and **Packing slip** give pages to print or save as a PDF, and a quote can go to the customer as a link where they accept it. Orders from Etsy and WooCommerce come in by themselves. **Sales report** shows what you sold and made by month, your best sellers, top customers and where it sold, and downloads your orders and payments as CSV files.

![The Orders page on To print: the stage tabs with their counts, search and sort, and confirmed orders due first, each with what is printed, its total, Start Printing and Queue 8](images/orders.png)

More: [orders](orders.md).

## 📊 Stats

What you printed over the last 3, 6, 12 or 24 months: prints, filament used, filament and electricity cost, and failed prints. It also shows grams by month, and by material, brand, printer (with each printer's electricity) and project, and your **Records**, such as your most printed model and longest print. **Slicer accuracy** compares the slicer's grams with what your scale saw. **Share your stock** makes a picture of your collection.

![The Stats page: prints, filament used and costs, records, filament by month, and grams by material, brand and printer, with each printer's electricity, why prints failed, and Slicer accuracy by filament and printer](images/stats.png)

More: [stats](prints.md#-stats), [share images](spools.md#-share-images).

## 🕑 Activity

Who added, changed, moved, weighed or printed with what, newest first. It covers your inventory and the locations shared with you. Prints that a connected printer logged show as **A printer**.

![The Activity page: prints logged, the weights they took off each spool, and spools changed](images/activity.png)

More: [activity](spools.md#-activity).

## 🔖 Labels

Pick spools and print QR labels for them, one per page on a label printer or a sheet on paper. Scanning a label opens the spool on your phone. Set **QR codes open** to the address your phone uses for Rollcall.

![The Labels page: the design, label size and printer, and the spools to choose from](images/labels-page.png)

**Design your own** sets the size, where the QR code goes, and which lines the label shows:

![The label designer, with the lines of a label and a preview](images/label-designer.png)

More: [QR labels](labels-and-tags.md#-qr-labels), [designing labels](labels-and-tags.md#-designing-labels).

## 🔧 Settings

Your own settings come first: general, appearance, locations, shop, your account, notifications, AI assistants, apps and printers, custom fields and exporting spools. Under them are the server's, for admins: accounts, materials, reusable spools, backups, AI, email, Home Assistant, logging, data kept and exchange rates. A **?** beside a field opens a short explanation of it.

![The settings page: the menu of your settings and the server's, and General with Flag spools not checked](images/settings.png)

**Appearance** sets the theme, light or dark, and workshop mode, for each browser:

![Settings › Appearance: light, dark or match device, the seven themes, and workshop mode](images/appearance.png)

**Reusable spools** lists the spools refills go on, with what each weighs empty:

![Settings › Reusable spools, with the Bambu Lab, Marswork, Masterspool and Sunlu spools and their empty weights](images/reusable-spools.png)

**Notifications** sends alerts where you want them, such as this reorder reminder in Discord:

![A Discord message from Rollcall: time to reorder HATCHBOX PLA True Black, about 14 days left at 37.7 g a day](images/notify-discord.png)

**About Rollcall** shows the version you run and whether a newer one is out:

![Settings › About Rollcall](images/about.png)

More: [settings](settings.md#-settings), [themes](settings.md#-themes), [notifications](notifications.md#-notifications), [backups](docker.md#-backups).

# 🔧 Settings and more

[← Usage](usage.md) · [All documentation](README.md)

## 🔧 Settings

Select **Settings** in the bar at the top (on a phone or tablet, under **More**). The menu down the side holds your own settings, then the server's (admins only), then **About Rollcall**. A view-only account sees Appearance, Locations, Your account, AI assistants and About Rollcall.

![The settings page](images/settings.png)

- **General**: the weight under which a spool counts as low stock (200 g by default; it goes by all you have left of that filament, so a spool taken out of a group, or with other spools of the same filament, isn't low while they make up the weight), the currency for new spools that don't name one, the humidity over which you're told about a spool or a location, the two **Quick deduct buttons** on each spool (10 g and 50 g to start with; each account has its own), how many days ahead you're [warned that a filament runs out](spools.md#-time-to-reorder).
- **Appearance**: the color [theme](#-themes), light or dark, [workshop mode](#-workshop-mode), the [page width](#-page-width), and how to [install Rollcall as an app](#-install-as-an-app). These are kept in the browser, not in your account.
- **Locations**: add, rename, reorder, and delete the places where your spools live, put one **Inside** another, and say how many spools it **Holds**. Each shows its newest [humidity reading](filament-care.md#-humidity). To change the order they appear in, drag one by its handle (the dots on its left) up or down among the ones beside it, and what's inside it comes along; on a keyboard, focus the handle and press the up and down arrow keys. A new location goes at the end of the ones beside it. When you delete a location, its spools keep everything else and just lose the location, and the locations inside it move up a level.
- **Shop**: **Track orders and customers** turns on the [Shop](orders.md): orders, customers, the sales report and the price calculator. Below it, what your invoices and quotes carry (a logo, your business name and details, a note at the bottom), the [payment methods](orders.md#payment-methods) they list, and the connection to your [Etsy](orders.md#-etsy) shop.
- **Your account**: change your password, sign out, and manage [API tokens](accounts.md#-api-tokens). It also shows the room your photos and uploaded model files take, and how much of the admin's limit that is when there is one.
- **Notifications**: where to hear about low stock, prints, printers, humidity and more, and the [sensors read over MQTT](notifications.md#-sensors-over-mqtt). See [notifications](notifications.md#-notifications).
- **AI assistants**: connect an AI assistant over MCP, and whether it may change things. See [AI assistants](notifications.md#-ai-assistants).
- **Custom fields**: your own fields on every spool. See [custom fields](#-custom-fields).
- **Spreadsheet**: download your spools as a CSV file, or add spools from a CSV or JSON file, exports from Spoolman and OctoPrint's SpoolManager among them. See [spreadsheets](#-spreadsheets).
- **Accounts** (admins only): turn registration on or off, set the [storage for each account](accounts.md#-accounts-and-signing-in), and manage accounts and their [roles](accounts.md#-accounts-and-signing-in).
- **Materials** (admins only): the materials every account picks from, and what new filaments of each start with. Add one, rename it, or remove one that no filament uses. See [the spool page](spools.md#-the-spool-page).
- **Reusable spools** (admins only): the reusable spools that refills go on, with what each weighs empty. See [adding a spool](spools.md#-adding-a-spool).
- **Backups** (admins only): how often Rollcall backs up by itself and how many backups it keeps, **Back up now**, and the list of backups to download, check, restore or delete. Each backup is [checked](docker.md#-checking-that-a-backup-restores) after it is made, by restoring it into an empty database on the side, and the list says how that went. **Password protection** [encrypts](docker.md#-password-protected-backups) new backups with a password only you have, and **A copy somewhere else** [copies](docker.md#-a-copy-somewhere-else) each one to S3-compatible storage. You can also restore a backup file from your computer. Restoring replaces everything and signs everyone out. When a backup fails, the page says why, and admins can be [told](notifications.md#-notifications). See [Docker](docker.md#-backups).
- **AI** (admins only): the model that helps read product pages and [labels](spools.md#-reading-a-label). See [the AI step](configuration.md#-the-ai-step).
- **Email** (admins only): the mail server for email notifications and [emailed invoices](orders.md#emailing-an-invoice): its host, port, security, username and password, and the **Send from** address. **Send a test email** checks the saved settings. With **None** as the security, mail and its password cross the network unencrypted; pick it only for a relay on the same machine or your own network. The page also says whether saved passwords and tokens are [encrypted](configuration.md#-saved-passwords-and-tokens).

  ![Settings › Email: the mail server, the address to send from, and a test email](images/settings-email.png)

- **Home Assistant** (admins only): the MQTT broker for [Home Assistant sensors](notifications.md#-home-assistant-sensors).
- **About Rollcall**: the version and build you're running, its channel and Docker tags, links to Rollcall's website ([rollcallapp.dev](https://rollcallapp.dev)), the repository, the changelog and the documentation, and ways to support Rollcall on GitHub Sponsors or Ko-fi. Admins also see the newest release and when updates were last checked, with a **Check for updates** button, and how this Rollcall runs: Docker or not, the platform, the database and its version, how long it has been up, and the versions of the software it's built with. One image carries several tags (`:latest` and `:0.2.1` are the same build), so the page lists the tags of its channel, not the one you pulled.

  ![Settings › About Rollcall](images/about.png)

## 🎨 Themes

Under **Settings › Appearance**, pick a color theme and whether Rollcall is light, dark, or follows your device. Besides Rollcall's own orange, there are themes in the colors of Bambu Lab, Prusa, Snapmaker, Elegoo, Creality and Anycubic, each in light and dark. The choice is kept in the browser, so your phone and your computer can each have their own.

![Settings › Appearance: light, dark or match device, the seven themes, and workshop mode](images/appearance.png)

Dark mode uses neutral greys with a hint of the theme's color, in three steps: the page, the cards on it, and fields and other raised things on a card. Lines around cards, buttons and fields are strong enough to see in a dim room.

Messages such as **prints need a spool picked**, errors and confirmations take a tint of the theme's color, and an icon says which kind each one is, in the same shape and color in every theme: an amber triangle for a warning, a red octagon with an × for an error, a green circle with a check mark when something worked, and a circle with an *i*, in the theme's color, for information.

### 📐 Page width

**Page width** under **Settings › Appearance** sets how much of a big screen Rollcall's pages use. **Standard** keeps them at a width that is easy to read; **Wide** uses three quarters of the screen and **Full** all of it, and the dashboard, equipment and model pages fit more cards to a row. Phones and small windows look the same with each. Like the theme, it's kept in the browser.

### 🧤 Workshop mode

Turn on **Workshop mode** under **Settings › Appearance** on the phone or tablet you use at the printer. Text and buttons get bigger, with buttons and fields tall enough to hit with dusty hands or gloves, text and lines get stronger contrast for bright light, the bar that shows what's left on a spool gets thicker, and links are underlined so nothing depends on pointing at it. It works with every theme, light and dark, and like the theme it's kept in the browser, so the phone in the workshop can have it on while your computer doesn't.

## 📱 Install as an app

Rollcall can be installed on a phone, tablet or computer. It then opens from the home screen or dock in its own window, without the browser's bars, and starts faster because the device keeps the app's own files. Your inventory is never kept on the device: every spool, photo and print still comes from your server each time, so the app needs the server to be reachable. When it isn't, the app says **Can't reach Rollcall** and tries again by itself every few seconds.

Installing needs Rollcall over HTTPS (or `localhost`), as the camera and NFC do; browsers don't install apps from plain `http://` addresses. See [reverse proxy](reverse-proxy.md) for HTTPS.

- **Android (Chrome, Edge, Samsung Internet)**: open Rollcall, then **Settings › Appearance › Install Rollcall**. Or open the browser's menu (⋮) and choose **Install app** or **Add to Home screen**.
- **iPhone and iPad**: open Rollcall in Safari, tap **Share**, then **Add to Home Screen**. Other browsers on iOS 16.4 or newer have it in their Share menu too.
- **Computer (Chrome, Edge)**: **Settings › Appearance › Install Rollcall**, or the install icon at the end of the address bar. In Safari on a Mac: **File › Add to Dock**.

**Settings › Appearance** says which of these applies to the browser you're using, and tells you when Rollcall is already installed. Pressing and holding the app's icon on Android offers shortcuts: **Add a spool**, **Scan a label** (the camera scanner), **Prints** and **Printers**. The first two are also plain addresses you can bookmark: `/?add` opens the dashboard with the add-spool dialog, and `/?scan` with the scanner.

After you update the server, an open Rollcall page or app shows **Rollcall has been updated** with a **Reload** button. Nothing reloads by itself, so a form you're filling in is safe; a page opened after the update is already the new version. To remove the app, uninstall it like any other; your data stays on the server.

## 🧩 Custom fields

Add your own fields to every spool in **Settings › Custom fields**: text, a number, yes or no, a date, or a list of choices, such as the dryer you use or a shop note. Fill them in under **Custom fields** on a spool's page; the ones with a value show on the spool's card too. On the spool list, pick a field under **Any custom field** to show only the spools with a value: text matches any part of it, and the others match exactly.

The order number sets the order the fields appear in. A field's type can't change after you add it, and deleting a field deletes its values on every spool. People you share a location with see your fields on your spools there, and can fill them in if they can edit.

## 📑 Spreadsheets

**Settings › Spreadsheet › Download spools (CSV)** saves your own spools, of every status, as a CSV file that Excel, Numbers and Google Sheets open. Spools in locations shared with you aren't included.

Text that a spreadsheet would run as a formula, such as a note starting with `=`, `+`, `-` or `@`, is written with a `'` in front, so it shows as text. Adding spools from the file takes the `'` off again.

**Download for HueForge (CSV)** below it saves your filaments that have a color and a TD value in HueForge's filament library layout, to load into HueForge's library. Filaments with more than one color are left out, as HueForge models one color, and the ones you have in stock are marked as owned.

To add many spools at once, fill in a CSV file with the same columns and choose it under **Add spools from a file**:

| Column | Notes |
| --- | --- |
| `brand`, `material`, `color`, `initial_weight_g` | Required. `material` is a material's code, such as `PLA` or `PETG-CF`. One that isn't in the materials list yet, such as `PLA-WOOD`, is added to it |
| `product`, `color_hex`, `diameter_mm` | `color_hex` like `#1A2B3C`; `diameter_mm` 1.75 (the default), 2.85 or 3 |
| `finish`, `color_hexes`, `multi_color` | `finish` is `matte`, `glossy`, `silk`, `translucent`, `sparkle`, `glow`, `marble`, `wood` or `carbon`; left empty, Rollcall goes by the names, and `none` leaves it unset. `color_hexes` lists every color of a multi-color filament, separated by spaces (`#FF0000 #00FF00 #0000FF`), and then wins over `color_hex`. `multi_color` is `coextruded` (side by side) or `gradient` (changing along the spool). The download has these three as its last columns |
| `status`, `location` | `sealed` (the default), `active`, `drying`, `empty` or `archived`. A location you don't have yet is created |
| `spool_count`, `remaining_weight_g`, `tare_weight_g` | `spool_count` is how many spools (1 by default); `initial_weight_g` and `remaining_weight_g` are totals across them. `remaining_weight_g` defaults to `initial_weight_g` |
| `refill` | `true` for a refill (filament without a spool of its own), `false` (the default) for a spool |
| `purchase_price`, `currency`, `purchase_date`, `vendor` | `purchase_date` like `2026-11-28`; `currency` like `USD` |
| `acquisition`, `discounted`, `discount_note` | `bought` (the default), `gift` or `other`; `discounted` is `true` or `false` |
| `label_code`, `lot_number`, `notes` | |

Column names don't care about case, and you can leave out any column that isn't required. Each row adds a new spool, so importing the same file twice adds the spools twice. If any row has a problem, nothing is added (no spools and none of the locations the file names), and the message lists the lines to fix. A label code can be on only one row, and not on a spool you already have.

The same box takes files from other inventory apps. Rollcall tells them apart by their columns, shows the first five spools as it reads them, and adds them when you choose **Add N spools**:

- **Spoolman**: the spools export, as CSV or JSON. Vendor, material, name, color (with multi-color ones), diameter, weights, empty spool weight, price, location, lot number and comment come across. What's left is the weight new less the weight used, and archived spools stay archived. Spoolman keeps no color names, so each spool gets the name of its color family, such as Black or Red.
- **OctoPrint's SpoolManager**: its CSV export. Its spool name becomes the product, its serial number goes in the notes, and dates and currency signs (€, $, £, ¥) are turned into Rollcall's.
- **Any other CSV or JSON file**: pick which of its columns holds the brand, material, color name, weight new and the rest. Rollcall guesses from the column names first. Without a status column, a spool with some used is active and one with none left is empty.

A spool needs a brand, material, color name and weight new; a file from Spoolman or SpoolManager without a vendor or color name gets `Generic` or `Unknown`. While any spool lacks one of these, **Add** stays off and Rollcall says how many do; match the columns, or fill them in in the file. The rows are then checked like a Rollcall file, so if any row has a problem, nothing is added.

![Settings › Spreadsheet with a Spoolman export picked: the first five of its six spools with brand, material, color, weight and status, and Add 6 spools](images/settings-spreadsheet.png)

## ✋ Unsaved changes

A form you've changed but not saved asks before you leave it. Following a link, using the back button or opening another settings section asks **Leave without saving your changes to …?**, naming what would be lost, such as this spool or the general settings. Choose **Cancel** to stay and keep what you typed. Closing the tab or reloading the page asks too, in your browser's own words. A form you opened and left as it was doesn't ask, and neither does one you've just saved. A pop-up closed with **Cancel** doesn't ask either.

## 🔄 Live updates

Open pages keep up by themselves. When you change something in another tab or on your phone, or someone you share a location with changes one of its spools, the dashboard, the spool page and the prints page reload what changed within a moment. A spool page waits while you're editing or weighing, and reloads once you're done.

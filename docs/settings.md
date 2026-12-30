# 🔧 Settings and more

[← Usage](usage.md) · [All documentation](README.md)

## 🔧 Settings

Select **Settings** in the bar at the top (on a phone or tablet, under **More**). The menu down the side holds your own settings, then the server's (admins only), then **About Rollcall**. A view-only account sees Appearance, Locations, Your account, AI assistants, Apps and printers (to delete its addresses) and About Rollcall.

![The settings page: the menu of your settings and the server's, and General with Flag spools not checked](images/settings.png)

A **?** beside a field that needs explaining, here and on other pages, opens a short explanation, with **More in the docs** for the section that says more. Point at it to read it, or click or tap it to keep it open. Escape or a click elsewhere closes it.

![A ? beside a field, open, with a short explanation and More in the docs](images/help-icon.png)

- **General**: the weight under which a spool counts as low stock (200 g by default; it goes by all you have left of that filament, so a spool taken out of a group, or with other spools of the same filament, isn't low while they make up the weight), the currency for new spools that don't name one, the humidity over which you're told about a spool or a location, the two **Quick deduct buttons** on each spool (10 g and 50 g to start with; each account has its own), your electricity rate per kWh (for [power costs](prints.md#-power-costs)), how many days ahead you're [warned that a filament runs out](spools.md#-time-to-reorder), the Amazon store **Find it** searches (kept in this browser), whether a filament's page offers to [share it with the Rollcall Filament Database](spools.md#-sharing-a-filament) (on to start with; each account has its own), and **Flag spools not checked**: after 3, 6 (to start with) or 12 months, or never, a spool not seen in a [stocktake](spools.md#-stocktake) or weighed shows **Not checked since** (each account has its own).
- **Appearance**: the color [theme](#-themes), light or dark, [workshop mode](#-workshop-mode), the [page width](#-page-width), and how to [install Rollcall as an app](#-install-as-an-app). These are kept in the browser, not in your account.
- **Locations**: add, rename, reorder, and delete the places where your spools live, put one **Inside** another, and say how many spools it **Holds**. A spool loaded in a printer takes no room: a location's count leaves it out and says **+1 in printers** beside it. Each shows its newest [humidity reading](filament-care.md#-humidity). To change the order they appear in, drag one by its handle (the dots on its left) up or down among the ones beside it, and what's inside it comes along; on a keyboard, focus the handle and press the up and down arrow keys. A new location goes at the end of the ones beside it. When you delete a location, its spools keep everything else and just lose the location, and the locations inside it move up a level. **Stocktake** beside a location starts a [stocktake](spools.md#-stocktake) of it. A renamed Shelf is tagged **the Shelf**, and can't be deleted (see [the Shelf](spools.md#-the-shelf-and-the-printers)).
- **Shop**: **Track orders and customers** turns on the [Shop](orders.md): orders, customers, products, the sales report and the price calculator. Below it, what your invoices and quotes carry (a logo, your business name and details, a note at the bottom, and how many days customers have to pay), the wording of your emails to customers, the [payment methods](orders.md#payment-methods) your invoices list, what an hour of [your time](orders.md#what-an-order-costs-you) counts for, the [package sizes](orders.md#labels-from-pirate-ship) you ship in, and the connections to your [Etsy](orders.md#-etsy) shop, your [WooCommerce](orders.md#-woocommerce) store and [Stripe](orders.md#stripe-payment-links).
- **Your account**: change your password, sign out, and manage [API tokens](accounts.md#-api-tokens). It also shows the room your photos and uploaded model files take, and how much of the admin's limit that is when there is one.
- **Notifications**: where to hear about low stock, prints, printers, humidity and more, and the [sensors read over MQTT](notifications.md#-sensors-over-mqtt). See [notifications](notifications.md#-notifications).
- **AI assistants**: connect an AI assistant over MCP, and whether it may change things. See [AI assistants](notifications.md#-ai-assistants).
- **Apps and printers**: addresses for printers and apps that work with Spoolman (Klipper, the Snapmaker U1, SpoolPainter, SpoolSense) to use Rollcall as their Spoolman server, with each one's setup steps. See [Spoolman API](printers.md#-spoolman-api). Below them, **Helpers**: the small programs on your own network that Rollcall reaches printers through, each with whether it is connected right now. Admins add, rename and remove them, and the accounts that may connect a printer through a helper see the list. See [printers through a helper](prints.md#-printers-through-a-helper).
- **Custom fields**: your own fields on every spool. See [custom fields](#-custom-fields).
- **Export spools**: download your spools as a CSV file, or your filaments for HueForge. See [exporting spools](#-export-spools). Adding spools from a file is under **+ Add spool**: see [from another app](spools.md#-from-another-app).
- **Accounts** (admins only): turn registration on or off, set the [storage for each account](accounts.md#-accounts-and-signing-in), and manage accounts and their [roles](accounts.md#-accounts-and-signing-in).
- **Materials** (admins only): the materials every account picks from, and what new filaments of each start with. Add one, rename it, or remove one that no filament uses. See [the spool page](spools.md#-the-spool-page).
- **Reusable spools** (admins only): the reusable spools that refills go on, with what each weighs empty. See [adding a spool](spools.md#-adding-a-spool).
- **Backups** (admins only): how often Rollcall backs up by itself and how many backups it keeps, **Back up now**, and the list of backups to download, check, restore or delete. Each backup is [checked](docker.md#-checking-that-a-backup-restores) after it is made, by restoring it into an empty database on the side, and the list says how that went. **Password protection** [encrypts](docker.md#-password-protected-backups) new backups with a password only you have, and **A copy somewhere else** [copies](docker.md#-a-copy-somewhere-else) each one to S3-compatible storage. You can also restore a backup file from your computer. Restoring replaces everything and signs everyone out. When a backup fails, the page says why, and admins can be [told](notifications.md#-notifications). See [Docker](docker.md#-backups).
- **AI** (admins only): the model that helps read product pages and [labels](spools.md#-reading-a-label). See [the AI step](configuration.md#-the-ai-step).
- **Email** (admins only): the mail server for email notifications and [emailed invoices](orders.md#emailing-an-invoice): its host, port, security, username and password, and the **Send from** address. **Send a test email** checks the saved settings. With **None** as the security, mail and its password cross the network unencrypted; pick it only for a relay on the same machine or your own network. On [a hosted Rollcall](configuration.md#-a-hosted-rollcall) the mail server has to be at an internet address. The page also says whether saved passwords and tokens are [encrypted](configuration.md#-saved-passwords-and-tokens).

  ![Settings › Email: the mail server, the address to send from, and a test email](images/settings-email.png)

- **Home Assistant** (admins only): the MQTT broker for [Home Assistant sensors](notifications.md#-home-assistant-sensors).
- **Logging** (admins only): how much goes in the log, how often a new log file starts, how many are kept, and **Download logs**. See [logging](#-logging).
- **Data kept** (admins only): how long the activity feed and humidity readings are kept. See [data kept](#-data-kept).
- **Exchange rates** (admins only): the rates that add up totals in several currencies, and whether Rollcall fetches them once a day. See [exchange rates](#-exchange-rates).
- **About Rollcall**: the version and build you're running, its channel and Docker tags, links to Rollcall's website ([rollcallapp.dev](https://rollcallapp.dev)), the repository and the documentation, a **Changelog** button that lists every change to Rollcall in a window (newest first), and ways to support Rollcall on GitHub Sponsors or Ko-fi. After an update, Rollcall opens a **What's new** window with the changes you haven't seen yet in this browser; **Got it** puts it away until the next update. Admins also see the newest release and when updates were last checked. Opening About checks for updates, and **Check for updates** checks again. Admins also see how this Rollcall runs: Docker or not, the platform, the database and its version, how long it has been up, and the versions of the software it's built with. One image carries several tags (`:latest` and `:0.2.1` are the same build), so the page lists the tags of its channel, not the one you pulled.

  ![Settings › About Rollcall](images/about.png)

## 🎨 Themes

Under **Settings › Appearance**, pick a color theme and whether Rollcall is light, dark, or follows your device. Besides Rollcall's own orange, there are themes in the colors of Bambu Lab, Prusa, Snapmaker, Elegoo, Creality and Anycubic, each in light and dark. The choice is kept in the browser, so your phone and your computer can each have their own.

![Settings › Appearance: light, dark or match device, the seven themes, and workshop mode](images/appearance.png)

Dark mode uses neutral greys with a hint of the theme's color, in three steps: the page, the cards on it, and fields and other raised things on a card. Lines around cards, buttons and fields are strong enough to see in a dim room.

Messages such as **prints need a spool picked**, errors and confirmations take a tint of the theme's color, and an icon says which kind each one is, in the same shape and color in every theme: an amber triangle for a warning, a red octagon with an × for an error, a green circle with a check mark when something worked, and a circle with an *i*, in the theme's color, for information.

### 📐 Page width

**Page width** under **Settings › Appearance** sets how much of a big screen Rollcall's pages use. **Standard** keeps them at a width that is easy to read; **Wide** uses three quarters of the screen and **Full** all of it, and the dashboard, equipment and model pages fit more cards to a row. Phones and small windows look the same with each. Like the theme, it's kept in the browser.

### 🧤 Workshop mode

Turn on **Workshop mode** under **Settings › Appearance** on the phone or tablet you use at the printer. Text and buttons get bigger, with buttons and fields tall enough to hit with dusty hands or gloves, text and lines get stronger contrast for bright light, the bar that shows what's left on a spool gets thicker, fields, outline buttons and tabs get a 2 px line, links are underlined so nothing depends on pointing at it, and nothing fades or slides, so a change shows at once (a progress bar with no percentage still moves, to show the work is going on). It works with every theme, light and dark, and like the theme it's kept in the browser, so the phone in the workshop can have it on while your computer doesn't.

## 📱 Install as an app

Rollcall can be installed on a phone, tablet or computer. It then opens from the home screen or dock in its own window, without the browser's bars, and starts faster because the device keeps the app's own files. Your inventory is never kept on the device: every spool, photo and print still comes from your server each time, so the app needs the server to be reachable. When it isn't, the app says **Can't reach Rollcall** and tries again by itself every few seconds.

Installing needs Rollcall over HTTPS (or `localhost`), as the camera and NFC do; browsers don't install apps from plain `http://` addresses. See [reverse proxy](reverse-proxy.md) for HTTPS.

- **Android (Chrome, Edge, Samsung Internet)**: open Rollcall, then **Settings › Appearance › Install Rollcall**. Or open the browser's menu (⋮) and choose **Install app** or **Add to Home screen**.
- **iPhone and iPad**: open Rollcall in Safari, tap **Share**, then **Add to Home Screen**. Other browsers on iOS 16.4 or newer have it in their Share menu too.
- **Computer (Chrome, Edge)**: **Settings › Appearance › Install Rollcall**, or the install icon at the end of the address bar. In Safari on a Mac: **File › Add to Dock**.

**Settings › Appearance** says which of these applies to the browser you're using, and tells you when Rollcall is already installed. Pressing and holding the app's icon on Android offers shortcuts: **Add a spool**, **Scan a label** (the camera scanner), **Prints** and **Printers**. The first two are also plain addresses you can bookmark: `/?add` opens the dashboard with the add-spool dialog, and `/?scan` with the scanner.

After you update the server, an open Rollcall page or app shows **Rollcall has been updated** with a **Reload** button. Nothing reloads by itself, so a form you're filling in is safe; a page opened after the update is already the new version. To remove the app, uninstall it like any other; your data stays on the server.

## 📜 Logging

Rollcall writes what it does to its log: to its console (`docker logs` with Docker), and to files in `LOG_DIR` when that's set, as it is in the Docker image (`/app/data/logs`). **Settings › Logging** (admins only) says where the files are and changes how much goes in them.

![Settings › Logging: the level, how often a new file starts, how many to keep, and Download logs](images/logging-settings.png)

- **Level**: **Normal** logs what Rollcall does and what goes wrong. **Debug** adds each request and the steps of printer connections and other work in the background. **Verbose** adds what printers and other services send, cut short after 4 KB, and makes the log grow quickly. Pick Debug or Verbose to find out why something doesn't work, such as a printer that won't connect. A level picked here lasts a day, or until Rollcall restarts, and the page says until when; then the server's `LOG_LEVEL` (Normal unless it's set) comes back. While the server's `RUST_LOG` is set, it decides the level and the page can't change it.
- **Start a new file**: every hour, every day or every week (on Sunday at midnight UTC). **Default** goes by the server's `LOG_ROTATION`, every day unless it's set.
- **Files to keep**: how many log files stay, 1 to 1000. The oldest go first. Left empty, the server's `LOG_KEEP` decides, 14 unless it's set.
- **Download logs**: all the log files in one ZIP, to look through or to attach to a [bug report](https://github.com/tronyx/rollcall/issues/new/choose). Logs can hold your spool and printer names and your network's addresses, so read them before sharing them.

Debug adds, for printer connections: connecting, losing the connection and when it's tried again, each print starting and ending, where its grams came from, and which spool a slot's tag was matched to. It also adds each Spoolman API request with its answer and the reason for a refusal, what the link parser found on a page and where each field came from, which notification channels an event went to and how sending went, and the steps of each backup and restore. Verbose also adds what printers, the MQTT broker, shop pages (the details read from them, not the whole page) and backup storage sent, what apps sent to the Spoolman API, and what Rollcall sent to notification channels, each cut short after 4 KB. In both, passwords, tokens, access codes, API keys and the secret part of a webhook's address show as `***`; spool, printer and channel names, file names and network addresses don't.

Both file settings take effect at once and are kept in [backups](docker.md#-backups). Without `LOG_DIR`, there are no files to keep or download, and only the level shows. The same settings can come from the environment: see [configuration](configuration.md).

## 🧹 Data kept

The activity feed and [humidity readings](filament-care.md#-humidity) grow for as long as Rollcall runs. An AMS alone adds a reading for each slot every hour. **Settings › Data kept** (admins only) sets how long they are kept, for every account. Both keep everything until you pick a limit: 3, 6, 12 or 24 months, or 5 years.

![Settings › Data kept: Activity set to 24 months and Humidity readings in full to 12 months, each saying what it deletes or thins](images/data-kept.png)

- **Activity**: entries older than the limit are deleted. Each spool keeps its newest entry, so its history is never empty. A spool that is drying keeps the entry that says when it began drying.
- **Humidity readings in full**: readings older than the limit are thinned, not deleted. Each spool and each location keeps its last reading of each day (by UTC), so long-term charts keep their shape. These are real readings, not averages. The newest reading of each spool and location always stays.

A clean-up applies the limits a few minutes after Rollcall starts, then once a day. It deletes in small batches, and the log says how much it removed. It waits while a backup or a restore is running, and a backup or restore started during a clean-up waits for it to finish; a backup says so while it waits. After the first clean-up, the next ones only read the humidity readings that are new since the one before. Restoring a backup or merging spools makes the next clean-up go through all of them again. What it deletes can't be brought back, so Rollcall asks before saving a shorter limit. The settings are kept in [backups](docker.md#-backups). Restoring a backup made before Rollcall had these settings keeps the limits set here, so the next clean-up applies them to the restored history too.

On SQLite the database file doesn't get smaller after a clean-up: SQLite reuses the freed space for new data instead of giving it back.

## 💱 Exchange rates

Some totals add up prices in more than one currency: the **Value** tile on the Spools page, the cost tiles on the Stats page, and merging spools. With exchange rates, Rollcall adds them up in your own currency, the **Default currency** under **Settings › General**. The prices you entered never change.

Once a day, Rollcall fetches the European Central Bank's rates from Frankfurter (`api.frankfurter.dev`). It sends nothing about you or your spools (see [configuration](configuration.md#exchange-rates)). **Settings › Exchange rates** (admins only) shows:

- **Fetch rates once a day**: on to start with. Turn it off for an install without internet, or if you don't want Rollcall to contact the service. With it off, the bank rates fetched so far stay in use.
- **Bank rates from** the day of the newest bank rate. When that is more than a week ago, it says how many days, in amber, so old rates are easy to spot. **Last fetched** beside it says when Rollcall last fetched them.
- **Fetch now**: fetches the bank's rates at once and says whether it worked. It is greyed out while the fetch is off.
- A table of the currencies in use, with what 1 EUR buys in each: the bank's rate with its date, and **Your rate**. A rate you type wins over the bank's. It can be as small as 0.000001 and keeps six decimal places. Leave it empty to use the bank's again.

![Settings › Exchange rates: Fetch rates once a day on, the date of the bank rates, Fetch now, and GBP and USD with the bank's rate and a rate typed for GBP](images/exchange-rates.png)

Every rate is against the euro, so Rollcall converts from one currency to another through EUR. A total shows the date of the rates it used: point at **Includes 2 converted** under the Value tile to see it. A currency with no rate is listed apart, as before. The rates are the same for every account, and are kept in [backups](docker.md#-backups). Restoring a backup that has no rates, such as one made before Rollcall had them, keeps the rates here as they are.

## 🧩 Custom fields

Add your own fields to every spool in **Settings › Custom fields**: text, a number, yes or no, a date, or a list of choices, such as the dryer you use or a shop note. Fill them in under **Custom fields** on a spool's page; the ones with a value show on the spool's card too. On the spool list, pick a field under **Any custom field** to show only the spools with a value: text matches any part of it, and the others match exactly.

The order number sets the order the fields appear in. A field's type can't change after you add it, and deleting a field deletes its values on every spool. People you share a location with see your fields on your spools there, and can fill them in if they can edit.

## 📤 Export spools

**Settings › Export spools › Download spools (CSV)** saves your own spools, of every status, as a CSV file that Excel, Numbers and Google Sheets open. Spools in locations shared with you aren't included.

Text that a spreadsheet would run as a formula, such as a note starting with `=`, `+`, `-` or `@`, is written with a `'` in front, so it shows as text. Adding spools from the file takes the `'` off again.

**Download for HueForge (CSV)** below it saves your filaments that have a color and a TD value in HueForge's filament library layout, to load into HueForge's library. Filaments with more than one color are left out, as HueForge models one color, and the ones you have in stock are marked as owned.

To add spools from a file, such as this one or an export from Spoolman, see [from another app](spools.md#-from-another-app).

## ✋ Unsaved changes

A form you've changed but not saved asks before you leave it. Following a link, using the back button or opening another settings section asks **Leave without saving your changes to …?**, naming what would be lost, such as this spool or the general settings. Choose **Cancel** to stay and keep what you typed. Closing the tab or reloading the page asks too, in your browser's own words. A form you opened and left as it was doesn't ask, and neither does one you've just saved. A pop-up closed with **Cancel** doesn't ask either.

## 🔄 Live updates

Open pages keep up by themselves. When you change something in another tab or on your phone, or someone you share a location with changes one of its spools, the dashboard, the spool page and the prints page reload what changed within a moment. A spool page waits while you're editing or weighing, and reloads once you're done.

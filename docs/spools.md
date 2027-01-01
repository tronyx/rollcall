# 🧵 Spools

[← Usage](usage.md) · [All documentation](README.md)

## 📊 Dashboard

The top of the page shows how many spools you have (each roll counts, so a `2 × 1 kg` entry is two), how many are open and sealed, the kilograms left, what the filament left on your spools is worth, and the entries that are low (under 200 g by default). Spools priced in other currencies are added into your own currency at the [exchange rates](settings.md#-exchange-rates), and **Includes 2 converted** says how many were; point at it for the rates' date. A currency with no rate is listed under the worth. Under the worth, **2 spools without a price** counts the spools it leaves out; press it to list only those, and **Show all spools** to go back. Search takes several words in any order, such as `red petg` or `bambu red`, and finds the spools that have every word somewhere in their brand, material, color, product name, label code, lot number, notes, location (for your own spools, the locations it is inside count too) or the printer it's loaded in. Filter by material, brand, location, status (sealed, open, drying, empty or archived), color, finish and [custom fields](settings.md#-custom-fields). The material, brand, location, status and finish drop-downs each take as many as you tick, so you can show, say, Bambu Lab and Elegoo spools that are open or drying: a spool shows when it matches one of the ticked values in every drop-down you've set. **Brand** lists only the brands of spools you can see, yours and those shared with you; a brand you've ticked stays in the list until you clear it. **Location** starts with **None**, for spools in no location and no printer, then lists your printers, above your locations: a spool loaded in a printer slot is at that printer, so it shows under the printer and not under its location, which is where it goes back to when you take it out. Someone you share a location with doesn't see your loaded spools under that location, since their **Location** filter lists only their own printers. Tick **Not checked in 6 months** to list the spools not seen in a [stocktake](#-stocktake) or weighed for that long (the months are yours to set). Sort by brand, least left, recently changed or color, and tick **Show empty spools** to include used-up ones (or pick Empty or Archived under status). The server does the searching, filtering and sorting, and the page shows the first 60 spools and loads more as you reach the end of the list (or when you select **Load more**), so a large inventory opens as fast as a small one; the count beside the filters is of every spool that matches, loaded or not. Your own spools always come first, then the ones each other person shares with you. The filters and sort stay in the page's address, so going back to the dashboard or bookmarking it keeps them. On a phone, **Filters** opens them.

**By material**, under the panels, shows how many spools of each material you have and the weight left on them. It counts the same spools as the panels above, whatever the search and filters are set to. Each material has its own panel, so PLA, PLA+ and PLA-CF are apart; the **Material** drop-down puts them together as one family. Press a material to list only its spools, press more to list them together, and press one again to take it off. Spools shared with you are counted apart. Press **By material** to fold the section away or open it; your browser remembers which.

The color chips under the search narrow the list to one color family (reds, blues, blacks and so on); select the chip again to show every color. **Cards** and **List** switch between the cards with their weight buttons and a dense list for long inventories, with each spool's status, how much is left in grams and percent and, where there's room, in metres; your browser remembers which you picked. A spool with a purchase price shows what the filament left on it is worth.

The bar at the top of every page links to your spools, printers and equipment, prints, models, stats, activity, labels and settings. On a phone, a tablet or a window narrower than 1,280 pixels it shows the first four, and **More** opens the rest.

If the list can't be loaded, for example when the server is restarting, Rollcall says so and keeps showing the spools it loaded last. **Retry** loads them again.

A request that gets no answer doesn't leave a button spinning for good. After a few seconds a note at the top says **Taking longer than usual**, with **Retry** (for loading) or **Stop waiting** (for a change that was sent). After 20 seconds the request is given up and an error says so; uploads, backups and reading a product page get longer. Searching while you type only shows the answer to what you typed last. While the AI model reads a label (or answers **Test**), the note says **Still working…** instead, since a model that was asleep can take a minute or two to start.

### 🔤 Keyboard shortcuts

Press `?` on any page for the list. `/` searches, `g` then `s`, `e`, `p`, `m`, `u`, `a`, `w`, `l` or `t` goes to spools, printers and equipment, prints, models, stats, activity, the wall view, labels or settings, `n` adds a spool and `v` switches between cards and list on the dashboard, and `w`, `p` and `r` weigh, log a print and set remaining on a spool's page. They don't fire while you type in a field.

![The dashboard: the Scan, Stocktake and Add spool buttons, the tiles with the Value and Includes 2 converted, the filters with Not checked in 6 months, and spool cards](images/dashboard.png)

On a phone, the cards stack in one column:

<img src="images/phone-dashboard.png" alt="The dashboard on a phone" width="300">

## ➕ Adding a spool

Coming from Spoolman or OctoPrint's SpoolManager? Add all your spools at once from their export file: see [from another app](#-from-another-app).

Select **+ Add spool**. The quickest way is **Search the community catalog**: type the brand, material and color, such as `Polymaker PETG blue`, and pick the color (or one of its sizes, when it comes in several). Rollcall fills in the brand, material, color, temperatures, drying, weight, diameter, and the empty spool's weight when it's known, and you check the form before saving. Its box barcode, when the catalog has one, is linked too, so scanning that box later finds the filament.

![The Add spool form, filled in from the community catalog](images/add-spool.png)

The catalog combines three community lists: the [Open Filament Database](https://openfilamentdatabase.org/), about 16,000 colors from almost 200 brands; [SpoolmanDB](https://github.com/Donkie/SpoolmanDB), about 6,600 colors from almost 90 brands; and the [Rollcall Filament Database](https://github.com/tronyx/rollcalldb), Rollcall's own, which adds filaments the other two don't have and fixes their records where they're wrong. Results from SpoolmanDB or the Rollcall Filament Database say so. A color in more than one shows once, with the details of each. Rollcall loads them when it starts (downloading them the first time), keeps a copy, and refreshes them once a day. See [configuration](configuration.md#-the-filament-catalog) to point them somewhere else or turn any of them off.

You can also paste a product link from Amazon or a manufacturer's store and select **Fetch details**. Rollcall fills in the brand, material, color, weight, diameter, and recommended temperatures. Check the form before you save it:

- Fields that Rollcall guessed are amber and say **check**.
- Fields it needs but did not find are red and say **not found**. Optional ones it didn't find just say **not found, optional**.
- Nothing is saved until you select **Save spool**.

**Product page** on the form is the link to buy it again, for [Find it](#-find-it). A fetched link fills it in; after picking from the catalog or reading a label, paste the store's page there before saving. When **From** is empty, it starts out as the link's site. Adding a spool of a filament you already have, with a product page, gives that filament the link if it had none.

You can also select **Enter manually** and fill in the form by hand. A second spool of the same brand, material, and color reuses the filament's details, so you only enter the weights, price, and location. When what you typed is a filament you already have, the form says how many spools of it you have and offers **Add spool(s) to it instead**, which skips the rest of the form.

**Material** lists the materials Rollcall knows. For one that isn't there, such as wood-filled PLA or PEEK, pick **Add a material…** and type its code as the box has it (`PLA-WOOD`, `PEEK`). It joins the list when you save the spool, for every account, with starting values taken from what its code says: `PLA-WOOD` is filed with PLA and starts with PLA's temperatures and drying settings, and a code with `CF` or `GF` in it is marked abrasive. A catalog entry, a product page or an imported file that names a new material adds it the same way. Admins tidy the list under **Settings › Materials** (see [the spool page](#-the-spool-page)).

Under **Colors**, pick the filament's color, or several for a dual-color, tri-color or rainbow filament (up to eight, in order). **Pick a color** opens your device's color picker, **+ Color** adds another, the **×** on a color removes it, and you can type or paste hex codes instead. **Scan color** (where there's a camera, over HTTPS) sets the color to the one in the middle of the camera's view with **Use this color**; with several colors it's **Scan color 1** and replaces the first. It's approximate, as the light changes it, so check it against the spool. With more than one color, **The colors are** says how the filament carries them: **Side by side** for dual and tri-color filament that shows every color at once, or **Changing along the spool** for rainbow and gradient filament.

**Finish** is how the filament looks: glossy, matte, silk, translucent, sparkle, glow in the dark, marble, wood or carbon fiber, or **Standard** for the usual semi-gloss of most filament. It's part of what makes a filament one: a matte spool and a Standard one of the same product are two filaments. Rollcall fills it in from the catalog when the entry says, and otherwise goes by the names, so "Silk Gold" starts as silk and "Galaxy Black" as sparkle. The form says when it did, and you can change it.

The swatch next to the colors shows how the filament will look everywhere in Rollcall: silk has a sheen, matte is flat, translucent looks like tinted glass (thinner the higher the filament's TD value), sparkle has flecks, and several colors sit side by side or blend from the hub outwards. A filament with no color set that is called natural or clear gets an off-white or a see-through swatch instead of the "no color" checker. Printed labels keep to the plain colors, so they print well on any label printer.

Under **This spool**, pick whether it **comes as** a **Spool** or a **Refill**. A refill is filament sold without a spool of its own, to put on a reusable spool. For a refill, the empty spool weight is that reusable spool's, for weighing it on one, and the catalog's spool weight isn't filled in. Refills have a **refill** tag on their card.

For a refill, **Reusable spool it goes on** lists the reusable spools you keep, such as a Bambu Lab or Marswork spool. Picking one fills in its empty weight. An admin keeps the list under **Settings › Reusable spools**: each spool's name and what it weighs empty, weighed once on a kitchen scale. The list starts with Bambu Lab's reusable spool at 255 g (with its cardboard core), Marswork's at 203 g and Sunlu's at 180 g. These are typical weights; a maker can change its spools, so weigh one of yours and correct the entry if it differs.

![Settings › Reusable spools, with the Bambu Lab, Marswork, Masterspool and Sunlu spools and their empty weights](images/reusable-spools.png)

For a regular spool, Rollcall suggests the empty weights other people measured for that brand's spools, under **Empty spool weight (g)**. Tap one to fill it in. The weights come from [spoolz](https://github.com/jtrmal/spoolz), a public domain list built into Rollcall; weighing one of your own empty spools is still the surest.

**Lot number** keeps the batch printed on the box or spool, so you can tell two batches of one color apart. Labels and search show it.

### 📷 Reading a label

**Read a label** in **Add spool** takes or picks up to three photos of the spool's label, its box or its bag. Rollcall reads the text on them itself, on your server, and finds the brand, material, color, temperatures, drying, net weight, diameter and lot number in it. Every field it filled is marked **check** in the form. A field the label doesn't show stays empty; nothing is guessed from the material. On a phone, the button offers the camera.

When an admin has set up [the AI step](configuration.md#-the-ai-step), the AI model helps where the text falls short:

- If the brand, material, color or either temperature is still empty, the model is sent the text Rollcall read (not the photos) and fills in only what's missing.
- If Rollcall can't read any of the brand, material and color, or can't read the photos at all, the model reads the photos as before.

Without an AI step, reading a label costs nothing. The first time anyone reads one, Rollcall downloads the files it reads text with (about 12 MB, see [`OCR_MODELS_URL`](configuration.md)), so that first read takes a few seconds longer.

Then Rollcall looks for the filament in the [community catalog](#-adding-a-spool) (the Open Filament Database, SpoolmanDB and the Rollcall Filament Database), by the brand, material and color the label shows:

- **Found**: **Is it one of these?** lists up to five records of that brand and material whose color fits, best first. Pick one, and the form is filled in from the catalog's record, in the size the label shows, with the lot number from the label and any temperature the catalog leaves out. **None of these: add a new filament from the label** fills it in from the label instead.
- **Not found**: the form is filled in from the label as a new filament, and says so.

Either way, if you already have that filament, the form says so and offers **Add spool(s) to it instead** (see [below](#-adding-more-of-a-filament)).

![Add spool with Read a label between the catalog search and the product link](images/read-a-label.png)

The page shrinks each photo to a JPEG of at most 1568 pixels on its long side before sending it, so a photo of several MB goes as about 200 KB. The photos are not kept, and go to the AI model only when it reads them itself. With Claude, filling in from the text costs much less than reading the photos, which costs about as much as reading a product page. An OpenAI-compatible model (on your own server or hosted, such as RunPod) has to be one that takes pictures, such as `qwen2.5vl`, `llama3.2-vision` or `gemma3`; a text-only model answers with an error, which the form shows. [Running your own AI model](local-ai.md) sets one up with Ollama. Sharp, straight-on photos in good light read best, and the label's small print (temperatures, lot number) is where a closer photo helps.

Two more ways in: **Paste the order email** adds everything in an order confirmation at once (see [below](#-from-an-order-email)), and scanning a box's barcode that Rollcall doesn't know offers **Add a new spool**, which links the barcode to the filament when you save (see [barcode scanning](labels-and-tags.md#-barcode-scanning)).

If you have several of the same spool, such as two 1 kg rolls, set **How many spools** and enter one spool's net weight. The price is for all of them together (the field says **Price, all 2**). They stay one entry: the card shows `2 × 1,000 g` and the weight left across all of them, and, once some are used up, how many spools are left. The dashboard counts each spool. To add or take off spools later, change **Spools** when you edit it. Rollcall adds or takes off full spools of filament and logs that in the history.

![A spool card for an entry with two 1 kg spools](images/card-several-spools.png)

### 🛒 Adding more of a filament

**Add spool(s)** adds new sealed spools of a filament you already have, such as a new box of one you buy often. It's on the card of a used-up or archived spool (tick **Show empty spools** to see them), on every spool's page, and next to each filament under **Time to reorder**.

It asks only what changes from one purchase to the next: how many spools, the weight of each, the price, the date and the lot number. The filament, the empty spool weight, the shop and the currency come from the spool you started from.

For filament that came as a refill the button says **Add refill(s)**: the new entry is a refill too, for the same reusable spool and its empty weight.

Several spools stay one entry with a count. If you already have a sealed entry of that filament, the new spools join it without asking, so sealed stock of one filament stays one card: the entry you started from when it's sealed, otherwise your oldest sealed entry of it. Their price adds to that entry's. Opened spools stay entries of their own.

### 🔎 Find it

**Find it**, at the top of a spool's page and next to each filament under **Time to reorder**, is where to shop for more. It opens a short list, each in a new tab:

- **The product page**, when the filament was added from a link.
- **Maker's page**, the filament's page on its maker's own site, when Rollcall knows it. **this color** means it opens on your color; **choose the color there** means it opens the product. The pages come from the [Rollcall Filament Database](configuration.md#the-rollcall-filament-database), and go by the brand, material, product line and color, so a filament named differently from the catalog may have none.
- **Amazon**, searching for the brand, product line, material and color. Pick your country's Amazon under **Settings › General** (kept in this browser).
- **The maker's own store**, for makers with one Rollcall knows (Bambu Lab, Polymaker, eSun, Sunlu, Elegoo, Creality, Anycubic, Overture, Hatchbox, Prusa, Inland at Micro Center, and others).
- **The store you bought it from**, when it's one with a search page (Micro Center, Best Buy, Walmart, Target, Costco, Newegg, eBay, AliExpress, MatterHackers, 3DJake).
- **Compare prices**, on Google Shopping.

These are plain links: Rollcall sends nothing to the stores, and adds no affiliate tags.

![Find it on a spool's page: Amazon, the Bambu Lab store and Compare prices](images/find-it.png)

### 🛒 Time to reorder

**Time to reorder**, above the spool list, is your shopping list. A filament gets on it in three ways, and each line says why:

- **By count**: you have fewer spools left than you keep. Set **Keep at least** on the [spool page](#-the-spool-page), under **Filament**.
- **By use**: it runs out soon at the pace you use it, such as "about 9 days left at 32 g a day". Rollcall works out the grams a day from your prints, quick deducts and weigh-ins over the last 30 and 90 days, with the last 30 counting double. A filament you haven't used in the last 30 days isn't suggested this way.
- **By orders**: your confirmed and printing [orders](orders.md#the-filament-an-order-needs) still need more of it than you have, such as "orders need 640 g and 210 g is left". This needs the Shop turned on, and items with a filament and a sliced model.

How soon is "soon" is yours to set: **Warn me this many days ahead**, under **Settings › General › Reorder suggestions** (14 days to start with; each account has its own). Set it to 0 to go by the spool count and your orders only. The same place lists what you're using with how long each lasts, and the same for each material with all its colours together.

For a filament you don't want to buy again, select **Not this one** on its line (or **Don't suggest** in the settings, or on the spool page next to **Reorder**). It stays off the list for running out, and still shows when you set a count for it or your orders need it. **Suggest again** puts it back.

With a [notification](notifications.md#-notifications) channel that's told about low stock, you hear about each filament once when it gets on the list, and not again until you've restocked it and it runs low once more.

![A Discord message from Rollcall: time to reorder HATCHBOX PLA True Black, about 14 days left at 37.7 g a day](images/notify-discord.png)

### 🔁 Duplicates

When you save a sealed spool and you already have a sealed entry of the same filament, kind (spool or refill) and spool size, Rollcall asks whether to **Add to the existing entry** or **Keep separate**. A spool's page also lists your other entries like it, with **Merge into this one**. Merging makes one entry: the spools, weights and prices add up, the furthest status wins (an opened spool stays opened), and photos, humidity readings, custom field values and prints move over. The merged entries' weight history becomes one line, **Merged in 1 spool**, which has no Undo. Only sealed entries are offered, since an open spool is tracked by itself, and only the owner can merge. To merge several at once, select **Select** on the Spools page, select the entries, and then **Merge…**: they go into the oldest one, after a word on what that does. When some of the entries have a price and some don't, the spools with no price count at the average price of the others, gram for gram, so 5 spools at $20 and 4 with no price make $180 for 9. When the entries are priced in different currencies, the prices are converted to the currency of the entry that is kept (the oldest, when you merge with **Select**) at the latest [exchange rates](settings.md#-exchange-rates), and the line in the history says what was converted. Without a rate for one of the currencies, the merge is refused. An entry with no price has no currency to convert: when the priced entries are all in one currency, the merged entry takes that currency and needs no exchange rate, even when the kept entry, with no price, was in another. When they are in several, they are converted to the kept entry's currency, priced or not.

To track one spool of an entry by itself, such as the one you put on a reusable spool and in the dryer, use **Take one out** under **This spool**. It gets an entry of its own for the same filament: the spool in use, with what's left of it, or else a sealed one. The rest stay in their entry, sealed, with the weights and price shared out and a line in each weight history. Its label code, tags, photos and printer slots stay with the entry, and custom field values are copied. It keeps the entry's purchase date and the day the entry was added. Setting one spool of a sealed entry to **Open** or **Drying**, or picking an entry of several for a printer slot, takes one out by itself, and the page moves to the new entry. A spool's page lists your other entries of the same filament.

![A spool's page listing another entry of the same filament, with Merge into this one](images/duplicates.png)

[Link parser](link-parser.md) explains how a page is read.

### 🛒 From an order email

**Paste the order email** under **+ Add spool** adds everything you bought at once. Paste the email's text (Amazon, a maker's store and most shops work), and Rollcall reads each line that names a filament material, with the brand, color, weight, how many and the price it finds near it. A 2-pack counts as two spools at half the price each, and a store's own email (such as the Bambu Lab store's) gives its brand to items that don't name one.

Check each one, untick what isn't filament, pick a location and the day you bought them, and **Add** puts each in as one entry of sealed spools. Nothing in the email is sent anywhere else, and no AI is used.

### 📥 From another app

**Import a file** under **+ Add spool** adds spools from a CSV or JSON file: an export from Spoolman or OctoPrint's SpoolManager, a spools CSV downloaded from Rollcall, or a file of your own. With no spools yet, the Spools page shows an **Import a file** button too.

To add many spools at once, fill in a CSV file with the columns below, the same ones as the [download](settings.md#-export-spools), and choose it in **Import a file**:

| Column | Notes |
| --- | --- |
| `brand`, `material`, `color`, `initial_weight_g` | Required. `material` is a material's code, such as `PLA` or `PETG-CF`. One that isn't in the materials list yet, such as `PLA-WOOD`, is added to it |
| `product`, `color_hex`, `diameter_mm` | `color_hex` like `#1A2B3C`; `diameter_mm` 1.75 (the default), 2.85 or 3 |
| `finish`, `color_hexes`, `multi_color` | `finish` is `matte`, `glossy`, `silk`, `translucent`, `sparkle`, `glow`, `marble`, `wood` or `carbon`; left empty, Rollcall goes by the names, and `none` leaves it unset. `color_hexes` lists every color of a multi-color filament, separated by spaces (`#FF0000 #00FF00 #0000FF`), and then wins over `color_hex`. `multi_color` is `coextruded` (side by side) or `gradient` (changing along the spool). The download has these three as its last columns |
| `status`, `location` | `sealed` (the default), `active`, `drying`, `empty` or `archived`. A `drying` spool gets a [drying run](filament-care.md#-drying) in no dryer, for its filament's drying time and temperature. A location you don't have yet is created |
| `spool_count`, `remaining_weight_g`, `tare_weight_g` | `spool_count` is how many spools (1 by default); `initial_weight_g` and `remaining_weight_g` are totals across them. `remaining_weight_g` defaults to `initial_weight_g` |
| `refill` | `true` for a refill (filament without a spool of its own), `false` (the default) for a spool |
| `purchase_price`, `currency`, `purchase_date`, `vendor` | `purchase_date` like `2026-11-28`; `currency` like `USD` |
| `acquisition`, `discounted`, `discount_note` | `bought` (the default), `gift` or `other`; `discounted` is `true` or `false` |
| `label_code`, `lot_number`, `notes` | |

Column names don't care about case, and you can leave out any column that isn't required. Each row adds a new spool, so importing the same file twice adds the spools twice. If any row has a problem, nothing is added (no spools and none of the locations the file names), and the message lists the lines to fix. A label code can be on only one row, and not on a spool you already have.

**Import a file** also takes files from other inventory apps. Rollcall tells them apart by their columns, shows the first five spools as it reads them, and adds them when you choose **Add N spools**:

- **Spoolman**: the spools export, as CSV or JSON. Vendor, material, name, color (with multi-color ones), diameter, weights, empty spool weight, price, location, lot number and comment come across. What's left is the weight new less the weight used, and archived spools stay archived. Spoolman keeps no color names, so each spool gets the name of its color family, such as Black or Red.
- **OctoPrint's SpoolManager**: its CSV export. Its spool name becomes the product, its serial number goes in the notes, and dates and currency signs (€, $, £, ¥) are turned into Rollcall's.
- **Any other CSV or JSON file**: pick which of its columns holds the brand, material, color name, weight new and the rest. Rollcall guesses from the column names first. Without a status column, a spool with some used is active and one with none left is empty.

A spool needs a brand, material, color name and weight new; a file from Spoolman or SpoolManager without a vendor or color name gets `Generic` or `Unknown`. While any spool lacks one of these, **Add** stays off and Rollcall says how many do; match the columns, or fill them in in the file. The rows are then checked like a Rollcall file, so if any row has a problem, nothing is added.

![Import spools from a file with a Spoolman export picked: the first five of its six spools with brand, material, color, weight and status, and Add 6 spools](images/import-spools.png)

## 📉 Updating the weight

Each spool card has these buttons:

| Button | What it does |
| --- | --- |
| `−10g`, `−50g` | Subtract that amount. Set your own two amounts under **Settings › General**, **Quick deduct buttons** |
| `−…` | Subtract an amount you type |
| **Log print** | Subtract the grams that a print used |
| **Undo** | Reverse the last change |

Every change is written to the spool's history. Weighing a spool also marks it as checked, as a [stocktake](#-stocktake) does, since you had it in your hand.

Rollcall asks before a change uses a spool up. If you take more than is left, it says how much is left and offers **Take the rest**, which sets the spool to 0 g and marks it `empty`. Nothing changes until you confirm. An amount of more than the spool ever held (its full weight and a tenth over) is refused, since that is a slip such as `2500` for `25.00`.

For a print that used several filaments, select **Log print** and then **More than one filament? Log them together**. The form has a row for each filament, with its spool and grams, and **+ Another filament** adds a row. All of them are taken together as one print, or none are if something is wrong with one. **Log by hand** on the Prints page opens the same form.

### 📡 A scale that reads NFC tags

A scale you build (an ESP32 with a load cell and an NFC reader, say) can send its reading straight to Rollcall. Put the spool on it, and it sends what the spool's [NFC tag](labels-and-tags.md#-nfc-tags) holds with the weight:

```sh
curl -X POST https://rollcall.example.com/api/spools/scale \
  -H "Authorization: Bearer YOUR_TOKEN" -H "Content-Type: application/json" \
  -d '{"spool": "<what the tag holds>", "tag_uid": "04:A2:3B:4C:5D:6E:70", "weight_g": 1043.5}'
```

- `weight_g` is the reading with the spool on it. Rollcall takes off the empty spool's weight, as for **Weigh**, and logs a weigh-in "From the scale". The spool needs its empty weight set.
- `spool` is what the tag holds: an OpenSpool tag's JSON (or just its `rollcall_id`), a link tag's address, or the spool's label code.
- `tag_uid` is the tag's serial number. Send it with `spool` once, and Rollcall links the tag to that spool, so after that a reader that only sees serial numbers can send `tag_uid` alone. A tag linked on the spool page works too, and a spool can have several tags.
- The same reading again, within a gram, logs nothing, so the scale can send every few seconds. It still marks the spool checked, as a [stocktake](#-stocktake) does, at most once an hour. The answer has the spool and `changed`.
- Make an [API token](accounts.md#-api-tokens) under **Settings › Your account** for the scale. It needs **Read and write**, which is what a new token gets.

## 🛒 How you got a spool

Every spool records how you got it. You fill this in when you add the spool, or later on its page:

- **Acquired**: **Bought** (the default), **Gift**, or **Other**.
- **On**: the date you got it.
- **From**: the store, website, or person. Typing in it suggests the stores you've used before, then popular places to buy filament (Amazon, Bambu Lab, Micro Center, eSun, Hatchbox, MatterHackers and many more); any other name can be typed in, and is suggested from then on. When you add a spool from a link, this starts out as the link's site, such as `amazon.com`.
- **Price, if known**: leave it empty for gifts or when you don't remember.
- **Bought at a discount**: tick it and describe the deal, such as "Black Friday, 30% off". The spool page shows it next to the price.

## 🧵 The spool page

Select a spool's color name to open its page. It has:

![A spool's page: its weight and buttons, Status and Goes back to for a spool in a printer, and This spool with Last checked](images/spool-page.png)

- The same weight buttons, plus **Weigh** and **Set remaining**:
  - **Weigh**: enter what the scale shows for the whole spool. Rollcall subtracts the empty-spool weight and shows what's left before you save. It also says what it expects the scale to show (the filament it thinks is left plus the empty spool), so a wrong reading stands out. A reading under the empty spool's weight, or one that leaves nothing, gets a warning and has to be confirmed before the spool is marked `empty`. A reading of more than a full spool of that size weighs isn't saved; check it, or correct the net weight under **This spool** first. If the spool has no empty-spool weight yet, Weigh asks for it once and keeps it. For an entry with several spools, weigh the one in use; the others count as full.
  - **Set remaining**: type the remaining weight directly. Rollcall logs the difference as a correction.
- **Status** and **Location**, which save as soon as you pick one. For a spool loaded in a printer, **Location** shows the printer and slot, and the picker reads **Goes back to**: where **Back to shelf** puts it. A loaded spool with no location shows your Shelf there. If the location is full, Rollcall asks first (see [locations](#-locations-and-status)).
- The weight history, latest first, with **Undo** on the latest change and **Show all** for older ones.
- **This spool**: edit the status, location, the number of spools, whether it came as a spool or a refill, weights, how you got the spool, label code, lot number (which you can also enter when adding the spool), last drying date, and notes. The remaining weight only changes through the weight buttons, so the history stays complete.
- **Filament**: edit the brand, material (or add a new one), color name, colors, how several colors sit together, finish, diameter, temperatures, speeds, drying settings, TD value, and product page. Spools of the same product share these details, so the page tells you when a change affects more than one spool. When other entries share the filament, choose **All N spools** or **Only this spool**. Only this spool gives the spool a filament of its own with your changes, such as the one roll of a product that's matte, or moves it to one of yours that already has them, and the other spools keep the filament as it was. A new filament keeps the reorder level and tuned settings; its photos, barcodes, product page and remembered slicer presets stay with the other spools' filament. The spool's past prints and uses stay with the filament it had then, so the usage stats and reorder by use count them there. It needs a change to the brand, material, product, color, diameter or finish, since those are what make a filament another one; temperatures and the other details are the same for every spool of a filament.
- **Share this filament** or **Suggest a correction**, under the filament's details. See [Sharing a filament](#-sharing-a-filament).
- **Humidity**: hygrometer readings for this spool. See below.
- **Dry by**: for an open spool, when its material says it's due for drying, counted from when it was opened or last dried. Past that, the spool gets a **needs drying** tag; **Dried it today** starts the count again, and so does taking a spool out of the dryer: changing its status from **Drying** to anything else sets its last drying date to that moment, unless you set the date yourself. Admins set the days per material under **Settings › Materials**, along with the default temperatures, drying settings and density that new filaments start from.
- **Settings › Materials** is also where admins look after the list of materials, which every account shares. Anyone adds a material by using it on a spool; only admins add one there directly, rename it (its name, its code, and the **group** the dashboard's material filter files it under), or **Remove** it. A material can be removed only while no filament of any account uses it, and the list says how many do.
- **Abrasive**: carbon and glass fibre filaments wear out brass nozzles. They're marked from their material (change it under the filament's **Abrasive**), and Rollcall warns when one goes in a printer slot of a printer without **Hardened nozzle** ticked. A hardened nozzle item on the printer ticks it for you (see [printers](printers.md)).
- How many metres are left, worked out from the filament's density and diameter.
- **Slicer profile**: this filament as a profile for Bambu Studio or OrcaSlicer. See [slicer profiles](filament-care.md#-slicer-profiles).
- **Tuned settings**: what you've dialed in for this filament on each printer. See below.
- **Reorder**: the fewest spools of this filament you like to keep. When fewer are left (empty and archived spools don't count), the dashboard lists it under [**Time to reorder**](#-time-to-reorder), and a low stock notification says so. Under it is how long what you have lasts at the pace you use it.
- **Prices paid**: what you paid for this filament before, from your own spools of it with a price, used up and archived ones too. Spools priced 0 and gifts (**How you got it**) are left out, since nothing was paid for them. Each purchase gives a price per kg: what you paid over the kilos you got. An entry of several spools is one purchase, and stays one when you open its spools one by one. The table lists the date (the purchase date, or the day you added the spool if it has none), the price per kg, what you paid and whether it was discounted, newest first, with the lowest marked and the purchase of the spool you're on marked **This spool**. It shows the newest 10; **Show all** lists the rest. Above it, each currency has a small chart and its lowest, average and latest price per kg. The chart has a dot for each purchase, the lowest in green. Point at a dot or tap it to see its date and price per kg under the chart. With a keyboard, Tab to the chart and use the arrow keys (Home and End for the first and last). The average is by weight: all you paid over all the kilos you bought, so a big purchase counts for more than a small one. Currencies are never converted. With no priced spools it says **No prices yet**. Spools someone shares with you don't count, and the section isn't on their page.
- **Delete spool…** (**Delete entry…** for several spools): removes it and its history, after asking. To keep the history, set the status to `archived` instead.

![Prices paid on a spool's page: the lowest, average and latest price per kg, a chart with a dot for each purchase and one picked, and the table with the lowest marked and This spool](images/prices-paid.png)

The page has its own address, `/spools/<id>`, so you can bookmark it.

### 🎨 Colors that go with it

For a multi-color print, a spool's page lists your other spools in stock whose colors go with it, by the color wheel: the opposite color, the ones next to it, a three-way split and a split opposite. It only pairs spools that print together: the same material family (PLA with PLA+ and silk PLA, ABS with ASA), and not support materials. Black, white and greys go with anything, so they get no suggestions.

Near a holiday (two weeks before it, or all of Pride Month), a spool whose color is one of the holiday's also shows your spools of its other colors, such as green and gold next to a red in December, and which colors you don't have.

### 📸 Share images

**Share image** on a spool's page makes a picture of it, with its color, what's left and its tags; **Share your stock** on the Stats page makes one of everything you have in stock, with its colors, weight, worth and materials. A phone opens its share sheet; a computer saves the PNG.

### 🌍 Sharing a filament

When the [community catalog](#-adding-a-spool) doesn't have a filament, its page offers **Share this filament**. When the catalog has it with other values, such as other temperatures or another color, the page offers **Suggest a correction** instead. When the catalog has it the same, there's nothing to share, and neither shows.

![Suggest a correction under a filament's details](images/share-filament.png)

Either one opens a form on GitHub for the [Rollcall Filament Database](https://github.com/tronyx/rollcalldb) in a new tab, filled in from the filament: the brand, material, product line, color, temperatures, speeds, drying, density, TD value, spool size and source link. GitHub can't fill in the form's drop-down lists from a link, so the finish, whether it's abrasive and the multi-color type are listed under **Where the values came from** for you to pick. A correction lists only the values that differ. What you paid, your notes, lot numbers and the vendor are never filled in. The source link is, without anything after the page's address; if it points to the shop you bought from, remove it on the form. When Rollcall's AI read the filament's values, the form says so, so they get checked against the label.

Nothing is sent until you submit the form, which needs a GitHub account. The database checks it, and once it's accepted, it reaches every Rollcall's catalog with the database's next release. The database's [contributing guide](https://github.com/tronyx/rollcalldb/blob/main/.github/CONTRIBUTING.md) explains each field.

Only the spool's owner sees the links. Turn them off for your account under **Settings › General** (**Offer to share filaments**). An admin can point them at another copy of the database, or hide them for everyone, with `ROLLCALLDB_SHARE_REPO` (see [configuration](configuration.md#the-rollcall-filament-database)).

## 💾 The shelf and the printers

A spool is either **in a printer** or **on the shelf**. On the shelf means in no printer slot, wherever it is: sealed boxes and opened spools in a dry box alike. Filament only comes off a spool that's in a printer, so a print or a quick deduct never takes from a box of sealed spools.

- Every account has a **Shelf**: a top-level location of the shelf kind that Rollcall makes with the account. **Add spool** puts a new spool there (`POST /api/locations/shelf`); pick another location in the form if you like. Every move picker offers it. Make your dry boxes locations inside the Shelf to keep them together.
- You can rename the Shelf, but you can't delete it, put it inside another location or change its kind. Once it has another name, **Settings › Locations** tags it **the Shelf**, and the location pickers and filters show "(the Shelf)" after its name, so you can still tell which one it is. An account that already had a location of the shelf kind at the top level, or one named "Shelf", keeps that one as its Shelf. A Shelf known by its name keeps that name until you make it a top-level location of the shelf kind.
- A change that would make another location the Shelf is refused too, such as moving an older location of the shelf kind to the top, or deleting the location it sits in.
- **Printer slot**, in **Add spool**, loads a new spool straight into one of your printers' slots, and sets it to **Open**. As with **Load into printer**, it says which spool a taken slot already holds; that one goes back to the shelf.
- **Load into printer**, on a spool's card in place of the −10g and Log print buttons, and on a spool's page, picks a printer and its slot. When the slot already holds a spool, it says which one (that one goes back to the shelf) and the button reads **Swap it in**. From an entry of several spools, one goes in as its own entry and the rest stay on the shelf. **Weigh** beside it opens the weigh form on the spool's page.
- On the Printers page, choose **View details** on a printer's card to see **What's loaded**: each of its slots with the spool in it, which you can change right there. A connected printer reports its own slots (its AMS trays and external spool). For one that isn't connected, set **Filament slots** when you edit the printer (4 for an AMS, 5 for an MMU); without it, a printer has one slot for each tool.
- A spool in a printer shows the printer's name on its card, where a spool on the shelf shows its location. Hover over it for the slot.
- **Back to shelf** takes it out of its printer slot and puts it back where it lives: loading a spool leaves its location alone, so a spool from Dry box 1 goes back to Dry box 1. A spool with no location of its own, or one still at a printer's location from an older Rollcall, goes to the Shelf (`POST /api/spools/{id}/shelf`, with a `location_id` to put it somewhere else).
- A spool on the shelf offers **Load into printer** instead of **−10g**, **−50g**, a custom amount and **Log print**. **Weigh** and **Set remaining** work anywhere, for correcting a weight. Without any printers there are no slots, so this doesn't apply.
- A print from the slicer script only comes off a spool in that printer's slots (any printer's, before a printer reports it). When the filament it needs is only on the shelf, the print waits under **Needs a spool**, and its notification says what to check out and which printer to put it in.

![A spool card loading into a printer slot that already holds a spool](images/load-into-printer.png)

![What's loaded in a printer that isn't connected, with four filament slots](images/printer-slots.png)

Updating from an older Rollcall splits up an entry of several spools left in a printer slot, once: one spool per slot, as its own entry. An entry of several at a printer's location keeps one spool there and the rest go to the Shelf.

## 📍 Locations and status

A spool can have a storage location, such as a dry box or an AMS slot, and a status: `sealed`, `active`, `drying`, `empty`, or `archived`. Choosing **Drying** in the status list on a spool's page opens the [Dry dialog](filament-care.md#-drying), to pick the dryer and slot; cancel it and the status stays as it was.

In **Add spool**, choosing **Drying** asks for the dryer and its slot (the next free one unless you pick another). Drying starts once the spool is saved, at the drying temperature and for the drying time in the form; one left empty comes from the filament, or its material. When drying can't start, the spool is still saved and the dialog says why; start it from the spool's page. A new spool can only be loaded into a printer or dried when you add one spool, since each takes a slot of its own.

A location can sit inside another, such as a dry box on a shelf in the garage, and can say how many spools it holds. Pickers then show the whole path (`Garage › Top rack › Dry box A`) and how many spots are free, or **full**. Each roll counts, and empty and archived spools don't take a spot. Filtering the dashboard by a location includes the locations inside it.

Moving a spool into a location that is full asks what to do:

- **A location that holds one spool**, such as an AMS slot, with a spool in it: **Swap them** puts that spool where yours came from, and **Move it out to** sends it to a location you pick (or to no location). Both spools move in one step, so there is never a moment with two in the slot.
- **A shelf or box that is full**: Rollcall says how many it holds and how many are in it, and **Put it there anyway** moves the spool in.

Moving several spools at once asks the same way. A full location is never a hard stop, because the count can be off when a spool was used up without being logged.

### 📋 Stocktake

A stocktake finds the spools whose records no longer match the shelf. Select **Stocktake** at the top of the Spools page, or **Stocktake** beside a location under **Settings › Locations**.

1. Pick a location and select **Start**. Rollcall lists the spools it expects there and in the locations inside it. A spool loaded in a printer is at the printer, so it isn't listed, as with the **Location** filter. Spools in no location can't be counted this way: find them with **None** in the **Location** filter.
2. Mark each spool you see. Scan its NFC tag or QR label with **Scan tag** or **Scan**, or select **Seen** on its row. Both scanners stay open for the next spool until you close them. With the camera open, what the last scan found shows under the camera's view, errors in red. A spool scanned again says it was seen already. A barcode scanner works too. An entry of several spools shows how many it has: marking it seen checks the whole entry. To record what it weighs, select **Add weight** and type the scale's reading (or the grams left, if Rollcall doesn't know the empty spool's weight). The weight is optional. A weight that would use the spool up asks first, as on the spool's page.
3. A spool you scan that Rollcall keeps somewhere else shows under **Found here, kept elsewhere**, with where Rollcall has it. Select **Move it here** to move its record here and mark it seen. For a spool Rollcall has loaded in a printer, **Back to shelf here** takes it out of the printer: it goes back to its own location when that is here (or in a box here), else it comes here.
4. Select **Finish**. The summary lists the spools you saw and the ones you didn't, and any found here that you haven't moved. Each one you didn't see has **Move** (pick a place first), **Mark empty** and **Archive**. Nothing changes until you select one. A spool's name opens its page in a new tab, so the summary stays where it is.

![A stocktake of the Shelf: 4 of 11 seen, the others with Seen to tap, and a TPU spool Rollcall keeps in Dry Box 2 under Found here, kept elsewhere, with Move it here](images/stocktake.png)

The stocktake is kept while the browser tab is open, for up to 12 hours. Leave the page and come back, and it carries on where it was: the spools checked since it started count as seen. Opening a stocktake of another location while one isn't finished asks whether to carry on with the unfinished one or start the new one, which drops the unfinished one. **Start over** ends it, and **Done** ends it and goes back to the Spools page.

Each spool you mark seen gets the date it was last checked. Its page shows it as **Last checked** under **This spool**, or **Never** for a spool not checked yet. A spool not checked for 6 months shows **Not checked since** there instead, in amber, with the date it was last checked (or added, if it never was). Set 3, 6 or 12 months, or never, under **Settings › General**, **Flag spools not checked**. A view-only account can't do a stocktake.

### ⭐ Stars and changing several spools at once

The star on a spool's card or page marks the spools you use most, and **Starred only** above the list shows just those.

**Select** above the list lets you tap several spools, or **Select all** that the filters show, then move them to a location, set their status, star them, [dry them](filament-care.md#-drying), [merge them](#-duplicates), or delete them in one go. Each spool changes as it would on its own: opening one of a sealed entry of several takes it out into its own entry, and the changes are in the activity feed. A spool shared with you to view only is left as it is, and the bar says why. Choosing **Drying** in the status list opens the [Dry dialog](filament-care.md#-drying) for the selected spools instead of only changing their status.

## 📷 Photos

Add your own photos to a spool, to a filament, to a piece of equipment or an accessory, or to a print. Select **+ Add photos** and pick one or more JPEG, PNG, WebP, GIF, or AVIF images, up to 20 MB each. On a phone, you can take the photo right away. If the admin set a [storage limit](accounts.md#-accounts-and-signing-in), a photo that doesn't fit in what the spool's owner has left is refused.

- **Photos of this spool**, on the spool page: the label, the box, a print you made with it.
- **Filament photos**, on the spool page too: shared by every spool of that filament, so add a swatch or a benchy once.
- **Equipment and accessories**: edit an item to add photos. The first one shows on its card.
- **Prints**: **Add photos** under a print on the Prints page keeps how it came out. See [prints](prints.md#-projects-and-failed-prints).

Select a photo to see it larger, add a caption, go to the next one with the arrow keys, or delete it. Deleting a spool, an item or a print deletes its photos too. Photos are saved as files in the `UPLOAD_DIR` folder (see [Configuration](configuration.md)), so include that folder in your [backups](docker.md#-backups).

## 🕑 Activity

The **Activity** page (on a phone or tablet, under **More**; `g a`) lists who added, changed, moved, weighed, printed with, merged, took a spool out of or deleted what, newest first and grouped by day. It covers your inventory, what you did in someone else's, and the spools in locations shared with you, so you can see what a housemate took from the shared dry box. Prints a connected printer logs show as **A printer**. **You** and **Others** narrow it down, and **Show older** pages back.

![The Activity page: prints logged, the weights they took off each spool, and spools changed](images/activity.png)

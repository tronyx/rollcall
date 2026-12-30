# 🧰 Printers

[← Usage](usage.md) · [All documentation](README.md)

## 🧰 Printers and equipment

Select **Printers** in the bar at the top for your printers and everything else besides filament.

**Printers** come first. Select **+ Add printer** and give it a name, and optionally the model, nozzle size, how many **filament slots** it has (4 with an AMS, 5 with an MMU, for loading spools when Rollcall isn't connected to it), its **Build volume** in mm (width, depth and height: all three or none, so a [model's page](models.md#-model-library) can say which printers it fits on), and notes. For a printer with a nozzle on each tool (an IDEX printer or a tool changer), **+ Add a nozzle for a second tool** adds one for T1, and so on; the first nozzle is then tool T0's. Pick one as the default. Each printer shows how many items it has. Select a printer to see only its items; **+ Add for** and the printer's name then adds the new item for that printer. Select it again, **All printers**, **× Show all**, or click beside the printer cards to see everything again. Deleting a printer keeps its items, which then count for any printer, and deletes its [tuned settings](filament-care.md#-tuned-settings). Each printer lists the spools loaded in it, and **View details** on its card shows **What's loaded**, slot by slot, where you can load a spool or take one out (see [the shelf and the printers](spools.md#-the-shelf-and-the-printers)).

A connected printer's card shows what it's doing. While it prints, a ring around its picture fills, and a panel gives the file, how far it got, the layer, the time left and when it will be done. Chips show the nozzle, bed and chamber temperatures, and each filament slot is a spool ring that fills to how much is left, with the slot in use outlined. An idle printer shows how its last print ended, where the printer says, and an offline one is greyed out and says why.

**View details** on a printer's card opens a pop-up with a larger view of it, above its connection and maintenance. While a connected printer prints, a banner gives the print's elapsed time, time left, when it will be done, the layer, the speed and any faults. Around the printer's picture are its temperatures and the filament in use, and below it is every slot, with each AMS unit's humidity and temperature. Units sit side by side, so several one-slot units, such as AMS HT, fill a row. For many Bambu Lab printers and the Snapmaker U1, the pop-up shows the maker's photo of the printer in place of the drawing. To show your own photo there and on the card, add one under **Picture** when you edit the printer (see **Pictures of printers and dryers** below). Select a slot to see its filament, colour and amount left, and the Rollcall spool in it. The pop-up refreshes every 5 seconds while that printer prints, and every 10 otherwise. What a printer doesn't report isn't shown: OctoPrint and Prusa printers don't report layers, and only Bambu Lab printers say which slot is in use.

**Dryers** come after the printers, and are described [below](#-dryers).

Below them are your items:

- **Equipment**: nozzles, hotends, AMS units, enclosures, cameras, and upgrades. Dryers are kept [separately](#-dryers).
- **Accessories**: build plates, tools, spare parts, glue, and other supplies.

**+ Add item** and **Edit** open a form over the page, so the list stays where it was. Each item has a kind, a name, a brand, a model or part number, a printer (or **Any printer, or none**), a quantity, **Keep at least** (see [Running low](#-running-low)), and how you got it, the same way as a spool.

For an item with a printer, **Where is it?** says whether it's **on the printer now** or **a spare, or just fits it**. The item's card then reads "On X1C now" or "For X1C", and each printer lists what is on it. A nozzle or hotend also has a **Nozzle size**, and a build plate a **Plate surface** such as Textured PEI; both show on the card and with the printer. A nozzle can also say whether it's **Hardened**. When a nozzle that says is on a printer, it sets the printer's nozzle size and **Hardened nozzle**, so the abrasive warning goes by what's fitted; the printer's own checkbox then names that nozzle and can't be changed there. Fitting a brass nozzle in its place turns **Hardened nozzle** off again. Brands are shared with filament, so typing "bambu lab" matches "Bambu Lab".

![The printers and equipment page: a printer printing at 64% with 1 task due, a second printing at 23%, a third showing its last print finished, the dryers, a notice that 1 item is running low, and a nozzle marked Running low with 1 left, keep 3 and Used one](images/equipment.png)

Filter the list with the **All**, **Equipment**, and **Accessories** tabs, by brand, and by printer. **Not tied to a printer** shows items for any printer.

When something wears out or you give it away, edit it and tick **Retired**. Retired items are hidden unless you tick **Show retired**.

### 🖼️ Pictures of printers and dryers

Each printer and dryer card shows a picture. Rollcall has its own drawings of many printers and dryers. When you type in **Model**, the list offers the models it has drawings for, such as Bambu Lab, Prusa, Creality, Elegoo, Anycubic, Flashforge, QIDI, Sovol and Snapmaker printers, and Sunlu, Creality, Comgrow, Elegoo, Flashforge, Sovol, Polymaker and eSUN dryers. A model it doesn't know gets a general drawing, by its kind where the name says one, such as IDEX or dry box.

For some printers, the **View details** pop-up shows the maker's own product photo in place of the drawing. The card keeps the drawing. For now, these are the Bambu Lab A1, A1 mini, A2L, H2C, H2D, H2S, H3C, P1S, P2S, P3C, X1 Carbon and X2D, and the Snapmaker U1.

To use your own picture, edit the printer or dryer. Under **Picture**:

- **Upload** takes a JPEG, PNG, WebP, GIF or AVIF file of up to 20 MB.
- **From a link** takes a link to a picture, or to a product page that has one. Rollcall fetches the picture once and keeps it. If the page is blocked or has no picture, it says so, and the old picture stays.
- **Remove** deletes your picture, and the drawing shows again.

A new picture replaces the old one. A new printer or dryer gets its picture after you save it. Deleting a printer or dryer deletes its picture.

### 🔥 Dryers

**Dryers** is its own section on the page, after Printers. Select **+ Add dryer** and give it a name, optionally the model, how many **slots** it has (1 to 32, one for each spool it holds), and notes. Typing a name or kind such as "filament dryer" in the equipment form shows a hint to use **+ Add dryer** instead.

Each dryer card lists the spools drying in it, with their colours, as a printer card lists what's loaded. Select a dryer to see **What's drying**, slot by slot. Select it again, or click beside the cards, to put it away. A full slot shows the spool, the temperature, a live countdown, and **End now**. The countdown follows the server's clock, so a device whose own clock is wrong still counts right. An empty slot has **Dry a spool here**: pick a spool, and the Dry dialog opens with that dryer and slot. See [Drying](filament-care.md#-drying).

![A dryer with four slots under Dryers: two spools drying, each with its temperature, the time left and End now, and two empty slots with Dry a spool here](images/dryers.png)

You can't set a dryer's slots below a slot that's in use, and you can't delete a dryer while spools are drying in it. Deleting one keeps the drying history, which still names it.

When you upgrade from an earlier version, each equipment item that a drying run used becomes a dryer, with the same name, model and notes, and as many slots as spools were drying in it at the time (at least 1). The equipment item is then deleted, and its price, purchase details and photos aren't kept. Restoring a backup made before this version does the same.

### 🔧 Wear and when to replace

For an item that is **on the printer now**, Rollcall counts what it has been through: the hours and the grams of every print logged for that printer while the item was on it, with abrasive filament (carbon or glass fibre, glow, metal filled) counted on its own as well. The card shows the totals, such as "212 h · 3,400 g · 600 g abrasive". Taking the item off the printer, or moving it to another one, ends the count there; the prints of each stay are counted once. Prints with no printer don't count for any item.

**Edit** an item to see **Wear** under the form:

- **Replace after**: up to three limits, in hours, in grams, and in grams of abrasive filament. Leave one empty for no limit. A bar on the card shows how close the item is, and at a limit it gets a **Due for replacement** badge. With **Maintenance due** ticked on a [notification](notifications.md#-notifications) channel you're told once.
- **On the printer since**: when it went on. For items you already had on a printer this starts as the day you added them, so set it back if the nozzle has been in longer and its earlier prints should count.
- **Replaced it: reset counters** starts the count from zero, for when you fit a new one and keep the same entry. It also writes "Replaced Brass 0.4" in the [maintenance](#-maintenance) log of the printer the item is on, or is for, so you can see when it was last replaced.

### 🪛 Maintenance

Choose **View details** on a printer's card to see its **Maintenance** section, under the printer's connection. It holds jobs that come round, like "Lubricate the Z rods every 200 h", and a log of what was done.

- **+ Add task**: give it a name, and **Every (print hours)**, **Every (days)**, or both. With both it's due at whichever comes first. Print hours are the hours of every print logged for the printer, the same ones [wear](#-wear-and-when-to-replace) counts.
- Each task reads like "every 200 h or 90 days · 143 h / 40 days since". It counts from the last time it was done, or from when you added it. At 90% of an interval it's **Due soon**, and at the interval it's **Due**. The printer's card then shows "1 task due".
- **Done** writes the task in the log with today's date, and the task counts from zero again.
- **+ Add entry** writes anything else in the log, like "Replaced the belt". Leave **When** empty for now, or set the date it was done.
- The log lists everything newest first: tasks done, parts replaced and your own entries. **Delete** takes back an entry written by mistake. A task then counts from the entry before it.

![A printer's Maintenance section: three tasks, one Due and one Due soon, each with Done, and the log of tasks done, a part replaced and an entry of your own](images/printer-maintenance.png)

Deleting a task keeps its entries in the log, with the task's name. Deleting an item keeps its "Replaced" entries too. Deleting the printer deletes its tasks and its log.

With **Maintenance due** ticked on a [notification](notifications.md#-notifications) channel, you're told once when a task comes due. You're told again after you mark it done and it comes due again. A view-only account sees the tasks and the log but can't change them.

### 📉 Running low

Give a nozzle, a plate or another spare a **Keep at least** to be warned before you run out. When you have fewer than that, the card gets a **Running low** badge and reads "2 left, keep 3". Leave it empty for no minimum. Retired items are never low.

A card with a minimum has a **Used one** button. Select it when you swap one in: the quantity goes down by one, and never below 0. You can still change the quantity in the form, for example when you restock.

When anything is low, a notice above the list says how many items are running low. It counts only what the list would show with the tab, printer and other filters you've picked. Select it to show only those, and again to show all. The address keeps this filter, so a link or a reload keeps it too, and a link to the page without it (such as **Printers** in the menu) shows everything again.

With **Nozzles, plates or other spares running low** ticked on a [notification](notifications.md#-notifications) channel, you're told when an item goes under its minimum. You're told again only after it has been back at its minimum. It's off until you tick it, and an item that was already low when you ticked it is told the next time it goes under.

### 💻 Wall view

**Wall view** on the Printers page (or `g` then `w`) is a dark, full-screen page for a tablet or screen by your printers. Each connected printer shows whether it's connected and what it's printing, with a progress bar, and each of its filament slots shows the spool in it: its color, name, grams left, and **low**, **needs drying** and **abrasive · no hardened nozzle** tags. If you have dryers, they show after the printers, also when no printer is connected yet. A dryer with nothing in it says **Nothing drying**. One that is drying says how many of its slots are in use, and shows each slot's spool, with its color, name and grams left, or **Empty**. A dryer shows the temperature, how long it has been drying and the time left, with a progress bar when the dry has a planned time, or **Until stopped** when it hasn't. Spools that went in at different times or with different settings each show their own. A dry whose time is up turns green and says **Done** until it ends, which Rollcall does by itself within a minute. The times follow the server's clock, so a tablet whose own clock is wrong still counts right. It refreshes by itself every 15 seconds and right after a change, keeps the screen awake where the browser allows it, and **Full screen** hides the browser's bars. Select a spool to open it.

![The wall view on a tablet: three connected printers, one printing at 62% with its progress bar, each slot with its spool and grams left, then Dryers: a FilaDryer S4 at 55°C, drying for 3 h 10 min with 4 h 49 min left and a progress bar, two spools in it and two slots Empty, and a PolyDryer at 50°C drying Until stopped](images/wall.png)

## 🔌 Spoolman API

Klipper printers and the Snapmaker U1 with the community [Extended Firmware](https://github.com/paxx12/SnapmakerU1) can track filament with [Spoolman](https://github.com/Donkie/Spoolman). Rollcall answers the part of Spoolman's API they use, so they can use Rollcall in its place: Moonraker takes the filament each print uses off the spool you picked in Mainsail or Fluidd, and the U1 links its NFC cards to your spools. The [SpoolPainter](https://github.com/ni4223/SpoolPainter) Android app can use it too, to write NFC tags for your spools, and so can [SpoolSense](https://github.com/SpoolSense) (its iPhone app, NFC scanner and middleware), to find your spools by their tags.

### Setting it up

1. Under **Settings › Apps and printers**, pick what the address is **For** (it decides the setup steps shown), give it a name, such as the printer's (it's only a label for your list, not the printer's IP), and choose **Make an address**. Copy the address it shows: it has a secret in it and isn't shown again. **Setup steps** beside an address shows its steps again later. It looks like `https://rollcall.example.com/spoolman/rcsm_…`, with your base path in it if Rollcall has one.

   ![Settings › Apps and printers: an address just made, with Copy address and its setup steps](images/spoolman-api-settings.png)

2. **Klipper (Moonraker)**: add this to `moonraker.conf` and restart Moonraker:

   ```ini
   [spoolman]
   server: https://rollcall.example.com/spoolman/rcsm_…
   sync_rate: 5
   ```

   Mainsail and Fluidd then show a Spoolman panel with your Rollcall spools. Pick the spool that's loaded, and Moonraker reports what the printer pushes through every few seconds while it prints.
3. **Snapmaker U1 (Extended Firmware)**: in the firmware's settings, under **Integrations**, set **Spoolman Integration** to **Enabled** and paste the address as the **Spoolman URL**. The firmware checks the address and restarts Klipper and Moonraker. Either tag store works: the default (`card_uids`), or Spoolman's native tags.
4. **SpoolPainter**: paste the address as its Spoolman server. It then lists your spools, and a tag it writes for one is linked to that spool in Rollcall. Add new spools in Rollcall: SpoolPainter can't make them here.
5. **SpoolSense**: paste the address as the Spoolman URL in the SpoolSense app's settings, or as the Spoolman server in the middleware's `config.yaml`. It finds your spools by their NFC tags and can link a new tag to one. Add new spools in Rollcall: the scanner can't make them here. The SpoolSense app isn't open source and hasn't been tried with Rollcall yet, so please [report](https://github.com/tronyx/rollcall/issues) anything that doesn't work.

The printer or app has to reach Rollcall at that address. Over the internet, use HTTPS: the address is all the printer needs to act as your account here.

### What it does

- **Spools**: the printer sees your spools and the ones shared with you, with their filament, brand, color, temperatures and weights in Spoolman's shape. Used-up and archived spools count as Spoolman's archived ones, so they're left out unless a client asks for them. An entry of several spools shows as one spool with their totals.
- **Filaments and brands**: an app can list your filaments and those of the spools shared with you, with their brands, as Spoolman's filaments and vendors. A filament stays listed after its last spool is gone, as in Spoolman.
- **Numbers**: Spoolman numbers its spools, so Rollcall gives each spool, filament and brand a number the first time the API is used, in the order they were added. A number stays with its spool and isn't given again after the spool is deleted, so a printer never ends up with the wrong spool. Backups keep the numbers.
- **Filament used**: Moonraker's reports, in millimetres, are turned into grams with the filament's diameter and density (1.24 g/cm³, PLA's, when the filament and its material have none) and taken off the spool, never below 0; at 0 the spool is used up. Reports up to 15 minutes apart make one line in the spool's history, noted "Used by a printer, as it reported through the Spoolman API", and they count in your usage stats.
- **NFC tags**: a spool's [NFC tags](labels-and-tags.md#-nfc-tags) come three ways, so each client finds the one it reads: as the U1's `card_uids` list, as SpoolSense's `nfc_id`, and as Spoolman 0.27's native `tags`. Rollcall says it's Spoolman 0.27.1. `nfc_id` holds one tag, the newest, so the SpoolSense scanner finds a spool with several tags only by its newest; apps that read the native `tags`, and the U1, see them all. A tagged spool's `nfc_link` reads `user`, so the scanner never archives it or points it at another tag on its own.
- **Linking a tag**: when the U1, SpoolPainter or SpoolSense links a tag to a spool (by `card_uids`, `nfc_id` or a native tag), the tag's serial number becomes one of that spool's NFC tags, and **Scan tag** in Rollcall finds it too. Through `card_uids` or `nfc_id`, a tag already on another of the owner's spools moves; a native tag link answers that another spool has it, as Spoolman does, so the app can ask first. A tag on a spool you can't change stays where it is, and the printer or app is told no. Unlinking it takes it off, and an empty `nfc_id` takes off the newest. A spool has at most 20 tags. Rollcall doesn't keep a tag's format.
- **Who can do what**: the address acts as the account that made it, with that account's access to shared spools. A spool shared with you to view can't be used or tagged from the printer. A view-only account can't make an address, but can delete the ones it made before (signed in with its password).

### Counted once

If Rollcall is also [connected to the printer](prints.md#-straight-from-a-klipper-printer) (Printers › Connection, turned on), Rollcall logs that printer's prints itself. Then the Spoolman reports for a spool loaded in one of that printer's slots are left out, so the filament isn't taken twice: **Rollcall's own print log wins**. A spool that's not in a slot of a printer Rollcall is connected to is charged from the reports. If you want Moonraker's reports to count instead, turn off Rollcall's connection to the printer.

### Not supported

- Adding, changing or deleting filaments, brands and spools from the printer, Mainsail, Fluidd or an app (Spoolman's `POST`, `PATCH` and `DELETE` on `/filament`, `/vendor` and `/spool`, apart from a spool's NFC tags). Do that in Rollcall; the API answers that it can't. The U1's filament app, SpoolPainter and the SpoolSense scanner can't create spools here.
- NFC tags on a filament rather than a spool, and Spoolman 0.27's tag scan relay (`/tag/scan`).
- Locations, exports, backups and other settings than the currency.
- Live updates: the WebSocket stays open, as Moonraker needs, but sends no events, so Mainsail and Fluidd see a change made in Rollcall when they next load the list.
- Spoolman's Home Assistant integration. Use Rollcall's own [Home Assistant sensors](notifications.md#-home-assistant-sensors) instead.

### Keeping it safe

- Each address works only for this API, and Rollcall's API tokens don't work here. Make one address per printer or app, so you can delete one without the others.
- **Delete** under **Settings › Apps and printers** stops an address straight away, and changing your password stops them all. An open WebSocket is closed within a minute.
- **It lasts** sets a lifetime when you make an address: 7 days, 30 days, 90 days or a year. After its last day the address is refused, as a deleted one is, and the list marks it **Expired**. Make a new one for the printer. The list also shows when each address was last used, so you can spot one that's no longer in use.
- After 10 requests with a wrong address in 15 minutes from one place, more wrong ones from there are refused for a while, as with signing in. Requests with a right address always go through, so a printer left with a deleted address doesn't stop the others beside it.
- Rollcall leaves the secret part of the address out of its log. A reverse proxy in front of Rollcall writes the whole address in its own access log unless told not to. In nginx, for example, log the address with the secret cut out:

  ```nginx
  map $request_uri $rollcall_uri {
      ~^(?<start>.*/spoolman/)[^/]+(?<rest>.*)$ $start***$rest;
      default $request_uri;
  }
  log_format rollcall '$remote_addr [$time_local] "$request_method $rollcall_uri" $status';
  access_log /var/log/nginx/rollcall.log rollcall;
  ```

# 🧰 Printers

[← Usage](usage.md) · [All documentation](README.md)

## 🧰 Printers and equipment

Select **Printers** in the bar at the top for your printers and everything else besides filament.

**Printers** come first. Select **+ Add printer** and give it a name, and optionally the model, nozzle size, how many **filament slots** it has (4 with an AMS, 5 with an MMU, for loading spools when Rollcall isn't connected to it), its **Build volume** in mm (width, depth and height: all three or none, so a [model's page](models.md#-model-library) can say which printers it fits on), and notes. For a printer with a nozzle on each tool (an IDEX printer or a tool changer), **+ Add a nozzle for a second tool** adds one for T1, and so on; the first nozzle is then tool T0's. Pick one as the default. Each printer shows how many items it has. Select a printer to see only its items; **+ Add** then adds the new item for that printer. Select it again, **All printers**, or **× Show all** to see everything again. Deleting a printer keeps its items, which then count for any printer, and deletes its [tuned settings](filament-care.md#-tuned-settings). Each printer lists the spools loaded in it, and selecting it shows **What's loaded**, slot by slot, where you can load a spool or take one out (see [the shelf and the printers](spools.md#-the-shelf-and-the-printers)).

Below the printers are your items:

- **Equipment**: nozzles, hotends, AMS units, dryers, enclosures, cameras, and upgrades.
- **Accessories**: build plates, tools, spare parts, glue, and other supplies.

**+ Add item** and **Edit** open a form over the page, so the list stays where it was. Each item has a kind, a name, a brand, a model or part number, a printer (or **Any printer**), a quantity, and how you got it, the same way as a spool.

For an item with a printer, **Where is it?** says whether it's **on the printer now** or **a spare, or just fits it**. The item's card then reads "On X1C now" or "For X1C", and each printer lists what is on it. A nozzle or hotend also has a **Nozzle size**, and a build plate a **Plate surface** such as Textured PEI; both show on the card and with the printer. A nozzle can also say whether it's **Hardened**. When a nozzle that says is on a printer, it sets the printer's nozzle size and **Hardened nozzle**, so the abrasive warning goes by what's fitted; the printer's own checkbox then names that nozzle and can't be changed there. Fitting a brass nozzle in its place turns **Hardened nozzle** off again. Brands are shared with filament, so typing "bambu lab" matches "Bambu Lab".

![The printers and equipment page, showing one printer's items](images/equipment.png)

Filter the list with the **All**, **Equipment**, and **Accessories** tabs, by brand, and by printer. **Not tied to a printer** shows items for any printer.

When something wears out or you give it away, edit it and tick **Retired**. Retired items are hidden unless you tick **Show retired**.

### 🔧 Wear and when to replace

For an item that is **on the printer now**, Rollcall counts what it has been through: the hours and the grams of every print logged for that printer while the item was on it, with abrasive filament (carbon or glass fibre, glow, metal filled) counted on its own as well. The card shows the totals, such as "212 h · 3,400 g · 600 g abrasive". Taking the item off the printer, or moving it to another one, ends the count there; the prints of each stay are counted once. Prints with no printer don't count for any item.

**Edit** an item to see **Wear** under the form:

- **Replace after**: up to three limits, in hours, in grams, and in grams of abrasive filament. Leave one empty for no limit. A bar on the card shows how close the item is, and at a limit it gets a **Due for replacement** badge. With **Nozzle, plate or other item due for replacement** ticked on a [notification](notifications.md#-notifications) channel you're told once.
- **On the printer since**: when it went on. For items you already had on a printer this starts as the day you added them, so set it back if the nozzle has been in longer and its earlier prints should count.
- **Replaced it: reset counters** starts the count from zero, for when you fit a new one and keep the same entry.

### 💻 Wall view

**Wall view** on the Printers page (or `g` then `w`) is a dark, full-screen page for a tablet or screen by your printers. Each connected printer shows whether it's connected and what it's printing, with a progress bar, and each of its filament slots shows the spool in it: its color, name, grams left, and **low**, **needs drying** and **abrasive · no hardened nozzle** tags. It refreshes by itself every 15 seconds and right after a change, keeps the screen awake where the browser allows it, and **Full screen** hides the browser's bars. Select a spool to open it.

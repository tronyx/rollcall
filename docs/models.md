# 🧊 Models

[← Usage](usage.md) · [All documentation](README.md)

## 🧊 Model library

The **Models** page (`g m`) keeps your STL, 3MF, OBJ and STEP files.

![The Models page, with filters by tag, file type, printer and nozzle over a grid of model pictures](images/models.png)

**Add models** (or drop files on the page) uploads them. Each file becomes a model of its own, or tick **These are parts of one model** to keep them together. A ZIP becomes one model with every model file in it, keeping its folders; other files in it are left out, but a picture in it becomes the model's picture. If the admin set a [storage limit](accounts.md#-accounts-and-signing-in), an upload that doesn't fit in what you have left is refused, and a ZIP counts by what comes out of it.

If an upload repeats a model you already have, with a file of the same contents or the same name, Rollcall asks what to do before it keeps anything:

- **Add as new model** keeps both, under a free name such as "Benchy (2)" that you can change.
- **Replace** puts the new files in place of that model's, and deletes its old ones. The model keeps its name, picture, designer, tags, notes, parts and prints, so use it for a new version of a file. A model from the library folder can't be replaced this way: change its files in the folder and scan again.
- **Cancel this upload** keeps nothing. When you upload several files, the others go on as usual.

Scripts that upload through the API aren't asked. They send `duplicates=ask` to get a `409` that lists the models it repeats and a free name, `duplicates=replace` with `replace=<model id>` to replace one, or nothing to always add a new model.

An admin can also keep models in a folder and **Scan library folder**. Rollcall reads the folder `LIBRARY_DIR` points to (in Docker, mount it at `/app/library`, read-only if you like) and leaves the files where they are:

- A model file at the top of the folder is a model.
- A folder with model files in it is one model, with every model file under it, named for the folder.
- A folder without model files of its own, like a folder per designer, holds models: each folder in it is looked at the same way.
- Folders called `STL`, `3MF`, `Files`, `Parts`, `Plates`, `Supported` and the like are always parts of the model above them.

A scan runs in the background: the page shows how far it is and what it found, and you can go on working, leave the page or close the tab while it runs. **Cancel** stops it after the model it is reading; what it added so far stays. Scanning again adds new files and drops the ones that are gone. A file you rename or move keeps its place in its model, and so do the links between it and your prints: Rollcall finds it by its contents. Renaming or moving a model's folder keeps the model too, with its name, picture, tags, notes and prints. Deleting a scanned model takes it out of Rollcall only, so a scan adds it back unless you move its files.

A model's page shows its files in 3D: drag to turn, pinch or scroll to zoom, and **Show in 3D** on another file to look at that one. Files over 40 MB wait for **Show in 3D**. STEP files download but can't be shown. Each model gets a picture: the one a slicer saved in a 3MF, otherwise one Rollcall draws from its first file. **Use as picture** saves the 3D view as it is, and **Upload a picture** takes a photo of the print.

A sliced 3MF (saved from Bambu Studio or OrcaSlicer after slicing) shows what each plate takes: grams, the slicer's time and the materials. One never sliced says **Not sliced** with its plates and materials. When the slicer saved a picture of each plate in the 3MF, as Bambu Studio and OrcaSlicer do, the pictures show under the file; select one to see it full size. A 3MF from Bambu Studio, OrcaSlicer or PrusaSlicer also says what it was set up to print on: the printer, the nozzle, the layer height and the build plate.

Above a model's files is its size, in mm: the largest width, depth and height among its files, measured from its STL, OBJ and 3MF files (a 3MF's parts as they're placed on the plate). Give your printers a **Build volume** on the Printers page, and the line also says which printers the model fits on and which it's too big for. A part may be turned on the plate, but not tipped over.

**What it takes** on a model's page lists each filament it needs, by material and color, with the grams, and whether you have it:

- It reads a sliced 3MF, all plates added up or one plate, or failing that the model's last print. Pick which above the list when there's more than one.
- A 3MF project saved without slicing (as most MakerWorld downloads are) still lists the filaments it's set to print with, plate by plate, including colors painted onto the model, and whether you have them. It can't say how much without slicing: slice it, save it, and upload it again with **Replace** for the grams and cost.
- **✓** names the spool in stock that matches the material and color (within a few shades), and how much is left. **Only … left** means you have that color but not enough; **None in stock** means you have none.
- The cost comes from that spool's price per gram. When no spool of that color has a price, it's **≈** your average price for that material. Spools without a price leave their filament out.
- Below the list: the filament's grams and cost, the **Electricity** it takes (kWh over the slicer's time, or the print's, at your printer's watts and rate per kWh), and the **Total**. **Power for printer** picks whose watts to use when you have more than one. The grams and time come from the file, which was sliced for one printer; slice it for another and add that 3MF to compare.
- Without a sliced 3MF or a print, it says what to add.

**Open in** under an STL, 3MF or OBJ file hands it to the slicer on this computer through a link that works for 15 minutes, so the slicer can fetch it without signing in. The button opens the slicer you used last in this browser; the arrow beside it lists the others: Bambu Studio, OrcaSlicer (and Anycubic Slicer Next), UltiMaker Cura, ElegooSlicer, Snapmaker Orca, Creality Print and QIDI Studio. Bambu Studio and QIDI Studio may ask whether to trust the link. PrusaSlicer only opens links from Printables, so **Download for PrusaSlicer** downloads the file to open in it.

![A model's page: its file in 3D; its size and the printers it fits; a 3MF's print setup, plate pictures and Open in button; Add to queue; and What it takes with the spool for each color and what a print costs](images/model-page.png)

**Price it** next to What it takes opens the price calculator with that model.

## 🧾 Pricing a print

**Price calculator**, in the Shop's menu, works out what a print costs to make and what to charge for it. Pick a model and it fills in each filament's grams and its price per kg (from a matching spool in stock) and the print time, the same way What it takes does; pick a plate or the last print when there's more than one. Or leave the model empty and pick each filament yourself: the filament fields are spool pickers you can type in to search, by brand, material, color or label, and picking a spool fills in its price per kg from what you paid. Pick **Not from my spools** to type a price instead.

- **The print**: the filaments for one plate, the time, how many pieces a plate holds and how many plates the order takes.
- **Printer and electricity**: the printer's watts and your rate per kWh come from the printer and Settings. Its wear is the printer's price over the hours it lasts, plus upkeep per hour for nozzles, plates and repairs.
- **Your time and failed prints**: minutes of preparing and finishing per plate at your hourly rate, and the share of prints that fail. A failed print's filament, power and wear are paid for by the ones that work.
- **Extras, fees and profit**: packaging, postage and the like for the whole order; marketplace fees and profit as shares of the price; then sales tax or VAT on top.

The price is the cost to make divided by what's left after fees and profit (30% profit on a $10 cost is $14.29, so profit really is 30% of the price). The result shows the price for the order and for each piece, with every part of it. Your rates (everything except the print itself) are kept in this browser; **Reset rates** puts back the defaults.

![The price calculator: filament, electricity, printer wear, time, failed prints, cost to make, fees, profit and the price](images/price-calculator.png)

Prints are linked to a model by name: a print called `Benchy_plate_1` from the slicer or a printer goes with the model, or the model file, called Benchy, when only one matches. Pick a model for any print on the Prints page. The model's page then says how many times it was printed and lists its prints, and **Surprise me** on the Models page opens a random model from the list when you can't decide what to print.

**Edit** sets the name, designer, where it's from, license, tags, notes, and **Part of**, for a part or remix of another model, which then lists it. **Download all** gets every file in one ZIP. **Add to queue** puts the model at the bottom of the [print queue](prints.md#-the-print-queue), one copy of every plate; the button then reads **In the queue** and leads there.

On the Models page, search names, file names, tags and notes, filter by tag, designer, license, file type, printer or nozzle, and sort by name, newest, oldest or largest. The printer and nozzle come from what each 3MF was set up for in the slicer. **Duplicates** lists files that are in your library more than once. **Select** picks models to tag, give a designer or license, or delete together.

Uploaded model files are in [backups](docker.md#-backups). Files in the library folder aren't, so back that folder up yourself.

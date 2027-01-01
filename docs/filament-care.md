# 💧 Slicer profiles, tuned settings, humidity and drying

[← Usage](usage.md) · [All documentation](README.md)

## 📄 Slicer profiles

**Slicer profile**, on the spool page, gives you the filament as a profile for **Bambu Studio** or **OrcaSlicer**, without tuning it first. Select **Make a profile**, pick your printer, and select **Download .json**. Then, in the slicer, choose **File › Import › Import Configs…** and pick the file.

- **Printer** starts on your default printer. If Rollcall can't tell which Bambu Lab model it is from its name or model, pick the **Model**. Set the printer's model on the [equipment page](printers.md#-printers-and-equipment) to skip that next time.
- **Nozzle** starts on the printer's size.
- Each value says where it's from. Your [tuned settings](#-tuned-settings) come first: the ones for this printer and nozzle size, then for this printer, then for any printer with this nozzle size, then for any printer. Next comes the brand's own preset, if the slicers have one for this filament, and then the filament's own values, with the middle of a range. The slicer's own generic preset for the material fills in the rest, such as cooling and start G-code.
- OrcaSlicer and Bambu Studio come with presets for many filaments of Bambu Lab and other brands, such as eSUN PLA+ and PolyLite PETG. Rollcall takes their temperatures, max volumetric speed, flow ratio and fan, whichever slicer and printer you pick, and the section names the preset. It looks for the same brand and the same words in the product's name, in any order, and uses none if it isn't sure. A preset made for one printer is only used on that printer. On a Bambu Lab printer, the speed is never higher than the slicers' fastest preset for the material there. With a 0.2 mm nozzle, a speed meant for 0.4 mm isn't used.
- For a Bambu Lab printer, the profile is complete and builds on nothing else, so Bambu Studio offers it when you pick a filament for an AMS slot. For other printers, OrcaSlicer's generic preset for the material is what it builds on. OrcaSlicer 2.5.5 doesn't have the P3C, so a profile for one works that way too.
- One profile covers every color of the filament. It's named after the product, printer and nozzle size, such as `eSUN PLA+ @Bambu Lab P3C 0.4 nozzle`. Importing it again replaces the one you had, if you say yes when the slicer asks.
- When the slicer has no preset for the material on that printer and nozzle, such as silk PLA with a 0.2 mm nozzle, the section says so.
- People you share the spool with can download it too, for their own printers.

Rollcall includes the presets, so this works offline. It also remembers the profile's name together with the filament's color, so [prints](prints.md#-prints-from-your-slicer) in that color are taken from your spool of it. You can use the one profile for every color you have: select **Download .json** once on a spool of each color, or pick the spool on the Prints page the first time.

## 🎯 Tuned settings

The filament's temperatures and speeds are the maker's ranges. **Tuned settings**, on the spool page, hold what actually works for you: nozzle and first-layer temperature, bed, speed, max volumetric speed, flow ratio, pressure advance, retraction, fan, and drying.

![Tuned settings for a filament on two printers](images/tuned-settings.png)

- Select **+ Add** and choose a printer, or **Any printer** for settings that apply everywhere. Add your printers on the [equipment page](printers.md#-printers-and-equipment) first.
- **Nozzle size** is **Any nozzle** unless you pick one. Pick a size when the settings differ by nozzle, such as a higher temperature and volumetric speed with a 0.6 mm nozzle. A printer gets one set for each nozzle size, and one for any.
- Fill in only what you changed. Empty fields fall back to the filament's values, which the form shows in grey and the summary shows as "maker".
- Tick **I've printed with these settings and they work** to mark them tested. The date you first marked them is kept until you untick it.
- The settings belong to the filament, so every spool of it shows them. Deleting a printer deletes its settings too.

### 📤 Export to your slicer

Select **Export** on a set of tuned settings to download it as a filament preset for **OrcaSlicer** or **Bambu Studio**. Then, in the slicer, choose **File › Import › Import Configs…** and pick the file.

- **Preset name**: the filament and the printer, and the nozzle size for settings that have one ("@X1C 0.6 nozzle"), ending in "(Rollcall)". Change it if you like. The preset's notes say which nozzle it was dialed in with.
- **For a Bambu Lab printer**, the file is a complete profile for that printer and nozzle size, and builds on nothing else in your slicer. Bambu Studio offers it when you pick a filament for an AMS slot, under the part of the name before the `@`. A name without an `@` gets the printer added, because the AMS list needs it. The form names the slicer's own preset that the other settings, such as cooling and start G-code, are filled in from. The nozzle size is the one the settings are for, or else the printer's.
- **Based on**, for other printers and for **Any printer**: the slicer's own generic preset for the material, such as `Generic PLA @System` in OrcaSlicer. You also see this field for a Bambu Lab printer when the slicer has no preset for the material, nozzle size or printer: OrcaSlicer 2.5.5 doesn't have the P3C, for one. The preset keeps everything else from it, such as cooling and start G-code. Rollcall suggests one from the material, the printer's name or model, and the nozzle size: the one the settings are for, or else the printer's. The field stays empty when the slicer has no preset for them, such as silk PLA with a 0.2 mm nozzle in Bambu Studio. If your slicer doesn't have that preset, it skips the import, so pick one it has, or leave the field empty for a standalone preset.
- The preset gets the nozzle and first-layer temperatures, the bed temperature for the textured and smooth PEI plates, max volumetric speed, flow ratio, pressure advance, retraction, fan, the maker's temperature range, the brand, type, color, diameter, and density. Empty tuned values use the ones of the [brand's own preset](#-slicer-profiles), if there is one, and then the maker's, as the summary shows. Print speed and drying have no filament setting in the slicers, so they aren't exported.
- Rollcall remembers which slicer you picked last.
- Rollcall also remembers the preset name, so [prints](prints.md#-prints-from-your-slicer) made with it are taken from this filament's spool.

## 💧 Humidity

If you keep a hygrometer in a dry box or dryer, log its readings on the spool page under **Humidity**: select **+ Add reading**, and enter the humidity, and optionally the temperature and a note. The time starts out as now.

The newest 200 readings show at first; **Load older readings** brings in more. The latest reading shows a tag: **Dry** under 20%, **OK** up to 40%, and **Humid: dry it soon** above that. A line shows the trend of the last 30 readings.

![Humidity readings with a trend line](images/humidity.png)

A hygrometer usually measures a place, not one spool. Under **Settings › Locations**, each location shows its newest reading and a trend line; select it (or **+ Humidity reading**) to log one by hand and to look through or delete the past ones. A reading for a location goes for every spool kept there and in the locations inside it, so the spool page shows it too, marked with the place. A spool in a box that has no reading of its own uses the nearest place around it that has one. A spool loaded in a printer isn't at its location, so it shows only its own readings, such as an AMS's.

To hear about damp filament, set **Humidity alert above (%)** under **Settings › General**, and tick **Humidity over your limit** on a [notification](notifications.md#-notifications) channel. You're told once when a spool's latest reading (from the last day) is over the limit, and again only after it has dropped three points under it and risen back. A location over the limit is told once for the place, with how many open spools are in it, not once for each spool.

A sensor can also write the readings by itself, over MQTT. See [sensors over MQTT](notifications.md#-sensors-over-mqtt).

## 🔥 Drying

Add your dryers first, under **Dryers** on the [Printers page](printers.md#-dryers). A dryer has a number of slots, one for each spool it holds.

When a spool goes in the dryer, select **Dry it…** under **Drying** on its page. Give the temperature, the hours (or tick **Until I stop it**), and the dryer; the first two start from what the filament or its material says, and with Hours left empty the filament's time is used. Each spool gets the next free slot of the dryer, which you can change; a slot that's in use, or picked for another spool, can't be picked. To dry several spools at once, use **Select** above the spool list and then **Dry…**; leave temperature and hours empty there to use each filament's own. Under **Dryers** on the Printers page, select a dryer, then **Dry a spool here** on an empty slot: it picks the spool and opens the same dialog.

![The Dry dialog for two spools: the temperature, the hours, an Until I stop it box, the dryer, and a slot for each spool](images/dry-dialog.png)

The spool's status becomes **Drying**, and its page shows how long is left, by the server's clock, so a device whose own clock is wrong still counts right. When the time is up Rollcall sets it back to **Open**, notes the time as **Last dried**, and tells you if a [notification](notifications.md#-notifications) channel has **Drying finished** ticked. **End now** does the same early. Tick **Until I stop it** in the dialog to dry with no time set, even when the filament has a drying time: Hours is cleared, and the run goes on until you end it. A spool whose filament and material have no drying time also dries until you end it when Hours is empty. Changing the status by hand ends the run too.

Choosing **Drying** in a spool's status list opens the same dialog instead of only changing the status. Cancel it and the status stays as it was. An empty or archived spool isn't offered **Drying**. In the form for a new spool, **Drying** asks for the dryer and slot, and the run starts once the spool is saved, with the form's drying temperature and time, or the filament's where those are empty (see [Locations and status](spools.md#-locations-and-status)). The edit form offers it only for a spool that is drying already. A spool that becomes **Drying** another way, such as through the [API](api.md) or a [spreadsheet import](spools.md#-from-another-app), gets a run too, in no dryer, with the temperature and hours its filament (or its material) says, as the dialog starts from. The timer ends it like any other run. With no drying time on the filament or its material, it goes on until you end it or change the status.

Each run stays in the spool's **Drying** history. A running one reads "In Sunlu S4, slot 2 · 1 h 20 min left". A finished one names the dryer and the slot, with how long it ran and how hot. If you used **End now** before the time was up, it reads "ended early, 2 h 10 min of 4 h". If the status was changed some other way, it reads "stopped when its status changed". Deleting a dryer keeps its history, which still names it.

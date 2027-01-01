# 🧾 Prints and stats

[← Usage](usage.md) · [All documentation](README.md)

## 🧾 Prints from your slicer

Rollcall can take the filament each print uses off the right spool by itself, in one of two ways:

- **Straight from the printer**: Rollcall connects to a [Bambu Lab](#-straight-from-a-bambu-lab-printer), [Klipper](#-straight-from-a-klipper-printer), [Prusa](#-straight-from-a-prusa-printer) or [OctoPrint](#-straight-from-octoprint) printer over your network and logs each print when it ends, with the spools in the slots it used. The grams come from the print's file when the printer shares it. Bambu Lab printers mostly don't (never when printing from internal storage), so their prints come in without grams: use the slicer script for those, or enter the grams on the Prints page. Klipper, Prusa and OctoPrint connections are meant to read the grams with no script, but haven't been tested on real printers yet.
- **From the slicer**: OrcaSlicer and Bambu Studio run Rollcall's script on the G-code they make. For a Bambu Lab printer they run it each time they slice a plate, also a slice you only look at; for other printers, OrcaSlicer runs it when you export the G-code or send it to the printer. Snapmaker Orca's **Print** button doesn't run it: export the file, or [connect the printer](#-straight-from-a-klipper-printer). The script reads the grams of each filament from the G-code and sends them to Rollcall. This works with any printer. With a Bambu Lab printer, use both: the printer says when a print ran and from which slots, and the script gives its grams.

### What Rollcall does by itself, and what the script adds

| Printer | Rollcall by itself (printer connected, no script) | What the slicer script adds |
| --- | --- | --- |
| **Bambu Lab** | Logs each print when it ends or stops, with the printer, the AMS slots it used and the spools in them. Reads the grams only when the printer shares the print's file, which most don't: never from internal storage (X2D, P3C), MakerWorld or the printer's screen. Otherwise the print waits with a **needs grams** tag and an AMS estimate when there is one, and a print you've run before takes the grams it had last time. | The grams of every print: the slice waits until the printer reports it, then its grams come off the spools in the slots it used. **Recommended.** |
| **Klipper, Prusa, OctoPrint** | Logs each print with its grams, read from the file (Moonraker's metadata, PrusaLink's file, OctoPrint's analysis). Not yet tested on real printers. | Nothing needed. It still works: the printer's record replaces the waiting slice. |
| **Not connected** | Nothing. Use **Log print** on a spool, or **+ Add from G-code** on the Prints page. | The grams of every slice. Mark it **Printed it** on the Prints page, or add `--printed` to the script's line to take the filament straight away. |

### ⏳ Slices wait until they're printed

You often slice a model several times while you change colors, supports or settings, so a slice from the script takes no filament yet. It waits on the Prints page as **sliced, not printed yet**:

- **When a connected printer reports the print**, by the same name (a printer's "Dragon_plate_1" is the slice "Dragon"), the waiting slice is printed: its grams come off the spools, from the tray the printer fed from when it used one filament, otherwise by slicer preset. This also gives a Bambu Lab printer that doesn't share its file the grams it can't read.
- **Sent straight to a printer from Bambu Studio**, a slice gets a temporary name such as `.46884.0` instead of the model's, so it can't be matched by name. The next print a connected printer reports is taken as it, and it gets the printer's name for the job. With more than one printer, Rollcall goes by the printer preset of the slice: a slice for "Bambu Lab P3C 0.4 nozzle" is left for the printer whose name or model says P3C. Two slicer windows sending to two printers at once then keep their prints apart. With **Slice all** on a project of several plates, each plate gets a temporary name of its own (`.46884.0`, `.46884.1` and so on), and all of them wait; slicing one plate again replaces only that plate. A new slice replaces only a waiting slice of the same name that no printer has started. When a Bambu Lab, OctoPrint or PrusaLink printer starts a print, the slice it matches is kept for it until the print ends, so you can slice the project's next plate while one prints, even under the same name. A slice under a temporary name that no print took within 24 hours is dropped, unless a printer is printing it. Each print the printer reports takes the plate whose grams and print time it matches, as far as the printer reports them, and otherwise the first plate still waiting, so plates printed in order get their own grams. A print that stopped part way or had objects skipped goes by its whole plate's grams and time, where the printer shares its print file. The script hears of every plate you slice, also one you only sliced to look at. So when a printer that shares its print file prints a plate whole, the plates of that project still waiting before it are taken as skipped and removed; print the plates in order to keep each one's grams from the slicer.
- **Printed it** on the Prints page does the same by hand, for a printer that isn't connected.
- **Slicing the same model again** replaces the slice that's waiting, so only the version you print counts. A model's name is compared without case.
- **Remove** drops a slice you won't print, and a slice that isn't printed within 7 days goes by itself.

Waiting slices don't count as prints anywhere else: not under **Needs a spool**, on the Stats page, in projects or on a model's page. If you print everything you export, add `--printed` to the script's line in the slicer, and each print takes its filament straight away, as before. Don't with a Bambu Lab printer: the slicer runs the script on every slice there, so a plate you only looked at would take its filament too.

A print with more than one filament waiting gets **Take all**, which takes each from the spool shown for it. Prints show what their filament cost when the spools have a purchase price.

Prints you log by hand with **Log print** on a spool's card or page show on the **Prints** page too. Undo on the card or in the spool's history removes the print again, and deleting it on the Prints page puts the filament back.

Select **Prints** in the bar at the top to see them.

![The Prints page: Queue at the top, each print folded to one line with its colors, date, printer, time, grams, cost and order, one marked Mixed lots, a slice waiting to be printed, and one print open with its spool](images/prints.png)

### 🔎 Finding printers

You don't have to look up a printer's address. On **Printers and equipment**, choose **View details** on the printer's card, then **+ Connect this printer**. The form starts with **Find printers**.

![The connection form with Find printers and Scan an address range above a list of four printers found: three with a Use this printer button and one marked Already added](images/find-printers.png)

**Find printers** listens on your network for 6 seconds, then lists the printers it heard:

- **Bambu Lab** printers announce themselves every few seconds, on UDP ports 2021 and 1990, with their address, name, model and serial number.
- **Klipper, OctoPrint and Prusa** printers answer over mDNS: Moonraker when `moonraker.conf` has a `[zeroconf]` section, OctoPrint through its bundled Discovery plugin, and PrusaLink in the printer's own firmware.

**Use this printer** fills in the kind of printer, its address and, for a Bambu Lab printer, its serial number. That is all it does. You still enter the access code, password or API key, and nothing is saved until you choose **Connect**. A printer you already connected shows **Already added**.

Once you have a [Rollcall Connector](#-printers-through-a-rollcall-connector), **Find printers** also lists the printers on the list of each Rollcall Connector that is connected, after the ones Rollcall hears itself, each with its Rollcall Connector's name. **Use this printer** then fills in the Rollcall Connector too. A Rollcall Connector that shows no printers is named with what to do: start it when it isn't connected, or add printers to its list when that is empty.

When a printer isn't listed, choose **Scan an address range** and enter the addresses to try:

- a network, as `192.168.1.0/24`. A `/24` is the largest, and scans 254 addresses.
- a first and a last address in the same `/24`, as `192.168.1.20-192.168.1.40`.
- one address, as `192.168.1.50`.

Rollcall asks each address what it is on the printer ports only (8883 and 990 for Bambu Lab, 7125, 80 and 5000), 64 checks at a time (one check is one port of one address), and stops after 20 seconds at most with what it found by then.

Things to know:

- Admins can look for printers. Members can while an admin has [local network addresses](accounts.md#-accounts-and-signing-in) on for everyone, the same rule as for typing in a printer's address; a Member who can't sees why in place of the button. View-only accounts and API tokens that only read can't.
- Only addresses on a home or office network count: `10.x.x.x`, `172.16.x.x` to `172.31.x.x` and `192.168.x.x`. A printer at any other address isn't listed (when a Bambu Lab printer announces one, Rollcall uses the address the announcement came from instead), and a range outside them is refused before anything is sent.
- Rollcall in Docker on the default bridge network hears no announcements, so **Find printers** lists nothing there. Scan an address range, or [run the container on the host's network](docker.md#-finding-printers-from-a-container).
- Rollcall looks once at a time. A second search while one runs is told to try again in a few seconds.
- A Klipper printer whose Moonraker asks for sign-in may not be recognized by a scan. **Find printers** still lists it when Moonraker announces itself.
- Rollcall talks to Klipper, OctoPrint and Prusa printers over plain HTTP only. One that announces itself on port 443, as OctoPrint behind an HTTPS proxy does, is listed as `address:443`, and Rollcall can't connect to it there. Type the address and port where it answers over plain HTTP instead, such as `192.168.1.80:5000`.
- Nothing on the network proves which device is the printer, so one serial number at two addresses shows as two entries. Pick the address you know.
- A found printer is only an address to fill in. Rollcall connects when you save the form, with the code, password or key you enter.
- [A hosted Rollcall](configuration.md#-a-hosted-rollcall) doesn't look for printers and doesn't connect to them itself, since its server isn't on your network. Once it has a [Rollcall Connector](#-printers-through-a-rollcall-connector), **Find printers** there shows the Rollcall Connectors' lists, and nothing is scanned. While it has none, the connection form isn't shown, and the printer's card says where an admin adds a Rollcall Connector.

### 🔌 Straight from a Bambu Lab printer

Rollcall follows the printer the way Bambu Studio does on your network: over the printer's local MQTT connection, with its LAN access code. When a print ends, Rollcall tries to download the print's file from the printer to read how many grams of each filament it used. A print you stop or that fails partway takes its share: one stopped at 40% takes 40% of its filament.

When the printer shares the file, it also says how many objects are on the plate, which Rollcall offers as the print's [pieces on the plate](#-pieces-on-the-plate). An object you skip on the printer lowers that count by one. The printer doesn't say what a skipped object would have used, so Rollcall estimates it: each object is an equal share of the plate's grams, and a skipped one leaves out the part of its share after the percent the print was at when you skipped it. The print says so, as in **1 object skipped at 12%, about 0.4 g less**.

When the printer doesn't share the file, the slice from the slicer script gives the grams, and the G-code it sends doesn't say how many objects there are. Rollcall still notes the objects you skipped. It takes off their grams the same way only when the slice has a count of objects, from a [library model](models.md) with a single sliced plate. The pieces you set on a slice don't count for this, as they may be pairs. A print that waits for its grams notes the skipped objects and nothing more.

**Set up the [slicer script](#set-up-the-slicer-script-once) too.** Most Bambu Lab printers don't share the print's file: one printing from internal storage (such as the X2D and P3C) never does, and neither does a print started from MakerWorld or the printer's screen. Without the script, those prints are logged with no grams, and you enter them by hand. With it, the slice the script sent waits until the printer reports the print, and then takes its grams.

1. On the printer's screen, find its **IP address** and **access code** in the network (WLAN) settings, and its **serial number** in the device settings.
2. On **Printers and equipment**, add the printer, choose **View details** on its card, then **+ Connect this printer**. Pick **Bambu Lab**, enter the three and choose **Connect**. [Find printers](#-finding-printers) can fill in the address and serial number for you. The card shows when it's connected and what the printer is doing.
3. Under **Spools in the printer**, pick the spool in each AMS slot and the external spool holder. Change it when you swap a spool.

Bambu Lab spools have an RFID tag that the AMS reads, and Rollcall uses it so you pick each one only once. A slot with a tag shows **RFID: pick once**. When you pick the spool for it, Rollcall links the tag to that spool (**Matched by RFID**). From then on, loading that spool into any AMS slot, on any of your printers, puts it there by itself:

- Load an untagged or new spool where a linked one was, and the slot empties and waits for you to pick.
- Pick a different spool for a slot while the same tagged spool stays loaded, and the tag moves to the one you picked. Use this to correct a wrong match.
- Empty a slot by hand, and it stays empty until the spool in it changes.
- The spool page shows when a spool has a tag, with **Forget tag** to unlink it.

Spools from other makers usually have no tag, or one the AMS can't read, so you pick those yourself as before.

For each filament a print used, Rollcall takes the grams from the spool in the slot the printer fed it from. When it can't tell the slot, it falls back to the slicer preset, as the script does, or the print waits under **Needs a spool**.

Some printers don't share the print's file, for example one printing from internal storage, or a print started on its screen or from MakerWorld. Rollcall then logs the print anyway, with the printer, the AMS slots it used and the spools in them, and it waits on the Prints page with a **needs grams** tag. Enter the grams the print used (the slicer or MakerWorld shows them), and **Take** subtracts them from the spool. If the slicer script sent the same print, its [waiting slice](#-slices-wait-until-theyre-printed) is printed instead, with its grams, so there's nothing to enter. A print the script logged with `--printed` in the last day isn't added again. A print you've printed before on that printer, under the same name, takes the grams of the last time it printed to the end with all its grams known, whether you started it again on the printer or sent it again from the slicer without the script, so you enter its grams once.

For such a print, Rollcall suggests the grams from the AMS. The AMS reports how much of each tagged spool is left, in whole percent, and Rollcall compares that from the print's start to its end: a 1 kg spool that went from 64% to 61% suggests 30 g. The grams box is filled in with that, an **estimate** tag and a line saying where it comes from. Nothing is taken until you choose **Take**, so correct the number first when you know better. The suggestion is coarse (one percent of a 1 kg spool is 10 g, so a small print may show none), and there is none for a spool without a Bambu Lab tag, for the external spool holder, or when the spool was swapped during the print. The AMS can settle its count a little after the print ends, so the suggestion may still change for two minutes.

The printer's card also shows what the AMS reports:

- With more than one AMS, the slots are listed under their unit, as **AMS 2 · slot 3**. Rollcall numbers the slots as the printer does: unit 1 holds slots 0 to 3, unit 2 slots 4 to 7, and so on, so a slot picked before stays where it was.
- **AMS: 64% left** under a slot is the AMS's own count for a tagged spool. Rollcall's weight for the spool stays the one that counts; the percent never changes it.
- Each unit shows its humidity and temperature. When the AMS reports the humidity in percent, Rollcall adds it as a [humidity reading](filament-care.md#-humidity) to the spools you picked for that unit's slots, with the note "From AMS 1": once an hour, and sooner when it moves by 10 points or more. An AMS that only reports a level from 1 to 5 shows the level on the card, and no reading is added. [Humidity over your limit](notifications.md#-notifications) tells you about these readings like any other.
- A problem the printer reports (its HMS messages and print errors) shows on the card with the printer's code, and the **Printer error** notification tells you once for each. Rollcall names the part and how serious it is; the printer's screen, Bambu Studio or Bambu Handy say what to do.

**+ Add filament** on any print adds one it used that isn't listed, such as a second color the printer didn't report. Enter its grams and pick the spool, as above. **Remove** takes off a filament that isn't logged yet.

Things to know:

- Rollcall must be on the same network as the printer, and reach it on ports 8883 (MQTT) and 990 (FTPS). In Docker, the default bridge network can reach your LAN.
- Bambu Lab limits third-party access on newer firmware. If Rollcall can't connect, turn on **LAN Only** mode and **Developer Mode** on the printer. Developer Mode disconnects the printer from Bambu's cloud, so Bambu Handy and cloud printing stop working.
- The connection is encrypted. Rollcall remembers the printer's certificate key the first time it connects, as it comes, and from then on refuses a printer that shows another key. So set the printer up on a network you trust: see [Bambu Lab certificates](#-bambu-lab-certificates).
- Rollcall only logs a print it saw start. If Rollcall restarts during a print, it still logs it when the print ends.
- The access code is one of Rollcall's [saved passwords and tokens](configuration.md#-saved-passwords-and-tokens): kept encrypted, and in backups that way, so a restore on a server with the same key brings it back. Without that key, or with encryption turned off, enter it again after restoring. Enter it again too when you change the printer's address: a saved code is never sent to a new address.
- The script and the connection work together: the script's slice waits, and the printer's report prints it (or replaces it, when the printer shared its own file), so nothing is logged twice. Only a script line with `--printed` logs the print at once, and then the printer logs it again; leave `--printed` out for a connected printer.

#### When a spool runs out

If a spool ran out during a print, the print waits on the Prints page with an **estimate** tag, such as **Ran out at 82%, about 40.61 g**. Nothing is taken from a spool until you answer:

- **Check and split** opens the split, filled in. Correct it if you need to, then choose **Split it**. If Rollcall doesn't know which spool you put in, it asks.
- **It didn't run out** drops the estimate. Then pick the spool and take the filament as usual.

Rollcall offers this for a finished print when:

- The printer paused and said that the filament ran out.
- The printer paused, and the spool in the slot it printed from was changed during the pause or after it, by you or by its RFID tag.
- The AMS moved on to another slot by itself, in a print of one filament. With several filaments, use **Ran out partway** yourself.

After you put in a new spool, pick it under **Spools in the printer** before the print ends.

Things to know:

- If the new spool ran out too, split the first part, then use **Split this part** on the second.
- A print that failed or was cancelled gets no offer.
- The percent is the printer's and may differ a little from the slicer's, so the grams are an estimate.
- This is tested with a simulated printer, not yet with a real one. If a spool ran out and no offer came, please [open an issue](https://github.com/tronyx/rollcall/issues) with the error code the printer showed.

### 🔐 Bambu Lab certificates

A Bambu Lab printer shows a certificate when Rollcall connects, which holds the printer's public key, and it proves that it has the private half of that key. Rollcall remembers the key the first time it connects, once the printer has proved it holds it. Every time after, on both the MQTT port (8883) and the file server (990), Rollcall checks that the printer still has the same key. It does so while the encrypted connection is being set up, before it sends the serial number or the access code. From then on, a device that shows another key gets neither.

The first connection is trusted as it comes. Rollcall can't tell then whether the device is your printer: it remembers the key of the one that answers at the address you entered, and sends it the access code. So set up a printer on a network you trust. To be sure, [compare the key yourself](#compare-the-key-with-the-printer).

The same goes for a printer you connected before this version: Rollcall remembers its key the next time it connects, as it comes. There is nothing to set up, but let that first connection happen on a network you trust.

When the printer shows a different key, Rollcall stops following it. On **Printers and equipment**, the printer's connection then says **The printer's certificate has changed**, with the first characters of the key Rollcall trusts (**Trusted key**) and of the one the printer shows now (**New key**), and the **Trust the new certificate** button. If only the file server shows another key, the print is still logged, but its file isn't read, so it waits for its grams as when the printer doesn't share the file. The printer's connection says so.

- Trust the new key when you know why it changed. A printer may show a new key after a reset to factory settings or a swap of its mainboard. Choose **Trust the new certificate**, then **Yes, trust it**. Rollcall trusts the key shown there and no other. If the printer shows yet another key in the meantime, Rollcall asks you to look again.
- Don't trust it when nothing changed on the printer. Another device on your network may be answering at the printer's address, to read the access code. Check that the address is still the printer's (its screen shows it), and look at what else is on the network. Rollcall keeps refusing the new key until you trust it, and sends it no access code.
- When you replaced the printer with another one, trusting isn't enough: the new printer has its own serial number and access code. Enter those in the connection, and Rollcall remembers the new printer's key on the next connection.

The printer's owner can trust a new key, and so can an admin through the [API](api.md). A view-only account can't, and neither can a read-only API token.

#### Compare the key with the printer

The key Rollcall shows, as in **Certificate key: 3fa9 c21e 80b4 7d56…**, is the first 16 characters of the SHA-256 hash of the printer's public key, in groups of four. A hash is a short fingerprint of the key: two different keys don't give the same one. To read the key from the printer yourself, run this with the printer's address, in a terminal on Linux or macOS, or in Git Bash on Windows. Don't run it in PowerShell or the Windows command prompt: it fails there, or prints a wrong hash.

```text
openssl s_client -connect 192.168.1.50:8883 </dev/null 2>/dev/null | openssl x509 -pubkey -noout | openssl pkey -pubin -outform der | openssl dgst -sha256
```

It prints a label that ends in `=` and then the hash, without spaces, as in `SHA2-256(stdin)= 3fa9c21e80b47d56…`. The label differs between versions of OpenSSL, so go by the hash after the `=`: compare its first 16 characters with the key Rollcall shows. To compare the whole key, read it from the [API](api.md): `GET /api/printer-connections` gives all 64 characters, as `certificate` for the key Rollcall trusts and `new_certificate` for one it refused. Run the command from a computer on the same network as the printer, at a time you trust that network.

Things to know:

- Rollcall forgets the key when you change the printer's kind, address or serial number. The next connection is a first one again: Rollcall remembers the key of whatever answers, with no warning. Changing only the access code keeps the key.
- Rollcall remembers the key, not the whole certificate. A printer that renews its certificate and keeps its key goes on as before.
- The key is kept in backups, and so is a new key Rollcall refused that you hadn't trusted yet. A restore brings back the keys as the backup had them. So a printer that was reset since the backup, and whose new key you trusted, shows as changed again: trust its key again. Restoring a backup made before this version forgets the keys, and Rollcall remembers them again on the next connection, as it does the first time.
- Only Bambu Lab connections are checked this way. Klipper, Prusa and OctoPrint connections are not.

### 🔌 Straight from a Klipper printer

Rollcall follows a Klipper printer through Moonraker, the same API Mainsail and Fluidd use. It keeps a WebSocket open to Moonraker, which tells it right away when a print starts, moves on or ends, and when a print ends it reads the grams of each filament from what Moonraker found in the G-code. Every print, finished or cancelled, takes the slicer's grams in the share the printer really pushed through, against the slicer's total: one that pushed 90% of it takes 90% of each filament's grams (never more than 125%). Without the slicer's total, a finished print takes the slicer's grams.

When the G-code defines its objects (OrcaSlicer, PrusaSlicer and SuperSlicer do with **Label objects** on, and Klipper needs `[exclude_object]`), Rollcall offers their count as the print's [pieces on the plate](#-pieces-on-the-plate). An object you exclude while it prints lowers the count by one. Klipper doesn't say what each object used, so a finished print says how much less the whole print used than the slicer said, as in **1 object skipped, used 0.4 g less than sliced**. Klipper only knows the objects of the file it has loaded, so a print Rollcall logs after the next one has started has no count.

This connection has been tested against a simulated printer but not yet on a real one. If a print isn't logged or its grams look wrong, please [open an issue](https://github.com/tronyx/rollcall/issues) with what the printer's card and the log say.

1. On **Printers and equipment**, add the printer, choose **View details** on its card, then **+ Connect this printer**.
2. Pick **Klipper (Moonraker), Snapmaker U1** and enter the address you open Mainsail or Fluidd at, like `192.168.1.60` or `voron.local`. [Find printers](#-finding-printers) can fill in the address for you. Rollcall uses Moonraker's port, 7125, unless you add another: `voron.local:80` goes through Mainsail's or Fluidd's web server instead.
3. If Moonraker asks for an API key, copy it from the Mainsail or Fluidd settings (or open `http://<printer>:7125/access/api_key` from a trusted computer). Leave it empty if Rollcall's address is in `trusted_clients` under `[authorization]` in `moonraker.conf`. Choose **Connect**.
4. Under **Spools in the printer**, pick the spool on each tool. A printer with one extruder has one, **Extruder**. With a toolchanger or a filament changer, slicer filament 1 is tool T0, filament 2 is T1, and so on, as the `T` commands number them.

Things to know:

- Moonraker's print history must be on: `moonraker.conf` needs a `[history]` section, which Mainsail and Fluidd installs (KIAUH, MainsailOS) add.
- OrcaSlicer, PrusaSlicer and SuperSlicer write the grams Moonraker reads. When Moonraker has none, Rollcall downloads the G-code and reads it the way the slicer script does.
- Rollcall logs prints from the printer's history, so a print that ends while Rollcall is down is logged when it's back. The first time it connects, it starts after the printer's latest print; older ones aren't logged.
- A print cancelled with no slicer total to compare against isn't logged, and the card says so.
- When the WebSocket can't open, for example behind a proxy that doesn't pass WebSockets on, Rollcall asks Moonraker every few seconds instead, as it did before, and tries the WebSocket again later. Nothing to set up either way.
- Rollcall shows up in Moonraker as a client named Rollcall. It never sends G-code, and it starts, pauses or stops nothing.
- A macro can tell Rollcall which spool is on a tool, so you don't pick it on the card after a swap. Rollcall registers `rollcall_set_spool` with Moonraker; call it with the spool's [label code](labels-and-tags.md#-qr-labels) (or its id), and the tool when it isn't T0. An empty `spool` empties the slot. For example, in `printer.cfg`:

  ```ini
  [gcode_macro ROLLCALL_SPOOL]
  description: Tell Rollcall which spool is on a tool: ROLLCALL_SPOOL SPOOL=R-0012 TOOL=0
  gcode:
    {action_call_remote_method("rollcall_set_spool", spool=params.SPOOL|default(""), tool=params.TOOL|default(0)|int)}
  ```

  This needs the WebSocket, and a Moonraker that lets Rollcall register as an agent; when another agent already holds the place Rollcall would take, it follows the printer as a plain client and the macro does nothing.
- The API key is one of Rollcall's [saved passwords and tokens](configuration.md#-saved-passwords-and-tokens): kept encrypted, and in backups that way, so a restore on a server with the same key brings it back. Without that key, or with encryption turned off, enter it again after restoring. Enter it again too when you change the printer's address.
- With the slicer script set up too, leave `--printed` out of its line, as with Bambu Lab, or the print is logged twice.
- Moonraker can also report to Rollcall as if Rollcall were Spoolman, which the U1's Extended Firmware uses for its NFC cards: see the [Spoolman API](printers.md#-spoolman-api). With both, a spool in this printer's slots is charged from the print log only.

#### Snapmaker U1

A Snapmaker U1 runs Klipper and Moonraker, so it connects as above: pick **Klipper (Moonraker), Snapmaker U1** and enter the printer's address. Rollcall sees that it's a U1 and reads more from it:

- **What's in each toolhead**: the four tools, T0 to T3, show the filament the printer's screen shows, with its brand, type and color, read from the spool's tag or set on the screen. An empty toolhead shows as empty.
- **Spool tags**: a Snapmaker spool's RFID tag works like a Bambu Lab one. Pick the spool for its toolhead once and Rollcall links the tag to it; after that the spool goes to whichever toolhead reads its tag.
- **Which toolhead each filament printed on**: the U1 maps the slicer's filaments to its toolheads before a print (filament 1 can print on T2). Rollcall takes each filament's grams from the spool on the toolhead it was mapped to, not from tool N-1.
- The U1's own Moonraker names the grams and colors in the G-code differently (`filament_weight` and `filament_colour`); Rollcall reads both names, on any Klipper printer.

Like the rest of the Klipper connection, this is tested against a simulated U1 built from Snapmaker's published firmware, not yet on a real one. Spools without a Snapmaker tag show what was set on the screen, but aren't linked by tag.

### 🔌 Straight from a Prusa printer

Rollcall follows a Prusa printer through PrusaLink, the web page the printer serves on your network. It checks the printer every few seconds, and when a print ends it takes the grams of each filament from the print file: from what PrusaLink read out of it, or by reading the file itself, binary G-code (`.bgcode`) included. A print you stop takes its share: one stopped at 40% takes 40% of its filament.

This is meant for the MK4, MK3.9, CORE One, XL and MINI with PrusaLink turned on, and an MK3 with PrusaLink on a Raspberry Pi.

This connection has been tested against a simulated printer but not yet on a real one. If a print isn't logged or its grams look wrong, please [open an issue](https://github.com/tronyx/rollcall/issues) with what the printer's card and the log say.

1. On the printer, open **Settings › Network › PrusaLink**, turn it on, and note the **IP address**, the **user name** (usually `maker`) and the **password**.
2. On **Printers and equipment**, add the printer, choose **View details** on its card, then **+ Connect this printer**.
3. Pick **Prusa (PrusaLink)**, enter the three and choose **Connect**. For an older PrusaLink that uses an API key, leave the user name empty and enter the key as the password. [Find printers](#-finding-printers) can fill in the address for you.
4. Under **Spools in the printer**, pick the spool on each tool. A printer with one extruder has one, **Extruder**. With an MMU or on an XL, slicer filament 1 is tool T0, filament 2 is T1, and so on.

Things to know:

- Rollcall only logs a print it saw start. If Rollcall restarts during a print, it still logs it, and a print that ended while Rollcall was away is logged when it's back, as long as the printer still shows it.
- PrusaLink signs in with HTTP Digest over plain HTTP, as the printer's own web page does. Keep the printer on a network you trust.
- The password is one of Rollcall's [saved passwords and tokens](configuration.md#-saved-passwords-and-tokens): kept encrypted, and in backups that way, so a restore on a server with the same key brings it back. Without that key, or with encryption turned off, enter it again after restoring.
- With the slicer script set up too, leave `--printed` out of its line, or the print is logged twice.
- A link the printer hands Rollcall, such as the one to a print's file, must be at the printer's saved address. Rollcall doesn't follow one that leads somewhere else, so a printer can't send its password or API key to another address.
- When the printer answers with a redirect, Rollcall follows it only on the same host, such as from `http` to `https` or to another port. A redirect to another host is not followed: save the address the printer really is at. The same goes for Klipper and OctoPrint printers.
- A known limit: a printer that signs in with a user name and password, behind a redirect to another port or to `https`, reads as a wrong password, because the sign-in doesn't go along with the redirect. Save the address and port the printer answers at without a redirect.

### 🔌 Straight from OctoPrint

Rollcall follows any printer run by OctoPrint. It checks OctoPrint every few seconds, and when a print ends it works out the grams from OctoPrint's own analysis of the file: the length of filament per tool, turned into grams with the diameter and density of the spool you picked for that tool. A print you cancel takes its share: one stopped at 40% takes 40% of its filament.

This connection has been tested against a simulated printer but not yet on a real one. If a print isn't logged or its grams look wrong, please [open an issue](https://github.com/tronyx/rollcall/issues) with what the printer's card and the log say.

1. In OctoPrint, open **Settings › Application Keys**, enter a name such as `Rollcall` and choose **Generate**. Copy the key.
2. On **Printers and equipment**, add the printer, choose **View details** on its card, then **+ Connect this printer**.
3. Pick **OctoPrint**, enter the address you open OctoPrint at and the key, and choose **Connect**. Add the port when it isn't 80: OctoPi answers on 80, and OctoPrint started by itself listens on 5000, as in `192.168.1.80:5000`. [Find printers](#-finding-printers) can fill in the address for you.
4. Under **Spools in the printer**, pick the spool on each tool. A printer with one extruder has one, **Extruder**. With more, slicer filament 1 is tool T0, filament 2 is T1, and so on.

Things to know:

- The grams need a spool on each tool the print used, and that spool's filament needs a density (most materials come with one). A print Rollcall can't work out waits on the Prints page with a **needs grams** tag; tools it could work out come with the grams filled in as an **estimate**.
- OctoPrint analyses a file after you upload it, which can take a minute for a large one. A print started before the analysis is done, and a print from the printer's own SD card, has no lengths and waits for its grams.
- Rollcall only logs a print it saw start. If Rollcall restarts during a print, it still logs it when the print ends.
- Rollcall reads OctoPrint's job and printer state, and nothing else. It never starts, pauses or stops a print.
- The key is one of Rollcall's [saved passwords and tokens](configuration.md#-saved-passwords-and-tokens): kept encrypted, and in backups that way, so a restore on a server with the same key brings it back. Without that key, or with encryption turned off, enter it again after restoring. Enter it again too when you change the address.
- With the slicer script set up too, leave `--printed` out of its line, or the print is logged twice.

### 🏠 Printers through a Rollcall Connector

A Rollcall Connector is a small program on your own network. It connects out to Rollcall and keeps that connection open, and Rollcall reaches the printers on that network through it. That is how a Rollcall that isn't on the printers' network follows them: [a hosted Rollcall](configuration.md#-a-hosted-rollcall), or your own server in another place. Rollcall Connectors belong to the whole Rollcall, not to one account.

[Rollcall Connector](connector.md) runs on a computer on the printers' network, in Docker or as an app for Windows. That page has how to run it, pair it and approve its printers.

To pair a Rollcall Connector, as an admin:

1. Open **Settings › Apps and printers**. Under **Rollcall Connectors**, enter a name, such as where it runs, and choose **Add a Rollcall Connector**.
2. Rollcall shows **Rollcall's address** and a **Pairing code**. Enter both in the Rollcall Connector program. The code works once, for 10 minutes, and isn't shown again. When it runs out, add the Rollcall Connector again for a new one.
3. The Rollcall Connector trades the code for a key of its own and connects with it. The list shows the Rollcall Connector as **Connected**, with what it runs on, its version and when it was last seen.

Each Rollcall Connector keeps its own list of the printers it serves: the kind of each printer, its address and its ports. You keep that list on the Rollcall Connector. Rollcall reads it and can't add to it or change it.

What Rollcall asks of a Rollcall Connector, and what it can't:

- Rollcall asks a Rollcall Connector to open a connection to a port of an address on its list, and nothing else. It can't ask a Rollcall Connector to scan your network, or to reach any other device. The Rollcall Connector checks every request against its list too.
- A Bambu Lab printer sends a print's file over a second connection, on a port the printer picks. For that, a Rollcall Connector also connects to ports from 1024 up on the address of a Bambu Lab printer on its list, and only while the connection to that printer's file server (port 990) is open through the same Rollcall Connector: at most two at a time for each such connection, and only within 30 seconds of it opening or of the last one ending.
- A connection through a Rollcall Connector is never made another way. While the Rollcall Connector isn't connected, or refuses, the printer waits and its card says why; Rollcall doesn't try the printer directly. It is followed again as soon as the Rollcall Connector is back.
- Rollcall follows no redirect from a printer through a Rollcall Connector. Put the address and port the printer really answers at on the Rollcall Connector's list.
- One Rollcall Connector carries at most 32 open connections, for all its printers together. A Bambu Lab printer holds one, and two more while a print's file is read. A Klipper printer holds up to two, and a Prusa or OctoPrint printer one at a time.
- A Rollcall Connector's key opens its own connection to Rollcall. Once an admin has chosen an account under **Log its slices under**, it can also send slices, which wait on that account's Prints page and take no filament by themselves. It does nothing else: it isn't an API token, and Rollcall keeps only its SHA-256.

To connect a printer through a Rollcall Connector, open its connection form. Once there is a Rollcall Connector, the form has a **Connect through** choice: **Directly**, or one of your Rollcall Connectors. With a Rollcall Connector, the kind of printer and its address come from its list, so you choose the printer with [Find printers](#-finding-printers) instead of typing an address. You still enter the access code, password or API key. An address from a Rollcall Connector's list is never used for a direct connection: with **Directly** the address is the one you type. Moving a printer from one Rollcall Connector to another keeps its saved access code, password or API key. Moving it between a Rollcall Connector and **Directly** forgets them, because the same address can be a different device on the other network, so enter it again. Either way, a Bambu Lab printer keeps its [certificate key](#-bambu-lab-certificates).

Who may use Rollcall Connectors:

- Admins add, rename and remove Rollcall Connectors, and choose the account each one's slices are logged under. It starts as **Nobody**, and Rollcall then takes no slices from it. A view-only account can't be chosen.
- Admins connect printers through a Rollcall Connector. Members do too on a hosted Rollcall. On your own server, Members do while an admin has [local network addresses](accounts.md#-accounts-and-signing-in) on for everyone, since a Rollcall Connector reaches addresses on a local network. These accounts also see the list of Rollcall Connectors.
- A view-only account never uses a Rollcall Connector, and isn't shown them.
- When an account may no longer use a Rollcall Connector, because the setting was turned off or its role changed, its printers that connect through one stop being followed and say so on their cards. A member can still turn such a connection off; turning it on again, or changing it, needs the right. A view-only account changes nothing, and its printers wait until an admin changes its role.

When an admin removes a Rollcall Connector, Rollcall asks first: "Remove this Rollcall Connector? Printers that connect through it are turned off until you choose another way to reach them." The Rollcall Connector's key stops working and its connection is closed at once. Every printer connection that went through it is turned off, and none goes on to connect another way. Such a printer's card says "The Rollcall Connector this printer connected through was removed. Edit the connection to choose how Rollcall reaches the printer.", and its form opens with nothing chosen and asks "How should Rollcall reach this printer?". The form opens with **Connected** as it was before the Rollcall Connector was removed: choose another Rollcall Connector, or **Directly**, and save. Rollcall doesn't turn the connection on before that.

Things to know:

- A Rollcall Connector has one connection to Rollcall: a second one with the same key takes the place of the first. If someone else may have a Rollcall Connector's key, remove it and add it again, which ends the old key.
- Backups hold the Rollcall Connectors, with the SHA-256 of each key and not the key. After a restore, a Rollcall Connector the backup has connects again by itself. Pairing codes aren't in a backup.
- Behind a reverse proxy, the proxy has to pass WebSocket upgrades on for `/api/connector/tunnel`: see [reverse proxy](reverse-proxy.md#-what-rollcall-needs-from-the-proxy).
- What a printer's card says while its Rollcall Connector can't be used is under [a printer that connects through a Rollcall Connector](troubleshooting.md#-a-printer-that-connects-through-a-rollcall-connector-wont-connect).

### Set up the slicer script once

1. On the **Prints** page, open **Log prints from your slicer with a script**. Download `rollcall-print.py` and `rollcall-print.json` into the same folder. The script needs Python 3 and nothing else. The second file is its settings, with your Rollcall's address.
2. Create an [API token](accounts.md#-api-tokens) under **Settings › Your account**, and copy it. Leave it on **Read and write**: the script adds prints, so a read-only token is refused. Open `rollcall-print.json` in a text editor and put the token in place of `PASTE-YOUR-TOKEN-HERE`.
3. In the slicer's process settings, under **Others › Post-processing Scripts**, add the line the page shows, with the real paths. For example:

   ```text
   "/usr/bin/python3" "/home/me/rollcall-print.py"
   ```

   On Windows, use the full path to `python.exe`. Save the process preset so every print uses it.
4. Tell Rollcall which filament each slicer preset is. Either [export the preset](filament-care.md#-export-to-your-slicer) from Rollcall and use it in the slicer, or pick the spool on the **Prints** page the first time a preset shows up in a color. Rollcall remembers it after that, as [below](#-how-rollcall-picks-the-spool).

The script sends only the lines Rollcall reads (the grams, the print time and the presets' names), and never changes the G-code. If Rollcall can't be reached, the script says so and lets the slicer finish the export.

**With a Rollcall Connector**, the script can hand it the slices instead, and needs no token: see [slices from your slicer](connector.md#-slices-from-your-slicer). You still download the script and do step 4.

**Don't put the token in the slicer's line.** Slicers save that line in every G-code and project file (3MF), so anyone you share one with can read it. If your line has `--token`, delete that token in Rollcall, put a new one in `rollcall-print.json`, and take `--url` and `--token` out of the line. Files you already saved keep the old token, so deleting it is what makes them safe. `--url`, `--token` and the `ROLLCALL_TOKEN` environment variable still work, and win over the file.

### 🎯 How Rollcall picks the spool

The G-code names the slicer's filament preset for each filament, such as `Bambu PLA Basic @BBL X2D 0.4 nozzle`, and the color you gave it in the slicer. Many people use one preset for every color of a filament, so Rollcall remembers a preset **per color**.

When you pick the spool for a filament on the **Prints** page, the box **Next time "…" prints in this color, take it from this spool's filament by itself** is ticked. Rollcall then remembers that the preset, in that color, is that spool's filament. Pick a Bambu Green spool for a green print and a Black spool for a black one, and the same preset now stands for each, by color.

On the next print, for each filament:

1. Rollcall looks for the preset remembered in the print's color, from a spool you picked or a [slicer profile](filament-care.md#-slicer-profiles) you downloaded. A color counts as the same when it's within a few shades, so a slicer's `#00AE42` matches a spool saved as `#00AF43`, but Bambu Green doesn't match Mistletoe Green.
2. Failing that, a preset with [tuned settings you exported](filament-care.md#-export-to-your-slicer) counts for any color, but only takes from a spool of the print's color.
3. If that filament has exactly one open spool (active or drying), or no open spool and exactly one sealed one, the grams come off it by themselves.
4. Otherwise, such as a color it hasn't seen, or two open spools of that filament, the print waits under **Needs a spool** for you to pick.

Untick the box for a one-off, such as a spool you're trying once, so the next print in that color still asks. To change what a preset and color mean, pick another spool with the box ticked. `GET /api/slicer-profiles` lists what Rollcall remembers, with each one's `color_hex` (empty for any color), and `DELETE /api/slicer-profiles/{name}` forgets a preset in every color.

### What Rollcall does with a print

- For each filament the print uses, Rollcall looks up the slicer preset in the print's color, [as above](#-how-rollcall-picks-the-spool). If that gives one spool, the grams are taken from it, as a **print** in its weight history.
- Otherwise the print waits under **Needs a spool**, and the dashboard says how many prints are waiting. Pick the spool, or **Skip** a filament you didn't use. The list puts the likeliest spools first: the preset's filament, then the same material, then the closest color.
- **Undo** puts one filament back on its spool. **Didn't print it…** deletes the print and puts back everything it took.
- When a spool runs out partway and another finishes the print, use **Ran out partway** on that filament. Enter the percent the printer showed when it stopped, or the grams from either spool; the rest follows. Each spool then gives its own part. If the print was logged on the new spool, pick the one that ran out. **Undo split** puts both spools back as they were.
  - **is empty now** (on by default) marks the old spool as empty. What Rollcall still had on it counts as other use, not as used by the print. For an entry of several spools, only the one in use is emptied.
  - The percent is of the whole print. With more than one filament it's a rougher guess, so enter the grams if you know them.
  - If the new spool runs out too, split its part again. Undo the splits last first.
  - **Undo** on one part puts back only that part. To remove a part or change its grams, undo the split first.
  - A connected Bambu Lab printer can fill it in for you: see [when a spool runs out](#when-a-spool-runs-out).
  - After one of the spools is merged into another entry, the split can't be undone.
- The same upload twice within 10 minutes counts once, also when both arrive at the same moment. A connected printer's prints show which printer they came from.
- A print's date is when it finished: when the printer reported it done, or when you marked a waiting slice as printed. A slice that still waits shows when it was sliced.
- **+ Add from G-code** adds a G-code file by hand, for a print sliced on another computer. It counts as printed, so it takes its filament straight away. A whole G-code file can be up to 256 MB; Rollcall reads it as it arrives and keeps only the few lines that say what the print used.
- **Log by hand** logs a print without a file: a name and a row for each filament, with its spool and grams. A multi-color print is one entry with all its filaments.
- When a waiting filament is more than its spool has left, the Prints page says so before you take it. What the slicer or the printer measured is taken as it is, and the spool is marked used up.
- Colors can differ from one lot to the next. When two filaments of a print use spools of the same filament with different lot numbers, the print says so while you pick its spools, and in **Log by hand**: "Spools from different lots: Bambu Lab PLA Basic · Black (lots A123, B456). Color may differ." The folded print shows **Mixed lots**: select it to open the print and read which filament and lots. It is only a warning. Lot numbers are compared without case or spaces at the ends, and a spool with no lot number never counts. Neither does a skipped filament, or a spool you've since deleted. A slice that isn't printed yet shows the same warning when you open it, from the spools saved for it. Queued prints don't have spools yet, so the warning shows once a queued print is printed and you pick its spools.
- Spool pickers show each spool's material, color, location and grams left, with the likeliest first. Two spools that would otherwise read the same also show when each was added, or, for rolls of one pack added the same day, `id` and the last four characters of each one's id, such as `id a1b2`. That comes first on the line, and the field shows it for the spool picked.
- A print keeps what it used as it was when the filament was taken: which filament (brand, material and color) and what those grams cost at the spool's price then. Changing the spool's price later, renaming the filament or deleting the spool doesn't change a print you already logged; a print whose spool is gone still shows what it was taken from and what it cost. **Undo** clears what was kept, and taking the filament again records it afresh. One thing is filled in later: a print taken from a spool that had no price gets its cost the first time you give that spool a price, and keeps it from then on.
- Each print folds to one line: its colors, when it printed, the printer, how long it took, the grams, what it cost and its order. Select its name to open it. A print that needs you, because it isn't printed yet or a filament needs a spool, starts open. **Expand all** and **Collapse all** are next to the project list.
- The Prints page shows the newest 50 prints and loads more as you reach the end of the list, or when you select **Load more**. **Needs a spool** finds every waiting print, however old.
- **Every printer** next to the project list picks one or more printers, and the list shows only the prints done on them. **No printer** finds the prints logged by hand, added from a G-code file without a printer, or done on a printer you've since removed. It works with **Needs a spool** and the project list, and the count and **Load more** go by it. The printers picked stay in the page's address, so a reload or a bookmark keeps them.

![A print opened on the Prints page, taken from two Black spools of different lots: a warning names the filament and its lots B2408-11 and B2410-03 and says the color may differ](images/mixed-lots.png)

### 📁 Projects and failed prints

Under each print, pick a project for it, or **+ New project…** to start one. Pick a project next to **All** and **Needs a spool** to see only its prints, with what they took and cost; **Rename**, **Archive** and **Delete…** are there too. Deleting a project keeps its prints. Archived projects drop out of the list under each print.

With [Orders](orders.md) on, each print also has an order menu that lists the items of your open orders: confirmed, printing, assembling and ready ones, and ones waiting for pickup or delivery. Pick one to count the print toward it as one piece (the order page changes how many), and **View order** opens it. **Not for an order** stops counting it. When a finished print looks made for your open orders, Rollcall [offers to count it](orders.md#-whats-printed).

### 🧩 Pieces on the plate

**Pieces on the plate** under a print says how many pieces it made, such as 14 pairs of earrings. An [order](orders.md#-whats-printed) counted toward some of them is charged only its share of the print. Until you set it, the order is charged the whole print. It shows when [Orders](orders.md) are turned on, or for a print already counted toward an order.

Rollcall finds the objects on the plate, less any you skipped, from a Bambu Lab printer that shares the print's file, from a Klipper printer whose G-code defines its objects, and for a print of a library model whose 3MFs have one sliced plate between them. It shows them next to the box, as in **28 objects on the plate**, and **Use as pieces** copies them in. They are only a suggestion: a pair of earrings is two objects, and a box with its lid is two objects but one piece, so type the right count when it differs. A G-code file from the slicer script or **+ Add from G-code** doesn't give a count. Objects skipped after you set the pieces don't change them; the print's line says what was skipped, so you can.

![A print opened on the Prints page: Pieces on the plate with 11 objects on the plate and Use as pieces, and a line saying 1 object skipped at 12%, about 0.8 g less](images/print-pieces.png)

**Print again** logs the same print once more and takes the same grams from the same spools, for a part you print more than once. A filament whose spool was never picked waits under **Needs a spool** as usual. A filament that was split is one again, taken from the spool that finished it.

**Mark failed** marks a print that didn't come out. Its filament still counts as used, since it came off the spool, and the Stats page shows how much went to failed prints. A connected printer's print that stopped early is marked failed by itself; **✕ Failed** undoes that if it was on purpose. Under a failed print, **Why it failed** says what went wrong: it came off the bed, spaghetti, a clog, a layer shift, warping, the filament, power or the connection, or something else, with a short note if you like. Nothing is picked for you.

**Add photos** under a print keeps pictures of how it came out: the first layer, a flaw to fix next time, or the finished piece. Once it has some, the button says how many, as in **Photos (2)**, and opens them. Click a photo to see it large, give it a caption or delete it. Deleting a print deletes its photos too, and backups keep them like any other photos.

### 📋 The print queue

**Queue** at the top of the Prints page lists what to print next, in your order. Add a model there, with how many copies, which plate of its 3MF (or all of them), a printer if it matters, and a note, or with **Add to queue** on the model's page, which adds one copy of every plate. **Pieces a copy**, under **Change**, is how many pieces one copy makes, such as 14 clips on a plate. A new entry takes it from the model's latest print with its pieces set, or 1. **↑ Up** and **↓ Down** change the order; **Change** and **Remove** do what they say.

![The print queue: an entry for two orders of a dice tower that spools cover, one short of filament with a note, and two orders of cable clips to queue together under For your orders](images/print-queue.png)

Each print of the model ticks off a copy of the top entry for it that was queued before the print finished, as long as the print didn't fail. Prints are tied to a model by name, as on the model's page. Copies printed before you queued it, or without Rollcall seeing them, go in **Done by hand** under **Change**. **Clear 2 done** (with how many) takes finished entries off.

When the model has a sliced 3MF, each entry shows the filament its remaining copies take, from the slicer's grams, and whether your spools cover it: **Spools cover it**, or **Short of filament** with how many grams short. Spools count when they're of the same material and color family and not empty or archived. Entries higher up take their filament first, so a short entry lower down shows what runs out. The page also adds up the slicer's time estimates for everything left.

With [Orders](orders.md) on, **For your orders** lists the open order items that still need pieces, by model. **Queue all 8 together** makes one entry for every order of a model, so one run serves them all. **Queue 3** (with the pieces left) makes one for a single item. The copies are worked out from **Pieces a copy**, and an item printed on several plates gets an entry for each plate. Each entry lists the orders it's for and how many pieces each one gets. Pieces already on the queue aren't offered again: an entry for an order covers that order, and an entry for no order covers its model's oldest orders first.

### ⚡ Power costs

Give each printer its **Power while printing (W)** on the Printers page, and **Electricity per kWh** under **Settings › General** (in your default currency, up to five decimal places as on your bill, such as 0.10263). Each print then shows how long it ran and what that cost in power next to its filament cost, with the two added up as its total, and projects and the Stats page add it up. A print from the slicer uses the default printer's watts.

A print's power cost is worked out once, when it's logged, from the rate and the printer's watts at that moment, and kept. Changing your rate or a printer's watts later changes what new prints cost, not the ones you already have. A print logged before you entered a rate or the watts is priced the first time both are known. **Change time** on a print works its cost out again from the watts and rate that were kept with it.

The time comes from the printer when it's connected and Rollcall saw the print start, and otherwise from the slicer's estimate in the G-code (OrcaSlicer, PrusaSlicer and Bambu Studio write one; update `rollcall-print.py` to send it). **Add time** or **Change time** on a print sets it by hand.

### 🧮 Planned filament

A project shows **Planned filament** when you pick it. **+ Plan a filament** adds one of your filaments with the grams the project needs, and each line shows how much its prints have used and how much is left on your spools of it. When what's still to print needs more than you have, it says how many grams short you are, so you can order before you start.

## 📊 Stats

The Stats page adds up the prints of the last 3, 6, 12 or 24 months: how many, how much filament and what it cost, and how much went to failed prints. Below that are the grams by month, and by material, brand, printer and project. Each printer with a failed print shows its success rate, and **Why prints failed** counts the failed prints by their reason. A month is the month on the clock of the device you look from, and a print counts in the month it finished, not the month it was sliced. The costs come in three tiles: **Filament cost** from each spool's purchase price (spools without one add grams but no cost), **Electricity cost** from your printers' watts and rate per kWh, and **Total cost**, the two together. When the costs are in more than one currency, the tiles add them up in your default currency at the [exchange rates](settings.md#-exchange-rates), and **Total cost** says which currencies were converted; point at it for the rates' date. A currency with no rate is listed apart. A print waiting for a spool counts once you pick it. **Records** names the most printed model, your favorite filament by grams, the longest and shortest print, and the prints that took the most and least filament, counting successful prints only. Each printer's row also shows the kWh its prints took and what that cost, when it has its watts.

![The Stats page: prints, filament used and costs, records, filament by month, and grams by material, brand and printer, with each printer's electricity, why prints failed, and Slicer accuracy by filament and printer](images/stats.png)

Costs are what each print cost when it was logged (see [what Rollcall does with a print](#what-rollcall-does-with-a-print) and [power costs](#-power-costs)), so a price or rate you change today doesn't rewrite last year's numbers, and a spool you delete stays in them.

**Other use** is filament that left a spool without a logged print: a weigh-in that came out lighter, a quick deduct, a new remaining weight, or a reading from an NFC scale. It counts as used, in the month it happened and under the spool's material and brand, and shows as its own share next to what your prints took: in the **Filament used** and **Filament cost** tiles, as the grey part of each month's bar, and under each material and brand. Nothing is counted twice: for each spool and month, Rollcall takes what those changes removed, less what they put back, and never less than nothing. So a weigh-in that only confirms what your prints took adds nothing, and undoing a print doesn't count as use. Other use is priced like a print's filament, at the spool's price when it happened. Filament on spools shared with you counts for their owner.

**Slicer accuracy** shows how far the slicer's grams are from what your scale sees. It uses two weigh-ins of the same spool with only prints between them. The slicer said the grams of those prints. The scale saw the drop between the two readings. Each row is one filament on one printer, with the grams from the slicer and the scale and the difference: +6% means the scale saw 6% more than the slicer said. **Overall**, at the top, is the same difference over every pair, with how many weigh-ins went into it. A pair whose prints came from more than one printer, or were logged by hand, shows as **No single printer**. Bigger pairs count for more, since the grams are added up before the difference is taken. A pair counts in the months of its second weigh-in. Only your own spools count, also ones used up or archived since. To get numbers, weigh a spool before and after a few prints. Rollcall only reports the difference; it doesn't change your prints' grams.

How the pairs are chosen:

- A pair is left out when anything but a print changed the spool between the two weigh-ins: a quick deduct, a new remaining weight, a refill, or a print undone or deleted, even after the second weigh-in.
- A pair is left out when the slicer said under 20 g, where scale error matters too much.
- Two weigh-ins in a row with nothing between count as one: the later one. So if a reading was wrong, weigh the spool again.
- A weigh-in taken while one of the spool's prints was running doesn't start or end a pair. This matters for a scale that reports all the time. A print needs its start time, or how long it ran, for this.
- Some pairs are left out as implausible, and the card counts them: the scale saw less than half or more than twice what the slicer said, the empty spool's weight was changed between the two weigh-ins, or a reading was at or under the empty spool.

A print counts when it's logged, so a print logged after the next weigh-in falls in the wrong pair. Filament taken by a Spoolman-compatible client is a quick deduct, so those spools have no pairs.

When you update from a version before 0.2.0, Rollcall fills these in once for the prints and weight changes you already have, from the prices, rate and watts you have today, since the older values were never kept. It does that when the server starts (and after a backup is restored), and running it again changes nothing.

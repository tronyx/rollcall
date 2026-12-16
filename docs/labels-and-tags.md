# 🔖 Labels, barcodes and NFC tags

[← Usage](usage.md) · [All documentation](README.md)

## 🔖 QR labels

Print a label for each spool, and scan it with your phone's camera to open that spool's page next to the printer.

![A sheet of QR labels](images/labels.png)

- **One spool**: select **Print label** on its page.
- **Several spools**: select **Labels** in the bar at the top. Nothing is chosen to start with, since most visits are for a few new spools. Tick the ones you want, or use **Select all in stock** (every spool that isn't `empty` or `archived`), **Select shown** (what the filter box matches, added to what's chosen) and **Select none**.

The **Standard** design has a QR code, the color, brand, material and product, the print temperatures, a swatch, and the label code (or the diameter, if the spool has no code). Choose:

- **Design**: Standard, or one of your own (see [designing labels](#-designing-labels)).
- **Label size**, for the Standard design: 40 × 30, 50 × 30, 62 × 29 (Brother DK), or 70 × 40 mm.
- **Print on**: a label printer, which prints one label per page at the label's size, or paper, which prints a sheet with cut lines.
- **QR codes open**: the address your phone opens Rollcall at, such as `http://192.168.1.20:8080`. It starts out as the address in your browser, so change it if that's `localhost`.

The browser remembers these settings. In the print dialog, choose your label printer and set the margins to none, if it asks.

### 🎨 Designing labels

Select **Design your own** next to **Design** to make a label of your own, starting from the one shown. You choose:

- **Size**: one of the sizes above, or any width from 15 to 150 mm and height from 10 to 100 mm.
- **QR code**: on the left, on the right, or none.
- **Lines**, top to bottom, up to 8: each shows one thing, such as the color, brand, location, remaining weight, lot number, purchase date, a [custom field](settings.md#-custom-fields), or your own text, in one of four sizes, bold or not. A line with nothing to show for a spool is left out.
- **Bottom corner**: one more thing, such as the label code, next to an optional color dot.

The preview updates as you go. Give the design a name and save it; it's saved with your account, so it's there on your phone too. **Edit** changes a saved design, and can save it as a new one or delete it.

![The label designer, with the lines of a label and a preview](images/label-designer.png)

## 🔎 Barcode scanning

Scan a barcode or a Rollcall QR label to find a spool:

- **With a barcode scanner**: a USB or Bluetooth scanner works on any page, without opening anything first. Rollcall tells a scan from typing because a scanner types the whole code and Enter in a blink. With the cursor in a field, the scanner types into the field as usual.
- **With a phone or tablet camera**: **Scan** on the Spools page opens the camera. Point it at the barcode or label. It reads QR codes, EAN, UPC, Code 128 and Code 39. The camera needs Rollcall over HTTPS (or `localhost`); the button only shows where it works.

What happens:

- A Rollcall QR label or a location's NFC link opens that spool or shows that location's spools.
- A spool's **label code** opens that spool.
- A barcode Rollcall doesn't know yet, such as the UPC or EAN on a box, offers two things. **Add a new spool** opens **Add spool**, and when you save, the barcode is linked to that spool's filament. Or pick which of your filaments it's on. Either way you do it once. If the box's barcode is in the community catalog, the scan shows that filament and size with **Add spool**, which opens the form filled in from it.
- After that, scanning it lists your spools of that filament that aren't used up, fullest first, so you can open one. **Add another** opens [Add spool(s)](spools.md#-adding-more-of-a-filament) from your newest spool of that filament, used up or not, so a new box of the same filament takes a scan and a save. **Unlink** forgets the barcode.
- A 12-digit UPC and the same code read as a 13-digit EAN are the same barcode.

![A scan of a barcode Rollcall doesn't know yet, offering Add a new spool or a filament to link it to](images/scan-unknown.png)

Codes are your own: each account links its own. Nothing is looked up online.

## 📶 NFC tags

An NFC sticker on a spool can be one of two kinds. Pick one when you write it:

| | For the printer (OpenSpool) | Tap to open (link) |
| --- | --- | --- |
| Holds | the filament, in the [OpenSpool](https://openspool.io/) format, and the spool's id | the spool page's address |
| An OpenSpool reader on the printer | sets the filament's type, color, brand and temperatures | can't use it |
| Tapping it with a phone, screen on | does nothing; use **Scan tag** | opens the spool's page, on Android and iPhone |
| **Scan tag** in Rollcall | opens the spool | opens the spool |
| Stickers | NTAG215 or NTAG216 | any, NTAG213 too |

Choose OpenSpool if you have an OpenSpool reader, and a link if you just want a quick way into Rollcall from your phone.

NFC tags and [QR labels](#-qr-labels) work side by side: put both on a spool, the QR label for any phone's camera and the NFC tag for the printer's reader.

- **Write a tag** on a spool's page with **Write NFC tag**, choose **For the printer (OpenSpool)** or **Tap to open (link)**, then hold the tag to the back of your phone. Rollcall reads the tag first, then writes it: keep holding it until it says it's written. Lift it too soon and it isn't written; hold it there again.
- **Scan a tag** from the dashboard with **Scan tag** to open its spool. An OpenSpool tag that another app wrote has no spool in it, so Rollcall lists up to 5 of your spools that fit it (same brand and material, closest color first) to open, or **Add as a new spool** opens **Add spool** filled in from the tag.
- **Link a tag**: every NFC tag has a serial number of its own. Rollcall links the serial of a tag it writes to the spool, and the serial of another app's OpenSpool tag to the spool that fits it that you pick, so **Scan tag** finds the spool by it next time. On a spool's page, **NFC tags** under **This spool** lists the tags linked to it, and **Link a tag** links one more: scan any tag, even one written by another app or one you can't write. A spool can have several tags. A tag is on one spool at a time: when the tag you scan is on another spool, Rollcall asks before moving it. **Remove** unlinks a tag.
- **Tag a location**: **NFC tag** next to a location under **Settings › Locations** writes a link to it. Tapping it with any phone, or scanning it with **Scan tag**, shows the spools there, and **Move with a tag** on a spool's page puts the spool in the location whose tag you scan, such as a dry box.
- **On the printer**, an [OpenSpool reader](https://openspool.io/) reads an OpenSpool tag when you load the spool and sets its type, color, brand and nozzle temperatures, for example in a Bambu AMS slot.

An OpenSpool tag holds one `application/json` record, as OpenSpool describes:

```json
{"protocol":"openspool","version":"1.0","type":"PLA","color_hex":"FFAABB","brand":"Polymaker","min_temp":"190","max_temp":"230","bed_min_temp":"55","bed_max_temp":"65","subtype":"Silk","rollcall_id":"0192f0a4-7b1c-7d2e-9f00-123456789abc"}
```

- `type` is the slicer's filament type for the spool's material, so Silk PLA and Matte PLA are written as `PLA`.
- `min_temp` and `max_temp` are the filament's nozzle temperatures. When it has none, they're the usual range for its type.
- `color_hex` is the filament's color, without the `#`.
- `bed_min_temp` and `bed_max_temp` are the filament's bed temperatures, left out when it has none. `subtype` is its finish, such as `Silk`, `Matte` or `CF`, and `Basic` when it has none or is glossy. OpenSpool's own readers ignore these three; the community [Snapmaker U1 Extended Firmware](https://github.com/paxx12-snapmaker-u1/SnapmakerU1-Extended-Firmware/blob/main/docs/design/openspool.md) reads them.
- `rollcall_id` is the spool's id, which only Rollcall reads.

Change a spool's filament and write its OpenSpool tag again to update it. A link tag never needs rewriting. Scanning also opens a tag that holds just a spool's id as text.

Writing and scanning in Rollcall use Web NFC, which Chrome on Android has, and only over HTTPS (or `localhost`); the buttons appear only where it works. On an iPhone, or over plain HTTP, write the tag with an app such as NFC Tools: a URL record with the spool page's address for a link tag, or a MIME record of type `application/json` holding the JSON above, with the spool's id from its page address, for an OpenSpool tag. Any phone with NFC opens a link tag.

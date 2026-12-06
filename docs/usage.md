# 🚀 Usage

[← All documentation](README.md)

## 🔐 Accounts and signing in

Rollcall asks you to sign in before it shows anything.

- **The first account is the admin.** On a new install, or the first time you open Rollcall after updating to a version with sign-in, the login page asks you to create the admin account. Do it right away, before anyone else on your network can.
- **Registration is off by default.** The admin can turn on **Let people create their own accounts** in **Settings › Accounts**. While it's off, the login page has no sign-up, and only the admin can add accounts.
- **The admin manages accounts** in **Settings › Accounts**: add one, pick its role, reset a password, or remove an account. There's always at least one admin, and you can't remove your own account.
- **Roles**: every account is an **Admin**, a **Member** or **View only**, and an admin picks which next to the account's name. An admin does everything, including accounts, backups and the server's settings. A member has its own inventory and what others share with it; an account that registers itself is a member. A [view-only account](#-view-only-accounts) looks and changes nothing. The last admin can't be made anything else.
- **Your account** in **Settings** changes your password (which signs out your other devices and revokes your API tokens) and signs you out.
- **Who is signed in**: your username shows at the right of the bar on every page. Select it for **Your account** and **Sign out**. On a phone, both are under **More**, below **Signed in as**.
- **Local network addresses**: **Let everyone connect to addresses on the local network**, in **Settings › Accounts**, is on by default, so anyone can connect a printer or send notifications to a server at home. Turned off, only admins can use local addresses for printer connections and notification channels (ntfy, Home Assistant, Gotify, webhooks); everyone else can use public addresses only, and their channels and printers already set up for local addresses stop. Turn it off if you open registration to people you don't know, since otherwise they can make Rollcall connect to devices on your network. Addresses on the machine Rollcall runs on (`localhost`, `127.0.0.1`) and link-local addresses are for admins only, whichever way this is set.
- **Storage for each account**: an admin can set **Storage for each account (MB)** in **Settings › Accounts** to cap the room an account's photos and uploaded model files take. It's empty by default, which means no limit. An upload that doesn't fit is refused with a message that says so, and nothing is deleted when an account is already over a new limit: it can't add more until it makes room. Photos count for the owner of the spool, filament or equipment they are of. Files read from the [library folder](#-model-library) and model pictures don't count. **Settings › Your account** shows how much you use.
- **Too many tries**: after 10 failed sign-ins from one address in 15 minutes, or 10 new accounts in an hour, Rollcall answers "Too many…" until the time is up.
- **Updates**: when a newer build of the image or download you run is out (a release on `latest`, a preview on `develop`), admins see a note at the top of each page with the number of changes and a link to them. **Dismiss** hides it until the next one. Turn the check off with `UPDATE_CHECK=false` (see [configuration](configuration.md)).
- **The AI step**: the admin picks in **Settings › AI** whether an AI model helps read product pages and photos of labels: none, a model on your own server (such as Ollama), or Claude with an API key. See [the AI step](configuration.md#-the-ai-step).
- **API tokens**, also in **Settings › Your account**, let scripts sign in as you. Rollcall shows a new token once, so copy it then. Scripts send it as `Authorization: Bearer <token>`. Changing or resetting the account's password revokes all of its tokens, so make new ones after. See [API tokens](#-api-tokens) for what a token may do and how long it lasts.
- **Forgot your password?** Ask the admin to reset it. If you're the only admin, run this in the container to get a new random password:

  ```bash
  docker compose exec rollcall rollcall reset-password USERNAME
  ```

A sign-in lasts 30 days from the last time you used it, and 90 days at most; after that you sign in again. On an HTTPS page the sign-in cookie is marked secure. After 10 wrong passwords from one address, or 30 for one account, in 15 minutes, signing in waits (see [troubleshooting](troubleshooting.md#-too-many-failed-sign-ins)).

### 👀 View-only accounts

A view-only account is for someone who should see your filament and never change it: a housemate, a friend picking a color, a wall display, a dashboard. Add one in **Settings › Accounts** with the role **View only**, or change an account to it.

- It sees what a member would: its own inventory (which stays empty, as it can't add to it) and what others share with it. To show it yours, open **Settings › Locations**, then **Share all your locations at once**, and enter its username. That shares every location you have now; a location you add later isn't shared until you share it, and spools with no location stay yours alone. **Stop sharing all** undoes it.
- It changes nothing. The pages leave out the buttons that add, edit, move, weigh, log and delete, a **View only** chip sits in the bar on every page, and **Settings** has only what it can use. If a change is tried anyway, Rollcall says the account is view only.
- It can still sign in and out, change its own password, and make its own [API tokens](#-api-tokens), which only read.
- The server enforces this, not just the pages: every request from a view-only account that would change something is refused, whether it comes from the web interface, an API token, a scale or an AI assistant. A location shared with it to edit is still only viewed.

Prints, printers, equipment, models and stats belong to each account and aren't shared, so a view-only account sees those pages empty.

### 🔑 API tokens

Under **Settings › Your account**, **API tokens** makes a token for a script, a scale, a dashboard or an AI assistant. Pick what it can do and how long it lasts:

| It can | What that means | For |
| --- | --- | --- |
| **Read and write** (`write`) | Everything a member can do, and nothing that needs an admin: no backups, accounts or server settings, even when the token is an admin's | The [slicer script](#-prints-from-your-slicer), a [scale](#%EF%B8%8F-a-scale-that-reads-nfc-tags), an AI assistant that may change things |
| **Read only** (`read`) | Looks, and changes nothing | A dashboard, Home Assistant sensors, an AI assistant that should only look |
| **Full access** (`full`) | Whatever your account can do, admin features included | A script that downloads backups |

- New tokens are **Read and write** and **Never expire** unless you pick otherwise. **It lasts** can be 7, 30 or 90 days or a year; after its last day the token is refused with a message that says it has expired, and the list marks it **Expired** until you delete it.
- A token never does more than its account. A view-only account's tokens only read, and when an account's role changes, its tokens follow.
- The list shows what each token can do, when it was last used (to within a few minutes) and when it expires.
- **Tokens from before 0.2.0** keep working exactly as they did, which is **Full access** with no expiry. To narrow one, make a new token with the access it needs, put it where the old one was (the slicer's `--token`, the scale, the assistant), and delete the old one. A token's access can't be changed after it is made.
- A token can't make a token with more access than it has itself.

## 🎨 Themes

Under **Settings › Appearance**, pick a color theme and whether Rollcall is light, dark, or follows your device. Besides Rollcall's own orange, there are themes in the colors of Bambu Lab, Prusa, Snapmaker, Elegoo, Creality and Anycubic, each in light and dark. The choice is kept in the browser, so your phone and your computer can each have their own.

![Settings › Appearance: light, dark or match device, the seven themes, and workshop mode](images/appearance.png)

Dark mode uses neutral greys with a hint of the theme's color, in three steps: the page, the cards on it, and fields and other raised things on a card. Lines around cards, buttons and fields are strong enough to see in a dim room.

Messages such as **prints need a spool picked**, errors and confirmations take a tint of the theme's color, and an icon says which kind each one is, in the same shape and color in every theme: an amber triangle for a warning, a red octagon with an × for an error, a green circle with a check mark when something worked, and a circle with an *i*, in the theme's color, for information.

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

## 🤝 Your inventory and sharing

Each account has its own spools, filaments, locations, printers, equipment, prints, and settings. Other accounts can't see them. Brands and materials are one list for everyone.

To add many locations at once, such as 36 dry boxes, set **How many** when adding one in **Settings › Locations**. Rollcall names them "Dry box 1" to "Dry box 36", all of the same kind, place and size, and skips a name you already have. **Start at** adds more later, from 37 on.

To let someone else see some of your spools, share a location with them. In **Settings › Locations**, select **Share** next to the location, then enter their username and pick an access level:

- **Can view**: they see the spools in that location, with their weight history, humidity, photos, and tuned settings, but can't change anything.
- **Can edit and add**: they can also log weight and prints, edit the spools, add humidity readings and photos, and add new spools to that location. Spools they add are still yours.

On the dashboard, your own spools come first under **Your spools**, and each person's follow under **Shared with you by** their name. **Yours** and **Shared with you** above the list show one or the other. The numbers at the top count your own spools and say how many more are shared with you, so someone else's dry box doesn't look like your stock.

A spool you can only view says **View only** on its card and page instead of offering buttons that wouldn't work. It also doesn't show what its owner paid: the price, the discount and what the filament left is worth are for the owner and for people who can edit (the API leaves `purchase_price` and `discount_note` empty for a view-only spool).

Shared spools show the owner's name on the card. Only the owner can delete a spool, edit its filament or tuned settings, or take it out of the shared location. Someone with edit access can move a spool only between your locations that they can edit. A location shared with you is listed under **Shared with you**, where you can **Leave** it.

To share everything in one step, open **Share all your locations at once** under the list in **Settings › Locations**, enter a username and pick the access. It shares each location you have now, the same as sharing them one by one, and **Stop sharing all** takes them all back. This is how a [view-only account](#-view-only-accounts) gets to see a whole inventory.

When an admin removes an account, its whole inventory is removed with it.

## ➕ Adding a spool

Select **+ Add spool**. The quickest way is **Search the community catalog**: type the brand, material and color, such as `Polymaker PETG blue`, and pick the color (or one of its sizes, when it comes in several). Rollcall fills in the brand, material, color, temperatures, drying, weight, diameter, and the empty spool's weight when it's known, and you check the form before saving.

![The Add spool form, filled in from the community catalog](images/add-spool.png)

The catalog combines two community lists: the [Open Filament Database](https://openfilamentdatabase.org/), about 16,000 colors from almost 200 brands, and [SpoolmanDB](https://github.com/Donkie/SpoolmanDB), about 6,600 colors from almost 90 brands. Results from SpoolmanDB say so. A color in both shows once, with the details of both. Rollcall downloads them the first time someone searches, keeps a copy, and refreshes them once a day. See [configuration](configuration.md#-the-filament-catalog) to point them somewhere else or turn either off.

You can also paste a product link from Amazon or a manufacturer's store and select **Fetch details**. Rollcall fills in the brand, material, color, weight, diameter, and recommended temperatures. Check the form before you save it:

- Fields that Rollcall guessed are amber and say **check**.
- Fields it needs but did not find are red and say **not found**. Optional ones it didn't find just say **not found, optional**.
- Nothing is saved until you select **Save spool**.

You can also select **Enter manually** and fill in the form by hand. A second spool of the same brand, material, and color reuses the filament's details, so you only enter the weights, price, and location. When what you typed is a filament you already have, the form says how many spools of it you have and offers **Buy it again instead**, which skips the rest of the form.

**Material** lists the materials Rollcall knows. For one that isn't there, such as wood-filled PLA or PEEK, pick **Add a material…** and type its code as the box has it (`PLA-WOOD`, `PEEK`). It joins the list when you save the spool, for every account, with starting values taken from what its code says: `PLA-WOOD` is filed with PLA and starts with PLA's temperatures and drying settings, and a code with `CF` or `GF` in it is marked abrasive. A catalog entry, a product page or an imported file that names a new material adds it the same way. Admins tidy the list under **Settings › Materials** (see [the spool page](#-the-spool-page)).

Under **Colors**, pick the filament's color, or several for a dual-color, tri-color or rainbow filament (up to eight, in order). **Pick a color** opens your device's color picker, **+ Color** adds another, the **×** on a color removes it, and you can type or paste hex codes instead. With more than one color, **The colors are** says how the filament carries them: **Side by side** for dual and tri-color filament that shows every color at once, or **Changing along the spool** for rainbow and gradient filament.

**Finish** is how the filament looks: glossy, matte, silk, translucent, sparkle, glow in the dark, marble, wood or carbon fiber, or **Not set**. Rollcall fills it in from the catalog when the entry says, and otherwise goes by the names, so "Silk Gold" starts as silk and "Galaxy Black" as sparkle. The form says when it did, and you can change it.

The swatch next to the colors shows how the filament will look everywhere in Rollcall: silk has a sheen, matte is flat, translucent looks like tinted glass (thinner the higher the filament's TD value), sparkle has flecks, and several colors sit side by side or blend from the hub outwards. A filament with no color set that is called natural or clear gets an off-white or a see-through swatch instead of the "no color" checker. Printed labels keep to the plain colors, so they print well on any label printer.

Under **This spool**, pick whether it **comes as** a **Spool** or a **Refill**. A refill is filament sold without a spool of its own, to put on a reusable spool. For a refill, the empty spool weight is that reusable spool's, for weighing it on one, and the catalog's spool weight isn't filled in. Refills have a **refill** tag on their card.

For a refill, **Reusable spool it goes on** lists the reusable spools you keep, such as a Bambu Lab or Marswork spool. Picking one fills in its empty weight. An admin keeps the list under **Settings › Reusable spools**: each spool's name and what it weighs empty, weighed once on a kitchen scale. The list starts with Bambu Lab's reusable spool at 255 g (with its cardboard core), Marswork's at 203 g and Sunlu's at 180 g. These are typical weights; a maker can change its spools, so weigh one of yours and correct the entry if it differs.

![Settings › Reusable spools, with the Bambu Lab, Marswork and Sunlu spools and their empty weights](images/reusable-spools.png)

For a regular spool, Rollcall suggests the empty weights other people measured for that brand's spools, under **Empty spool weight (g)**. Tap one to fill it in. The weights come from [spoolz](https://github.com/jtrmal/spoolz), a public domain list built into Rollcall; weighing one of your own empty spools is still the surest.

**Lot number** keeps the batch printed on the box or spool, so you can tell two batches of one color apart. Labels and search show it.

### 📷 Reading a label

When an admin has set up [the AI step](configuration.md#-the-ai-step), **Read a label** in **Add spool** takes or picks up to three photos of the spool's label, its box or its bag. The AI model reads the brand, material, product line, color, temperatures, drying, net weight, diameter and lot number from them, and every field it filled is marked **check** in the form. A field the label doesn't show stays empty; nothing is guessed from the material. On a phone, the button offers the camera.

Then Rollcall looks for the filament in the [community catalog](#-adding-a-spool) (the Open Filament Database and SpoolmanDB), by the brand, material and color the label shows:

- **Found**: **Is it one of these?** lists up to five records of that brand and material whose color fits, best first. Pick one, and the form is filled in from the catalog's record, in the size the label shows, with the lot number from the label and any temperature the catalog leaves out. **None of these: add a new filament from the label** fills it in from the label instead.
- **Not found**: the form is filled in from the label as a new filament, and says so.

Either way, if you already have that filament, the form says so and offers **Buy it again instead** (see [below](#%EF%B8%8F-buying-a-filament-again)).

![Add spool with Read a label between the catalog search and the product link](images/read-a-label.png)

The page shrinks each photo to a JPEG of at most 1568 pixels on its long side before sending it, so a photo of several MB goes as about 200 KB. The photos go to the model and are not kept. With Claude, reading a label costs about as much as reading a product page. A model on your own server has to be one that takes pictures, such as `qwen2.5vl`, `llama3.2-vision` or `gemma3`; a text-only model answers with an error, which the form shows. Sharp, straight-on photos in good light read best, and the label's small print (temperatures, lot number) is where a closer photo helps.

Two more ways in: **Paste the order email** adds everything in an order confirmation at once (see [below](#-from-an-order-email)), and scanning a box's barcode that Rollcall doesn't know offers **Add a new spool**, which links the barcode to the filament when you save (see [barcode scanning](#-barcode-scanning)).

If you have several of the same spool, such as two 1 kg rolls, set **How many spools** and enter one spool's net weight. They stay one entry: the card shows `2 × 1,000 g` and the weight left across all of them, and, once some are used up, how many spools are left. The dashboard counts each spool. To add or take off spools later, change **Spools** when you edit it. Rollcall adds or takes off full spools of filament and logs that in the history.

![A spool card for an entry with two 1 kg spools](images/card-several-spools.png)

### 🛍️ Buying a filament again

**Buy again** adds new sealed spools of a filament you already have. It's on the card of a used-up or archived spool (tick **Show empty spools** to see them), on every spool's page, and next to each filament under **Time to reorder**.

It asks only what changes from one purchase to the next: how many spools, the weight of each, the price, the date and the lot number. The filament, the empty spool weight, the shop and the currency come from the spool you started from.

For filament that came as a refill the button says **Refill**: the new entry is a refill too, for the same reusable spool and its empty weight.

Several spools stay one entry with a count. If you already have a sealed entry of that filament, Rollcall asks whether to add the new spools to it, as under [duplicates](#-duplicates), so sealed stock of one filament stays one card.

### 🛒 Time to reorder

**Time to reorder**, above the spool list, is your shopping list. A filament gets on it in two ways, and each line says why:

- **By count**: you have fewer spools left than you keep. Set **Keep at least** on the [spool page](#-the-spool-page), under **Filament**.
- **By use**: it runs out soon at the pace you use it, such as "about 9 days left at 32 g a day". Rollcall works out the grams a day from your prints, quick deducts and weigh-ins over the last 30 and 90 days, with the last 30 counting double. A filament you haven't used in the last 30 days isn't suggested this way.

How soon is "soon" is yours to set: **Warn me this many days ahead**, under **Settings › General › Reorder suggestions** (14 days to start with; each account has its own). Set it to 0 to go by the spool count only. The same place lists what you're using with how long each lasts, and the same for each material with all its colours together.

For a filament you don't want to buy again, select **Not this one** on its line (or **Don't suggest** in the settings, or on the spool page next to **Reorder**). It stays off the list for running out, and still shows when you set a count for it. **Suggest again** puts it back.

With a [notification](#-notifications) channel that's told about low stock, you hear about each filament once when it gets on the list, and not again until you've restocked it and it runs low once more.

![A Discord message from Rollcall: time to reorder HATCHBOX PLA True Black, about 14 days left at 37.7 g a day](images/notify-discord.png)

### 🔁 Duplicates

When you save a sealed spool and you already have a sealed entry of the same filament, kind (spool or refill) and spool size, Rollcall asks whether to **Add to the existing entry** or **Keep separate**. A spool's page also lists your other entries like it, with **Merge into this one**. Merging makes one entry: the spools, weights and prices add up, the furthest status wins (an opened spool stays opened), and photos, humidity readings, custom field values and prints move over. The merged entries' weight history becomes one line, **Merged in 1 spool**, which has no Undo. Only sealed entries are offered, since an open spool is tracked by itself, and only the owner can merge.

To track one spool of an entry by itself, such as the one you put on a reusable spool and in the dryer, use **Take one out** under **This spool**. It gets an entry of its own for the same filament: the spool in use, with what's left of it, or else a sealed one. The rest stay in their entry, sealed, with the weights and price shared out and a line in each weight history. Its label code, tags, photos and printer slots stay with the entry, and custom field values are copied. Setting one spool of a sealed entry to **Active** or **Drying**, or picking an entry of several for a printer slot, takes one out by itself, and the page moves to the new entry. A spool's page lists your other entries of the same filament.

![A spool's page listing another entry of the same filament, with Merge into this one](images/duplicates.png)

[Link parser](link-parser.md) explains how a page is read.

### 🛒 From an order email

**Paste the order email** under **+ Add spool** adds everything you bought at once. Paste the email's text (Amazon, a maker's store and most shops work), and Rollcall reads each line that names a filament material, with the brand, color, weight, how many and the price it finds near it. A 2-pack counts as two spools at half the price each, and a store's own email (such as the Bambu Lab store's) gives its brand to items that don't name one.

Check each one, untick what isn't filament, pick a location and the day you bought them, and **Add** puts each in as one entry of sealed spools. Nothing in the email is sent anywhere else, and no AI is used.

## ⚖️ Updating the weight

Each spool card has these buttons:

| Button | What it does |
| --- | --- |
| `−10g`, `−50g` | Subtract that amount. Set your own two amounts under **Settings › General**, **Quick deduct buttons** |
| `−…` | Subtract an amount you type |
| **Log print** | Subtract the grams that a print used |
| **Undo** | Reverse the last change |

Every change is written to the spool's history.

Rollcall asks before a change uses a spool up. If you take more than is left, it says how much is left and offers **Take the rest**, which sets the spool to 0 g and marks it `empty`. Nothing changes until you confirm. An amount of more than the spool ever held (its full weight and a tenth over) is refused, since that is a slip such as `2500` for `25.00`.

For a print that used several filaments, select **Log print** and then **More than one filament? Log them together**. The form has a row for each filament, with its spool and grams, and **+ Another filament** adds a row. All of them are taken together as one print, or none are if something is wrong with one. **Log by hand** on the Prints page opens the same form.

### ⚖️ A scale that reads NFC tags

A scale you build (an ESP32 with a load cell and an NFC reader, say) can send its reading straight to Rollcall. Put the spool on it, and it sends what the spool's [NFC tag](#-nfc-tags) holds with the weight:

```sh
curl -X POST https://rollcall.example.com/api/spools/scale \
  -H "Authorization: Bearer YOUR_TOKEN" -H "Content-Type: application/json" \
  -d '{"spool": "<what the tag holds>", "tag_uid": "04:A2:3B:4C:5D:6E:70", "weight_g": 1043.5}'
```

- `weight_g` is the reading with the spool on it. Rollcall takes off the empty spool's weight, as for **Weigh**, and logs a weigh-in "From the scale". The spool needs its empty weight set.
- `spool` is what the tag holds: an OpenSpool tag's JSON (or just its `rollcall_id`), a link tag's address, or the spool's label code.
- `tag_uid` is the tag's serial number. Send it with `spool` once, and Rollcall remembers it, so after that a reader that only sees serial numbers can send `tag_uid` alone.
- The same reading again, within a gram, logs nothing, so the scale can send every few seconds. The answer has the spool and `changed`.
- Make an [API token](#-api-tokens) under **Settings › Your account** for the scale. It needs **Read and write**, which is what a new token gets.

## 🛒 How you got a spool

Every spool records how you got it. You fill this in when you add the spool, or later on its page:

- **Acquired**: **Bought** (the default), **Gift**, or **Other**.
- **On**: the date you got it.
- **From**: the store, website, or person. When you add a spool from a link, this starts out as the link's site, such as `amazon.com`.
- **Price, if known**: leave it empty for gifts or when you don't remember.
- **Bought at a discount**: tick it and describe the deal, such as "Black Friday, 30% off". The spool page shows it next to the price.

## 🧵 The spool page

Select a spool's color name to open its page. It has:

![A spool's page](images/spool-page.png)

- The same weight buttons, plus **Weigh** and **Set remaining**:
  - **Weigh**: enter what the scale shows for the whole spool. Rollcall subtracts the empty-spool weight and shows what's left before you save. It also says what it expects the scale to show (the filament it thinks is left plus the empty spool), so a wrong reading stands out. A reading under the empty spool's weight, or one that leaves nothing, gets a warning and has to be confirmed before the spool is marked `empty`. A reading of more than a full spool of that size weighs isn't saved; check it, or correct the net weight under **This spool** first. If the spool has no empty-spool weight yet, Weigh asks for it once and keeps it. For an entry with several spools, weigh the one in use; the others count as full.
  - **Set remaining**: type the remaining weight directly. Rollcall logs the difference as a correction.
- **Status** and **Location**, which save as soon as you pick one. If the location is full, Rollcall asks first (see [locations](#-locations-and-status)).
- The weight history, latest first, with **Undo** on the latest change and **Show all** for older ones.
- **This spool**: edit the status, location, the number of spools, whether it came as a spool or a refill, weights, how you got the spool, label code, lot number (which you can also enter when adding the spool), last drying date, and notes. The remaining weight only changes through the weight buttons, so the history stays complete.
- **Filament**: edit the brand, material (or add a new one), color name, colors, how several colors sit together, finish, diameter, temperatures, speeds, drying settings, TD value, and product page. Spools of the same product share these details, so the page tells you when a change affects more than one spool.
- **Humidity**: hygrometer readings for this spool. See below.
- **Dry by**: for an open spool, when its material says it's due for drying, counted from when it was opened or last dried. Past that, the spool gets a **needs drying** tag; **Dried it today** starts the count again, and so does taking a spool out of the dryer: changing its status from **Drying** to anything else sets its last drying date to that moment, unless you set the date yourself. Admins set the days per material under **Settings › Materials**, along with the default temperatures, drying settings and density that new filaments start from.
- **Settings › Materials** is also where admins look after the list of materials, which every account shares. Anyone adds a material by using it on a spool; only admins add one there directly, rename it (its name, its code, and the **group** the dashboard's material filter files it under), or **Remove** it. A material can be removed only while no filament of any account uses it, and the list says how many do.
- **Abrasive**: carbon and glass fibre filaments wear out brass nozzles. They're marked from their material (change it under the filament's **Abrasive**), and Rollcall warns when one goes in a printer slot of a printer without **Hardened nozzle** ticked.
- How many metres are left, worked out from the filament's density and diameter.
- **Tuned settings**: what you've dialed in for this filament on each printer. See below.
- **Reorder**: the fewest spools of this filament you like to keep. When fewer are left (empty and archived spools don't count), the dashboard lists it under [**Time to reorder**](#-time-to-reorder), and a low stock notification says so. Under it is how long what you have lasts at the pace you use it.
- **Delete spool…** (**Delete entry…** for several spools): removes it and its history, after asking. To keep the history, set the status to `archived` instead.

The page has its own address, `/spools/<id>`, so you can bookmark it.

### 🎨 Colors that go with it

For a multi-color print, a spool's page lists your other spools in stock whose colors go with it, by the color wheel: the opposite color, the ones next to it, a three-way split and a split opposite. It only pairs spools that print together: the same material family (PLA with PLA+ and silk PLA, ABS with ASA), and not support materials. Black, white and greys go with anything, so they get no suggestions.

Near a holiday (two weeks before it, or all of Pride Month), a spool whose color is one of the holiday's also shows your spools of its other colors, such as green and gold next to a red in December, and which colors you don't have.

### 📸 Share images

**Share image** on a spool's page makes a picture of it, with its color, what's left and its tags; **Share your stock** on the Stats page makes one of everything you have in stock, with its colors, weight, worth and materials. A phone opens its share sheet; a computer saves the PNG.

## 🏷️ QR labels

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
- **Lines**, top to bottom, up to 8: each shows one thing, such as the color, brand, location, remaining weight, lot number, purchase date, a [custom field](#-custom-fields), or your own text, in one of four sizes, bold or not. A line with nothing to show for a spool is left out.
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
- A barcode Rollcall doesn't know yet, such as the UPC or EAN on a box, offers two things. **Add a new spool** opens **Add spool**, and when you save, the barcode is linked to that spool's filament. Or pick which of your filaments it's on. Either way you do it once.
- After that, scanning it lists your spools of that filament that aren't used up, fullest first, so you can open one. **Add another** opens [Buy again](#%EF%B8%8F-buying-a-filament-again) from your newest spool of that filament, used up or not, so a new box of the same filament takes a scan and a save. **Unlink** forgets the barcode.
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

NFC tags and [QR labels](#%EF%B8%8F-qr-labels) work side by side: put both on a spool, the QR label for any phone's camera and the NFC tag for the printer's reader.

- **Write a tag** on a spool's page with **Write NFC tag**, choose **For the printer (OpenSpool)** or **Tap to open (link)**, then hold the tag to the back of your phone.
- **Scan a tag** from the dashboard with **Scan tag** to open its spool.
- **Tag a location**: **NFC tag** next to a location under **Settings › Locations** writes a link to it. Tapping it with any phone, or scanning it with **Scan tag**, shows the spools there, and **Move with a tag** on a spool's page puts the spool in the location whose tag you scan, such as a dry box.
- **On the printer**, an [OpenSpool reader](https://openspool.io/) reads an OpenSpool tag when you load the spool and sets its type, color, brand and nozzle temperatures, for example in a Bambu AMS slot.

An OpenSpool tag holds one `application/json` record, as OpenSpool describes:

```json
{"protocol":"openspool","version":"1.0","type":"PLA","color_hex":"FFAABB","brand":"Polymaker","min_temp":"190","max_temp":"230","rollcall_id":"0192f0a4-7b1c-7d2e-9f00-123456789abc"}
```

- `type` is the slicer's filament type for the spool's material, so Silk PLA and Matte PLA are written as `PLA`.
- `min_temp` and `max_temp` are the filament's nozzle temperatures. When it has none, they're the usual range for its type.
- `color_hex` is the filament's color, without the `#`.
- `rollcall_id` is the spool's id, which only Rollcall reads.

Change a spool's filament and write its OpenSpool tag again to update it. A link tag never needs rewriting. Scanning also opens a tag that holds just a spool's id as text.

Writing and scanning in Rollcall use Web NFC, which Chrome on Android has, and only over HTTPS (or `localhost`); the buttons appear only where it works. On an iPhone, or over plain HTTP, write the tag with an app such as NFC Tools: a URL record with the spool page's address for a link tag, or a MIME record of type `application/json` holding the JSON above, with the spool's id from its page address, for an OpenSpool tag. Any phone with NFC opens a link tag.

## 🎯 Tuned settings

The filament's temperatures and speeds are the maker's ranges. **Tuned settings**, on the spool page, hold what actually works for you: nozzle and first-layer temperature, bed, speed, max volumetric speed, flow ratio, pressure advance, retraction, fan, and drying.

![Tuned settings for a filament on two printers](images/tuned-settings.png)

- Select **+ Add** and choose a printer, or **Any printer** for settings that apply everywhere. Add your printers on the [equipment page](#-printers-and-equipment) first.
- **Nozzle size** is **Any nozzle** unless you pick one. Pick a size when the settings differ by nozzle, such as a higher temperature and volumetric speed with a 0.6 mm nozzle. A printer gets one set for each nozzle size, and one for any.
- Fill in only what you changed. Empty fields fall back to the filament's values, which the form shows in grey and the summary shows as "maker".
- Tick **I've printed with these settings and they work** to mark them tested. The date you first marked them is kept until you untick it.
- The settings belong to the filament, so every spool of it shows them. Deleting a printer deletes its settings too.

### 📤 Export to your slicer

Select **Export** on a set of tuned settings to download it as a filament preset for **OrcaSlicer** or **Bambu Studio**. Then, in the slicer, choose **File › Import › Import Configs…** and pick the file.

- **Preset name**: the filament and the printer, and the nozzle size for settings that have one ("@X1C 0.6 nozzle"), ending in "(Rollcall)". Change it if you like. The preset's notes say which nozzle it was dialed in with.
- **Based on**: the slicer's own generic preset for the material, such as `Generic PLA @System` in OrcaSlicer, or `Generic PLA @BBL A1` in Bambu Studio for an A1. The preset keeps everything else from it, such as cooling and start G-code. Rollcall suggests one from the material and the printer's name or model. If your slicer doesn't have that preset, it skips the import, so pick one it has, or leave the field empty for a standalone preset.
- The preset gets the nozzle and first-layer temperatures, the bed temperature for the textured and smooth PEI plates, max volumetric speed, flow ratio, pressure advance, retraction, fan, the maker's temperature range, the brand, type, color, diameter, and density. Empty tuned values use the maker's, as the summary shows. Print speed and drying have no filament setting in the slicers, so they aren't exported.
- Rollcall remembers which slicer you picked last.
- Rollcall also remembers the preset name, so [prints](#-prints-from-your-slicer) made with it are taken from this filament's spool.

## 💧 Humidity

If you keep a hygrometer in a dry box or dryer, log its readings on the spool page under **Humidity**: select **+ Add reading**, and enter the humidity, and optionally the temperature and a note. The time starts out as now.

The newest 200 readings show at first; **Load older readings** brings in more. The latest reading shows a tag: **Dry** under 20%, **OK** up to 40%, and **Humid: dry it soon** above that. A line shows the trend of the last 30 readings.

![Humidity readings with a trend line](images/humidity.png)

A hygrometer usually measures a place, not one spool. Under **Settings › Locations**, each location shows its newest reading and a trend line; select it (or **+ Humidity reading**) to log one by hand and to look through or delete the past ones. A reading for a location goes for every spool kept there and in the locations inside it, so the spool page shows it too, marked with the place. A spool in a box that has no reading of its own uses the nearest place around it that has one.

To hear about damp filament, set **Humidity alert above (%)** under **Settings › General**, and tick **Humidity over your limit** on a [notification](#-notifications) channel. You're told once when a spool's latest reading (from the last day) is over the limit, and again only after it has dropped three points under it and risen back. A location over the limit is told once for the place, with how many open spools are in it, not once for each spool.

A sensor can also write the readings by itself, over MQTT. See [sensors over MQTT](#-sensors-over-mqtt).

## ♨️ Drying

When a spool goes in the dryer, select **Dry it…** under **Drying** on its page. Give the temperature, the hours, and the dryer (any [equipment](#-printers-and-equipment) item with "dryer" in its name or kind); the first two start from what the filament or its material says. To dry several spools at once, use **Select** above the spool list and then **Dry…**; leave temperature and hours empty there to use each filament's own.

The spool's status becomes **Drying**, and its page shows how long is left. When the time is up Rollcall sets it back to **Active**, notes the time as **Last dried**, and tells you if a [notification](#-notifications) channel has **Drying finished** ticked. **End now** does the same early. A run without hours goes on until you end it. Changing the status by hand ends the run too.

Each run stays in the spool's **Drying** history, with how long it ran, how hot, and in which dryer. You can still set the status to **Drying** by hand without a run, as before.

## 📷 Photos

Add your own photos to a spool, to a filament, or to a piece of equipment or an accessory. Select **+ Add photos** and pick one or more JPEG, PNG, WebP, GIF, or AVIF images, up to 20 MB each. On a phone, you can take the photo right away. If the admin set a [storage limit](#-accounts-and-signing-in), a photo that doesn't fit in what the spool's owner has left is refused.

- **Photos of this spool**, on the spool page: the label, the box, a print you made with it.
- **Filament photos**, on the spool page too: shared by every spool of that filament, so add a swatch or a benchy once.
- **Equipment and accessories**: edit an item to add photos. The first one shows on its card.

Select a photo to see it larger, add a caption, go to the next one with the arrow keys, or delete it. Deleting a spool or an item deletes its photos too. Photos are saved as files in the `UPLOAD_DIR` folder (see [Configuration](configuration.md)), so include that folder in your [backups](docker.md#-backups).

## 🧾 Prints from your slicer

Rollcall can take the filament each print uses off the right spool by itself, in one of two ways:

- **Straight from the printer**: Rollcall connects to a [Bambu Lab](#-straight-from-a-bambu-lab-printer), [Klipper](#-straight-from-a-klipper-printer) or [Prusa](#-straight-from-a-prusa-printer) printer over your network and logs each print when it ends. Nothing runs in the slicer. A Bambu Lab printer that doesn't share the print's file, such as one printing from internal storage, logs the print without grams, and you enter them on the Prints page.
- **From the slicer**: OrcaSlicer and Bambu Studio run Rollcall's script each time they slice, export or send a print. The script reads the grams of each filament from the G-code and sends them to Rollcall. This works with any printer, and with both together the printer and the slicer each fill in what the other can't.

### ⏳ Slices wait until they're printed

You often slice a model several times while you change colors, supports or settings, so a slice from the script takes no filament yet. It waits on the Prints page as **sliced, not printed yet**:

- **When a connected printer reports the print**, by the same name (a printer's "Dragon_plate_1" is the slice "Dragon"), the waiting slice is printed: its grams come off the spools, from the tray the printer fed from when it used one filament, otherwise by slicer preset. This also gives a Bambu Lab printer that doesn't share its file the grams it can't read.
- **Sent straight to a printer from Bambu Studio**, a slice gets a temporary name such as `.46884.0` instead of the model's, so it can't be matched by name. The next print a connected printer reports is taken as it, and it gets the printer's name for the job. With more than one printer, Rollcall goes by the printer preset of the slice: a slice for "Bambu Lab P3C 0.4 nozzle" is left for the printer whose name or model says P3C. Two slicer windows sending to two printers at once then keep their prints apart.
- **Printed it** on the Prints page does the same by hand, for a printer that isn't connected.
- **Slicing the same model again** replaces the slice that's waiting, so only the version you print counts. A model's name is compared without case.
- **Remove** drops a slice you won't print, and a slice that isn't printed within 7 days goes by itself.

Waiting slices don't count as prints anywhere else: not under **Needs a spool**, on the Stats page, in projects or on a model's page. If you only export what you print, add `--printed` to the script's line in the slicer, and each print takes its filament straight away, as before.

A print with more than one filament waiting gets **Take all**, which takes each from the spool shown for it. Prints show what their filament cost when the spools have a purchase price.

Prints you log by hand with **Log print** on a spool's card or page show on the **Prints** page too. Undo on the card or in the spool's history removes the print again, and deleting it on the Prints page puts the filament back.

Select **Prints** in the bar at the top to see them.

![The Prints page with prints two connected Bambu Lab printers logged, each filament taken from a spool with its cost](images/prints.png)

### 🔌 Straight from a Bambu Lab printer

Rollcall follows the printer the way Bambu Studio does on your network: over the printer's local MQTT connection, with its LAN access code. When a print ends, Rollcall downloads the print's file from the printer and reads how many grams of each filament it used. A print you stop or that fails partway takes its share: one stopped at 40% takes 40% of its filament.

1. On the printer's screen, find its **IP address** and **access code** in the network (WLAN) settings, and its **serial number** in the device settings.
2. On **Printers and equipment**, add the printer, select it, and choose **+ Connect this printer**. Pick **Bambu Lab**, enter the three and choose **Connect**. The card shows when it's connected and what the printer is doing.
3. Under **Spools in the printer**, pick the spool in each AMS slot and the external spool holder. Change it when you swap a spool.

Bambu Lab spools have an RFID tag that the AMS reads, and Rollcall uses it so you pick each one only once. A slot with a tag shows **RFID: pick once**. When you pick the spool for it, Rollcall links the tag to that spool (**Matched by RFID**). From then on, loading that spool into any AMS slot, on any of your printers, puts it there by itself:

- Load an untagged or new spool where a linked one was, and the slot empties and waits for you to pick.
- Pick a different spool for a slot while the same tagged spool stays loaded, and the tag moves to the one you picked. Use this to correct a wrong match.
- Empty a slot by hand, and it stays empty until the spool in it changes.
- The spool page shows when a spool has a tag, with **Forget tag** to unlink it.

Spools from other makers usually have no tag, or one the AMS can't read, so you pick those yourself as before.

For each filament a print used, Rollcall takes the grams from the spool in the slot the printer fed it from. When it can't tell the slot, it falls back to the slicer preset, as the script does, or the print waits under **Needs a spool**.

Some printers don't share the print's file, for example one printing from internal storage, or a print started on its screen or from MakerWorld. Rollcall then logs the print anyway, with the printer, the AMS slots it used and the spools in them, and it waits on the Prints page with a **needs grams** tag. Enter the grams the print used (the slicer or MakerWorld shows them), and **Take** subtracts them from the spool. If the slicer script sent the same print, its [waiting slice](#-slices-wait-until-theyre-printed) is printed instead, with its grams, so there's nothing to enter. A print the script logged with `--printed` in the last day isn't added again.

For such a print, Rollcall suggests the grams from the AMS. The AMS reports how much of each tagged spool is left, in whole percent, and Rollcall compares that from the print's start to its end: a 1 kg spool that went from 64% to 61% suggests 30 g. The grams box is filled in with that, an **estimate** tag and a line saying where it comes from. Nothing is taken until you choose **Take**, so correct the number first when you know better. The suggestion is coarse (one percent of a 1 kg spool is 10 g, so a small print may show none), and there is none for a spool without a Bambu Lab tag, for the external spool holder, or when the spool was swapped during the print. The AMS can settle its count a little after the print ends, so the suggestion may still change for two minutes.

The printer's card also shows what the AMS reports:

- With more than one AMS, the slots are listed under their unit, as **AMS 2 · slot 3**. Rollcall numbers the slots as the printer does: unit 1 holds slots 0 to 3, unit 2 slots 4 to 7, and so on, so a slot picked before stays where it was.
- **AMS: 64% left** under a slot is the AMS's own count for a tagged spool. Rollcall's weight for the spool stays the one that counts; the percent never changes it.
- Each unit shows its humidity and temperature. When the AMS reports the humidity in percent, Rollcall adds it as a [humidity reading](#-humidity) to the spools you picked for that unit's slots, with the note "From AMS 1": once an hour, and sooner when it moves by 10 points or more. An AMS that only reports a level from 1 to 5 shows the level on the card, and no reading is added. [Humidity over your limit](#-notifications) tells you about these readings like any other.
- A problem the printer reports (its HMS messages and print errors) shows on the card with the printer's code, and the **Printer error** notification tells you once for each. Rollcall names the part and how serious it is; the printer's screen, Bambu Studio or Bambu Handy say what to do.

**+ Add filament** on any print adds one it used that isn't listed, such as a second color the printer didn't report. Enter its grams and pick the spool, as above. **Remove** takes off a filament that isn't logged yet.

Things to know:

- Rollcall must be on the same network as the printer, and reach it on ports 8883 (MQTT) and 990 (FTPS). In Docker, the default bridge network can reach your LAN.
- Bambu Lab limits third-party access on newer firmware. If Rollcall can't connect, turn on **LAN Only** mode and **Developer Mode** on the printer. Developer Mode disconnects the printer from Bambu's cloud, so Bambu Handy and cloud printing stop working.
- The connection is encrypted, but Rollcall doesn't check the printer's certificate, which Bambu Lab signs itself. The access code keeps others out.
- Rollcall only logs a print it saw start. If Rollcall restarts during a print, it still logs it when the print ends.
- The access code isn't in backups. Enter it again after restoring on a new server, and when you change the printer's address: a saved code is never sent to a new address.
- Use one way per printer: a print sent from Bambu Studio with the script set up and the printer connected is logged twice. Remove the script line from that printer's process preset.

### 🔌 Straight from a Klipper printer

Rollcall follows a Klipper printer through Moonraker, the same API Mainsail and Fluidd use. It keeps a WebSocket open to Moonraker, which tells it right away when a print starts, moves on or ends, and when a print ends it reads the grams of each filament from what Moonraker found in the G-code. A print you cancel takes its share, from how much filament the printer pushed against the slicer's total.

1. On **Printers and equipment**, add the printer, select it, and choose **+ Connect this printer**.
2. Pick **Klipper (Moonraker)** and enter the address you open Mainsail or Fluidd at, like `192.168.1.60` or `voron.local`. Rollcall uses Moonraker's port, 7125, unless you add another: `voron.local:80` goes through Mainsail's or Fluidd's web server instead.
3. If Moonraker asks for an API key, copy it from the Mainsail or Fluidd settings (or open `http://<printer>:7125/access/api_key` from a trusted computer). Leave it empty if Rollcall's address is in `trusted_clients` under `[authorization]` in `moonraker.conf`. Choose **Connect**.
4. Under **Spools in the printer**, pick the spool on each tool. A printer with one extruder has one, **Extruder**. With a toolchanger or a filament changer, slicer filament 1 is tool T0, filament 2 is T1, and so on, as the `T` commands number them.

Things to know:

- Moonraker's print history must be on: `moonraker.conf` needs a `[history]` section, which Mainsail and Fluidd installs (KIAUH, MainsailOS) add.
- OrcaSlicer, PrusaSlicer and SuperSlicer write the grams Moonraker reads. When Moonraker has none, Rollcall downloads the G-code and reads it the way the slicer script does.
- Rollcall logs prints from the printer's history, so a print that ends while Rollcall is down is logged when it's back. The first time it connects, it starts after the printer's latest print; older ones aren't logged.
- A print cancelled with no slicer total to compare against isn't logged, and the card says so.
- When the WebSocket can't open, for example behind a proxy that doesn't pass WebSockets on, Rollcall asks Moonraker every few seconds instead, as it did before, and tries the WebSocket again later. Nothing to set up either way.
- Rollcall shows up in Moonraker as a client named Rollcall. It never sends G-code, and it starts, pauses or stops nothing.
- A macro can tell Rollcall which spool is on a tool, so you don't pick it on the card after a swap. Rollcall registers `rollcall_set_spool` with Moonraker; call it with the spool's [label code](#%EF%B8%8F-qr-labels) (or its id), and the tool when it isn't T0. An empty `spool` empties the slot. For example, in `printer.cfg`:

  ```ini
  [gcode_macro ROLLCALL_SPOOL]
  description: Tell Rollcall which spool is on a tool: ROLLCALL_SPOOL SPOOL=R-0012 TOOL=0
  gcode:
    {action_call_remote_method("rollcall_set_spool", spool=params.SPOOL|default(""), tool=params.TOOL|default(0)|int)}
  ```

  This needs the WebSocket, and a Moonraker that lets Rollcall register as an agent; when another agent already holds the place Rollcall would take, it follows the printer as a plain client and the macro does nothing.
- The API key isn't in backups. Enter it again after restoring on a new server, and when you change the printer's address.
- Use one way per printer, as with Bambu Lab: remove the script line from that printer's process preset.

### 🔌 Straight from a Prusa printer

Rollcall follows a Prusa printer through PrusaLink, the web page the printer serves on your network. It checks the printer every few seconds, and when a print ends it takes the grams of each filament from the print file: from what PrusaLink read out of it, or by reading the file itself, binary G-code (`.bgcode`) included. A print you stop takes its share: one stopped at 40% takes 40% of its filament.

This works with the MK4, MK3.9, CORE One, XL and MINI with PrusaLink turned on, and an MK3 with PrusaLink on a Raspberry Pi.

1. On the printer, open **Settings › Network › PrusaLink**, turn it on, and note the **IP address**, the **user name** (usually `maker`) and the **password**.
2. On **Printers and equipment**, add the printer, select it, and choose **+ Connect this printer**.
3. Pick **Prusa (PrusaLink)**, enter the three and choose **Connect**. For an older PrusaLink that uses an API key, leave the user name empty and enter the key as the password.
4. Under **Spools in the printer**, pick the spool on each tool. A printer with one extruder has one, **Extruder**. With an MMU or on an XL, slicer filament 1 is tool T0, filament 2 is T1, and so on.

Things to know:

- Rollcall only logs a print it saw start. If Rollcall restarts during a print, it still logs it, and a print that ended while Rollcall was away is logged when it's back, as long as the printer still shows it.
- PrusaLink signs in with HTTP Digest over plain HTTP, as the printer's own web page does. Keep the printer on a network you trust.
- The password isn't in backups. Enter it again after restoring on a new server.
- Use one way per printer: remove the script line from that printer's process preset.

### 🔌 Straight from OctoPrint

Rollcall follows any printer run by OctoPrint. It checks OctoPrint every few seconds, and when a print ends it works out the grams from OctoPrint's own analysis of the file: the length of filament per tool, turned into grams with the diameter and density of the spool you picked for that tool. A print you cancel takes its share: one stopped at 40% takes 40% of its filament.

1. In OctoPrint, open **Settings › Application Keys**, enter a name such as `Rollcall` and choose **Generate**. Copy the key.
2. On **Printers and equipment**, add the printer, select it, and choose **+ Connect this printer**.
3. Pick **OctoPrint**, enter the address you open OctoPrint at and the key, and choose **Connect**. Add the port when it isn't 80: OctoPi answers on 80, and OctoPrint started by itself listens on 5000, as in `192.168.1.80:5000`.
4. Under **Spools in the printer**, pick the spool on each tool. A printer with one extruder has one, **Extruder**. With more, slicer filament 1 is tool T0, filament 2 is T1, and so on.

Things to know:

- The grams need a spool on each tool the print used, and that spool's filament needs a density (most materials come with one). A print Rollcall can't work out waits on the Prints page with a **needs grams** tag; tools it could work out come with the grams filled in as an **estimate**.
- OctoPrint analyses a file after you upload it, which can take a minute for a large one. A print started before the analysis is done, and a print from the printer's own SD card, has no lengths and waits for its grams.
- Rollcall only logs a print it saw start. If Rollcall restarts during a print, it still logs it when the print ends.
- Rollcall reads OctoPrint's job and printer state, and nothing else. It never starts, pauses or stops a print.
- The key isn't in backups. Enter it again after restoring on a new server, and when you change the address.
- Use one way per printer: remove the script line from that printer's process preset.

### Set up the slicer script once

1. On the **Prints** page, open **Log prints from your slicer with a script** and download `rollcall-print.py`. It needs Python 3 and nothing else.
2. Create an [API token](#-api-tokens) under **Settings › Your account**, and copy it. Leave it on **Read and write**: the script adds prints, so a read-only token is refused.
3. In the slicer's process settings, under **Others › Post-processing Scripts**, add the line the page shows, with the script's path and your token. For example:

   ```text
   "/usr/bin/python3" "/home/me/rollcall-print.py" --url http://rollcall.local:8080 --token rc_...
   ```

   On Windows, use the full path to `python.exe`. Save the process preset so every print uses it. Instead of `--token`, you can set the `ROLLCALL_TOKEN` environment variable.
4. Tell Rollcall which filament each slicer preset is. Either [export the preset](#-export-to-your-slicer) from Rollcall and use it in the slicer, or pick the spool on the **Prints** page the first time a preset shows up in a color. Rollcall remembers it after that, as [below](#-how-rollcall-picks-the-spool).

The script sends only the slicer's comment lines, a few kilobytes, and never changes the G-code. If Rollcall can't be reached, the script says so and lets the slicer finish the export.

### 🎯 How Rollcall picks the spool

The G-code names the slicer's filament preset for each filament, such as `Bambu PLA Basic @BBL X2D 0.4 nozzle`, and the color you gave it in the slicer. Many people use one preset for every color of a filament, so Rollcall remembers a preset **per color**.

When you pick the spool for a filament on the **Prints** page, the box **Next time "…" prints in this color, take it from this spool's filament by itself** is ticked. Rollcall then remembers that the preset, in that color, is that spool's filament. Pick a Bambu Green spool for a green print and a Black spool for a black one, and the same preset now stands for each, by color.

On the next print, for each filament:

1. Rollcall looks for the preset remembered in the print's color. A color counts as the same when it's within a few shades, so a slicer's `#00AE42` matches a spool saved as `#00AF43`, but Bambu Green doesn't match Mistletoe Green.
2. Failing that, a preset you [exported from Rollcall](#-export-to-your-slicer) counts for any color, but only takes from a spool of the print's color.
3. If that filament has exactly one open spool (active or drying), or no open spool and exactly one sealed one, the grams come off it by themselves.
4. Otherwise, such as a color it hasn't seen, or two open spools of that filament, the print waits under **Needs a spool** for you to pick.

Untick the box for a one-off, such as a spool you're trying once, so the next print in that color still asks. To change what a preset and color mean, pick another spool with the box ticked. `GET /api/slicer-profiles` lists what Rollcall remembers, with each one's `color_hex` (empty for any color), and `DELETE /api/slicer-profiles/{name}` forgets a preset in every color.

### What Rollcall does with a print

- For each filament the print uses, Rollcall looks up the slicer preset in the print's color, [as above](#-how-rollcall-picks-the-spool). If that gives one spool, the grams are taken from it, as a **print** in its weight history.
- Otherwise the print waits under **Needs a spool**, and the dashboard says how many prints are waiting. Pick the spool, or **Skip** a filament you didn't use. The list puts the likeliest spools first: the preset's filament, then the same material, then the closest color.
- **Undo** puts one filament back on its spool. **Didn't print it…** deletes the print and puts back everything it took.
- The same upload twice within 10 minutes counts once, also when both arrive at the same moment. A connected printer's prints show which printer they came from.
- A print's date is when it finished: when the printer reported it done, or when you marked a waiting slice as printed. A slice that still waits shows when it was sliced.
- **+ Add from G-code** adds a G-code file by hand, for a print sliced on another computer. It counts as printed, so it takes its filament straight away. A whole G-code file can be up to 256 MB; Rollcall reads it as it arrives and keeps only the few lines that say what the print used.
- **Log by hand** logs a print without a file: a name and a row for each filament, with its spool and grams. A multi-color print is one entry with all its filaments.
- When a waiting filament is more than its spool has left, the Prints page says so before you take it. What the slicer or the printer measured is taken as it is, and the spool is marked used up.
- Spool pickers show each spool's material, color, location and grams left, with the likeliest first. Two spools that would otherwise read the same also show when each was added.
- A print keeps what it used as it was when the filament was taken: which filament (brand, material and color) and what those grams cost at the spool's price then. Changing the spool's price later, renaming the filament or deleting the spool doesn't change a print you already logged; a print whose spool is gone still shows what it was taken from and what it cost. **Undo** clears what was kept, and taking the filament again records it afresh. One thing is filled in later: a print taken from a spool that had no price gets its cost the first time you give that spool a price, and keeps it from then on.
- The Prints page shows the newest 50 prints and loads more as you reach the end of the list, or when you select **Load more**. **Needs a spool** finds every waiting print, however old.

### 📁 Projects and failed prints

Under each print, pick a project for it, or **+ New project…** to start one. Pick a project next to **All** and **Needs a spool** to see only its prints, with what they took and cost; **Rename**, **Archive** and **Delete…** are there too. Deleting a project keeps its prints. Archived projects drop out of the list under each print.

**Print again** logs the same print once more and takes the same grams from the same spools, for a part you print more than once. A filament whose spool was never picked waits under **Needs a spool** as usual.

**Mark failed** marks a print that didn't come out. Its filament still counts as used, since it came off the spool, and the Stats page shows how much went to failed prints. A connected printer's print that stopped early is marked failed by itself; **✕ Failed** undoes that if it was on purpose.

### ⚡ Power costs

Give each printer its **Power while printing (W)** on the Printers page, and **Electricity per kWh** under **Settings › General** (in your default currency, up to five decimal places as on your bill, such as 0.10263). Each print then shows how long it ran and what that cost in power next to its filament cost, with the two added up as its total, and projects and the Stats page add it up. A print from the slicer uses the default printer's watts.

A print's power cost is worked out once, when it's logged, from the rate and the printer's watts at that moment, and kept. Changing your rate or a printer's watts later changes what new prints cost, not the ones you already have. A print logged before you entered a rate or the watts is priced the first time both are known. **Change time** on a print works its cost out again from the watts and rate that were kept with it.

The time comes from the printer when it's connected and Rollcall saw the print start, and otherwise from the slicer's estimate in the G-code (OrcaSlicer, PrusaSlicer and Bambu Studio write one; update `rollcall-print.py` to send it). **Add time** or **Change time** on a print sets it by hand.

### 🧮 Planned filament

A project shows **Planned filament** when you pick it. **+ Plan a filament** adds one of your filaments with the grams the project needs, and each line shows how much its prints have used and how much is left on your spools of it. When what's still to print needs more than you have, it says how many grams short you are, so you can order before you start.

## 📊 Stats

The Stats page adds up the prints of the last 3, 6, 12 or 24 months: how many, how much filament and what it cost, and how much went to failed prints. Below that are the grams by month, and by material, brand, printer and project. A month is the month on the clock of the device you look from, and a print counts in the month it finished, not the month it was sliced. The costs come in three tiles: **Filament cost** from each spool's purchase price (spools without one add grams but no cost), **Electricity cost** from your printers' watts and rate per kWh, and **Total cost**, the two together. A print waiting for a spool counts once you pick it.

![The Stats page: prints, filament used and costs, filament by month, and grams by material, brand and printer](images/stats.png)

Costs are what each print cost when it was logged (see [what Rollcall does with a print](#what-rollcall-does-with-a-print) and [power costs](#-power-costs)), so a price or rate you change today doesn't rewrite last year's numbers, and a spool you delete stays in them.

**Other use** is filament that left a spool without a logged print: a weigh-in that came out lighter, a quick deduct, a new remaining weight, or a reading from an NFC scale. It counts as used, in the month it happened and under the spool's material and brand, and shows as its own share next to what your prints took: in the **Filament used** and **Filament cost** tiles, as the grey part of each month's bar, and under each material and brand. Nothing is counted twice: for each spool and month, Rollcall takes what those changes removed, less what they put back, and never less than nothing. So a weigh-in that only confirms what your prints took adds nothing, and undoing a print doesn't count as use. Other use is priced like a print's filament, at the spool's price when it happened. Filament on spools shared with you counts for their owner.

When you update to this version, Rollcall fills these in once for the prints and weight changes you already have, from the prices, rate and watts you have today, since the older values were never kept. It does that when the server starts (and after a backup is restored), and running it again changes nothing.

## 🔔 Notifications

Under **Settings › Notifications**, add where Rollcall should tell you things, and tick what each place is told under **Tell me about**:

| Event | When you're told | On for a new channel |
| --- | --- | --- |
| **Low stock, and filaments to reorder** | A spool goes under your low-stock weight, or a filament has fewer spools left than you keep or [runs out soon](#-time-to-reorder) | Yes |
| **Prints that need a spool or grams** | A print waits for you to pick its spool, or to enter how much it used | Yes |
| **Drying due** | An open spool is due for drying | Yes |
| **Print finished** | A print finished | No |
| **Print failed or stopped** | A print failed, or was cancelled | Yes |
| **Printer offline, and back** | A connected printer has been out of reach for ten minutes (so turning it off and on isn't told), and when it answers again | Yes |
| **Printer error** | A Klipper printer reports an error, a Prusa printer reports one or waits for you, a printer behind OctoPrint reports one (also when OctoPrint has dropped the printer for it, which it calls "Offline after error"), or a Bambu Lab printer reports a problem (once for each of its codes) | Yes |
| **Humidity over your limit** | A spool's or a location's humidity reading is over the limit you set under **Settings › General** (see [humidity](#-humidity)) | Yes |
| **Spool used up** | A spool becomes empty | No |
| **Drying finished** | A [drying run](#%EF%B8%8F-drying) reached its planned time, or a spool set to **Drying** by hand has been in for its filament's drying time (or its material's) | No |
| **Nozzle, plate or other item due for replacement** | An item on a printer reached a limit you set for it (see [wear](#-wear-and-when-to-replace)). Told once, until you reset its counters | Yes |
| **Automatic backup failed** | A backup couldn't be made, didn't pass its [check](docker.md#-checking-that-a-backup-restores), or couldn't be copied to the [other storage](docker.md#%EF%B8%8F-a-copy-somewhere-else). Told once, until a backup works again (admins only) | Yes |
| **Backup made** | A backup was made, and passed its check and was copied where those are on (admins only) | No |
| **Newer Rollcall is out** | The update check found a newer build (admins only) | No |

The channels you already had keep what they were told about, and admins' channels also get **Automatic backup failed**. Tick the rest yourself.

Each thing is sent once, and again only after it clears (you top up the spool, pick the print's spool, dry it) and comes back. **Send test** checks that it arrives. The first time, you hear about everything that's already true, and about prints and backups from the moment you added the channel. If nothing could be delivered (the server was down, say), Rollcall keeps the notification and tries again, a minute later at first and then less often, up to every 15 minutes; a **Send test** that arrives sends what's waiting straight away. With several places set up, one that's down misses what another has delivered.

| Send with | What to give it |
| --- | --- |
| [ntfy](https://ntfy.sh/) | The topic's address, like `https://ntfy.sh/my-rollcall`, and an access token for a protected topic. Subscribe to the topic in the ntfy app |
| Home Assistant | Its address, a long-lived access token (your profile, **Security**), and a notify service such as `mobile_app_your_phone` |
| Email | Your address. An admin sets the mail server under **Settings › Email and Home Assistant** |
| Slack | A channel's incoming webhook address. Mattermost and Rocket.Chat incoming webhooks work the same way |
| Discord | A channel's webhook address (**Integrations › Webhooks**) |
| Telegram | A bot token from @BotFather and the chat id (or `@channel`) to send to |
| Pushover | An application's API token and your user key |
| [Gotify](https://gotify.net/) | The server's address and an application token |
| Webhook | An address to `POST` to, and an optional secret, sent as a bearer token or used to sign the body. It gets JSON with `event`, `title`, `message`, `items` and `url`, for n8n, Node-RED, Home Assistant or your own script. [Webhooks](metrics-and-webhooks.md#-webhooks) shows the body for each event and how to check the signature |

Set `PUBLIC_URL` (see [configuration](configuration.md)) and each notification links to its spool or page.

## 🏠 Home Assistant sensors

An admin can have Rollcall publish sensors to an MQTT broker, under **Settings › Email and Home Assistant**: the broker's host, port, username and password, and the discovery prefix (`homeassistant`). With Home Assistant's Mosquitto add-on, that's Home Assistant's own address and a Home Assistant user. The status next to the switch says whether it's connected.

**Encryption (TLS)** is off by default, which suits a broker on the same machine or a network you trust: the password and everything published cross the network as plain text. Turn it **On** for a broker that offers TLS (port 8883 by default, 1883 without). For a broker with a certificate of your own making, paste the **Certificate authority** that signed it, as PEM. **On, without checking the broker's certificate** encrypts but takes any certificate, so someone on the network could pose as the broker; use it only when you can't get the authority's certificate.

Each account becomes a device, **Rollcall** and the account's name, with sensors for its spools, kilograms left, low spools, prints needing a spool, and spools due for drying. Each open spool gets a sensor with its grams left, and its brand, material, color, location and drying state as attributes. A spool's sensor goes away when it's no longer open. They update a few seconds after a change, and every five minutes.

The values are also on plain MQTT topics: `rollcall/<account id>/state` and `rollcall/<account id>/spool/<spool id>`, as JSON.

Rollcall says whether it's there on `rollcall/status`: `online` while connected, and `offline` when it stops or drops off the network (the broker says so for it). The sensors in Home Assistant turn unavailable while it's away, and are announced again each time it connects, so they come back after Home Assistant or the broker restarts.

### 📥 Sensors over MQTT

With the broker set up, each account can have its own sensors read from it, under **Settings › Notifications › Sensors over MQTT**. Select **+ Add**, pick what it is, and give the exact topic the sensor publishes to (no `#` or `+`):

- A **Humidity sensor** sits **In a location**, like a dry box, or **With one spool**. Each message becomes a [humidity reading](#-humidity) for that spool, or one reading for the location, which goes for every spool kept there. The message is a number in percent, or JSON with `humidity` (and `temperature`), as Zigbee2MQTT, ESPHome and Tasmota send. A reading is kept when it differs from the last by a point or more, or after half an hour.
- A **Scale** weighs a spool like [a scale that reads NFC tags](#%EF%B8%8F-a-scale-that-reads-nfc-tags) does. The message is the weight in grams with the spool on it, or JSON with `weight_g`. Pick the spool, or leave it open and have the JSON name it with `spool` (its label code) or `tag_uid`.

The list shows when each topic was last heard, and what Rollcall made of the message. The message formats are listed under [MQTT](metrics-and-webhooks.md#-mqtt).

## 📍 Locations and status

A spool can have a storage location, such as a dry box or an AMS slot, and a status: `sealed`, `active`, `drying`, `empty`, or `archived`.

A location can sit inside another, such as a dry box on a shelf in the garage, and can say how many spools it holds. Pickers then show the whole path (`Garage › Top rack › Dry box A`) and how many spots are free, or **full**. Each roll counts, and empty and archived spools don't take a spot. Filtering the dashboard by a location includes the locations inside it.

Moving a spool into a location that is full asks what to do:

- **A location that holds one spool**, such as an AMS slot, with a spool in it: **Swap them** puts that spool where yours came from, and **Move it out to** sends it to a location you pick (or to no location). Both spools move in one step, so there is never a moment with two in the slot.
- **A shelf or box that is full**: Rollcall says how many it holds and how many are in it, and **Put it there anyway** moves the spool in.

Moving several spools at once asks the same way. A full location is never a hard stop, because the count can be off when a spool was used up without being logged.

### ⭐ Stars and changing several spools at once

The star on a spool's card or page marks the spools you use most, and **Starred only** above the list shows just those.

**Select** above the list lets you tap several spools, or **Select all** that the filters show, then move them to a location, set their status, star them, [dry them](#%EF%B8%8F-drying), or delete them in one go. Each spool changes as it would on its own: opening one of a sealed entry of several takes it out into its own entry, and the changes are in the activity feed. A spool shared with you to view only is left as it is, and the bar says why.

## 🕑 Activity

The **Activity** page (on a phone, under **More**; `g a`) lists who added, changed, moved, weighed, printed with, merged, took a spool out of or deleted what, newest first and grouped by day. It covers your inventory, what you did in someone else's, and the spools in locations shared with you, so you can see what a housemate took from the shared dry box. Prints a connected printer logs show as **A printer**. **You** and **Others** narrow it down, and **Show older** pages back.

![The Activity page: prints two printers logged, the weights they took off each spool, and spools added and changed](images/activity.png)

## 🧰 Printers and equipment

Select **Printers** in the bar at the top for your printers and everything else besides filament.

**Printers** come first. Select **+ Add printer** and give it a name, and optionally the model, nozzle size, and notes. For a printer with a nozzle on each tool (an IDEX printer or a tool changer), **+ Add a nozzle for a second tool** adds one for T1, and so on; the first nozzle is then tool T0's. Pick one as the default. Each printer shows how many items it has. Select a printer to see only its items; **+ Add** then adds the new item for that printer. Select it again, **All printers**, or **× Show all** to see everything again. Deleting a printer keeps its items, which then count for any printer, and deletes its [tuned settings](#-tuned-settings).

Below the printers are your items:

- **Equipment**: nozzles, hotends, AMS units, dryers, enclosures, cameras, and upgrades.
- **Accessories**: build plates, tools, spare parts, glue, and other supplies.

**+ Add item** and **Edit** open a form over the page, so the list stays where it was. Each item has a kind, a name, a brand, a model or part number, a printer (or **Any printer**), a quantity, and how you got it, the same way as a spool.

For an item with a printer, **Where is it?** says whether it's **on the printer now** or **a spare, or just fits it**. The item's card then reads "On X1C now" or "For X1C", and each printer lists what is on it. A nozzle or hotend also has a **Nozzle size**, and a build plate a **Plate surface** such as Textured PEI; both show on the card and with the printer. Brands are shared with filament, so typing "bambu lab" matches "Bambu Lab".

![The printers and equipment page, showing one printer's items](images/equipment.png)

Filter the list with the **All**, **Equipment**, and **Accessories** tabs, by brand, and by printer. **Not tied to a printer** shows items for any printer.

When something wears out or you give it away, edit it and tick **Retired**. Retired items are hidden unless you tick **Show retired**.

### 🔧 Wear and when to replace

For an item that is **on the printer now**, Rollcall counts what it has been through: the hours and the grams of every print logged for that printer while the item was on it, with abrasive filament (carbon or glass fibre, glow, metal filled) counted on its own as well. The card shows the totals, such as "212 h · 3,400 g · 600 g abrasive". Taking the item off the printer, or moving it to another one, ends the count there; the prints of each stay are counted once. Prints with no printer don't count for any item.

**Edit** an item to see **Wear** under the form:

- **Replace after**: up to three limits, in hours, in grams, and in grams of abrasive filament. Leave one empty for no limit. A bar on the card shows how close the item is, and at a limit it gets a **Due for replacement** badge. With **Nozzle, plate or other item due for replacement** ticked on a [notification](#-notifications) channel you're told once.
- **On the printer since**: when it went on. For items you already had on a printer this starts as the day you added them, so set it back if the nozzle has been in longer and its earlier prints should count.
- **Replaced it: reset counters** starts the count from zero, for when you fit a new one and keep the same entry.

### 🖥️ Wall view

**Wall view** on the Printers page (or `g` then `w`) is a dark, full-screen page for a tablet or screen by your printers. Each connected printer shows whether it's connected and what it's printing, with a progress bar, and each of its filament slots shows the spool in it: its color, name, grams left, and **low**, **needs drying** and **abrasive · no hardened nozzle** tags. It refreshes by itself every 15 seconds and right after a change, keeps the screen awake where the browser allows it, and **Full screen** hides the browser's bars. Select a spool to open it.

## 🧊 Model library

The **Models** page (`g m`) keeps your STL, 3MF, OBJ and STEP files.

![The Models page, with a grid of model pictures](images/models.png)

**Add models** (or drop files on the page) uploads them. Each file becomes a model of its own, or tick **These are parts of one model** to keep them together. A ZIP becomes one model with every model file in it, keeping its folders; other files in it are left out, but a picture in it becomes the model's picture. If the admin set a [storage limit](#-accounts-and-signing-in), an upload that doesn't fit in what you have left is refused, and a ZIP counts by what comes out of it.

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

A scan runs in the background: the page shows how far it is and what it found, and you can go on working, leave the page or close the tab while it runs. **Cancel** stops it after the model it is reading; what it added so far stays. Scanning again adds new files and drops the ones that are gone. Deleting a scanned model takes it out of Rollcall only, so a scan adds it back unless you move its files.

A model's page shows its files in 3D: drag to turn, pinch or scroll to zoom, and **Show in 3D** on another file to look at that one. Files over 40 MB wait for **Show in 3D**. STEP files download but can't be shown. Each model gets a picture: the one a slicer saved in a 3MF, otherwise one Rollcall draws from its first file. **Use as picture** saves the 3D view as it is, and **Upload a picture** takes a photo of the print.

A sliced 3MF (saved from Bambu Studio or OrcaSlicer after slicing) shows what each plate takes: grams, the slicer's time and the materials. One never sliced says **Not sliced** with its plates and materials.

**What it takes** on a model's page lists each filament it needs, by material and color, with the grams, and whether you have it:

- It reads a sliced 3MF, all plates added up or one plate, or failing that the model's last print. Pick which above the list when there's more than one.
- A 3MF project saved without slicing (as most MakerWorld downloads are) still lists the filaments it's set to print with, plate by plate, including colors painted onto the model, and whether you have them. It can't say how much without slicing: slice it, save it, and upload it again with **Replace** for the grams and cost.
- **✓** names the spool in stock that matches the material and color (within a few shades), and how much is left. **Only … left** means you have that color but not enough; **None in stock** means you have none.
- The cost comes from that spool's price per gram. When no spool of that color has a price, it's **≈** your average price for that material. Spools without a price leave their filament out.
- Below the list: the filament's grams and cost, the **Electricity** it takes (kWh over the slicer's time, or the print's, at your printer's watts and rate per kWh), and the **Total**. **Power for printer** picks whose watts to use when you have more than one. The grams and time come from the file, which was sliced for one printer; slice it for another and add that 3MF to compare.
- Without a sliced 3MF or a print, it says what to add. **Open in Bambu Studio** and **Open in OrcaSlicer** hand a file to the slicer on this computer through a link that works for 15 minutes, so the slicer can fetch it without signing in.

![A model's page: its file in 3D, What it takes with the spool for each color, and what its last print cost in filament and electricity](images/model-page.png)

Prints are linked to a model by name: a print called `Benchy_plate_1` from the slicer or a printer goes with the model, or the model file, called Benchy, when only one matches. Pick a model for any print on the Prints page. The model's page then says how many times it was printed and lists its prints, and **Surprise me** on the Models page opens a random model from the list when you can't decide what to print.

**Edit** sets the name, designer, where it's from, license, tags, notes, and **Part of**, for a part or remix of another model, which then lists it. **Download all** gets every file in one ZIP.

On the Models page, search names, file names, tags and notes, filter by tag, designer, license or file type, and sort by name, age or size. **Duplicates** lists files that are in your library more than once. **Select** picks models to tag, give a designer or license, or delete together.

Uploaded model files are in [backups](docker.md#-backups). Files in the library folder aren't, so back that folder up yourself.

## 🤖 AI assistants

Rollcall is an [MCP](https://modelcontextprotocol.io/) server, so an AI assistant such as Claude can answer questions about your inventory: what's low, which PETG you have, what last month's prints cost, what's loaded in the AMS. **Settings › AI assistants** has the address, `https://<your Rollcall>/api/mcp`, and the line to add it to Claude Code:

```sh
claude mcp add --transport http rollcall https://rollcall.example.com/api/mcp --header "Authorization: Bearer YOUR_TOKEN"
```

It signs in with an [API token](#-api-tokens), so it sees what that account sees. The assistant can search spools (by material, color, finish and more), read one in full, and look at the inventory summary, usage stats, prints, printers and locations (with each location's newest humidity reading). It can also read your [reorder list](#-time-to-reorder) and how long each filament and material lasts.

Changing things is off until you tick **Allow changes** there. Then it can also log a print against a spool, set what's left on a spool, and pick the spool for a print that's waiting. Those changes show in the spool's history like any other.

The token decides too. An assistant with a **Read only** token only looks, whatever **Allow changes** says, and so does one signed in to a [view-only account](#-view-only-accounts): the tools that change things aren't offered to it, and a call to one is refused. Give an assistant a **Read only** token unless you want it to change things.

## ⚙️ Settings

Select **Settings** in the bar at the top (on a phone, under **More**). The menu down the side holds your own settings, then the server's (admins only), then **About Rollcall**. A view-only account sees Appearance, Locations, Your account, AI assistants and About Rollcall.

![The settings page](images/settings.png)

- **General**: the weight under which a spool counts as low stock (200 g by default), the currency for new spools that don't name one, the humidity over which you're told about a spool or a location, the two **Quick deduct buttons** on each spool (10 g and 50 g to start with; each account has its own), and how many days ahead you're [warned that a filament runs out](#-time-to-reorder).
- **Appearance**: the color [theme](#-themes), light or dark, [workshop mode](#-workshop-mode), and how to [install Rollcall as an app](#-install-as-an-app). These are kept in the browser, not in your account.
- **Locations**: add, rename, reorder, and delete the places where your spools live, put one **Inside** another, and say how many spools it **Holds**. Each shows its newest [humidity reading](#-humidity). Lower order numbers come first in lists. When you delete a location, its spools keep everything else and just lose the location, and the locations inside it move up a level.
- **Your account**: change your password, sign out, and manage [API tokens](#-api-tokens). It also shows the room your photos and uploaded model files take, and how much of the admin's limit that is when there is one.
- **Notifications**: where to hear about low stock, prints, printers, humidity and more, and the [sensors read over MQTT](#-sensors-over-mqtt). See [notifications](#-notifications).
- **AI assistants**: connect an AI assistant over MCP, and whether it may change things. See [AI assistants](#-ai-assistants).
- **Custom fields**: your own fields on every spool. See [custom fields](#-custom-fields).
- **Spreadsheet**: download your spools as a CSV file, or add spools from one. See [spreadsheets](#-spreadsheets).
- **Accounts** (admins only): turn registration on or off, set the [storage for each account](#-accounts-and-signing-in), and manage accounts and their [roles](#-accounts-and-signing-in).
- **Materials** (admins only): the materials every account picks from, and what new filaments of each start with. Add one, rename it, or remove one that no filament uses. See [the spool page](#-the-spool-page).
- **Reusable spools** (admins only): the reusable spools that refills go on, with what each weighs empty. See [adding a spool](#-adding-a-spool).
- **Backups** (admins only): how often Rollcall backs up by itself and how many backups it keeps, **Back up now**, and the list of backups to download, check, restore or delete. Each backup is [checked](docker.md#-checking-that-a-backup-restores) after it is made, by restoring it into an empty database on the side, and the list says how that went. **Password protection** [encrypts](docker.md#-password-protected-backups) new backups with a password only you have, and **A copy somewhere else** [copies](docker.md#%EF%B8%8F-a-copy-somewhere-else) each one to S3-compatible storage. You can also restore a backup file from your computer. Restoring replaces everything and signs everyone out. When a backup fails, the page says why, and admins can be [told](#-notifications). See [Docker](docker.md#-backups).
- **AI** (admins only): the model that helps read product pages and [labels](#-reading-a-label). See [the AI step](configuration.md#-the-ai-step).
- **Email and Home Assistant** (admins only): the mail server for email notifications, and the MQTT broker for [Home Assistant sensors](#-home-assistant-sensors). With **None** as the mail server's security, mail and its password cross the network unencrypted; pick it only for a relay on the same machine or your own network. The page also says whether saved passwords and tokens are [encrypted](configuration.md#-saved-passwords-and-tokens).
- **About Rollcall**: the version and build you're running, its channel and Docker tags, and links to the repository, the changelog and the documentation. Admins also see the newest release and when updates were last checked, with a **Check for updates** button, and how this Rollcall runs: Docker or not, the platform, the database and its version, how long it has been up, and the versions of the software it's built with. One image carries several tags (`:latest` and `:0.2.1` are the same build), so the page lists the tags of its channel, not the one you pulled.

  ![Settings › About Rollcall](images/about.png)

## 🧩 Custom fields

Add your own fields to every spool in **Settings › Custom fields**: text, a number, yes or no, a date, or a list of choices, such as the dryer you use or a shop note. Fill them in under **Custom fields** on a spool's page; the ones with a value show on the spool's card too. On the spool list, pick a field under **Any custom field** to show only the spools with a value: text matches any part of it, and the others match exactly.

The order number sets the order the fields appear in. A field's type can't change after you add it, and deleting a field deletes its values on every spool. People you share a location with see your fields on your spools there, and can fill them in if they can edit.

## 📑 Spreadsheets

**Settings › Spreadsheet › Download spools (CSV)** saves your own spools, of every status, as a CSV file that Excel, Numbers and Google Sheets open. Spools in locations shared with you aren't included.

Text that a spreadsheet would run as a formula, such as a note starting with `=`, `+`, `-` or `@`, is written with a `'` in front, so it shows as text. Adding spools from the file takes the `'` off again.

**Download for HueForge (CSV)** below it saves your filaments that have a color and a TD value in HueForge's filament library layout, to load into HueForge's library. Filaments with more than one color are left out, as HueForge models one color, and the ones you have in stock are marked as owned.

To add many spools at once, fill in a CSV file with the same columns and choose it under **Add spools from a CSV file**:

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

## 📊 Dashboard

The top of the page shows how many spools you have (each roll counts, so a `2 × 1 kg` entry is two), how many are open and sealed, the kilograms left, and the entries that are low (under 200 g by default). Search takes several words in any order, such as `red petg` or `bambu red`, and finds the spools that have every word somewhere in their brand, material, color, product name, label code, lot number, notes or location (for your own spools, the locations it is inside count too). Filter by material, brand, color, finish, location and [custom fields](#-custom-fields), sort by brand, least left, recently changed or color, and tick **Show empty spools** to include used-up ones. The server does the searching, filtering and sorting, and the page shows the first 60 spools and loads more as you reach the end of the list (or when you select **Load more**), so a large inventory opens as fast as a small one; the count beside the filters is of every spool that matches, loaded or not. Your own spools always come first, then the ones each other person shares with you. The filters and sort stay in the page's address, so going back to the dashboard or bookmarking it keeps them. On a phone, **Filters** opens them.

The color chips under the search narrow the list to one color family (reds, blues, blacks and so on); select the chip again to show every color. **Cards** and **List** switch between the cards with their weight buttons and a dense list for long inventories, with each spool's status, how much is left in grams and percent and, where there's room, in metres; your browser remembers which you picked. A spool with a purchase price shows what the filament left on it is worth.

The bar at the top of every page links to your spools, printers and equipment, prints, models, stats, activity, labels and settings. On a phone it shows the first four, and **More** opens the rest.

If the list can't be loaded, for example when the server is restarting, Rollcall says so and keeps showing the spools it loaded last. **Retry** loads them again.

A request that gets no answer doesn't leave a button spinning for good. After a few seconds a note at the top says **Taking longer than usual**, with **Retry** (for loading) or **Stop waiting** (for a change that was sent). After 20 seconds the request is given up and an error says so; uploads, backups and reading a product page get longer. Searching while you type only shows the answer to what you typed last.

### ⌨️ Keyboard shortcuts

Press `?` on any page for the list. `/` searches, `g` then `s`, `e`, `p`, `u`, `a`, `w`, `l` or `t` goes to spools, printers and equipment, prints, stats, activity, the wall view, labels or settings, `n` adds a spool and `v` switches between cards and list on the dashboard, and `w`, `p` and `r` weigh, log a print and set remaining on a spool's page. They don't fire while you type in a field.

![The dashboard](images/dashboard.png)

On a phone, the cards stack in one column:

<img src="images/phone-dashboard.png" alt="The dashboard on a phone" width="300">

## 🔄 Live updates

Open pages keep up by themselves. When you change something in another tab or on your phone, or someone you share a location with changes one of its spools, the dashboard, the spool page and the prints page reload what changed within a moment. A spool page waits while you're editing or weighing, and reloads once you're done.

## 🔌 API

The web interface uses a JSON API under `/api`. Scripts send an [API token](#-api-tokens) as `Authorization: Bearer <token>`; with a token, a request works from anywhere. What a request may do depends on the account's role and the token's scope: a `read` token and a view-only account only make `GET` requests (and MCP calls that look), and only an admin's session or `full` token reaches the admin-only endpoints. A browser page on another site can't change anything with your sign-in (see [requests from other sites](configuration.md#-requests-from-other-sites)).

An error comes back with its HTTP status and `{"error": {"code": "...", "message": "..."}}`. The codes are `bad_request` (400, also for a malformed id in the address), `unauthorized` (401, also for an API token that has expired), `forbidden` (403), `view_only` (403, a change from a view-only account), `token_scope` (403, something the API token's scope doesn't allow), `not_found` (404, also for an `/api` address that doesn't exist), `method_not_allowed` (405), `conflict` (409), `payload_too_large` (413), `unsupported_media_type` (415), `validation_failed` (422), `too_many_requests` (429, with `Retry-After`), `internal` (500) and `unavailable` (503).

The whole API is described in one [OpenAPI](https://www.openapis.org/) 3.1 document: every address, what it takes, what it answers and who may call it. A signed-in account reads it at `GET /api/openapi.json` (an API token works: `curl -H "Authorization: Bearer $TOKEN" https://rollcall.example.com/api/openapi.json`), and the copy for the version on GitHub is [`docs/openapi.json`](https://github.com/tronyx/rollcall/blob/develop/docs/openapi.json). `rollcall openapi` prints the same document without starting the server. Any OpenAPI viewer or client generator can open it; Rollcall itself has no viewer built in, because its pages load no scripts from other sites. The document is made from the server's own code, so it matches the version you run.

Every response has an `X-Request-Id` header, and the server's log lines for that request carry the same id, so one failed request can be found in the log. Send your own `X-Request-Id` (up to 64 letters, digits, `-`, `_` or `.`), as a reverse proxy can, and Rollcall uses that one.

### 📄 Long lists come in pages

The lists that grow without end take `limit` and `cursor`. The answer is the same JSON array either way, so a script that ignores paging keeps working, and two response headers say what's left:

- `X-Next-Cursor`: send it back as `cursor` (with the same filters and sort) for the rows after these. It's missing on the last page. Treat it as an opaque string.
- `X-Total-Count`: how many rows match in all.

```bash
curl -si -H "Authorization: Bearer $TOKEN" "https://rollcall.example.com/api/prints?limit=100"
# x-next-cursor: 323032362d...   ← pass as &cursor= for the next 100
# x-total-count: 3120
```

Rows added or deleted between requests don't make the pages repeat a row or skip one. (A spool whose place in the order changes between requests, such as by its weight when you sort by what's left, can still show on two pages or on none.) A `cursor` that the list didn't give out is a `400`. Every list has a most it returns at once, and a larger `limit` is brought down to it:

| List | Without `limit` | Most at once | Order |
| --- | --- | --- | --- |
| `GET /api/prints` | 50 | 500 | Newest first, by when it finished |
| `GET /api/spools` | All, up to 5000 | 5000 | Yours first, then each sharer's; then as `sort` says |
| `GET /api/models` | All, up to 5000 | 5000 | As `sort` says |
| `GET /api/spools/{id}/humidity` | 200 | 1000 | Newest first |
| `GET /api/spools/{id}/weight-events` | 50 | 500 | Newest first (no cursor) |
| `GET /api/activity` | 50 | 200 | Newest first; pages with `before` |

`GET /api/spools` and `GET /api/models` answer with everything when you leave `limit` out, as they always did, up to 5000 rows; past that, `X-Next-Cursor` says there is more. The CSV export is not capped.

### ⏳ Background jobs

Work that takes a while runs in the background as a job: a scan of the library folder (`library_scan`), **Back up now** (`backup`) and a backup check (`backup_check`). The request that starts one answers `202` with the job, and you ask for it again until it has ended:

```json
{
  "id": "0193a7c2-…",
  "kind": "library_scan",
  "state": "running",
  "done": 12,
  "total": 40,
  "message": "Reading Benchy",
  "result": null,
  "error": null,
  "created_at": "2026-12-05T03:00:00Z",
  "updated_at": "2026-12-05T03:00:04Z",
  "finished_at": null
}
```

- `state` is `running`, then `done` (with `result`: what the scan found, the new backup, or the check), `failed` (with `error`), `cancelled`, or `interrupted` when Rollcall stopped or restarted while it ran. Nothing is picked up again by itself: start it again.
- `done` of `total` says how far it is; `total` is 0 while that isn't known yet.
- An account runs one job of a kind at a time. Starting a second answers `409`.
- `GET /api/jobs` lists your newest jobs (`?kind=` for one kind; an admin sees everyone's with `?all=true`) and `GET /api/jobs/{id}` reads one. A job is its owner's and admins'; to anyone else it is `404`. Rollcall keeps the last 20 finished jobs of each kind for each account.
- `POST /api/jobs/{id}/cancel` asks a running job to stop. It stops at the next safe point (a scan after the model it is reading, a backup before the file is in place), so the answer may still say `running`.
- [Live updates](#-live-updates) carry a `change` with topic `jobs` as a job moves and when it ends, so a page can follow one without asking every second.

The main endpoints are:

| Method and path | What it does |
| --- | --- |
| `GET /api/spools`, `POST /api/spools` | List or add spools. The list takes the filters `q`, `material`, `material_family`, `brand_id`, `filament_id`, `location_id` (with the locations inside it), `status`, `color`, `low_stock`, `include_empty`, `favorite`, `finish` and `field.<field id>`; `sort` (`default`, `remaining`, `recent` or `color`), `hue` (a color family: `red`, `orange`, `yellow`, `green`, `blue`, `purple`, `pink`, `brown`, `black`, `grey` or `white`), `needs_drying=true` and `owner` (`mine` or `shared`); and `limit` and `cursor` for [pages](#-long-lists-come-in-pages) |
| `GET /api/spools/summary` | Counts over every spool the same filters match, for showing beside a partly loaded list: `total`, `mine`, `shared`, `needs_drying` and `hues` (the color families that have a spool). `hue`, `needs_drying` and `owner` narrow `total` only |
| `GET`, `POST /api/label-templates`; `PUT`, `DELETE /api/label-templates/{id}` | Your saved label designs: `{ "name", "design" }`, where `design` is the JSON the labels page writes |
| `DELETE /api/spools/{id}/printer-tag` | Forget the Bambu Lab RFID tag linked to a spool. Spools have `printer_tag` with the tag, or null |
| `GET /api/events` | Live updates as [server-sent events](https://developer.mozilla.org/docs/Web/API/Server-sent_events): a `change` event with `{"topic": "spools", "client": "..."}` after any change you can see, where `topic` is the first part of the changed path and `client` is the `X-Rollcall-Client` header the change was sent with. Topic `*` means some were missed |
| `GET`, `POST /api/custom-fields`; `PUT`, `DELETE /api/custom-fields/{id}` | Your custom fields |
| `PUT /api/spools/{id}/custom` | Set a spool's custom values: `{ "<field id>": "value" or null }`. Filter the spool list with `field.<field id>=value` |
| `GET /api/spools/export.csv`, `POST /api/spools/import` | Your spools as CSV, or add spools from CSV sent as the request body |
| `GET`, `PUT`, `DELETE /api/spools/{id}` | Read, change, or delete a spool |
| `POST /api/spools/{id}/weight` | Adjust the weight, log a print (listed under prints too), or record a weigh-in; a `correction` with `undoes` set to a print's event puts that print back. `allow_empty: false` refuses a change that would use the spool up, with `409` and `{"error": {"code": "would_empty", ...}, "remaining_g", "spool_id"}`; `true` says you mean it. Left out, it is taken as before and stops at 0 g. Taking more than 1.1 times the spool's full weight by hand (`print`, `quick_adjust` or `correction`) is `400` either way, and so is a weigh-in below 0 g |
| `POST /api/spools/{id}/move` | Move a spool and deal with the spool in its way: `{ "location_id", "occupants": "leave" (the default), "swap" or "move", "occupants_to" }`. `swap` puts the spools that are there where this one came from, `move` puts them in `occupants_to` (null for no location). One transaction; returns `spool` and `moved_out` |
| `POST /api/prints/by-hand` | Log a print of several filaments without a file: `{ "name", "filaments": [{ "spool_id", "grams" }], "allow_empty" }` (1 to 32 filaments, each spool once). All are taken or none; returns the print (201) |
| `GET /api/spools/{id}/weight-events?limit=50` | A spool's weight history, newest first; `limit` up to 500 |
| `GET /api/spools/{id}/duplicates`, `POST /api/spools/{id}/merge` | Your other sealed entries of the same filament and spool size; merge `{"spool_ids": [...]}` into this one |
| `GET /api/filaments/hueforge.csv` | Your filaments with a color and a TD value, in HueForge's filament library layout (`Brand,Type,Color,Name,TD,Tags,Secondary_Type,Secondary_Color,Secondary_Strength,Owned,Uuid`). Filaments with more than one color are left out; `X-Skipped` counts those and the ones without a color or a TD value |
| `PUT /api/spools/{id}/favorite` | Star a spool or take its star off: `{ "favorite": true }`. `GET /api/spools?favorite=true` lists only starred spools |
| `POST /api/spools/batch` | One change to up to 500 spools: `{ "ids": [...], "action": "move", "location_id": … }`, `"action": "status", "status": …`, `"action": "favorite", "favorite": …` or `"action": "delete"`. Returns `changed` and, for any spool it couldn't change, `failed` with the reason |
| `POST /api/spools/{id}/split` | Takes one spool out of an entry of several into its own entry; returns the new entry (201) |
| `GET /api/filaments`, `GET /api/filaments/{id}` | Filament products. `color_hexes` lists every color in order (its first two are also `color_hex` and `color_hex_secondary`), `multi_color` is `coextruded`, `gradient` or null, and `finish` is `matte`, `glossy`, `silk`, `translucent`, `sparkle`, `glow`, `marble`, `wood`, `carbon` or null. Spools carry the same three fields; `GET /api/spools?finish=silk` lists only that finish |
| `PUT /api/filaments/{id}` | Change a filament's details (for every spool that uses it). Send `color_hexes` (up to eight) to set every color; without it, `color_hex` and `color_hex_secondary` set the first two. `finish`, `multi_color` and the colors after the second stay as they are when left out, and `null` clears them. A `material_code` that is new is added to the materials. When adding a spool (`POST /api/spools`), a `finish` or `multi_color` that is left out is worked out from the names |
| `PUT /api/filaments/{id}/reorder`; `GET /api/reorder` | Keep at least `{ "reorder_below": n }` spools of a filament (`null` turns it off); the filaments to buy again. Each has `reasons` (`count` for fewer spools than you keep, `days` for running out soon), `reason` in words, `grams_left`, `grams_per_day` and `days_left`; `reorder_below` is null for one listed only for running out |
| `GET /api/reorder/outlook`; `PUT /api/reorder/settings`; `PUT /api/reorder/skip/{filament id}` | How long the `filaments` and `materials` you're using last (`grams_left`, `grams_per_day`, `days_left`) and your `days_ahead`; set it with `{ "days_ahead": 0 to 365 }` (0 goes by count only); `{ "skip": true }` stops suggesting a filament for running out |
| `GET`, `PUT /api/filaments/{id}/tuned`; `DELETE /api/tuned/{id}` | Tuned settings for a filament, per printer or for any printer, and per `nozzle_diameter_mm` (null or left out for any nozzle). `PUT` changes the set with the same printer and nozzle size, or adds one |
| `GET`, `POST /api/spools/{id}/humidity`; `DELETE /api/humidity/{id}` | A spool's humidity readings, newest first: its own (`spool_id` set) and those of the location it's kept in (`location_id` and `location_name` set, `spool_id` null). The newest 200 unless you send `limit` (up to 1000), and `cursor` for the [ones before](#-long-lists-come-in-pages) |
| `GET /api/locations/humidity`; `GET`, `POST /api/locations/{id}/humidity` | The newest reading and `trend` of each location that has one; a location's readings, or add one: `{ "humidity_pct", "temperature_c", "measured_at", "note" }` |
| `GET`, `POST /api/spools/drying`; `POST /api/spools/drying/{id}/end`; `DELETE /api/spools/drying/{id}`; `GET /api/spools/{id}/drying` | The drying runs going on, or start one: `{ "spool_ids": [...], "temperature_c", "planned_min", "dryer_id", "note" }` (all but the spools optional; returns one run per spool). End one now, delete a finished one, or read a spool's runs with what its filament suggests |
| `GET /api/catalog?q=` | Search the community filament catalog. The answer has `enabled`, which is `false` (with no results) when the catalog is turned off |
| `GET`, `PUT /api/admin/ai` | The AI step: `none`, `local` (with `url`, `model`, optional `api_key`) or `claude` (with `api_key`, `model`). Admins only; the key is never returned |
| `POST /api/admin/ai/test` | Ask the chosen model to read a short sample |
| `POST /api/filaments/parse-url` | Read a product page and return a draft |
| `POST /api/filaments/read-label` | Read up to three photos of a label or box with the AI step, `{ "photos": [{ "media_type", "data" }] }` with `data` in base64 (JPEG, PNG, WebP or GIF, each up to 5 MB), and return a draft like `parse-url`'s, with `lot_number` and every field's source `llm`. Saves nothing and keeps no photo. 400 when there is no AI step |
| `GET /api/ai` | Whether there is an AI step: `provider` (`none`, `claude` or `local`) and `reads_labels`, for any account |
| `GET`, `PUT`, `DELETE /api/barcodes/{code}`; `GET /api/filaments/{id}/barcodes` | What a scanned code is (`spool_id` for a spool's label code; `filament`, its in-stock `spools` and `restock_from`, your newest spool of it to buy again, for a linked barcode); link it to one of your filaments with `{ "filament_id" }`, or unlink it; the codes linked to a filament |
| `POST /api/orders/parse` | Read the filament in a pasted order email: `{ "text": … }` returns `items`, each with `line`, `brand_name`, `material_code`, `color_name`, `color_hex`, `finish`, `weight_g`, `diameter_mm`, `quantity`, `unit_price` and `currency`. Saves nothing |
| `GET /api/auth/status` | Whether anyone is signed in, and whether registration is open |
| `POST /api/auth/login`, `POST /api/auth/register`, `POST /api/auth/logout` | Sign in, create an account, sign out |
| `PUT /api/account/password`; `GET`, `POST /api/account/tokens`; `DELETE /api/account/tokens/{id}` | Your password and API tokens. A new token takes `{ "name", "scope": "read", "write" (the default) or "full", "expires_in_days": 1 to 3650 (left out, it doesn't expire) }`. Tokens list `scope`, `last_used_at`, `expires_at` and `expired` |
| `GET`, `PUT /api/locations/{id}/shares`; `DELETE /api/locations/{id}/shares/{user_id}` | Who your location is shared with; share it, change the access, or stop sharing |
| `PUT /api/locations/shares`; `DELETE /api/locations/shares/{user}` | Share every location you own with an account at once: `{ "username", "access": "view" (the default) or "edit" }` returns `{ "locations": n }`. The `DELETE` stops sharing all of them with an account, named by its id or username |
| `GET`, `POST /api/users`; `PUT`, `DELETE /api/users/{id}`; `PUT /api/users/{id}/password` | Accounts (admins only). An account has `role` (`admin`, `member` or `viewer`) and `is_admin`, which is true for an admin. `POST` takes an optional `role` (`member` when left out); `PUT` takes `{ "role" }`, or `{ "is_admin" }` as before 0.2.0, where `false` takes admin away and leaves a viewer a viewer |
| `GET`, `PUT /api/admin/settings` | Whether registration is open, whether non-admins can use local network addresses, and the megabytes each account may upload (`registration_enabled`, `local_network_for_all`, `storage_quota_mb`, where `null` is no limit; admins only). A `PUT` changes only the ones it names |
| `GET /api/storage` | The room your photos and uploaded model files take: `used_bytes`, and `quota_bytes` (`null` with no limit). An upload that doesn't fit answers `413` |
| `GET /api/update`; `POST /api/update/check` | Whether a newer build is out: `version`, `commit`, `channel`, `checking`, `checked_at`, `error`, `newer` with its `commit`, `changes`, `published_at` and `url`, and `latest_release` (`version`, `published_at`, `url`) with `release_newer` when that release's version is higher than this one. `POST` looks now, at most once a minute (admins only) |
| `GET /api/about` | This Rollcall: `version`, `commit` and `commit_url`, `channel` (`release` or `preview`), the Docker `image_tags` of that channel, `repository_url`, `changelog_url`, `docs_url` and `license`. For admins, `details` adds `install` (`docker` or `native`), `platform`, `started_at`, `database`, `database_version` and `software` (Rust and the main libraries, each `{ "name", "version" }`) |
| `GET`, `POST /api/admin/backups` | List the backups, their schedule and the remote storage (`settings`, `folder`, `backups`, `remote`), or make a backup now (admins only). Each backup has `encrypted` and `check` (`checked_at`, `ok`, `detail`; null when it was never checked). `POST` waits and answers `201` with the new file; `POST /api/admin/backups?background=true` answers `202` with a [job](#-background-jobs) of kind `backup` |
| `PUT /api/admin/backups/settings` | Change the schedule: `enabled`, `interval_hours`, `keep`, and `check_after` (check each backup after it is made; left out, it stays as it is) |
| `PUT /api/admin/backups/password` | `{ "password" }` sets the password new backups are encrypted with (at least 8 characters); empty removes it. Never returned: `settings.password_set` says whether there is one |
| `PUT /api/admin/backups/remote`, `POST /api/admin/backups/remote/test` | The S3-compatible storage backups are copied to: `enabled`, `endpoint`, `region`, `bucket`, `prefix`, `access_key`, `secret_key`, `path_style`. A `secret_key` left out keeps the saved one, and it is never returned (`secret_key_set`). `last_at`, `last_name`, `last_error` and `last_error_at` say how copying went. `test` lists the bucket and answers `{ "backups": n }`, or `400` with what the storage said |
| `GET`, `DELETE /api/admin/backups/{name}` | Download or delete a backup |
| `POST /api/admin/backups/{name}/check` | Check that a backup can be restored, without touching anything: `202` with a [job](#-background-jobs) of kind `backup_check`, whose `result` is the check. For a protected backup the saved password doesn't open, send `{ "password" }` |
| `POST /api/admin/backups/{name}/restore` | Replace everything with a saved backup. `409` when its saved secrets were encrypted with another `SECRET_KEY`; `?without_secrets=true` restores without them. `409` with code `backup_password` when it is protected and the saved password doesn't open it (`wrong` is true when the one you sent didn't either): send the password, percent-encoded, in the `X-Backup-Password` header |
| `POST /api/admin/restore` | The same, with the backup file (`.zip` or `.zip.enc`) as the request body |
| `GET /api/jobs`, `GET /api/jobs/{id}`, `POST /api/jobs/{id}/cancel` | [Background jobs](#-background-jobs): list yours, read one, or ask a running one to stop |
| `POST /api/models/scan` | Scan the library folder (admins only): `202` with a [job](#-background-jobs) of kind `library_scan`, whose `result` is `models_added`, `files_added` and `files_removed`. It used to wait and answer `200` with those counts |
| `GET`, `POST /api/models`; `GET`, `PUT`, `DELETE /api/models/{id}` | Your [model library](#-model-library). The list takes `q`, `tag`, `designer`, `license`, `format`, `parent_id`, `sort`, and `limit` and `cursor` for [pages](#-long-lists-come-in-pages). `POST` adds a model from files sent as `multipart/form-data`. One model comes with its files and the prints of it |
| `POST /api/models/{id}/files`; `DELETE /api/model-files/{id}`; `GET /api/model-files/{id}/file` | Add files to a model, delete one, or read one (`?download=true` to save it) |
| `GET /api/models/{id}/download` | All of a model's files in one ZIP |
| `GET`, `PUT`, `DELETE /api/models/{id}/thumbnail` | A model's picture |
| `POST /api/models/batch` | Tag, move or delete several models at once |
| `GET /api/models/duplicates`; `GET /api/models/facets` | Files that are in your library more than once; the tags, file kinds and sources, for filters |
| `POST /api/model-files/{id}/open-link`; `GET /api/open/{token}/{name}` | A short-lived link a slicer opens a model file with (**Open in Bambu Studio** or **OrcaSlicer**), and the file by that link, without a sign-in |
| `PUT /api/prints/{id}/model` | Say which model a print was: `{ "model_id" }`, or null |
| `GET /api/brands`, `GET /api/materials` | Lookup lists. Each material has `filament_count`, the filaments of every account that use it |
| `POST /api/materials`; `PUT`, `DELETE /api/materials/{id}` | Add a material by its `code` (the rest is optional and otherwise worked out from the code), change one (its defaults, and its `code` and `family` when sent), or remove one that no filament uses (`409` otherwise). Admins only; anyone adds a material by using a new `material_code` on a filament |
| `GET`, `POST /api/reusable-spools`; `PUT`, `DELETE /api/reusable-spools/{id}` | The reusable spools refills go on, with their empty weight (admins change them) |
| `GET /api/spool-weights` | The empty weights of regular spools by brand, which new spools start with |
| `GET`, `POST /api/locations`; `PUT`, `DELETE /api/locations/{id}` | Storage locations, with `parent_id` (the one it sits in), `capacity` (spools it holds) and `spools_here` |
| `POST /api/locations/batch` | Add `count` locations (at most 100) named "`name` 1", "`name` 2" and so on, from `start` (1 by default), otherwise like `POST /api/locations`; names you have are skipped |
| `GET /api/activity?before=&spool_id=&limit=50` | Who changed what, newest first; `before` takes the last entry's id to page back |
| `GET`, `POST /api/printers`; `PUT`, `DELETE /api/printers/{id}` | Printers, with `power_w` (watts while printing) and `extra_nozzles`: `[{ "tool", "diameter_mm" }]` for tools 1 to 15 (`nozzle_diameter_mm` is tool 0's; left out of a `PUT`, they stay) |
| `GET /api/printer-connections`; `PUT`, `DELETE /api/printers/{id}/connection`; `PUT /api/printers/{id}/slots/{slot}` | How Rollcall follows a printer: `{ "kind": "bambu", "moonraker", "prusalink" or "octoprint", "host", "serial", "username", "secret", "enabled" }` (the secret is never sent back), with `live` (state, job, `trays`, and for Bambu Lab `ams` units and `faults`) and the spool picked for each slot (`{ "spool_id" }`, null to empty it). A Bambu Lab slot number is `unit * 4 + tray`, 254 for the external spool; elsewhere it is the tool's index |
| `GET`, `PUT /api/settings` | Low-stock threshold, default currency, `electricity_rate` (per kWh; null leaves power out), `humidity_alert_pct` (0 to 100; null tells about no humidity) and `quick_deduct_1_g`, `quick_deduct_2_g` (the two quick buttons, more than 0 and at most 5000; left out, they stay). A `PUT` sets the first four, so send back the ones you don't change |
| `GET /api/equipment/wear`; `PUT /api/equipment/{id}/wear`; `POST /api/equipment/{id}/wear/reset` | What each item has printed while on a printer (`prints`, `hours`, `grams`, `abrasive_grams`, `due`, `due_reason`, `periods`); set `{ "replace_after_hours", "replace_after_g", "replace_after_abrasive_g", "installed_since" }` (null for no limit); start the counters again |
| `GET`, `POST /api/equipment`; `GET`, `PUT`, `DELETE /api/equipment/{id}` | Equipment and accessories, with `nozzle_diameter_mm`, `plate_surface` and `installed` (on its printer now; false without a printer). Filters: `category`, `brand_id`, `printer` (an id or `none`), `q`, `include_retired` |
| `GET /api/photos?spool_id=` (or `filament_id`, `equipment_id`); `POST /api/photos` | List photos, or upload one as `multipart/form-data` with an owner id, a `file`, and an optional `caption` |
| `GET`, `PATCH`, `DELETE /api/photos/{id}`; `GET /api/photos/{id}/file` | A photo's details, its caption, deleting it, and the image itself |
| `GET /api/prints?pending=true`; `POST /api/prints?name=<file name>` | Prints, or log one: send G-code (or just its comment lines) as the body. It waits to be printed (`awaiting_print: true`) unless you add `printed=true`. A body can be up to 256 MB (`413` beyond that). A print has `created_at` (when it was logged or sliced, which never changes), `finished_at` (when it finished or was marked printed; null while it waits) and `started_at` (when a connected printer started it, when that is known); lists are ordered by `finished_at`, or `created_at` without one, and come 50 at a time unless you send `limit` (up to 500), with `cursor` for the [ones before](#-long-lists-come-in-pages). Each filament of a print (`slots`) has what it was when it was taken, which stays when the spool is deleted or its price changes: `filament_id`, `used` (`brand_name`, `material_code`, `color_name`, `color_hex`), `cost` and `currency`; `spool` is the spool as it is now, or null once it's deleted. The print has `power_wh`, `power_cost` and `power_currency`, worked out when it was logged. A filament a printer reported without grams has `printer_slot_label` (like `AMS 2 · slot 3`) and, when the AMS counted it, `estimated_grams`: a suggestion only, taken when you send `grams` |
| `POST /api/prints/{id}/printed` | A waiting slice was printed: take its filament now (`409` if it already was) |
| `GET`, `PUT`, `DELETE /api/prints/{id}`; `PUT /api/prints/{id}/slots/{slot}`; `POST /api/prints/{id}/slots/{slot}/undo` | A print; delete it and put its filament back; take a filament from a spool (`spool_id`, `remember`, `grams` for one that has none yet, and `allow_empty` as for a spool's weight) or skip it (`skip: true`); `grams` alone only sets them; undo one. `PUT` sets `{ "project_id", "outcome", "duration_s" }`, where `outcome` is `success` or `failed` and `duration_s` (seconds; left out, it stays) how long it ran. Prints have `duration_s`, `power_cost` and `power_currency` |
| `POST /api/prints/{id}/again` | Log a print once more, from the same spools |
| `GET`, `PUT /api/slicer-profiles`; `DELETE /api/slicer-profiles/{name}` | Which Rollcall filament each slicer preset is, in each color (`color_hex`, empty for any color) |
| `GET /api/stats` | Dashboard numbers. `spools_in_stock` and `remaining_kg` cover everything you can see; `shared_spools_in_stock` and `shared_remaining_kg` are the part of them that belongs to other people |
| `POST /api/mcp` | The MCP server for AI assistants (Streamable HTTP, JSON-RPC). `GET`, `PUT /api/mcp/settings` with `{ "write" }` turns changes on or off |
| `POST /api/spools/scale` | A scale's reading: `{ "spool", "tag_uid", "weight_g" }`. See [a scale](#%EF%B8%8F-a-scale-that-reads-nfc-tags) |
| `GET`, `POST /api/notifications/channels`; `PUT`, `DELETE /api/notifications/channels/{id}`; `POST .../{id}/test` | Where your notifications go. The token is never sent back; `token_set` says there is one. `events` lists what it's told besides `on_low_stock`, `on_print_pending` and `on_drying_due`: any of `print_finished`, `print_failed`, `printer_offline`, `printer_error`, `humidity_high`, `spool_emptied`, `drying_finished`, `backup_failed`, `backup_ok`, `update_available`. Left out, a new channel gets the defaults and a saved one keeps its own. A webhook with `"target": "hmac"` signs its body |
| `GET`, `POST /api/mqtt-inputs`; `DELETE /api/mqtt-inputs/{id}` | The MQTT topics your sensors are read from: `{ "topic", "kind": "humidity" or "scale", "spool", "location_id" }`. The list comes as `{ "broker", "inputs" }`, where `broker` says whether the server has one |
| `GET`, `PUT /api/admin/integrations` | The mail server and MQTT broker (admins), with `mqtt_tls` (`off`, `on` or `insecure`) and `mqtt_ca` (PEM; empty removes it). `secrets_encrypted` and `secrets_unreadable` say how saved secrets are kept |
| `GET /api/stats/usage?months=12&tz=-300` | What your prints used over the last 1 to 120 months: totals, by month, material, brand, printer and project. `tz` is how many minutes your clock is ahead of UTC (`-300` for New York in winter, `60` for Berlin), from `-840` to `840`; months are that clock's months, and UTC months without it. Costs are the ones kept with each print. `other_grams` and `other_costs`, on the totals, each month, and each material and brand, are filament that left spools without a logged print (weigh-ins, quick deducts, new remaining weights, scale readings): per spool and month, what those removed less what they put back and never below zero. They are not part of `grams` and `costs` |
| `GET`, `POST /api/projects`; `GET`, `PUT`, `DELETE /api/projects/{id}` | Your projects: `{ "name", "notes", "archived" }`, with their print count, grams, costs, `hours` and `power_cost`. `GET /api/prints?project_id=` lists a project's prints |
| `GET`, `PUT /api/projects/{id}/filaments` | What a project plans to use: `PUT` replaces it with `[{ "filament_id", "grams" }]`; each comes back with `used_g`, `in_stock_g` and `short_g` |
| `GET /api/health` | Health check: `{"status":"ok"}`, or `503` with `{"status":"unavailable", "error": …}` when the database doesn't answer within 2 seconds. No sign-in needed |
| `GET /metrics` | [Prometheus metrics](metrics-and-webhooks.md#-metrics), with the `METRICS_TOKEN` as bearer token. Not under `/api` |

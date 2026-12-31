# 🔐 Accounts and sharing

[← Usage](usage.md) · [All documentation](README.md)

## 🔐 Accounts and signing in

Rollcall asks you to sign in before it shows anything.

- **The first account is the admin.** On a new install, or the first time you open Rollcall after updating to a version with sign-in, the login page asks you to create the admin account. It asks for the setup code Rollcall writes to its log while there is no account (`docker compose logs rollcall`, or `journalctl -u rollcall`), so only someone who can read the log can claim a new install. A new password has at least 12 characters; passwords set before this rule keep working.
- **Registration is off by default.** The admin can turn on **Let people create their own accounts** in **Settings › Accounts**. While it's off, the login page has no sign-up, and only the admin can add accounts.
- **The admin manages accounts** in **Settings › Accounts**: add one, pick its role, reset a password, or remove an account. There's always at least one admin, and you can't remove your own account.
- **Roles**: every account is an **Admin**, a **Member** or **View only**, and an admin picks which next to the account's name. An admin does everything, including accounts, backups and the server's settings. A member has its own inventory and what others share with it; an account that registers itself is a member. A [view-only account](#-view-only-accounts) looks and changes nothing. The last admin can't be made anything else.
- **Your account** in **Settings** changes your password (which signs out your other devices, forgets them as browsers you've signed in on, and revokes your API tokens) and signs you out.
- **Who is signed in**: the profile icon at the far right of the bar, on every page, says who is signed in (hover over it, or open it). Select it for **Your account** and **Sign out**. On a phone, both are under **More**, below **Signed in as**.
- **Links for customers**: **Let shops send customers a link to their quote**, in **Settings › Accounts**, is off until an admin turns it on. Anyone with [such a link](orders.md#a-link-for-the-customer) sees that one quote and can accept it, without an account. Turning it off stops every link at once.
- **Local network addresses**: **Let everyone connect to addresses on the local network**, in **Settings › Accounts**, is off on a new install. Turn it on so anyone can connect a printer or send notifications to a server at home; an install set up before Rollcall 0.8.0 keeps the setting it had, which was on unless an admin turned it off. Off, only admins can use local addresses for printer connections and notification channels (ntfy, Home Assistant, Gotify, webhooks); everyone else can use public addresses only, and their channels and printers already set up for local addresses stop. While it's on, Members can also [look for printers and scan an address range](prints.md#-finding-printers) on your network, and connect a printer through a [Rollcall Connector](prints.md#-printers-through-a-rollcall-connector); off, only admins can. Turn it off if you open registration to people you don't know, since otherwise they can make Rollcall connect to devices on your network. Addresses on the machine Rollcall runs on (`localhost`, `127.0.0.1`) and link-local addresses are for admins only, whichever way this is set. On [a hosted Rollcall](configuration.md#-a-hosted-rollcall) the switch isn't shown, and local network addresses are off for every account, admins included.
- **Storage for each account**: an admin can set **Storage for each account (MB)** in **Settings › Accounts** to cap the room an account's photos and uploaded model files take. It's empty by default, which means no limit. An upload that doesn't fit is refused with a message that says so, and nothing is deleted when an account is already over a new limit: it can't add more until it makes room. Photos count for the owner of the spool, filament or equipment they are of. Files read from the [library folder](models.md#-model-library) and model pictures don't count. **Settings › Your account** shows how much you use.
- **Too many tries**: after 10 failed sign-ins from one address in 15 minutes, or 10 new accounts or wrong setup codes in an hour, Rollcall answers "Too many…" until the time is up.
- **Updates**: when a newer build of the image or download you run is out (a release on `latest`, a preview on `develop`), admins see a note at the top of each page with the number of changes and a link to them. **Dismiss** hides it until the next one. Turn the check off with `UPDATE_CHECK=false` (see [configuration](configuration.md)).
- **The AI step**: the admin picks in **Settings › AI** whether an AI model helps read product pages and photos of labels: none, an OpenAI-compatible model (on your own server, such as Ollama, or hosted, such as RunPod), or Claude with an API key. See [the AI step](configuration.md#-the-ai-step).
- **API tokens**, also in **Settings › Your account**, let scripts sign in as you. Rollcall shows a new token once, so copy it then. Scripts send it as `Authorization: Bearer <token>`. Changing or resetting the account's password revokes all of its tokens, so make new ones after. See [API tokens](#-api-tokens) for what a token may do and how long it lasts.
- **Forgot your password?** Ask the admin to reset it. If you're the only admin, run this in the container to get a new random password:

  ```bash
  docker compose exec rollcall rollcall reset-password USERNAME
  ```

A sign-in lasts 30 days from the last time you used it, and 90 days at most; after that you sign in again. On an HTTPS page the sign-in cookie is marked secure, and at the site's root it is a `__Host-` cookie, which another site under the same domain can't set for you. A plain sign-in cookie there counts only for a sign-in from before version 0.8.2, which gets the `__Host-` one the next time you use it. After 10 wrong passwords from one address, or 30 for one account, in 15 minutes, signing in waits. The per-account limit doesn't apply in a browser you've signed in on before (see [troubleshooting](troubleshooting.md#-too-many-failed-sign-ins)).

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
| **Read and write** (`write`) | Everything a member can do, and nothing that needs an admin: no backups, accounts or server settings, even when the token is an admin's | The [slicer script](prints.md#-prints-from-your-slicer), a [scale](spools.md#-a-scale-that-reads-nfc-tags), an AI assistant that may change things |
| **Read only** (`read`) | Looks, and changes nothing | A dashboard, Home Assistant sensors, an AI assistant that should only look |
| **Full access** (`full`) | Whatever your account can do, admin features included | A script that downloads backups |

- New tokens are **Read and write** and **Never expires** unless you pick otherwise. **It lasts** can be 7, 30 or 90 days or a year; after its last day the token is refused with a message that says it has expired, and the list marks it **Expired** until you delete it.
- A token never does more than its account. A view-only account's tokens only read, and when an account's role changes, its tokens follow.
- The list shows what each token can do, when it was last used (to within a few minutes) and when it expires.
- **Tokens from before 0.2.0** keep working exactly as they did, which is **Full access** with no expiry. To narrow one, make a new token with the access it needs, put it where the old one was (the slicer's `--token`, the scale, the assistant), and delete the old one. A token's access can't be changed after it is made.
- A token can't make a token with more access than it has itself.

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

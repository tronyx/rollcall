# 🔔 Notifications and Home Assistant

[← Usage](usage.md) · [All documentation](README.md)

## 🔔 Notifications

Under **Settings › Notifications**, add where Rollcall should tell you things, and tick what each place is told under **Tell me about**:

| Event | When you're told | On for a new channel |
| --- | --- | --- |
| **Low stock, and filaments to reorder** | A spool goes under your low-stock weight, or a filament has fewer spools left than you keep or [runs out soon](spools.md#-time-to-reorder) | Yes |
| **Prints that need a spool or grams** | A print waits for you to pick its spool, or to enter how much it used | Yes |
| **Drying due** | An open spool is due for drying | Yes |
| **Print finished** | A print finished | No |
| **Print failed or stopped** | A print failed, or was cancelled | Yes |
| **Printer offline, and back** | A connected printer has been out of reach for ten minutes (so turning it off and on isn't told), and when it answers again | Yes |
| **Printer error** | A Klipper printer reports an error, a Prusa printer reports one or waits for you, a printer behind OctoPrint reports one (also when OctoPrint has dropped the printer for it, which it calls "Offline after error"), or a Bambu Lab printer reports a problem (once for each of its codes) | Yes |
| **Humidity over your limit** | A spool's or a location's humidity reading is over the limit you set under **Settings › General** (see [humidity](filament-care.md#-humidity)) | Yes |
| **Spool used up** | A spool becomes empty | No |
| **Drying finished** | A [drying run](filament-care.md#-drying) reached its planned time. A spool set to **Drying** without the Dry dialog gets a run of its filament's drying time (or its material's), so it is told too | No |
| **Maintenance due: a printer task, or a part to replace** | A printer's [maintenance](printers.md#-maintenance) task came due, or an item on a printer reached a limit you set for it (see [wear](printers.md#-wear-and-when-to-replace)). Told once, until you mark the task done or reset the item's counters | Yes |
| **Nozzles, plates or other spares running low** | An item has fewer than its **Keep at least** (see [running low](printers.md#-running-low)). Told once, and again only after it has been back at its minimum | No |
| **New online order** | An order came in from [Etsy](orders.md#-etsy) or [WooCommerce](orders.md#-woocommerce). Ones placed more than a week before they came in aren't told | Yes |
| **Quote accepted** | A customer accepted a quote through [the link you sent them](orders.md#a-link-for-the-customer) | Yes |
| **Order due, or late** | An open order's due date has come, and again once it has passed | Yes |
| **Payment late** | An order isn't paid, and the [date to pay by](orders.md#when-to-pay-by) has passed | Yes |
| **Order paid** | An order's payments cover its total. Orders from Etsy and WooCommerce aren't told, as most come in paid | No |
| **Order's status changed** | An order moved to another status, with who moved it | No |
| **Automatic backup failed** | A backup couldn't be made, didn't pass its [check](docker.md#-checking-that-a-backup-restores), or couldn't be copied to the [other storage](docker.md#-a-copy-somewhere-else). Told once, until a backup works again (admins only) | Yes |
| **Backup made** | A backup was made, and passed its check and was copied where those are on (admins only) | No |
| **Newer Rollcall is out** | The update check found a newer build (admins only) | No |

The channels you already had keep what they were told about, and admins' channels also get **Automatic backup failed**. Tick the rest yourself.

The six about orders show only with the [Shop](orders.md) on. In a [shared shop](orders.md#-sharing-the-shop), everyone who works in it can turn them on for their own channels. Accounts have no time zone, so a day counts as over at noon UTC on the next one: you may hear that something is late some hours after your own midnight.

Each thing is sent once, and again only after it clears (you top up the spool, pick the print's spool, dry it) and comes back. **Send test** checks that it arrives. The first time, you hear about everything that's already true, and about prints and backups from the moment you added the channel. If nothing could be delivered (the server was down, say), Rollcall keeps the notification and tries again, a minute later at first and then less often, up to every 15 minutes; a **Send test** that arrives sends what's waiting straight away. With several places set up, one that's down misses what another has delivered.

| Send with | What to give it |
| --- | --- |
| [ntfy](https://ntfy.sh/) | The topic's address, like `https://ntfy.sh/my-rollcall`, and an access token for a protected topic. Subscribe to the topic in the ntfy app |
| Home Assistant | Its address, a long-lived access token (your profile, **Security**), and a notify service such as `mobile_app_your_phone` |
| Email | Your address. An admin sets the mail server under **Settings › Email** |
| Slack | A channel's incoming webhook address. Mattermost and Rocket.Chat incoming webhooks work the same way |
| Discord | A channel's webhook address (**Integrations › Webhooks**) |
| Telegram | A bot token from @BotFather and the chat id (or `@channel`) to send to |
| Pushover | An application's API token and your user key |
| [Gotify](https://gotify.net/) | The server's address and an application token |
| Webhook | An address to `POST` to, and an optional secret, sent as a bearer token or used to sign the body. It gets JSON with `event`, `title`, `message`, `items` and `url`, for n8n, Node-RED, Home Assistant or your own script. [Webhooks](metrics-and-webhooks.md#-webhooks) shows the body for each event and how to check the signature |

Set `PUBLIC_URL` (see [configuration](configuration.md)) and each notification links to its spool or page.

On [a hosted Rollcall](configuration.md#-a-hosted-rollcall) every channel, an admin's too, and the mail server take internet addresses only.

## 🏠 Home Assistant sensors

An admin can have Rollcall publish sensors to an MQTT broker, under **Settings › Home Assistant**: the broker's host, port, username and password, and the discovery prefix (`homeassistant`). With Home Assistant's Mosquitto add-on, that's Home Assistant's own address and a Home Assistant user. The status next to the switch says whether it's connected. On [a hosted Rollcall](configuration.md#-a-hosted-rollcall) the broker has to be at an internet address.

**Encryption (TLS)** is off by default, which suits a broker on the same machine or a network you trust: the password and everything published cross the network as plain text. Turn it **On** for a broker that offers TLS (port 8883 by default, 1883 without). For a broker with a certificate of your own making, paste the **Certificate authority** that signed it, as PEM. **On, without checking the broker's certificate** encrypts but takes any certificate, so someone on the network could pose as the broker; use it only when you can't get the authority's certificate.

Each account becomes a device, **Rollcall** and the account's name, with sensors for its spools, kilograms left, low spools, prints needing a spool, and spools due for drying. Each open spool gets a sensor with its grams left, and its brand, material, color, location and drying state as attributes. A spool's sensor goes away when it's no longer open. They update a few seconds after a change, and every five minutes.

Each [dryer](printers.md#-dryers) gets sensors on the account's device too, named after it:

- **Sunlu S4 drying**: on while any spool dries in it.
- **Sunlu S4 spools**: how many spools are in it, with each one's slot, name, temperature, start and end as attributes.
- **Sunlu S4 temperature**: the temperature the dry was started at, in °C. With spools started at different temperatures, the highest.
- **Sunlu S4 started** and **Sunlu S4 ends**: when the dry started and when its planned time is up. With spools that went in at different times, the first start and the last end.
- **Sunlu S4 time left**: minutes until then. It updates every minute while a dry has a planned time.

An idle dryer is off with no spools, and its temperature, times and time left are unknown, as is the end of a dry that runs until stopped. Renaming a dryer renames its sensors, which keep their entity IDs. Deleting it removes them. As with spool sensors, a dryer deleted while Rollcall isn't connected to the broker keeps its sensors, because their discovery messages stay on the broker. To remove them, clear those retained messages: send an empty retained message to each of the dryer's `config` topics under your discovery prefix, with MQTT Explorer or `mosquitto_pub -r -n -t <topic>`.

The values are also on plain MQTT topics: `rollcall/<account id>/state`, `rollcall/<account id>/spool/<spool id>` and `rollcall/<account id>/dryer/<dryer id>`, as JSON.

Rollcall says whether it's there on `rollcall/status`: `online` while connected, and `offline` when it stops or drops off the network (the broker says so for it). The sensors in Home Assistant turn unavailable while it's away, and are announced again each time it connects, so they come back after Home Assistant or the broker restarts.

### 📥 Sensors over MQTT

With the broker set up, each account can have its own sensors read from it, under **Settings › Notifications › Sensors over MQTT**. Select **+ Add**, pick what it is, and give the exact topic the sensor publishes to (no `#` or `+`):

- A **Humidity sensor** sits **In a location**, like a dry box, or **With one spool**. Each message becomes a [humidity reading](filament-care.md#-humidity) for that spool, or one reading for the location, which goes for every spool kept there. The message is a number in percent, or JSON with `humidity` (and `temperature`), as Zigbee2MQTT, ESPHome and Tasmota send. A reading is kept when it differs from the last by a point or more, or after half an hour.
- A **Scale** weighs a spool like [a scale that reads NFC tags](spools.md#-a-scale-that-reads-nfc-tags) does. The message is the weight in grams with the spool on it, or JSON with `weight_g`. Pick the spool, or leave it open and have the JSON name it with `spool` (its label code) or `tag_uid`.

The list shows when each topic was last heard, and what Rollcall made of the message. The message formats are listed under [MQTT](metrics-and-webhooks.md#-mqtt).

## 🤖 AI assistants

Rollcall is an [MCP](https://modelcontextprotocol.io/) server, so an AI assistant such as Claude can answer questions about your inventory: what's low, which PETG you have, what last month's prints cost, what's loaded in the AMS, what's drying. **Settings › AI assistants** has the address, `https://<your Rollcall>/api/mcp`, and the line to add it to Claude Code:

```sh
claude mcp add --transport http rollcall https://rollcall.example.com/api/mcp --header "Authorization: Bearer YOUR_TOKEN"
```

It signs in with an [API token](accounts.md#-api-tokens), so it sees what that account sees. The assistant can search spools (by material, color, finish and more), read one in full, and look at the inventory summary, usage stats, prints, printers and locations (with each location's newest humidity reading). It can list your dryers, one or all, with the spool in each slot (its label code and grams left), the temperature, when it started and how long is left, and your own spools drying in no dryer (as `GET /api/spools/drying` lists them; a spool shared with you isn't among them). It can also read your [reorder list](spools.md#-time-to-reorder) and how long each filament and material lasts.

Changing things is off until you tick **Allow changes** there. Then it can also log a print against a spool, set what's left on a spool, pick the spool for a print that's waiting, start drying spools (in a dryer and its slots, at a temperature and for a time or until stopped, as the **Dry** dialog does) and take a spool, or everything in a dryer, out again. Those changes show in the spool's history like any other.

The token decides too. An assistant with a **Read only** token only looks, whatever **Allow changes** says, and so does one signed in to a [view-only account](accounts.md#-view-only-accounts): the tools that change things aren't offered to it, and a call to one is refused. Give an assistant a **Read only** token unless you want it to change things.

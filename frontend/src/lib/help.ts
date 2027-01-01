// The help behind each ? beside a field: a few plain sentences, and the
// docs section that says more. A field shows one with <Help id="…" />, so an
// id that isn't here fails `npm run check`. `doc` is a page and heading of
// the docs site, as `printers/#-spoolman-api`; help.test.ts checks that each
// one is a heading in docs/.

import { DOCS_SITE } from '#lib/util/changelog.ts';
import { HOSTED_ONLY } from '#lib/util/hosted.ts';

export interface HelpEntry {
	/** One to three short sentences: what it is, what to enter, any catch. */
	text: string;
	/**
	 * What it says instead on a hosted Rollcall, which connects only to
	 * internet addresses: for a text that suggests a local one.
	 */
	hosted?: string;
	/** The docs section, as `page/#anchor`, from https://docs.rollcallapp.dev/. */
	doc?: string;
}

export const HELP = {
	// Settings › General
	'general.lowStock': {
		text: 'A filament counts as low stock when all you have left of it, across its spools, is under this weight. 200 g to start with.',
		doc: 'settings/#-settings'
	},
	'general.currency': {
		text: 'A three-letter code such as USD or EUR. New spools that name no currency get it, and electricity costs are in it.',
		doc: 'settings/#-settings'
	},
	'general.electricity': {
		text: 'What a kWh costs you, in your default currency, up to five decimal places as on your bill. With each printer’s watts, prints show what they cost in power. A new rate counts for new prints only.',
		doc: 'prints/#-power-costs'
	},
	'general.humidity': {
		text: 'When a spool’s or a location’s latest reading goes over this, you’re told through the notification channels that have Humidity over your limit ticked. Leave it empty for no alert.',
		doc: 'filament-care/#-humidity'
	},
	'general.quickDeduct': {
		text: 'The two amounts on the − buttons of every spool, 10 g and 50 g to start with. Set them to what your prints usually take. Each account has its own.',
		doc: 'spools/#-updating-the-weight'
	},
	'reorder.days': {
		text: 'A filament goes on Time to reorder when what you have lasts fewer days than this, at the pace you use it. 14 to start with; 0 goes by the spool count only.',
		doc: 'spools/#-time-to-reorder'
	},

	// Settings › AI
	'ai.url': {
		text: 'The model server’s address as Rollcall’s server reaches it, not as your browser does, such as http://192.168.1.50:11434, or http://ollama:11434 when both run in the same Compose file.',
		hosted: `The model server’s address as Rollcall’s server reaches it, not as your browser does, such as https://ai.example.com. ${HOSTED_ONLY}`,
		doc: 'local-ai/#-connect-rollcall'
	},
	'ai.key': {
		text: 'For Claude, an API key from the Anthropic Console. For your own server, only if it asks for one. A saved key is never shown again.',
		doc: 'configuration/#-the-ai-step'
	},

	// Settings › Notifications
	'notify.events': {
		text: 'What this channel is told about. Each thing is sent once, and again only after it clears and comes back. Admins also get the backup and update events.',
		doc: 'notifications/#-notifications'
	},
	'sensors.topic': {
		text: 'The exact MQTT topic the sensor publishes to, as in zigbee2mqtt/drybox. Wildcards (# and +) aren’t allowed. Needs the broker under Settings › Home Assistant.',
		doc: 'notifications/#-sensors-over-mqtt'
	},

	// Settings › Email and Home Assistant
	'email.security': {
		text: 'STARTTLS (port 587) or TLS (port 465), as your mail provider says. None sends mail and the password unencrypted: only for a relay on this machine or your own network.',
		hosted: `STARTTLS (port 587) or TLS (port 465), as your mail provider says. None sends mail and the password unencrypted across the internet. ${HOSTED_ONLY}`,
		doc: 'settings/#-settings'
	},
	'email.from': {
		text: 'The address emails come from, as in Rollcall <rollcall@example.com>. Most mail servers only send from an address of the account you sign in with.',
		doc: 'settings/#-settings'
	},
	'mqtt.tls': {
		text: 'Off suits a broker on the same machine or a network you trust. Pick On for a broker that offers TLS, usually on port 8883. Without checking the certificate, someone on the network could pose as the broker.',
		hosted: `Pick On for a broker that offers TLS, usually on port 8883. Without checking the certificate, someone in between could pose as the broker. ${HOSTED_ONLY}`,
		doc: 'notifications/#-home-assistant-sensors'
	},
	'mqtt.prefix': {
		text: 'Where Home Assistant looks for new MQTT devices. Leave it as homeassistant unless you changed it in Home Assistant’s MQTT settings.',
		doc: 'notifications/#-home-assistant-sensors'
	},

	// Settings › Logging
	'logging.level': {
		text: 'Debug and Verbose put more in the log, to find out what went wrong. They last a day, or until Rollcall restarts, and then the server’s default comes back.',
		doc: 'settings/#-logging'
	},
	'logging.rotation': {
		text: 'How often Rollcall starts a new log file. Weekly files start on Sunday at midnight UTC.',
		doc: 'settings/#-logging'
	},
	'logging.keep': {
		text: 'How many log files to keep. Older ones are deleted, the oldest first. Leave it empty for the server’s default.',
		doc: 'settings/#-logging'
	},

	// Settings › Data kept
	'retention.activity': {
		text: 'How long entries in the activity feed are kept. Older ones are deleted once a day, but each spool keeps its newest entry, and a drying spool the one that says when it began drying.',
		doc: 'settings/#-data-kept'
	},
	'retention.humidity': {
		text: 'How long every humidity reading is kept. Older readings are thinned to the last one of each day (by UTC), for each spool and each location, so charts keep their shape.',
		doc: 'settings/#-data-kept'
	},

	// Settings › Backups
	'backups.keep': {
		text: 'How many backups to keep. Older ones are deleted after each new one, here and in the copy somewhere else. 7 to start with.',
		doc: 'docker/#-backups'
	},
	'backups.password': {
		text: 'New backups are encrypted with it. There is no reset: lose the password and you lose the backups made with it, so keep it somewhere other than this server.',
		doc: 'docker/#-password-protected-backups'
	},
	'remote.address': {
		text: 'The S3-compatible storage’s address, such as https://s3.eu-central-1.amazonaws.com or http://nas.lan:9000 for MinIO. An address on your own network is fine.',
		hosted: `The S3-compatible storage’s address, such as https://s3.eu-central-1.amazonaws.com. ${HOSTED_ONLY}`,
		doc: 'docker/#-a-copy-somewhere-else'
	},
	'remote.region': {
		text: 'What the storage calls its region. Left empty, it’s us-east-1, which MinIO and most others accept.',
		doc: 'docker/#-a-copy-somewhere-else'
	},
	'remote.accessKey': {
		text: 'A key that may list, write and delete in this bucket, and nothing else. The secret key is kept as a saved secret and never shown again.',
		doc: 'docker/#-a-copy-somewhere-else'
	},

	// Settings › Apps and printers
	'spoolman.client': {
		text: 'The printer or app you’ll paste the address into. It only decides the setup steps shown: every address works the same way.',
		doc: 'printers/#setting-it-up'
	},
	'spoolman.name': {
		text: 'Only a label for your list, such as the printer’s or phone’s name. It isn’t an address: Rollcall never connects to the printer or app for this.',
		doc: 'printers/#setting-it-up'
	},

	'connectors.name': {
		text: 'Only a label for your list, such as where the Rollcall Connector runs: Garage, or Workshop PC. You can change it later.'
	},
	'connectors.slices': {
		text: 'The account whose Prints page gets the slices the slicer script hands to this Rollcall Connector. They wait there and take no filament by themselves. With Nobody, Rollcall takes none from it.'
	},

	// Settings › Your account and Accounts
	'tokens.scope': {
		text: 'Read and write suits the slicer script and a scale. Read only suits a dashboard. Full access can do whatever your account can, which for an admin includes downloading backups. It can’t be changed later.',
		doc: 'accounts/#-api-tokens'
	},
	'users.role': {
		text: 'An admin does everything, including accounts, backups and server settings. A member has its own inventory. View only looks and changes nothing.',
		doc: 'accounts/#-accounts-and-signing-in'
	},

	// Settings › Materials and Reusable spools
	'materials.code': {
		text: 'The material as the box names it, such as PLA-WOOD or PEEK. It starts with the values of the material its code says (PLA-WOOD with PLA’s), and one with a -CF or -GF part, such as PA-CF or PA6-GF30, is marked abrasive.',
		doc: 'spools/#-adding-a-spool'
	},
	'materials.group': {
		text: 'Which group the dashboard’s material filter files it under, such as PLA for PLA-CF and PLA-WOOD.',
		doc: 'spools/#-the-spool-page'
	},
	'materials.density': {
		text: 'What new filaments of this material start with. Rollcall uses it to turn length into grams, and to show the metres left on a spool. PLA is about 1.24.',
		doc: 'spools/#-the-spool-page'
	},
	'materials.dryAfter': {
		text: 'How many days an open spool stays dry, counted from when it was opened or last dried. After that it gets a needs drying tag. Leave it empty for never.',
		doc: 'spools/#-the-spool-page'
	},
	'reusable.weight': {
		text: 'What the reusable spool weighs empty, core included. Weigh one of yours on a kitchen scale: makers change their spools.',
		doc: 'spools/#-adding-a-spool'
	},
	'customFields.order': {
		text: 'Fields show in order of this number, lowest first, on the spool page and its card.',
		doc: 'settings/#-custom-fields'
	},

	// Settings › Locations
	'locations.kind': {
		text: 'What sort of place it is, shown in the list. The Shelf kind at the top level is the Shelf that new spools and Back to shelf go to.',
		doc: 'spools/#-the-shelf-and-the-printers'
	},
	'locations.holds': {
		text: 'How many spools fit, each roll counting as one; empty and archived spools don’t take a spot. Moving a spool into a full place asks first. Leave it empty for no limit.',
		doc: 'spools/#-locations-and-status'
	},
	'locations.howMany': {
		text: 'Adds several alike at once, numbered after the name: Dry box 1, Dry box 2 and so on, up to 100. Names you already have are skipped.',
		doc: 'settings/#-settings'
	},

	// Settings › Shop
	'payments.surcharge': {
		text: 'What paying this way adds: a percent of what’s due, a fixed amount, or both. Invoices and quotes show the total with it for each method.',
		doc: 'orders/#payment-methods'
	},
	'payments.link': {
		text: 'A web address where customers can pay you, such as your PayPal.Me page. Invoices and quotes show it with a QR code. {amount} in it becomes what’s due, with any surcharge, and {currency} its currency. Rollcall doesn’t see these payments: record them on the order yourself.',
		doc: 'orders/#payment-methods'
	},
	'payments.fee': {
		text: 'What being paid this way costs you, such as a card processor’s fee: a percent of the payment, a fixed amount, or both. New payments start from it, and it comes off the order’s profit. It never shows on an invoice.',
		doc: 'orders/#payment-methods'
	},
	'etsy.fees': {
		text: 'Etsy says the card processing fee of an order, but not the rest: a percent of the items, gift wrap and shipping before tax, and an amount for each item sold. Look yours up in Etsy’s fee policy. New orders use them; the ones already here keep their fees.',
		doc: 'orders/#-etsy'
	},
	'etsy.keystring': {
		text: 'The keystring and shared secret of the Etsy app you made for your shop at etsy.com/developers. Add Rollcall’s callback URL to the app first.',
		doc: 'orders/#-etsy'
	},

	// Printers
	'printer.nozzle': {
		text: 'The nozzle diameter, in mm. With a nozzle on each tool, this one is T0’s. A nozzle item on the printer that says whether it’s hardened sets it for you.',
		doc: 'printers/#-printers-and-equipment'
	},
	'printer.power': {
		text: 'About what the printer draws while it prints, in watts; a smart plug or the maker’s specs say. With Electricity per kWh under Settings › General, prints show their power cost.',
		doc: 'prints/#-power-costs'
	},
	'printer.slots': {
		text: 'How many spools you can load: 4 with an AMS, 5 with an MMU. Only for a printer Rollcall isn’t connected to; a connected one reports its own.',
		doc: 'spools/#-the-shelf-and-the-printers'
	},
	'printer.buildVolume': {
		text: 'Width, depth and height in mm, all three or none. A model’s page then says which printers it fits on.',
		doc: 'printers/#-printers-and-equipment'
	},
	'conn.bambu.host': {
		text: 'The printer’s IP address on your network, from its screen under the network (WLAN) settings. Rollcall must reach it on ports 8883 and 990.',
		doc: 'prints/#-straight-from-a-bambu-lab-printer'
	},
	'conn.bambu.serial': {
		text: 'The printer’s serial number, from its screen under the device settings, such as 01P00A123456789.',
		doc: 'prints/#-straight-from-a-bambu-lab-printer'
	},
	'conn.bambu.code': {
		text: 'The 8-character LAN access code on the printer’s network (WLAN) screen. With a secret key, which a new install makes, it’s kept encrypted and a backup brings it back on a server with the same key. It isn’t sent to a new address: enter it again then.',
		doc: 'prints/#-straight-from-a-bambu-lab-printer'
	},
	'conn.certificate': {
		text: 'Rollcall keeps the certificate a Bambu Lab printer first showed, and refuses it when it shows another. Trust a new one only after a reset or a mainboard swap. For another printer, enter its serial number and access code. The key shown starts the SHA-256 of its public key.',
		doc: 'prints/#-bambu-lab-certificates'
	},
	'conn.prusa.user': {
		text: 'The PrusaLink user name from the printer’s Settings › Network › PrusaLink, usually maker. For an older PrusaLink with an API key, leave it empty and put the key in Password.',
		doc: 'prints/#-straight-from-a-prusa-printer'
	},
	'conn.prusa.password': {
		text: 'The PrusaLink password from the printer, or the API key for an older PrusaLink. With a secret key, which a new install makes, it’s kept encrypted and a backup brings it back on a server with the same key.',
		doc: 'prints/#-straight-from-a-prusa-printer'
	},
	'conn.klipper.address': {
		text: 'The address you open Mainsail or Fluidd at, such as 192.168.1.60 or voron.local. Moonraker’s port 7125 is used unless you add another, as in voron.local:80.',
		doc: 'prints/#-straight-from-a-klipper-printer'
	},
	'conn.klipper.key': {
		text: 'Only if Moonraker asks for one: copy it from the Mainsail or Fluidd settings. Leave it empty when Rollcall’s address is in trusted_clients in moonraker.conf.',
		doc: 'prints/#-straight-from-a-klipper-printer'
	},
	'conn.octoprint.address': {
		text: 'The address you open OctoPrint at. Add the port when it isn’t 80: OctoPrint started by itself listens on 5000, as in 192.168.1.80:5000.',
		doc: 'prints/#-straight-from-octoprint'
	},
	'conn.octoprint.key': {
		text: 'An application key from OctoPrint’s Settings › Application Keys: enter a name such as Rollcall and choose Generate. With a secret key, which a new install makes, it’s kept encrypted and a backup brings it back on a server with the same key.',
		doc: 'prints/#-straight-from-octoprint'
	},
	'conn.find': {
		text: 'Rollcall listens for about 6 seconds for printers on your network, and adds those on the lists of connected Rollcall Connectors. Picking one fills in its address, how it is reached and a Bambu Lab printer’s serial number. You still enter its code, password or key.',
		hosted:
			'Shows the printers on the lists of your connected Rollcall Connectors. Picking one fills in its kind, address, Rollcall Connector and a Bambu Lab printer’s serial number. You still enter the access code, password or API key, and nothing is saved until you save.',
		doc: 'prints/#-finding-printers'
	},
	'conn.through': {
		text: 'Directly: Rollcall connects to the printer itself, so the printer must be on Rollcall’s network. A Rollcall Connector: a small program on the printer’s own network connects to it for Rollcall, and the printer must be on its list. Add one in Settings › Apps and printers.',
		hosted:
			'The Rollcall Connector that connects to the printer for Rollcall: a small program on the printer’s own network. The printer must be on its list. An admin adds one in Settings › Apps and printers.'
	},
	'conn.find.range': {
		text: 'The addresses to try, for printers Rollcall can’t hear, as in Docker without host networking. A network no larger than a /24 (192.168.1.0/24), a first and last address (192.168.1.20-192.168.1.40) or one address. Local network addresses only.',
		doc: 'prints/#-finding-printers'
	},
	'conn.enabled': {
		text: 'While it’s ticked, Rollcall follows the printer and logs each print when it ends. Untick it to pause that and keep the settings.',
		doc: 'prints/#-prints-from-your-slicer'
	},
	'dryer.slots': {
		text: 'From 1 to 32. It can’t go below a slot that’s in use, and the Dry dialog gives each spool the next free slot.',
		doc: 'printers/#-dryers'
	},

	// Equipment
	'equipment.where': {
		text: 'On the printer now counts its wear from that printer’s prints, and the card reads “On X1C now”. A spare, or one that just fits, reads “For X1C” and counts nothing.',
		doc: 'printers/#-printers-and-equipment'
	},
	'equipment.keep': {
		text: 'Rollcall warns on the Printers page when you have fewer than this. Leave it empty for no minimum.',
		doc: 'printers/#-running-low'
	},
	'equipment.hardened': {
		text: 'A hardened nozzle on a printer ticks the printer’s Hardened nozzle, so the warning for abrasive filament (CF, GF) goes by what’s fitted. A brass one unticks it.',
		doc: 'printers/#-printers-and-equipment'
	},
	'wear.hours': {
		text: 'Limits for this item, in hours printed, grams printed, and grams of abrasive filament. At a limit it’s due for replacement. Leave one empty for no limit.',
		doc: 'printers/#-wear-and-when-to-replace'
	},
	'wear.abrasive': {
		text: 'Grams of carbon fibre, glass fibre, glow and metal-filled filament printed while it was on. These wear a nozzle fastest.',
		doc: 'printers/#-wear-and-when-to-replace'
	},
	'maintenance.hours': {
		text: 'Print hours between one time and the next. Every print the printer logs counts. Leave it empty to go by days only.',
		doc: 'printers/#-maintenance'
	},
	'maintenance.days': {
		text: 'Days between one time and the next, printing or not. With hours set too, it’s due at whichever comes first.',
		doc: 'printers/#-maintenance'
	},
	'wear.since': {
		text: 'When it went on the printer. Prints from then on count. Set it earlier if it has been on longer than Rollcall knows.',
		doc: 'printers/#-wear-and-when-to-replace'
	},

	// A spool
	'spool.count': {
		text: 'Spools of the same filament bought together, kept as one entry. Each counts toward a location’s spots. One in use can be loaded into a printer on its own.',
		doc: 'spools/#-the-shelf-and-the-printers'
	},
	'spool.netWeight': {
		text: 'The filament on a full spool, without the spool itself: 1000 g for a 1 kg spool. Rollcall uses it to tell a weight that’s too much.',
		doc: 'spools/#-updating-the-weight'
	},
	'spool.remaining': {
		text: 'Filament left now, without the spool. Empty means full. After saving it changes only through the weight buttons, so every change is in the history.',
		doc: 'spools/#-updating-the-weight'
	},
	'spool.emptyWeight': {
		text: 'What the spool weighs with no filament on it. Weigh takes it off a scale reading to get the filament left. Most plastic spools weigh 150–250 g.',
		doc: 'spools/#-the-spool-page'
	},
	'spool.comesAs': {
		text: 'A refill is filament sold without a spool of its own, to put on a reusable spool. Its empty weight is then that reusable spool’s.',
		doc: 'spools/#-adding-a-spool'
	},
	'spool.reusable': {
		text: 'The reusable spool this refill goes on. Picking one fills in its empty weight. An admin keeps the list under Settings › Reusable spools.',
		doc: 'spools/#-adding-a-spool'
	},
	'spool.labelCode': {
		text: 'An optional code of your own, such as R-0012, shown on the spool’s label. Scanning it, or typing it into search, finds the spool.',
		doc: 'labels-and-tags/#-barcode-scanning'
	},
	'spool.lot': {
		text: 'The batch printed on the box or spool, to tell two batches of one color apart. Labels and search show it.',
		doc: 'spools/#-adding-a-spool'
	},

	// A filament
	'filament.density': {
		text: 'In g/cm³, about 1.24 for PLA. Rollcall uses it with the diameter to turn length into grams and to show the metres left. Empty, the material’s is used.',
		doc: 'spools/#-the-spool-page'
	},
	'filament.drying': {
		text: 'The temperature and time to dry it, from the maker. The Dry dialog starts from them; empty, the material’s are used.',
		doc: 'filament-care/#-drying'
	},
	'filament.td': {
		text: 'HueForge’s transmission distance: how far light gets through the filament. A filament with one goes into the HueForge export, and a higher value makes a translucent swatch thinner.',
		doc: 'settings/#-export-spools'
	},
	'filament.abrasive': {
		text: 'Carbon and glass fibre filament wears out brass nozzles. Rollcall warns when it goes in a printer without Hardened nozzle. “As its material is” uses what Settings › Materials says for its material.',
		doc: 'spools/#-the-spool-page'
	},
	'filament.colorsAre': {
		text: 'Side by side for dual and tri-color filament that shows every color at once. Changing along the spool for rainbow and gradient filament.',
		doc: 'spools/#-adding-a-spool'
	},
	'filament.finish': {
		text: 'How the filament looks, which the swatch shows: silk has a sheen, matte is flat, translucent looks like tinted glass. Rollcall guesses it from the name when it can.',
		doc: 'spools/#-adding-a-spool'
	},

	// Prints
	'print.pieces': {
		text: 'How many pieces this print made, such as 14 pairs of earrings. An order counted toward some of them is charged only its share. Until it’s set, the order is charged the whole print.',
		doc: 'prints/#-pieces-on-the-plate'
	},
	'print.failure': {
		text: 'What went wrong, for the Why prints failed count on the Stats page. Nothing is picked for you.',
		doc: 'prints/#-pieces-on-the-plate'
	},
	'queue.doneByHand': {
		text: 'Copies printed before you queued it, or without Rollcall seeing them. They count as done.',
		doc: 'prints/#-the-print-queue'
	},

	// Orders and pricing
	'order.product': {
		text: 'Fills in the item from a product: its name, price, SKU, filament, model and plates. The price follows the product’s quantity prices until you type your own. Changing the product later leaves the order as it is.',
		doc: 'orders/#-products'
	},
	'order.remember': {
		text: 'New Etsy orders of this listing, in the same options, get this product by themselves. Not needed when the listing has the product’s SKU on Etsy. The name and price stay Etsy’s. Untick it to forget.',
		doc: 'orders/#-etsy'
	},
	'order.valid_until': {
		text: "The last day this quote's prices hold. The quote says it, and your orders list points out a quote past it. You can still confirm one."
	},
	'order.pay_by': {
		text: 'When the customer is to pay by, which the invoice says while something is owed. An order gets it as it’s confirmed, from the customer’s own days to pay or else your usual ones in Settings › Shop. Due is when your work is due, and only you see it.',
		doc: 'orders/#-an-order'
	},
	'order.sku': {
		text: 'Your own code for what you sold, such as the SKU of an Etsy listing. The search on the Orders page finds it, and it shows on the packing slip.',
		doc: 'orders/#-an-order'
	},
	'product.options': {
		text: 'The ways you sell it, such as its colors or sizes. Each has its own SKU, filament and price. With only one, its name can stay empty.',
		doc: 'orders/#-products'
	},
	'product.stock': {
		text: "Pieces made and not in an order yet. What's left over of a print goes here from an order's page, and an order that takes some pays their share of the print. Correct the count here: pieces you add have no cost.",
		doc: 'orders/#leftover-pieces'
	},
	'product.quantityPrices': {
		text: 'A lower price for each piece when someone buys more of the same option, such as 10 each from 10 pieces.',
		doc: 'orders/#-products'
	},
	'product.pieces': {
		text: 'How many of it one plate makes, such as 6 dragons at once.',
		doc: 'orders/#-products'
	},
	'order.plates': {
		text: 'How many plates one piece is printed on. Each print counted toward the item is then one plate, and a piece is printed once all its plates are.',
		doc: 'orders/#-whats-printed'
	},
	'order.countPrint': {
		text: 'Counts a print toward this item, with how many of it the print made. What the print took and cost goes toward the order.',
		doc: 'orders/#-whats-printed'
	},
	'order.deposit': {
		text: 'What you ask for before you start, as a percent of the order or an amount. The quote and its email ask for it, and the order is marked until it’s paid. You can still start work without it.',
		doc: 'orders/#-an-order'
	},
	'order.discount': {
		text: 'Taken off the items, in the order’s currency. It can be as much as the whole order, shipping and tax included.',
		doc: 'orders/#-an-order'
	},
	'order.invoiceNote': {
		text: 'Printed at the bottom of this order’s invoice and quote, in place of the note from Settings › Shop.',
		doc: 'orders/#-an-order'
	},
	'pricing.pieces': {
		text: 'How many pieces one plate makes. The price per piece divides by it.',
		doc: 'models/#-pricing-a-print'
	},
	'pricing.lifespan': {
		text: 'How many hours of printing you expect from the printer. Its price over these hours is its wear for each hour it prints.',
		doc: 'models/#-pricing-a-print'
	},
	'pricing.failRate': {
		text: 'The share of prints that fail. Their filament, power and wear are paid for by the ones that work. Up to 90%.',
		doc: 'models/#-pricing-a-print'
	},
	'pricing.fees': {
		text: 'What the marketplace keeps, as a share of the price before tax.',
		doc: 'models/#-pricing-a-print'
	},
	'pricing.profit': {
		text: 'Your profit as a share of the price, not of the cost: 30% on a cost of 10 is a price of 14.29. Fees and profit together must stay under 100%.',
		doc: 'models/#-pricing-a-print'
	}
} as const satisfies Record<string, HelpEntry>;

export type HelpId = keyof typeof HELP;

/** The full address of a help entry's docs section. */
export function helpDocUrl(doc: string): string {
	return encodeURI(DOCS_SITE + doc);
}

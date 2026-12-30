# 🛒 Orders

[← Usage](usage.md) · [All documentation](README.md)

## 🛒 Orders and customers

If you sell what you print, Rollcall can keep your orders and customers next to the filament they use. It is off until you turn it on: in **Settings › Shop**, tick **Track orders and customers**. **Shop** then shows in the bar at the top (on a phone or tablet, under **More**). Each account turns it on for itself and has its own orders and customers.

![The Orders page on To print: the stage tabs with their counts, search and sort, and confirmed orders due first, each with what is printed, its total, Start Printing and Queue 8](images/orders.png)

**Orders**, the first page in the Shop, lists your orders by the work they need. Each tab says how many it holds:

- **To print**: confirmed orders. The page opens on this tab.
- **Printing**: orders you're printing or assembling.
- **To send**: ready orders, and ones waiting for pickup or for you to drop them off.
- **Unpaid**: every order still owed money, whatever its status, until it's paid. A shipped or completed one is marked **Unpaid**, or **Part paid** once some has been paid, and one past its [date to pay by](#when-to-pay-by) says **Payment late**.
- **Shipped and done**: finished orders that are paid. One still owed money stays under **Unpaid**.
- **Quotes**, **Cancelled** and **All**.
- **Archived**: the only tab that shows archived orders.

**Sort** puts them **Due first** (orders with no due date come last), **Newest**, by **Number** or by **Customer**. A long list loads more as you scroll, or with **Load more**. The tiles above the tabs count your open orders, the pieces still to print, the orders past their due date and your quotes. Search by customer, item, SKU, where it was sold, its order number there, notes or tracking number; `#12` finds order 12. The tab, sort and search stay in the page's address, so **Back** comes back to the same list.

Under each order is what you can do without opening it:

- Its next step, such as **Start Printing** or **Mark Ready**. A ready order that ships has **Ship…**, which opens the order.
- **Queue 3**, with the pieces it still needs, puts its items on the [print queue](prints.md#-the-print-queue). It shows for items that have a model.

### Several orders at once

Tick orders to work on them together. Orders at the same step move on with one button, such as **Mark Ready (3)**, and **Packing slips (3)** opens their [packing slips](#-packing-slips).

When every order you ticked is ready and ships, **Ship (3)** lists them with their addresses. Type the carrier once for all of them and a tracking number for each. **Enter** goes to the next box, so a barcode scanner can fill them in one after another. **Copy address** copies an order's address for its label. **Mark 3 shipped** ships them all, and can [email the customers](#telling-the-customer) as it does. To buy the labels first, see [labels from Pirate Ship](#labels-from-pirate-ship).

![Shipping three ticked orders: one carrier for all, Buy labels at Pirate Ship above them, each order's address with Copy address and a box for its tracking number, and the tick that emails the customers](images/orders-ship.png)

### Orders you already have

**Import** on the Orders page adds orders from a file: an export from another shop, or your own spreadsheet with a heading row, as CSV or JSON. Rows with the same order number are one order with several items.

1. Choose the file. Rollcall matches its columns to the parts of an order; check them, and pick the right one where it guessed wrong or found none.
2. Say where the orders are from, such as Shopify. Use the same name each time, so an order you imported before is left out. An order with no number can't be told apart, and comes in again.
3. Look over the first orders and the notes: who and what is new, what is there already, and which orders come to another total than the file says.
4. Press **Add**. Nothing is saved before that, and if one order has a problem, none is added.

An order's customer is added too, unless they're here already. One that was partly refunded comes in as paid in full and one partly paid as not paid, so correct the payments on those. A file can have up to 1,000 orders.

![Importing orders: the file, where they're from, which column is which, and the three orders it found with their items and totals](images/orders-import.png)

## 📝 An order

**New order** opens an empty order. Fill in:

- **Customer**: type part of their name, email, phone number or address to find them; with nothing typed, the ones who ordered most recently come first. Two people with the same name are told apart by their email, phone or town and how many orders they have. **+ Add "…" as a new customer** opens the customer form with what you typed. Once picked, their email, phone and anything they still owe show under it, with a link to their page.
- **Ship to**: one of the customer's [addresses](#-customers), the one orders ship to by default to start with. It says **Deliver to** for an order you drop off, and **Address** for one that's picked up. **+ New address** adds one in a pop-up.
- **Bill to**: the address the invoice is made out to. **Same as where it ships** to start with, or the customer's billing address if they have one; pick another of their addresses for an order that's paid by one place and sent to another.
- **Ordered**: the day it was placed, today for a new order. The sales report and the invoice go by it.
- **Due**: the day it should go out, or for one you drop off, the day you drop it off. An open order past it shows its date in red. Invoices don't show it.
- **Pay by**: the day the customer should have paid by, which the invoice shows. It [fills in by itself](#when-to-pay-by) if you've set your days to pay.
- **Valid until**, on a quote: the last day its prices hold. The quote, its PDF and its email say it, and past it your list and the order's page mark the quote as expired. You can still confirm one.
- **Sold on** and **Its order number there**: where the order came from, such as Etsy or a craft fair, and its number on that site.
- **Items**: what you're making. Each has a description, how many and the price of each, and, if you like, the filament and the [model](models.md) it uses. While you type the description, items from your earlier orders are suggested, with their last price; picking one fills in that price if the item has none yet. Once you have [products](#-products), **Product** fills the item in for you. **SKU** is your own code for it, such as `DRG-BLUE`: the search finds it, and packing slips show it.
- **Discount**, **Shipping charged** and **Tax**, in the order's **Currency** (yours from [Settings](settings.md) to start with). The discount can be as much as the whole order, shipping and tax included, which makes the order free. With [tax](#-tax) turned on, **Tax** is picked from your saved rates instead of typed.
- **Deposit**: what you ask for before you start, as a percent of the order or an amount (see [deposits](#deposits)).
- **Delivery**: how it reaches the customer. **Ship** sends it with a carrier, **Pickup** is for a customer who collects it, and **Delivery** is for one you drop off. New orders ship unless you pick another. Orders from before there was a choice ship, except ones waiting for pickup or with Pickup as their carrier, which are picked up.
- **Carrier** and **Tracking number**, for an order that ships. They're hidden for one that's picked up or dropped off, and kept if you switch back. The invoice gives the tracking number only for an order that ships.
- **Notes** (just for you), and a **Note on the invoice** in place of your usual one.

![An order's page: who it's for, when it's due, what's left to pay and by when, the next step first among the buttons, its progress, the form, a finished print offered under Items, each item with its product, SKU, prints and how many are printed, its costs and what it made, and the filament it still needs](images/order-page.png)

The top of a saved order's page says who it's for, when it's due and what's left to pay, with its steps below and the one it's at marked. The first button is the next step. **Invoice** (or **Quote**) and **Email** are beside it, and **…** has **Packing slip**, **Duplicate**, and **Remind them to pay** while something is owed.

**Duplicate** makes a new quote from an order, for a repeat order or a remake. The quote has the same customer, addresses, items, discount, shipping, delivery, deposit, notes and tax choice. Payments, prints, costs, credit notes, dates, tracking and numbers stay with the original.

The card on the right adds it up: the items, less the discount, plus shipping and tax, is the **Total**. Tax inside the prices isn't added again: the card shows it under the total, such as **Includes VAT (20%)**. Below it, **Printed** counts the pieces made so far, **Filament and power** is what the prints linked to the order cost, followed by its payment fees and [other costs](#what-an-order-costs-you). **Made** is the items, less the discount and all of those. It shows once a print is linked. Tax passes through, so it doesn't count toward what you made. Shipping doesn't either, until you fill in the postage you paid.

### What an order costs you

The **Costs** card on a saved order holds what it cost you besides its prints. Only people in your shop see it: it's never on an invoice, a quote or an email. **+ Add costs** (then **Change costs**) takes:

- **Postage you paid**. Once it's filled in, **Made** counts the shipping you charged and takes the postage off. Put 0 if sending it was free.
- **+ Add cost**, for anything else, such as a box or ribbon: a name and an amount, up to 20 of them.
- **Your time (minutes)**, and what it counts for **Per hour**. Left empty, that's your usual rate, from **Your time** under **Settings › Shop**. An order keeps the rate it was filled in with.

The fee on each payment is on the [Payments](#-payments) card. A [product](#-products) can hold its own packaging and minutes, which start an order's costs for you. They follow the order's items until you change the costs on the order.

### The filament an order needs

While an order isn't fully printed, up to **Printing**, its **Filament** card lists what the pieces still to print take: how much of each filament they need, how much you have on hand, how much is promised to your other confirmed and printing orders, and how much you're short. The grams come from each item's sliced 3MF. An item with no model, no filament or no sliced 3MF is listed under **Not counted**. For a model that prints in several filaments, only the one picked on the item is counted. Rollcall sets no spool aside: the numbers are worked out again each time.

A filament your open orders need more of than you have also shows under [Time to reorder](spools.md#-time-to-reorder).

## 🚦 Status

An order goes through these steps:

| Status | Means |
| --- | --- |
| Quote | A price you gave, not yet agreed. New orders start here |
| Confirmed | The customer said yes |
| Printing | You've started on it |
| Assembling | Printed in parts that you're putting together |
| Ready | Everything is printed and packed |
| Pending pickup | Waiting for the customer to collect it. It's never shown as late, whatever its due date |
| Pending delivery | Waiting for you to drop it off. It's shown as late once its due date has passed |
| Shipped | On its way. Rollcall notes the day |
| Completed | Done |
| Cancelled | Not going ahead |

Orders are never deleted, so their numbers are never used again. **Archive order**, at the bottom of a quote or of a shipped, completed or cancelled order, hides it from every tab but **Archived**. **Unarchive** brings it back. An order still being made is finished or cancelled first.

A new order starts as **A quote** unless you pick **A confirmed order** at the top of the form, for one that's already agreed. The first button at the top moves an order to its next step (**Confirm Order**, **Start Printing**, **Mark Ready**, then the step its delivery takes, then **Mark Completed**). Once every piece of a confirmed order is printed, the button is **Mark Ready** right away. A printing order also has **Start Assembling**, for one printed in parts you still have to put together; then **Mark Ready** moves it on.

A ready order goes on the way it reaches the customer:

- **Ship**: **Mark Shipped** asks for the carrier and tracking number right there, and says if some pieces aren't marked printed yet. Then **Mark Completed** completes it.
- **Pickup**: **Ready for Pickup** makes it pending pickup, and **Mark Picked Up** completes it.
- **Delivery**: **Ready for Delivery** makes it pending delivery, and **Mark Delivered** completes it.

Each of the buttons that complete an order asks first if some pieces aren't marked printed yet. The **Status** card moves it to any step, with an optional note. **History** lists every change to the order and its payments, newest first: what changed, who changed it (or Etsy, WooCommerce, Stripe or the customer, for what came from them) and when. An order from before Rollcall kept this shows the statuses it had until then.

## 💵 Payments

The **Payments** card on an order lists what the customer has paid and been refunded, with the **Paid** total (less refunds) and the **Balance due**. **+ Add payment** records another: the amount (what's still owed, to start with), how it was paid, the day and a note. **+ Add refund** records money given back, up to what was paid: the order owes it again, so lower the total too when the customer keeps less. Once an order is invoiced, a [credit note](#credit-notes) is the better way: it takes the items back and refunds them in one step, and the invoice stays as it was. **Void** takes a payment or refund off the balance. It stays on the card, struck through, with who voided it and when, and the invoice leaves it out. A payment that a refund came out of can't be voided until the refund is. A customer can pay for part of an order now and the rest later, such as two items up front and a third they asked for a week after. Adding an item leaves the balance owing until it's paid.

An order shows **Paid** once its payments cover the total, and **Part paid** before that, on the order and in the list. The **Sales report** counts what is still owed as not paid yet. Each payment can have a **Fee**: what was kept from it, such as by a card processor. It's filled in from the payment method if that has one, and **Add fee** or **Change fee** corrects it. Fees come off what you made, not off what the customer owes. Orders ticked **Paid** before payments came along became one payment of their total, on the day they were ticked.

### Deposits

**Deposit** on a quote or an order asks for part of the money first: a percent of the order, or an amount. The quote, its PDF and its email ask for it, and the ways to pay on a quote are worked out for the deposit. The order is marked **Deposit to pay** with what's left of it, on its page and in the list, until the payments cover it. Record it as a payment like any other. The mark is only there to remind you: you can start printing without it.

### When to pay by

**Days to pay** under **Settings › Shop**, **Invoices and quotes**, sets how long customers have, such as 14 days. Each order then gets its **Pay by** date as it's confirmed, counted from that day, and its invoice shows the date while something is owed. A customer can have **Days to pay an invoice** of their own, and you can change the date on any order. Leave **Days to pay** empty for no date. Orders you had already confirmed, and ones already paid, get none by themselves.

An unpaid order past its date says **Payment late**, on its page and in the list, with **Remind** beside it on the page. **Remind them to pay** is under **…** on any order that's still owed money. Both open an email with what's left to pay and the invoice attached, for you to look over and send. Rollcall sends no reminders by itself.

### Payment methods

Under **Settings › Shop**, **Payment methods** lists how customers can pay you, such as Venmo, cash or card. Each has a name, details the customer needs (a username, an email, who to make checks out to), and a surcharge if paying that way costs the customer extra: a percent, a fixed amount, or both. **Fee you pay** is what it costs you, which new payments made that way start from. Customers never see it. Mark the ones you'd rather be paid with **Recommended**, and untick **Show on invoices and quotes** to keep one off them. The names are offered when you add a payment. Deleting a method keeps the payments made with it.

**Payment link** is a web address where customers pay you that way, such as your PayPal.Me page. Invoices and quotes show it with a QR code to scan. Put `{amount}` in it where the amount goes and it becomes what's due, with any surcharge, and `{currency}` becomes the order's currency: `https://paypal.me/yourshop/{amount}{currency}`. The address has to start with `https://`. Rollcall doesn't see payments made there, so record them on the order yourself.

### Stripe payment links

With a [Stripe](https://stripe.com/) account, Rollcall can make a payment link for one order, and record the payment by itself.

1. In [Stripe's API keys](https://dashboard.stripe.com/apikeys), create a **restricted** key. Let it **write** Payment Links and Checkout Sessions, and **read** Payment Intents, Charges and Balance Transactions. Leave the rest at None.
2. Paste the key under **Settings › Shop › Stripe** and press **Connect**. Rollcall tries it at Stripe before it saves it.

A key that starts with `rk_test_` makes test links, which take test cards and no real money. The payments are still recorded on your orders, with a note, so try it on an order you don't mind.

On an order with something to pay, the **Payments** card then has **Make a payment link for** what's owed. With a deposit still to pay, you choose the deposit or all of it. The link goes on the invoice with a QR code, and in emails about it. It takes one payment. Rollcall asks Stripe every few minutes whether it was paid, so your Rollcall doesn't have to be reachable from the internet, and records the payment with the fee Stripe took. **Check now** asks straight away. Money from a bank transfer can take days, and is recorded once it's in.

If the amount due changes, the link is closed, so nobody pays the wrong amount: make a new one. **Close link** closes it yourself. Money you give back at Stripe isn't recorded by itself: the card says how much, and you add the refund. It also says when a customer disputes a payment, which you answer in Stripe. Rollcall never gives money back.

Stripe is told the amount and the invoice's or order's number, and nothing about your customer. The key is kept like Rollcall's other [saved passwords and tokens](configuration.md#-saved-passwords-and-tokens). **Remove** closes the open links and forgets it; the payments recorded stay.

## 🧾 Tax

Rollcall can work out the tax on your orders from rates you keep, instead of you typing it on each one. It's off to start with, and each order has the one **Tax** amount you type. Leave it off if you aren't registered to collect tax.

Rollcall adds up tax with the rates and choices you enter. It doesn't know if they're right for you, and it isn't tax advice. Check them with your tax authority or an accountant before you charge or file.

### Tax rates

Under **Settings › Shop**, **Tax**, tick **Work out tax from saved rates**. Then fill in where you're registered to collect tax, and your tax ID with what it's called there (such as **VAT number**). Your invoices print it.

**+ Add tax rate** keeps a rate:

- **Name**: your own, such as "Austin, TX" or "Craft fair".
- **Shown on invoices as**: what customers see, such as Sales tax, VAT or GST.
- **Parts**: one to eight, each with a name and a percent, such as a state, a county, a city and a transit district. The rate is the parts added up.
- **Where it applies**: a country, a state or region, and postcode beginnings. An order going there is offered the rate. A rate with none of them is only picked by hand.
- **Prices include this tax**, as VAT prices usually do. **Tax on shipping**, where shipping is taxed too. **Each part rounded on its own**, for taxes such as Canada's GST and Quebec's QST. **The rate for orders picked up from you**.
- **I checked this rate today**: each rate says the day you last checked it with your tax authority.

A rate no order has used can be deleted. One that has been used is archived instead: new orders no longer offer it, and the orders that used it keep it.

![Settings › Shop › Tax: tax worked out from saved rates, the country you're registered in, your tax ID, and an Austin, TX rate of 8.25% in three parts, with shipping taxed](images/tax-settings.png)

### An order's tax

With tax on, a new order takes the rate its address suggests (or the pickup rate), and says when no saved rate covers the address. **Tax** on the order can also be:

- another of your saved rates;
- **A rate for this order only**, typed in;
- **No tax**, with why: bought to resell; a charity, school or government; sent where you aren't registered; not registered for tax; export; a business in another EU country; reverse charge; or another reason you write down;
- **Type the tax**, an amount of your own. **Go back to the calculated tax** undoes that.

Tax on shipping and Prices include tax can be turned on or off for one order, and an item's **Taxed** box leaves it out of the tax. The totals show the tax by name and rate, such as **Sales tax (8.25%)**, as the server works them out.

An order keeps its own copy of its rate, so changing a saved rate changes no order. When the saved rate has changed since, the order says so, such as "Austin, TX is now 8.5%. This order uses 8.25%.", with **Use the new rate**. The order's **History** notes each change to its tax.

![An order worked out at Austin's 8.25% sales tax, with a credit note for one dragon that was refunded: invoiced $69.77, comes to $51.87 now, nothing due](images/order-tax.png)

### Customers who don't pay tax

On a customer's form, **Tax** says whether they pay it:

- **No, tax exempt**: why (bought to resell, a charity, a school or government, or other), the certificate number, the state or region it counts in (empty for anywhere), and the last day it counts.
- **No, reverse charge**: a business elsewhere that pays the VAT itself. Give their VAT number.

Their tax ID (EIN, VAT or GST number) goes beside it. A new order for an exempt customer starts with no tax, the reason, and the certificate number as its note. Sent outside the exemption's region, or once it has ended, the order suggests the usual rate and says why. A reverse-charge or EU business sale prints the customer's VAT number beside yours.

### Credit notes

Once an order is invoiced, its prices, discount, shipping and tax stay as they were invoiced. To give some of it back, **+ Take back** on the order's **Credit notes** card makes a credit note for:

- items, how many of each, and the shipping;
- an amount, tax included, such as money off for a late order;
- the tax alone, such as for an exemption certificate that came late.

The tax comes from the order's rate. Where you typed the order's tax, it's estimated, and you can say what it was. **Refund the money** records the refund in the same step, at most what was paid, so the balance stays right; untick it to only lower what the order comes to. Each credit note has a number of its own (CN-1, CN-2), a reason and a day, and a page that names the invoice, to print or download as a PDF. The invoice lists its credit notes, and the order's **History** shows each one.

![Credit note CN-2 for invoice 7: one dragon taken back, $16.53 plus $1.37 sales tax, refunded to the card](images/credit-note.png)

## 🧾 What's printed

Each item of a saved order says how many of it are printed. Tick its box when the item is done, or type how many are, such as 4 of 6. Untick it to take that back.

You can also count [prints](prints.md) toward an item. Press **Count a print** on the item, pick a print, say how many pieces of the item it made, and press **Count it**. The item then shows how many of it are printed, and the print's filament and electricity go into the order's cost. **Unlink** takes a print off again. A print can count toward several items, such as a plate with a dragon and its stand. A plate that made pieces for more than one order charges each order its share of the filament and electricity, by pieces: a plate of four clips, one for one order and three for another, charges them a quarter and three quarters. If a print was costed in another currency than the order's, the order shows no cost rather than one that leaves it out. Failed prints, and prints still waiting for a spool, don't count as printed pieces. You can also count a print from the [Prints](prints.md#-projects-and-failed-prints) page, with the order menu under the print.

When a print finishes and looks made for open orders, Rollcall asks, as in "Made for an order? Count 8 toward #7 · Ada (6), #8 (2)." You see it under the print on the Prints page, and at the top of the order's **Items**. **Count it** counts all of it, and **Not for an order** stops it asking about that print. **Undo** takes either one back. Rollcall counts nothing until you press **Count it**.

It asks about a print of a model that an open order still needs, when the print didn't fail, finished after the order was made and isn't counted toward an order yet. The pieces are the print's **Pieces on the plate**, or the **Pieces a copy** of its queue entry, or 1. They go to the orders that queue entry is for first, then to the ones due first, and no item gets more than it still needs.

A plate often makes more pieces than any one order needs, such as 14 pairs of earrings for an order of one pair. Each print has **Pieces on the plate** on the [Prints](prints.md#-pieces-on-the-plate) page, and an order is charged its pieces out of those: 2 earrings of a plate of 28 are 1/14 of its filament and electricity. A linked print then shows its pieces of the plate and the grams charged, as in **2 of 28 pieces · 3.1 g**. Rollcall finds the objects on the plate when it can, but they count only once you set the pieces: until then a linked print says, as in **28 objects on the plate: set its pieces to share the plate**, and the plate is shared only between the orders it's counted toward, as above. If the orders count more pieces than the plate says, their count is used.

![A print counted toward an order, showing 6 of 28 pieces · 18 g, and 22 left over with Keep as stock](images/order-plate-share.png)

For an item printed on several plates, the print counts plates of that item, not pieces, so leave its pieces empty, or 1.

A model sliced into several plates, printed one plate at a time, is printed only once every plate is. Give its item the number of **Plates** in the order form; picking a model from your library with a sliced 3MF fills it in. Each print counted toward the item is then one plate (or as many as you say it printed), and the item shows how many plates are done, such as 4 of 6. A piece counts as printed when all its plates are: six plate prints make one piece of a six-plate model. An item has one plate unless you say otherwise.

With the [print queue](prints.md#-the-print-queue), **For your orders** on the queue page lists open order items that still need pieces. One queue entry can print for several orders of the same model.

### Leftover pieces

When a counted print made more than its orders need, its item says so, as in "22 left over", with **Keep as stock**. That needs an item sold from a [product](#-products): the pieces become stock of that product's option. The same offer shows right after you press **Count it** on a print Rollcall asked about.

A later order with that product says how many there are, as in "22 in stock", and **Use 10** takes what the item still needs, from the oldest first. The print they came from is then counted toward that order too, so it pays its share of the filament and electricity: 10 pieces of a 48 g plate of 24 are charged 20 g. You can use stock while an order is confirmed, printing or assembling.

**Put back** returns what an item took. It also goes back when you unlink the print, remove the item, or lower how many are marked printed by hand. Cancelling an order doesn't return its stock: press **Put back** on its items.

An item printed on several plates has no leftovers to keep, since each of its prints makes a plate, not a whole piece.

## 🧾 Quotes and invoices

**Quote** (for an order still at Quote) or **Invoice** opens a page made for printing: your customer's name and address, the items and the totals. On an invoice with payments, the total is followed by each payment and refund and then the **Balance due**, even when that's nothing. While something is owed, an invoice says when to **Pay by**, if the order has a date for it, and a deposit still to pay is asked for. **Ways to pay** then lists (as it does on every quote) your payment methods shown on invoices, recommended ones first, with what each one's surcharge adds to the balance. **Download PDF** saves it as a PDF file, and **Print** opens your browser's print window. Each PDF you download or email is kept on the order: **Invoices sent** lists them, newest first, with who each was emailed to (or that it was downloaded), who gave it out and when. Click one to download the copy, exactly as the customer got it, whatever has changed on the order since. Backups keep them. The address under **Bill to** is the order's billing address, or where it ships when that's the same; when the two differ, a **Ship to** block shows where it goes. The order's notes stay off it.

An invoice has a number of its own, given when the order is first confirmed and kept even if the order is cancelled later, so your invoices have no gaps and no number is used twice. It says "Invoice 7", with "Order #12" beside it, and so do its PDF and file name. Quotes take none.

With tax worked out, an invoice words it as the order does: tax on top by name and rate (one line each for taxes rounded on their own), VAT inside the prices as **Includes VAT (20%)** with the total before VAT, items left out as **No tax**, and why an order has no tax, such as **Tax exempt: bought to resell** or **Reverse charge**. An order with no tax because you aren't registered says nothing about tax. A quote says the day its tax was worked out, and that it may change. With an ABN set, an Australian shop's invoices are titled **Tax invoice**.

Your business goes at the top: its logo, name and the details under it, with the customer under **Bill to**. A business customer is shown by its name, with the person to deal with there under it. Your note, such as "We appreciate your business!", goes at the bottom, or the order's own **Note on the invoice** when it has one. Set them under **Settings › Shop**, **Invoices and quotes**: **Choose a logo** takes a picture (PNG keeps a see-through background) and makes it small enough to keep.

![An invoice ready to print: a logo and business name, when to pay by, the customer, the items, the total, a payment, the balance due, the ways to pay with a link and its QR code, and a thank-you note](images/order-invoice.png)

![Settings › Shop: tracking turned on, the invoices' logo, business name, details, note and days to pay, the tax switch, the invoice emails, Etsy, WooCommerce, the payment methods with the fee on each, Stripe, the package sizes, your hourly rate and who shares the shop](images/invoice-settings.png)

### A link for the customer

A customer can look at their quote and accept it on a web page, without signing in. An admin turns this on first, with **Let shops send customers a link to their quote** under **Settings › Accounts**. It's off until then, because it opens a page of your Rollcall to people without an account.

On a saved quote, **Make a link** under **Link for the customer** keeps a copy of the quote's PDF and shows a link. Copy it right away and send it to the customer: it can't be shown again, and making a new one stops the old one. The page shows your business, the items, the total and the PDF. It never shows your notes, your costs or anything else in your shop.

To accept, the customer types their name and presses **Accept the quote**. The quote is marked **Accepted** in your list, and a [notification](notifications.md) can tell you. It stays a quote until you confirm it. A link isn't a signature: anyone who has it can open it, and accept under any name.

![The page a customer's link opens: the shop's logo and details, the quote with its last day, total and deposit, a button for the PDF, and a box to type their name and accept it](images/quote-page.png)

![Link for the customer on an order: the link to copy, how long it works, and the buttons to make a new one or stop it](images/quote-link.png)

A link stops working:

- after the quote's **Valid until** day (a year at most), or after 30 days when it has none;
- when the quote changes, such as its items, prices or address. Make a new link, so the customer accepts what you now offer;
- when you press **Stop the link**, or confirm or cancel the order;
- while an admin has these links turned off.

Once accepted, the page can still be opened for 30 days.

Customers have to be able to reach your Rollcall. At home that means a [reverse proxy](reverse-proxy.md) with HTTPS, and `PUBLIC_URL` set so the link starts with the right address; the order says when a link only works on your own network. [Links for customers](reverse-proxy.md#-links-for-customers) has what to set on the proxy.

### Emailing an invoice

Changes to an order's details, items and charges are kept when you press **Save changes**. Until then, a bar at the bottom says **Unsaved changes**, and leaving the page asks first (see [unsaved changes](settings.md#-unsaved-changes)). **Email** and **Invoice** (or **Quote**) save your changes before they open, so they always show what's on screen. The **Printed** ticks, payments and the status buttons save at once. On a ready order, **Mark Shipped**, **Ready for Pickup** and **Ready for Delivery** save your changes first, since the delivery method on screen picks the button. If the order changed after you opened it, say in another tab or because Etsy moved it on, **Save changes** says so instead of putting back what your page shows: **Reload** shows the order as it is now, and you make your changes again.

**Email** on an order sends its invoice (or quote) to the customer, as a PDF file attached to a message. The pop-up fills in the customer's email address, a subject and a message, which you can change before pressing **Send**. **Download the PDF to check it** saves the same PDF the email carries, and you can leave the PDF off. The email is noted in the order's history, such as `Invoice emailed to pat@example.com`.

It goes through the mail server an admin sets under **Settings › Email**, from its **Send from** address but showing your business name. Under **Settings › Shop**, **Invoice emails** sets where customers' replies go (your own address) and the subject and message each email starts with. **Payment reminder**, **Shipped** and **Ready for pickup** below have a subject and message of their own. Empty, each uses the text shown in its box. These are filled in:

| In your text | Becomes |
| --- | --- |
| `{Kind}` or `{kind}` | Invoice or Quote |
| `{number}` | The invoice's number, such as 7, or a quote's order number, such as #12 |
| `{order}` | The order's number, such as #12 |
| `{customer}` | Their first name. For a business, the first name of the person to deal with there, or the business's name when no one is named |
| `{business}` | Your business name |
| `{total}`, `{due}` | The order's total, and what's left to pay |
| `{deposit}` | What's left of the deposit |
| `{pay_by}` | The date to pay by |
| `{valid_until}` | The last day a quote is valid |
| `{pay_link}` | Where to pay online: the order's Stripe link, or the first payment method on the invoice with a link |
| `{carrier}`, `{tracking}` | Who it ships with, and its tracking number |

A line with `{deposit}`, `{pay_by}`, `{valid_until}`, `{pay_link}`, `{carrier}` or `{tracking}` is left out when the order has none.

Since the email goes out through the admin's mail account, a member (any account that isn't an admin) sends it only to the customer's saved email address, at most 20 emails an hour, and only with the Shop turned on. To send it somewhere else, change the address on the customer. If the email can't be sent, a member is told it didn't go through, and an admin can see why with **Send a test email** under **Settings › Email**. Admins can send to any address. The PDF can be up to 5 MB.

![Emailing an invoice: to, subject and message filled in, with the PDF attached](images/order-email.png)

![The invoice PDF: the logo and business, the customer, the items, the payments, the balance due and the ways to pay](images/invoice-pdf.png)

The PDF uses the fonts every PDF reader has, which cover Western European letters. Other letters, such as Chinese or Cyrillic, show as `?`; print the invoice page to a PDF for those.

### Telling the customer

As you ship an order, tick **Email … that it has shipped** beside **Mark Shipped** and the customer gets an email with the carrier and tracking number. Beside **Ready for Pickup**, the tick tells them it's ready to collect. **See the email** shows it first. Pressing the button sends it, and leaves the tick as you had it for next time.

It works for several orders too, on the **Ship (3)** page and with **Ready for Pickup** on orders you've ticked. The Orders page says who can't be emailed and why, such as a customer with no email address. Etsy buyers aren't emailed, since Etsy tells them itself. If an email can't be sent, the order still moves on, and Rollcall says which one didn't go. To send one later, use **Email that it shipped** or **Email that it's ready** under **…** on the order.

The tick shows once an admin has set a mail server. **Ready for Pickup** under a single order in the list, and the **Status** card, move the order without an email.

### Labels from Pirate Ship

[Pirate Ship](https://www.pirateship.com/) sells USPS and UPS labels, and takes a file of orders. Tick the orders that are ready to ship, press **Ship (3)** and open **Buy labels at Pirate Ship**:

1. Pick the **Package** each order goes in, or one for all of them, and check the weight in ounces. The weight fills in when every item is a [product](#-products) with a **Weight per piece**: the pieces and the empty package together. You can also leave it out and type it at Pirate Ship.
2. **Download the file** saves the packages and weights on the orders, and a CSV file with each order's address, package, weight and items.
3. Upload it at Pirate Ship and buy the labels there. It asks you once which column is which.
4. Export the labels you bought from Pirate Ship. Press **Add tracking** on the Orders page and pick the file, or several at once. Check what it filled in, and mark the orders shipped.

**Add tracking** reads Pirate Ship's Excel and CSV files. It finds each label's order by its number, or by name and ZIP code together. When it isn't certain, it asks which order the label is for. The shipping page then opens with each order's carrier and tracking number, and what the label cost becomes the **Postage you paid**. An order that has a postage keeps it, and one in another currency than US dollars gets none. You can still type or scan the tracking numbers yourself, as before.

An order with no address is left out. The file has no customs details, so an order going abroad needs them added at Pirate Ship.

**Package sizes** under **Settings › Shop** keeps your boxes and mailers: a name, the length, width and height in inches (no height for a flat mailer), and what each weighs empty.

![Buying labels at Pirate Ship: a package and a weight for each of three orders, and the button that downloads the file](images/pirate-ship.png)

## 📦 Packing slips

A packing slip goes in the box. It says where the order goes, or that it's for pickup, and lists the items with their SKUs and how many of each, with no prices. It ends with the order's **Note on the invoice**, or your usual one, and carries your logo and business name when you've set them.

**…**, **Packing slip** on an order opens its slip; a quote or a cancelled order has none there. For several, tick them on the Orders page and press **Packing slips (3)**: each order gets a page of its own. **Print** opens your browser's print window, and **Download PDF** saves them all as one file.

![A packing slip: the business name, who it ships to, the items with how many of each, and a note for the customer](images/packing-slip.png)

## 🧩 Products

**Products** in the Shop's menu lists what you sell, so you don't type it again on each order. Search by name, SKU or filament. **+ New product** adds one:

- **Name**, and the [model](models.md) it's printed from.
- **Plates per piece**, for one printed on several plates, or **Pieces per plate**, for several made at once.
- **Currency** its prices are in, and **Notes** only you see.
- **Packaging per piece** and **Your minutes per piece**: what packing one costs you and the time it takes, which start the [costs](#what-an-order-costs-you) of an order with it. Customers never see them.
- **Weight per piece**, in ounces: fills in what an order weighs for its [shipping label](#labels-from-pirate-ship).
- **Options**: the ways you sell it, such as its colors or sizes. Each has a name, a SKU, a filament and a price. A product sold one way has one option, and its name can stay empty. A SKU is used once in your shop.
- **+ Quantity price** on an option: a lower price for each piece when someone buys more of that option, such as $3 each from 10 pieces. **Use for every option** gives the other options the same ones.
- **In stock**, on a saved product: how many of the option are made and not in an order. [Leftover pieces](#leftover-pieces) go here. You can type the right count too, and it saves by itself; pieces you add this way have no cost. An option can't be removed while it has stock.

![A product: a snowflake ornament with its packaging and minutes per piece, in three colors, each with its SKU, filament, price, lower prices from 10 pieces, and how many are in stock](images/product.png)

On an order's item, pick a **Product** to fill in its price, SKU, filament, model and plates, and its name if you haven't typed one. The price follows the quantity prices as you change **How many**, until you type a price of your own. Each item goes by its own quantity: 5 blue and 5 red don't add up to 10. A product in another currency than the order's fills in no price.

An order keeps its own copy, so changing a product later changes no order. **Save as product** on an item makes a product of what you typed, and **Save as product** in the [price calculator](models.md#-pricing-a-print) opens a new one with the model, the filament and the price for one piece filled in.

A product that's in an order can't be deleted. **Archive** takes it off the list and out of the **Product** box, its orders keep it, and **Unarchive** brings it back.

## 👥 Customers

**Customers** in the Shop's menu lists the people and businesses you sell to. Tiles at the top count your customers, what they owe you, their open orders and how many are new in the last 30 days. The tabs show **All**, **Owes money**, **Open order** or **Archived**, each with how many it holds. Search by name, email, phone (any way it's written), address, notes or tag, and sort by **Name**, **Latest order** or **Most owed**. The tab, search and sort stay in the page's address, so **Back** comes back to the same list. **Download CSV** saves every customer, archived ones too, for a spreadsheet.

**Import** adds customers from a file: an export from another shop or address book, or your own spreadsheet with a heading row, as CSV or JSON. Check which of the file's columns is which, look over the first ones, and press **Add**. Someone already here is left out: a customer with the same email, or without one, the same name and phone. Nothing is saved until you press **Add**, and if a row has a problem, no one is added. A file can have up to 5,000 customers.

Click a customer to open their page: what they owe, what they ordered and paid, how many orders are open and when they last ordered, then their orders, addresses, notes and **History**: what happened to their orders and payments, newest first, the latest ten with **Show all** for the rest. **New order**, **Edit**, and **Archive** for one with orders or **Delete** for one with none are at the top. **All** opens every one of their orders on the Orders page. An archived customer keeps their orders and is left out of the list and the order page's **Customer** picker; the **Archived** tab lists them, and **Unarchive** brings one back.

![A customer's page: what they owe and ordered, their orders, and the addresses their orders ship to and are billed to](images/customers.png)

A customer is a **Person** or a **Business**. A business needs its name, and **Contact** is the person to deal with there; lists, invoices and the picker show the business first. **Tags** are words of your own to find customers by, such as "wholesale" or "school", with commas between. The list shows each customer's tags, and a row of tag buttons shows only the customers with one; a tag on a customer's page opens that list.

A customer can have several addresses, each with a name such as Home or Work. **+ Add an address** opens a pop-up with a field for each part: who it goes to (the customer, unless you say otherwise), the street, apartment or suite, city, the country (type to find it), and the state and ZIP code, or whatever the country calls them. **Ships here** marks the address orders ship to by default and **Bills here** the one invoices are made out to; **Ship here** and **Bill here** move them. A customer's first address is both. An address an order ships or bills to is archived rather than deleted: the order keeps it, and the customer's list no longer offers it.

While adding or changing a customer, **Already a customer?** says when someone already here has the same email, phone number or name, with a link to them. Adding one from an order offers **Use** them instead. On a customer's page, **May be the same person** lists the others who may be them. **Merge into …** moves their orders, addresses and tags to this customer, fills in an email or phone this one lacks, joins the notes, and removes the other; it says what moves first, and can't be undone. **Not the same** stops them being offered again.

A quote shows its customer as they are now. Once an order is confirmed it keeps the customer's name, email, phone and addresses as they were, so editing the customer later doesn't change its invoice. The order page says so under **Customer**. **Use their current details** puts the customer's details as they are now on it, and its **History** notes the change.

![Editing a customer: a business with its contact, tags, tax, days to pay and addresses](images/customer-edit.png)

**Their data**, at the bottom of a customer's page, is for a customer who asks what you keep about them, or asks to be forgotten. **Download their data** saves one file with everything about them, their orders in full and all their history. **Erase** takes away their name, email, phone, notes, tags and addresses, the details their orders copied, the invoices and quotes kept for those orders, and who they were in the history. Their orders stay, as "Erased customer", so your sales totals don't change; a customer with no orders is deleted. It says first that backups made before still hold them, and that it can't be undone.

## 🤝 Sharing the shop

Under **Settings › Shop**, **People** shares your shop with other logins on this Rollcall. **Invite** someone by their username, as **Staff** or a **Viewer**. Staff work the shop's orders, customers and payments, email its invoices, make payment links and links for customers, and read orders from Etsy or WooCommerce. Viewers look at all of it and change nothing. Only you change the shop's settings, payment methods, package sizes, its connections to Etsy, WooCommerce and Stripe, and who is in it. **Remove** takes someone out.

Nobody is in your shop until they accept. Your invite shows under **Invites** in their **Settings › Shop**, where they **Accept** or **Decline** it. Until then it waits under **People**, where **Cancel** takes it back. An invite runs out after two weeks.

Someone who accepts works in your shop instead of their own: the Shop menu says whose shop it is, and their **Settings › Shop** says who sets it up. Everything they do is in each order's **History** under their name. Someone works in one shop at a time, so a login already in a shop, or sharing their own, can't accept. Their own orders and customers stay as they were, and come back when they leave. **Leave the shop** in their **Settings › Shop** takes them out at any time.

## 🛒 Etsy

Your Etsy orders can come into Rollcall by themselves. Every 15 minutes, Rollcall reads your shop's orders:

- A new **paid** order becomes a **Confirmed** order here, already paid, with **Sold on** Etsy and its Etsy order number. Its buyer becomes a [customer](#-customers) (their next order finds them again) with their address as **Ship to**. A buyer whose email is that of a customer you added yourself becomes that customer, and a customer merged from two Etsy buyers is found by either. Each item keeps its title, its options (such as `Color: Blue`), how many, the price and the SKU. Etsy's discount, shipping and tax, any gift wrap, the buyer's message (in **Notes**), the day it was bought (as **Ordered**) and the day it should ship by (as **Due**) come too.
- An order sold to the US says Etsy collected its sales tax, as Etsy does there, and its invoice says "Sales tax, collected by Etsy". For orders sold elsewhere, who collected it isn't known.
- A new order comes in with what Etsy kept of it, as the fee on its payment (see [Etsy's fees](#etsys-fees)).
- New orders from Etsy ship. An order **shipped** on Etsy is marked shipped here, with its carrier and tracking number. One **cancelled** or fully refunded on Etsy is cancelled here.

When an item's SKU is the SKU of one of your [products](#-products), the item is sold from that product by itself, which fills in its filament, model and plates. Etsy's title and price stay. For a listing with no matching SKU, pick the **Product** on the order's item and tick **Use it for this listing's next orders**: later orders of that listing, in the same options, get it by themselves. Orders already here don't change.

Nothing else on an order changes once it's in, so your own edits stay. An order only moves on when Etsy says something new: one you moved back from shipped stays where you put it, and one you archived stays archived. The first read goes back 90 days. Rollcall only reads your shop: it never changes anything on Etsy.

To set it up, Etsy asks each shop to use its own app, which Etsy calls a **seller app**. It's free, and Etsy approves one for a shop in good standing within minutes. A seller app only works with your own shop, and Etsy allows one active app for each seller: if you already have one, use it.

1. In **Settings › Shop › Etsy**, copy the **callback URL** it shows. It's Rollcall's address with `/etsy` on the end, such as `https://rollcall.example.com/etsy`. Etsy only sends you back to an `https://` address, so open Rollcall at the address people use, behind your [reverse proxy](reverse-proxy.md), when you do this.
2. At [etsy.com/developers](https://www.etsy.com/developers/register-seller-app), sign in with your shop's account and choose **Create a seller app**. Under the app's callback URLs, add the callback URL from step 1 exactly as shown. Etsy refuses an address that differs at all, even by a slash at the end or a capital letter.
3. Copy the app's **keystring** and **shared secret** into Rollcall and **Save**.
4. **Connect to Etsy**: sign in to Etsy if it asks, and allow the app to read your orders. Etsy sends you back to Settings, connected to your shop.

![Settings › Shop › Etsy: the steps, the callback URL to copy, and boxes for the app's keystring and shared secret](images/etsy-settings.png)

**Read orders now** reads them straight away. Untick **Every 15 minutes** to read them only when you ask. **Remove** forgets the app and the sign-in; the orders that came in stay. If Etsy stops taking the sign-in (say, you removed the app's access on Etsy), Settings says so: **Connect to Etsy** again.

The shared secret and the sign-in are kept like Rollcall's other [saved passwords and tokens](configuration.md#-saved-passwords-and-tokens): encrypted with your `SECRET_KEY`, or with the key Rollcall makes when there is none.

### Etsy's fees

Etsy tells Rollcall the card processing fee of an order, but not the rest of what it keeps. Once your shop is connected, **Etsy's fees** under **Settings › Shop › Etsy** takes the rest, from Etsy's fee policy:

- **Percent of the order**: of the items, less the discount, plus gift wrap and shipping, before tax.
- **For each item sold**: an amount.

Leave both empty to count only the card processing fee. New orders use what you typed, and the ones already here keep their fees. **Change fee** on an order's payment corrects it.

## 🧺 WooCommerce

Orders from your own [WooCommerce](https://woocommerce.com/) store, the shop plugin for WordPress, can come in by themselves too. Every 15 minutes, Rollcall reads the store's orders:

- A new order that's paid, or that the store is already working on (**Processing**, such as one paid on delivery), becomes a **Confirmed** order here, with **Sold on** WooCommerce and its number there. Its customer, billing and shipping addresses, items with their SKUs, discounts, fees, shipping, tax and the customer's note come too. One paid at the store comes in paid. One still waiting for its payment comes in once it's paid.
- An order **completed** at the store is marked shipped here, or completed for one that's picked up. One paid later gets its payment, and one cancelled, failed or fully refunded there is cancelled here.
- Items find your [products](#-products) by SKU, as they do for Etsy.

Nothing else on an order changes once it's in, so your own edits stay. The first read goes back 90 days, and an order you had already imported from a file isn't added twice. Rollcall only reads your store: it never changes anything there, so mark an order completed at the store yourself if you ship it from Rollcall first.

To set it up:

1. In your store's WordPress, open **WooCommerce › Settings › Advanced › REST API** and add a key with **Read** permission, for a user who can see orders.
2. In **Settings › Shop › WooCommerce**, enter the store's address, which has to start with `https://`, and the key's **consumer key** and **consumer secret**. WooCommerce shows them only once.
3. Press **Connect**. Rollcall tries the key at the store before it saves it.

**Read orders now** reads them straight away. Untick **Every 15 minutes** to read them only when you ask. **Remove** forgets the store and its key; the orders that came in stay. The key is kept like Rollcall's other [saved passwords and tokens](configuration.md#-saved-passwords-and-tokens).

## 📈 Sales

**Sales report** in the Shop's menu shows what your orders came to over the last 3, 6, 12 or 24 months, or all of them. An order counts once it's confirmed, in the month it was ordered; quotes and cancelled orders are left out.

- **Sold**: what the orders came to, with shipping, less what credit notes took back, and how much of it isn't paid yet. With **Without tax** ticked, tax is left out: tax on top, VAT inside the prices, and tax a marketplace collected. It's ticked to start with once you work tax out.
- **Profit**: what you **Made** on the orders that have prints counted, after all their costs. It says how many of the orders that is, such as "on 1 of 11 orders, after their costs".
- **Pieces sold**, **Average order**, the orders **Open now**, and the **Quotes waiting** with what they're worth.
- **Sold by month**, as a chart or a table.
- **Best sellers**: the items sold most, by pieces, with what they brought in. Items with the same model count together; others go by their name, whatever its capitals or a plural "s", so "Dice towers" and "dice tower" are one.
- **Top customers** and **Where it sold**, such as Etsy or a craft fair.
- **What they cost you**: filament and power, payment fees, postage, other costs and your time, added up over the orders that have prints counted.

Amounts are in the currency most of your orders use. Orders in another currency are counted but not added in, and the page says so.

![The Sales report: sold, profit, pieces, average order, sold by month, best sellers, top customers, where it sold, what the orders cost you, and the two CSV files to download](images/sales.png)

### Orders and payments for a spreadsheet

**Download for a spreadsheet**, at the bottom of the page, saves two CSV files for the dates you pick:

- **Orders CSV**: the orders placed in those dates, with a row for each item. What belongs to the whole order, such as its shipping, tax, total, costs and profit, is only on its first row, so a column adds up. Quotes and cancelled orders are left out.
- **Payments CSV**: the payments and refunds made in those dates, with the fee on each and what's left after it. Refunds are below zero, and voided ones are left out. The payments of an order you cancelled later stay in.

Nothing is converted, so add up each currency on its own.

### Tax report

The **Tax** tab beside **Sales** adds up a period's tax: a month, a quarter or a year (**Before** and **After** step through them), or dates of your own. Each currency has its own tables, with nothing converted:

- **Summary**: all sales before tax, less marketplace sales and sales with no tax, the taxed sales, the tax collected, the tax refunded on credit notes, and **Tax you collected, to pay**.
- **By place and tax**: taxed sales and their tax for each place and rate.
- **No tax**: sales with no tax, by reason, with their notes (such as a certificate number).
- **Tax a marketplace collected**, such as Etsy's. Keep the marketplace's own report for it.
- **Check these**: orders to look at before you file, each linked: tax typed by hand, no way to tell who collected the tax, no tax and no reason, taxed with no address, or cancelled with money still on it.

Sales count on the day they were ordered, credit notes on their own day; quotes and cancelled orders are left out. **Download CSV** saves one row per sale and per credit note, for your accountant or a spreadsheet. Keep the CSV you file with: changing an old order changes its period. It's a report from the rates and choices you entered, not a tax return.

![The tax report for December: the summary down to the tax to pay, taxed sales in Texas at 8.25%, and sales with no tax by reason](images/tax-report.png)

## 🔌 In the API

Orders and customers are in the [API](api.md) under `/api/orders` and `/api/customers`, tax under `/api/orders/tax`, `/api/orders/tax-rates` and `/api/orders/tax-report`, and the connections under `/api/orders/etsy`, `/api/orders/woocommerce` and `/api/orders/stripe`. The setting only shows or hides the pages: the API works either way.

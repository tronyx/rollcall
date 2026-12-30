//! Reading orders: one, or a filtered list, with their items, prints,
//! payments and what printing them cost.

use super::order_tax::{TAX_PART_ROWS, TAX_ROWS, TaxPartRow, TaxRow, assemble};
use super::*;
use crate::models::{TaxCollectedBy, TaxMode};
use rust_decimal::prelude::ToPrimitive;

#[derive(sqlx::FromRow)]
struct OrderRow {
    id: Uuid,
    number: i32,
    invoice_number: Option<i32>,
    customer_id: Option<Uuid>,
    customer_name: Option<String>,
    customer_kind: Option<CustomerKind>,
    customer_company: Option<String>,
    customer_email: Option<String>,
    customer_phone: Option<String>,
    customer_tax_id: Option<String>,
    customer_details: Option<String>,
    address_id: Option<Uuid>,
    billing_address_id: Option<Uuid>,
    status: OrderStatus,
    source: Option<String>,
    external_ref: Option<String>,
    currency: String,
    #[sqlx(try_from = "Dec")]
    discount: Decimal,
    #[sqlx(try_from = "Dec")]
    shipping: Decimal,
    #[sqlx(try_from = "Dec")]
    tax: Decimal,
    // Nullable so an older backup restores.
    #[sqlx(try_from = "OptDec")]
    tax_included: Option<Decimal>,
    tax_mode: Option<TaxMode>,
    tax_collected_by: Option<TaxCollectedBy>,
    // Always set, but nullable so an older backup restores.
    ordered_on: Option<NaiveDate>,
    due_date: Option<NaiveDate>,
    payment_due_on: Option<NaiveDate>,
    valid_until: Option<NaiveDate>,
    quote_accepted_at: Option<DateTime<Utc>>,
    #[sqlx(try_from = "OptDec")]
    deposit_pct: Option<Decimal>,
    #[sqlx(try_from = "OptDec")]
    deposit_fixed: Option<Decimal>,
    delivery_method: DeliveryMethod,
    paid_at: Option<DateTime<Utc>>,
    shipped_at: Option<DateTime<Utc>>,
    archived_at: Option<DateTime<Utc>>,
    carrier: Option<String>,
    tracking: Option<String>,
    notes: Option<String>,
    invoice_note: Option<String>,
    #[sqlx(try_from = "OptDec")]
    postage: Option<Decimal>,
    package_id: Option<Uuid>,
    #[sqlx(try_from = "OptDec")]
    weight_oz: Option<Decimal>,
    labor_minutes: Option<i32>,
    #[sqlx(try_from = "OptDec")]
    labor_rate: Option<Decimal>,
    costs_from_products: Option<bool>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
    version: i32,
}

#[derive(sqlx::FromRow)]
struct ItemRow {
    id: Uuid,
    order_id: Uuid,
    description: String,
    sku: Option<String>,
    model_id: Option<Uuid>,
    model_name: Option<String>,
    product_option_id: Option<Uuid>,
    product_id: Option<Uuid>,
    pieces_per_plate: Option<i32>,
    in_stock: Option<Dec>,
    from_stock: Option<Dec>,
    from_listing: bool,
    remembered_option_id: Option<Uuid>,
    filament_id: Option<Uuid>,
    brand_name: Option<String>,
    material_code: Option<String>,
    color_name: Option<String>,
    color_hex: Option<String>,
    quantity: i32,
    #[sqlx(try_from = "Dec")]
    unit_price: Decimal,
    notes: Option<String>,
    printed_by_hand: i32,
    plates: i32,
    taxable: Option<bool>,
    #[sqlx(try_from = "OptDec")]
    discount_share: Option<Decimal>,
    #[sqlx(try_from = "OptDec")]
    tax_amount: Option<Decimal>,
}

#[derive(sqlx::FromRow)]
struct LinkRow {
    item_id: Uuid,
    print_id: Uuid,
    pieces: i32,
    name: String,
    finished_at: Option<DateTime<Utc>>,
    awaiting_print: bool,
    outcome: String,
    #[sqlx(try_from = "Dec")]
    grams: Decimal,
    /// The pieces the whole print made, if you set them.
    plate_pieces: Option<i32>,
    /// The objects Rollcall found on its plate.
    plate_objects: Option<i32>,
}

#[derive(sqlx::FromRow)]
struct PaymentRow {
    order_id: Uuid,
    id: Uuid,
    kind: PaymentKind,
    #[sqlx(try_from = "Dec")]
    amount: Decimal,
    method: Option<String>,
    paid_on: NaiveDate,
    note: Option<String>,
    voided_at: Option<DateTime<Utc>>,
    voided_by: Option<String>,
    #[sqlx(try_from = "OptDec")]
    fee: Option<Decimal>,
}

impl PaymentRow {
    fn split(self) -> (Uuid, Payment) {
        (
            self.order_id,
            Payment {
                id: self.id,
                kind: self.kind,
                amount: self.amount,
                method: self.method,
                paid_on: self.paid_on,
                note: self.note,
                voided_at: self.voided_at,
                voided_by: self.voided_by,
                fee: self.fee,
            },
        )
    }
}

/// What one print cost, in one currency.
#[derive(sqlx::FromRow)]
struct PrintCost {
    print_id: Uuid,
    currency: Option<String>,
    #[sqlx(try_from = "OptDec")]
    cost: Option<Decimal>,
}

#[derive(sqlx::FromRow)]
struct PowerCost {
    id: Uuid,
    #[sqlx(try_from = "OptDec")]
    power_cost: Option<Decimal>,
    power_currency: Option<String>,
}

/// The pieces a print made in all: the most of the pieces on its plate, the
/// pieces linked to any order (`linked`) and those made for this one
/// (`here`).
fn plate_total(linked: Option<Decimal>, plate: Option<i32>, here: Decimal) -> Decimal {
    let plate = plate.map(Decimal::from).unwrap_or_default();
    linked.unwrap_or(here).max(here).max(plate)
}

/// `amount` in the share of `here` pieces out of `all`.
fn share_of(amount: Decimal, here: Decimal, all: Decimal) -> Decimal {
    if all > Decimal::ZERO {
        amount * here / all
    } else {
        amount
    }
}

/// Who the order is for: its copy once it's past Quote, else the customer
/// as they are now.
fn details(r: &OrderRow, address: Option<&Address>, billing: Option<&Address>) -> CustomerDetails {
    if r.status != OrderStatus::Quote
        && let Some(d) = r
            .customer_details
            .as_deref()
            .and_then(|d| serde_json::from_str::<CustomerDetails>(d).ok())
    {
        return d;
    }
    CustomerDetails {
        name: r.customer_name.clone(),
        company: r
            .customer_company
            .clone()
            .filter(|_| r.customer_kind == Some(CustomerKind::Business)),
        email: r.customer_email.clone(),
        phone: r.customer_phone.clone(),
        address: address.map(ShipTo::from),
        billing: billing.map(ShipTo::from),
        tax_id: r.customer_tax_id.clone(),
        copied_at: None,
    }
}

/// Your orders in full, highest number first: the ones in `only`, or every
/// one when it's empty.
pub(super) async fn load(pool: &Db, me: Uuid, only: &[Uuid]) -> AppResult<Vec<Order>> {
    let rows: Vec<OrderRow> = pool
        .all(
            orders_query(r#"
        SELECT o.id, o.number, o.invoice_number, o.customer_id, c.name AS customer_name, c.kind AS customer_kind,
               c.company AS customer_company, c.email AS customer_email,
               c.phone AS customer_phone, c.tax_id AS customer_tax_id, o.customer_details,
               o.address_id,
               o.billing_address_id, o.status,
               o.source,
               o.external_ref, o.currency, o.discount, o.shipping, o.tax, o.tax_included,
               o.tax_mode, o.tax_collected_by, o.ordered_on,
               o.due_date, o.payment_due_on, o.valid_until, o.deposit_pct, o.deposit_fixed, o.delivery_method, o.paid_at, o.shipped_at, o.archived_at, o.carrier, o.tracking, o.notes,
               o.invoice_note, o.postage, o.package_id, o.weight_oz, o.labor_minutes, o.labor_rate, o.costs_from_products, o.created_at, o.updated_at, o.version,
               (SELECT l.accepted_at FROM quote_links l
                WHERE l.order_id = o.id AND l.cancelled_at IS NULL
                  AND (l.token_hash IS NOT NULL OR l.accepted_at IS NOT NULL)
                ORDER BY l.created_at DESC, l.id DESC LIMIT 1) AS quote_accepted_at
        FROM orders o
        LEFT JOIN customers c ON c.id = o.customer_id
        WHERE o.owner_id = $1 AND {ORDERS}
        ORDER BY o.number DESC
        "#, me, only),
        )
        .await?;
    if rows.is_empty() {
        return Ok(vec![]);
    }

    let items: Vec<ItemRow> = pool
        .all(orders_query(
            r#"
        SELECT i.id, i.order_id, i.description, i.sku, i.model_id, md.name AS model_name,
               i.product_option_id, po.product_id, pd.pieces_per_plate,
               (SELECT sum(st.pieces) FROM product_stock st
                WHERE st.option_id = i.product_option_id) AS in_stock,
               (SELECT sum(tk.pieces) FROM order_item_stock tk
                WHERE tk.item_id = i.id) AS from_stock,
               i.source_item IS NOT NULL AS from_listing,
               ps.option_id AS remembered_option_id, i.filament_id,
               b.name AS brand_name, m.code AS material_code, f.color_name, f.color_hex,
               i.quantity, i.unit_price, i.notes, i.printed_by_hand, i.plates, i.taxable,
               i.discount_share, i.tax_amount
        FROM order_items i
        JOIN orders o ON o.id = i.order_id
        LEFT JOIN models md ON md.id = i.model_id
        LEFT JOIN product_options po ON po.id = i.product_option_id
        LEFT JOIN products pd ON pd.id = po.product_id
        LEFT JOIN product_sources ps
               ON ps.owner_id = o.owner_id AND ps.source_item = i.source_item
        LEFT JOIN filaments f ON f.id = i.filament_id
        LEFT JOIN brands b ON b.id = f.brand_id
        LEFT JOIN materials m ON m.id = f.material_id
        WHERE o.owner_id = $1 AND {ORDERS}
        ORDER BY i.sort_order, i.id
        "#,
            me,
            only,
        ))
        .await?;
    let tax_rows: Vec<TaxRow> = pool.all(orders_query(TAX_ROWS, me, only)).await?;
    let tax_parts: Vec<TaxPartRow> = pool.all(orders_query(TAX_PART_ROWS, me, only)).await?;
    let mut copies = assemble(tax_rows, tax_parts);
    let links: Vec<LinkRow> = pool
        .all(orders_query(
            r#"
        SELECT l.item_id, l.print_id, l.pieces, p.name, p.finished_at, p.awaiting_print, p.outcome,
               p.pieces AS plate_pieces, p.objects AS plate_objects,
               coalesce((SELECT sum(ps.grams) FROM print_slots ps
                         WHERE ps.print_id = p.id AND ps.status = 'logged'), 0) AS grams
        FROM order_item_prints l
        JOIN order_items i ON i.id = l.item_id
        JOIN orders o ON o.id = i.order_id
        JOIN prints p ON p.id = l.print_id
        WHERE o.owner_id = $1 AND {ORDERS}
        ORDER BY p.created_at, p.id
        "#,
            me,
            only,
        ))
        .await?;
    let costs: Vec<PrintCost> = pool
        .all(orders_query(
            r#"
        SELECT ps.print_id, ps.currency, sum(ps.cost) AS cost
        FROM print_slots ps
        WHERE ps.status = 'logged' AND ps.print_id IN (
            SELECT l.print_id FROM order_item_prints l
            JOIN order_items i ON i.id = l.item_id
            JOIN orders o ON o.id = i.order_id
            WHERE o.owner_id = $1 AND {ORDERS})
        GROUP BY ps.print_id, ps.currency
        "#,
            me,
            only,
        ))
        .await?;
    // How many pieces each print made, over every item it's counted toward
    // (in any order), so an order is charged only its share of a plate
    // that made pieces for several. The pieces you set on the print raise
    // this, so a plate of 14 that made 1 for an order charges it 1/14. The
    // objects Rollcall found don't: they're a suggestion until you set them.
    #[derive(sqlx::FromRow)]
    struct Share {
        print_id: Uuid,
        #[sqlx(try_from = "Dec")]
        pieces: Decimal,
    }
    let shares: Vec<Share> = pool
        .all(orders_query(
            r#"
        SELECT l.print_id, sum(l.pieces) AS pieces FROM order_item_prints l
        WHERE l.print_id IN (
            SELECT l2.print_id FROM order_item_prints l2
            JOIN order_items i ON i.id = l2.item_id
            JOIN orders o ON o.id = i.order_id
            WHERE o.owner_id = $1 AND {ORDERS})
        GROUP BY l.print_id
        "#,
            me,
            only,
        ))
        .await?;
    let all_pieces: HashMap<Uuid, Decimal> =
        shares.into_iter().map(|s| (s.print_id, s.pieces)).collect();
    // What's kept of them as stock, or was before it was counted off.
    let stocked: HashMap<Uuid, i64> = pool
        .all::<Share>(orders_query(
            r#"
        SELECT s.print_id, sum(s.pieces + s.discarded) AS pieces FROM product_stock s
        WHERE s.print_id IN (
            SELECT l.print_id FROM order_item_prints l
            JOIN order_items i ON i.id = l.item_id
            JOIN orders o ON o.id = i.order_id
            WHERE o.owner_id = $1 AND {ORDERS})
        GROUP BY s.print_id
        "#,
            me,
            only,
        ))
        .await?
        .into_iter()
        .map(|s| (s.print_id, s.pieces.to_i64().unwrap_or(0)))
        .collect();
    let power: Vec<PowerCost> = pool
        .all(orders_query(
            r#"
        SELECT p.id, p.power_cost, p.power_currency FROM prints p
        WHERE p.id IN (
            SELECT l.print_id FROM order_item_prints l
            JOIN order_items i ON i.id = l.item_id
            JOIN orders o ON o.id = i.order_id
            WHERE o.owner_id = $1 AND {ORDERS})
        "#,
            me,
            only,
        ))
        .await?;

    // What each print cost, by currency.
    let mut print_cost: HashMap<Uuid, BTreeMap<String, Decimal>> = HashMap::new();
    let currency_of = |c: Option<&str>| {
        c.map(str::trim)
            .filter(|c| !c.is_empty())
            .unwrap_or("USD")
            .to_string()
    };
    for c in costs {
        if let Some(cost) = c.cost {
            *print_cost
                .entry(c.print_id)
                .or_default()
                .entry(currency_of(c.currency.as_deref()))
                .or_default() += cost;
        }
    }
    for p in power {
        if let Some(cost) = p.power_cost {
            *print_cost
                .entry(p.id)
                .or_default()
                .entry(currency_of(p.power_currency.as_deref()))
                .or_default() += cost;
        }
    }

    let mut links_by_item: HashMap<Uuid, Vec<LinkRow>> = HashMap::new();
    for l in links {
        links_by_item.entry(l.item_id).or_default().push(l);
    }
    let mut items_by_order: HashMap<Uuid, Vec<ItemRow>> = HashMap::new();
    for i in items {
        items_by_order.entry(i.order_id).or_default().push(i);
    }

    let mut payments_by_order: HashMap<Uuid, Vec<Payment>> = HashMap::new();
    for (order_id, p) in pool
        .all::<PaymentRow>(orders_query(
            r#"
        SELECT p.order_id, p.id, coalesce(p.kind, 'payment') AS kind, p.amount, p.method,
               p.paid_on, p.note, p.voided_at, u.username AS voided_by, p.fee
        FROM order_payments p
        JOIN orders o ON o.id = p.order_id
        LEFT JOIN users u ON u.id = p.voided_by
        WHERE o.owner_id = $1 AND {ORDERS}
        ORDER BY p.paid_on, p.created_at, p.id
        "#,
            me,
            only,
        ))
        .await?
        .into_iter()
        .map(PaymentRow::split)
    {
        payments_by_order.entry(order_id).or_default().push(p);
    }

    let mut credits_by_order = credits::of_orders(pool, me, only).await?;
    let mut costs_by_order = costs::of_orders(pool, me, only).await?;

    let addresses: HashMap<Uuid, Address> = addresses_of(pool, me, None, only, true)
        .await?
        .into_iter()
        .map(|a| (a.id, a))
        .collect();
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let mut subtotal = Decimal::ZERO;
        let mut pieces = 0;
        let mut printed_all = 0;
        // The pieces each print made for this order, its grams, and the
        // pieces on its plate.
        let mut made_here: BTreeMap<Uuid, (Decimal, Decimal, Option<i32>)> = BTreeMap::new();
        let mut order_items = Vec::new();
        for i in items_by_order.remove(&r.id).unwrap_or_default() {
            let mut prints = Vec::new();
            // Each counted print made `pieces` plates; a piece is printed
            // once all its plates are.
            let mut plates_printed = 0;
            for l in links_by_item.remove(&i.id).unwrap_or_default() {
                let failed = l.outcome == "failed";
                if !failed && !l.awaiting_print {
                    plates_printed += l.pieces;
                }
                let here =
                    made_here
                        .entry(l.print_id)
                        .or_insert((Decimal::ZERO, l.grams, l.plate_pieces));
                here.0 += Decimal::from(l.pieces);
                let linked = Decimal::from(l.pieces);
                let all = plate_total(all_pieces.get(&l.print_id).copied(), l.plate_pieces, linked);
                // Left over to keep, for an item that says which product it is.
                let left_over = match i.pieces_per_plate {
                    Some(per_plate) if i.plates <= 1 && !failed && !l.awaiting_print => {
                        stock::left_over(
                            l.plate_pieces.unwrap_or(per_plate),
                            all_pieces
                                .get(&l.print_id)
                                .and_then(|n| n.to_i64())
                                .unwrap_or(0),
                            stocked.get(&l.print_id).copied().unwrap_or(0),
                        )
                    }
                    _ => 0,
                };
                prints.push(OrderPrint {
                    left_over,
                    print_id: l.print_id,
                    name: l.name,
                    finished_at: l.finished_at,
                    failed,
                    pieces: l.pieces,
                    grams: l.grams.round_dp(1),
                    plate_pieces: l.plate_pieces.map(|_| all.to_i32().unwrap_or(i32::MAX)),
                    share_grams: share_of(l.grams, linked, all).round_dp(1),
                    plate_objects: l.plate_objects.filter(|_| l.plate_pieces.is_none()),
                });
            }
            let plates = i.plates.max(1);
            let printed = i.printed_by_hand + plates_printed / plates;
            subtotal += i.unit_price * Decimal::from(i.quantity);
            pieces += i.quantity;
            printed_all += printed.min(i.quantity);
            let filament_name = match (&i.brand_name, &i.material_code, &i.color_name) {
                (Some(b), Some(m), Some(c)) => Some(format!("{b} {m} {c}")),
                _ => None,
            };
            order_items.push(OrderLine {
                id: i.id,
                description: i.description,
                sku: i.sku,
                model_id: i.model_id,
                model_name: i.model_name,
                product_option_id: i.product_option_id,
                product_id: i.product_id,
                from_listing: i.from_listing,
                remembered_option_id: i.remembered_option_id,
                filament_id: i.filament_id,
                filament_name,
                color_hex: i.color_hex,
                quantity: i.quantity,
                unit_price: i.unit_price,
                notes: i.notes,
                plates,
                plates_printed,
                printed,
                printed_by_hand: i.printed_by_hand,
                in_stock: i.in_stock.and_then(|n| n.0.to_i32()).unwrap_or(0),
                from_stock: i.from_stock.and_then(|n| n.0.to_i32()).unwrap_or(0),
                prints,
                taxable: i.taxable.unwrap_or(true),
                discount_share: i.discount_share,
                tax_amount: i.tax_amount,
            });
        }
        // Each print's grams and cost, in the share of its pieces made for
        // this order. A print with any of its cost in another currency
        // leaves the order's cost unknown rather than quietly short.
        let mut grams = Decimal::ZERO;
        let mut cost: Option<Decimal> = None;
        let mut cost_known = true;
        for (print_id, (here, print_grams, plate_pieces)) in &made_here {
            let all = plate_total(all_pieces.get(print_id).copied(), *plate_pieces, *here);
            let share = share_of(Decimal::ONE, *here, all);
            grams += print_grams * share;
            let mut here_cost = Decimal::ZERO;
            for (currency, c) in print_cost.get(print_id).into_iter().flatten() {
                if currency == r.currency.trim() {
                    here_cost += c;
                } else {
                    cost_known = false;
                }
            }
            cost = Some(cost.unwrap_or_default() + here_cost * share);
        }
        let cost = cost.filter(|_| cost_known).map(|c| c.round_dp(2));
        let total = subtotal - r.discount + r.shipping + r.tax;
        let tax_included = r.tax_included.unwrap_or_default();
        let tax_details = copies.remove(&r.id);
        // What the items earned leaves out the tax inside their prices.
        let shipping_tax = tax_details
            .as_ref()
            .filter(|d| d.prices_include)
            .and_then(|d| d.shipping_tax)
            .unwrap_or_default();
        let items_tax = tax_included - shipping_tax;
        let payments = payments_by_order.remove(&r.id).unwrap_or_default();
        // Paid less refunded, leaving out what was voided.
        let amount_paid: Decimal = payments
            .iter()
            .filter(|p| p.voided_at.is_none())
            .map(|p| match p.kind {
                PaymentKind::Payment => p.amount,
                PaymentKind::Refund => -p.amount,
            })
            .sum();
        let fees: Decimal = payments
            .iter()
            .filter(|p| p.voided_at.is_none())
            .filter_map(|p| p.fee)
            .sum();
        let costs = costs_by_order.remove(&r.id).unwrap_or_default();
        let labor_cost = costs::labor(r.labor_minutes, r.labor_rate);
        let besides = fees + labor_cost + costs.iter().map(|c| c.amount).sum::<Decimal>();
        // What sending it made or lost, once what it cost is known. Until
        // then the shipping charged is taken to have gone on sending it.
        let sent = r
            .postage
            .map(|p| r.shipping - shipping_tax - p)
            .unwrap_or_default();
        let credits = credits_by_order.remove(&r.id).unwrap_or_default();
        let credited: Decimal = credits.iter().map(|c| c.money).sum();
        let net_total = total - credited;
        let address = r.address_id.and_then(|a| addresses.get(&a).cloned());
        let billing_address = r
            .billing_address_id
            .and_then(|a| addresses.get(&a).cloned());
        let customer_details = details(&r, address.as_ref(), billing_address.as_ref());
        out.push(Order {
            profit: cost.map(|c| subtotal - r.discount - items_tax - c - besides + sent),
            fees,
            costs,
            postage: r.postage,
            labor_minutes: r.labor_minutes,
            labor_rate: r.labor_rate,
            labor_cost,
            costs_from_products: r.costs_from_products.unwrap_or(false),
            id: r.id,
            number: r.number,
            invoice_number: r.invoice_number,
            customer_id: r.customer_id,
            // What the order calls them: a business by its name.
            customer_name: customer_details
                .company
                .clone()
                .or_else(|| customer_details.name.clone()),
            customer_details,
            address,
            address_id: r.address_id,
            billing_address,
            billing_address_id: r.billing_address_id,
            status: r.status,
            source: r.source,
            external_ref: r.external_ref,
            currency: r.currency.trim().to_string(),
            discount: r.discount,
            shipping: r.shipping,
            tax: r.tax,
            tax_included,
            tax_mode: r.tax_mode.unwrap_or_default(),
            tax_collected_by: r.tax_collected_by.unwrap_or_default(),
            tax_details,
            before_tax: total - r.tax - tax_included,
            ordered_on: r.ordered_on.unwrap_or_else(|| r.created_at.date_naive()),
            due_date: r.due_date,
            payment_due_on: r.payment_due_on,
            valid_until: r.valid_until,
            deposit: deposit(
                r.deposit_pct,
                r.deposit_fixed,
                net_total,
                amount_paid,
                r.status == OrderStatus::Cancelled,
            ),
            delivery_method: r.delivery_method,
            paid_at: r.paid_at,
            shipped_at: r.shipped_at,
            archived_at: r.archived_at,
            carrier: r.carrier,
            tracking: r.tracking,
            package_id: r.package_id,
            weight_oz: r.weight_oz,
            notes: r.notes,
            invoice_note: r.invoice_note,
            created_at: r.created_at,
            updated_at: r.updated_at,
            version: r.version,
            items: order_items,
            subtotal,
            total,
            pieces,
            printed: printed_all,
            grams: grams.round_dp(1),
            cost,
            events: vec![],
            stripe_links: vec![],
            quote_link: None,
            quote_accepted_at: r.quote_accepted_at,
            balance: net_total - amount_paid,
            amount_paid,
            credits,
            credited,
            net_total,
            payments,
        });
    }

    Ok(out)
}

pub async fn get(pool: &Db, me: Uuid, id: Uuid) -> AppResult<Order> {
    let mut order = load(pool, me, &[id])
        .await?
        .pop()
        .ok_or(AppError::NotFound("order"))?;
    order.events = pool
        .all(
            q(
                "SELECT status, note, created_at FROM order_events WHERE order_id = $1 \
               ORDER BY created_at, id",
            )
            .bind(id),
        )
        .await?;
    order.stripe_links = crate::repo::stripe::of_order(pool, me, &order).await?;
    order.quote_link = super::quote_links::of_order(pool, &order).await?;
    Ok(order)
}

/// The deposit an order that comes to `total` asks for, and what's left of
/// it once `paid` is paid.
fn deposit(
    pct: Option<Decimal>,
    fixed: Option<Decimal>,
    total: Decimal,
    paid: Decimal,
    cancelled: bool,
) -> Option<crate::models::Deposit> {
    let asked = match (pct, fixed) {
        (Some(p), _) => cents(total * p / Decimal::ONE_HUNDRED),
        (None, Some(f)) => f,
        (None, None) => return None,
    };
    let amount = asked.min(total).max(Decimal::ZERO);
    let due = if cancelled {
        Decimal::ZERO
    } else {
        (amount - paid).clamp(Decimal::ZERO, amount)
    };
    Some(crate::models::Deposit {
        pct,
        fixed,
        amount,
        due,
    })
}

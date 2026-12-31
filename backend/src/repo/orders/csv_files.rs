//! The Shop's orders and its money as CSV, for a spreadsheet or whoever does
//! the books. Text goes through [`guard`], so no cell runs as a formula.

use super::*;
use crate::repo::spool_csv::guard;

fn write(head: &[&str], rows: Vec<Vec<String>>) -> AppResult<String> {
    let err = |e: csv::Error| AppError::Internal(e.into());
    let mut w = csv::Writer::from_writer(Vec::new());
    w.write_record(head).map_err(err)?;
    for r in rows {
        w.write_record(r).map_err(err)?;
    }
    String::from_utf8(
        w.into_inner()
            .map_err(|e| AppError::Internal(e.into_error().into()))?,
    )
    .map_err(|e| AppError::Internal(e.into()))
}

fn text(v: Option<&str>) -> String {
    v.map(guard).unwrap_or_default()
}

fn amount(v: Decimal) -> String {
    format!("{:.2}", v.round_dp(2))
}

fn number(v: Option<i32>) -> String {
    v.map(|n| n.to_string()).unwrap_or_default()
}

/// Who an order is for, as it calls them: a business by its name.
fn customer(o: &Order) -> String {
    let d = &o.customer_details;
    text(d.company.as_deref().or(d.name.as_deref()))
}

/// Orders for Pirate Ship, whose upload has you say which column is which
/// once. Weights in ounces, sizes in inches.
pub(super) fn pirate_ship(
    orders: &[Order],
    sizes: &HashMap<Uuid, crate::models::Package>,
) -> AppResult<String> {
    let plain = |v: Option<Decimal>| v.map(|v| v.normalize().to_string()).unwrap_or_default();
    let mut rows = Vec::new();
    for o in orders {
        let who = &o.customer_details;
        let Some(a) = &who.address else {
            return Err(AppError::BadRequest(format!(
                "order #{} has no address",
                o.number
            )));
        };
        let package = o.package_id.and_then(|id| sizes.get(&id));
        let items: Vec<String> = o
            .items
            .iter()
            .map(|i| {
                let many = if i.quantity > 1 {
                    format!("{} x ", i.quantity)
                } else {
                    String::new()
                };
                let sku = i.sku.as_ref().map(|s| format!(" ({s})"));
                format!("{many}{}{}", i.description, sku.unwrap_or_default())
            })
            .collect();
        rows.push(vec![
            o.number.to_string(),
            text(a.recipient.as_deref().or(who.name.as_deref())),
            text(who.company.as_deref()),
            guard(&a.line1),
            text(a.line2.as_deref()),
            text(a.city.as_deref()),
            text(a.region.as_deref()),
            text(a.postal_code.as_deref()),
            text(a.country_code.as_deref().or(a.country.as_deref())),
            text(who.email.as_deref()),
            plain(o.weight_oz),
            plain(package.map(|p| p.length_in)),
            plain(package.map(|p| p.width_in)),
            plain(package.and_then(|p| p.height_in)),
            guard(&items.join("; ")),
        ]);
    }
    write(
        &[
            "Order ID",
            "Name",
            "Company",
            "Address",
            "Address Line 2",
            "City",
            "State",
            "ZIP",
            "Country",
            "Email",
            "Weight (oz)",
            "Length (in)",
            "Width (in)",
            "Height (in)",
            "Items",
        ],
        rows,
    )
}

/// The orders placed from `from` to `to`, a row for each item. What belongs
/// to the whole order is on its first row only, so a column adds up. Quotes
/// and cancelled orders are left out, as in the Sales report.
pub async fn orders_csv(pool: &Db, me: Uuid, from: NaiveDate, to: NaiveDate) -> AppResult<String> {
    tax_report::check_period(from, to)?;
    let mut orders = read::load(pool, me, &[]).await?;
    orders.retain(|o| {
        (from..=to).contains(&o.ordered_on)
            && !matches!(o.status, OrderStatus::Quote | OrderStatus::Cancelled)
    });
    orders.sort_by_key(|o| (o.ordered_on, o.number));
    let mut rows = Vec::new();
    for o in &orders {
        let other: Decimal = o.costs.iter().map(|c| c.amount).sum();
        let whole = [
            amount(o.discount),
            amount(o.shipping),
            amount(o.tax),
            amount(o.tax_included),
            amount(o.total),
            amount(o.credited),
            amount(o.amount_paid),
            amount(o.balance),
            o.cost.map(amount).unwrap_or_default(),
            amount(o.fees),
            o.postage.map(amount).unwrap_or_default(),
            amount(other),
            amount(o.labor_cost),
            o.profit.map(amount).unwrap_or_default(),
        ];
        // An order without items still has its row.
        for i in 0..o.items.len().max(1) {
            let mut row = vec![
                o.number.to_string(),
                number(o.invoice_number),
                o.ordered_on.to_string(),
                o.status.as_str().to_string(),
                customer(o),
                text(o.source.as_deref()),
                text(o.external_ref.as_deref()),
                o.currency.clone(),
            ];
            match o.items.get(i) {
                Some(item) => row.extend([
                    guard(&item.description),
                    text(item.sku.as_deref()),
                    item.quantity.to_string(),
                    amount(item.unit_price),
                    amount(item.unit_price * Decimal::from(item.quantity)),
                ]),
                None => row.extend(std::iter::repeat_n(String::new(), 5)),
            }
            if i == 0 {
                row.extend(whole.iter().cloned());
            } else {
                row.extend(std::iter::repeat_n(String::new(), whole.len()));
            }
            rows.push(row);
        }
    }
    write(
        &[
            "order",
            "invoice",
            "ordered_on",
            "status",
            "customer",
            "sold_on",
            "sold_on_number",
            "currency",
            "item",
            "sku",
            "quantity",
            "unit_price",
            "item_total",
            "discount",
            "shipping",
            "tax",
            "tax_in_prices",
            "total",
            "credited",
            "paid",
            "owed",
            "print_cost",
            "fees",
            "postage",
            "other_costs",
            "time_cost",
            "profit",
        ],
        rows,
    )
}

/// The payments and refunds dated from `from` to `to`, oldest first, with
/// what taking them cost. A refund is below zero. Voided ones are left out;
/// an order cancelled since keeps its own, as the money did move.
pub async fn payments_csv(
    pool: &Db,
    me: Uuid,
    from: NaiveDate,
    to: NaiveDate,
) -> AppResult<String> {
    tax_report::check_period(from, to)?;
    let orders = read::load(pool, me, &[]).await?;
    let mut paid: Vec<(&Order, &Payment)> = orders
        .iter()
        .flat_map(|o| o.payments.iter().map(move |p| (o, p)))
        .filter(|(_, p)| p.voided_at.is_none() && (from..=to).contains(&p.paid_on))
        .collect();
    paid.sort_by_key(|(o, p)| (p.paid_on, o.number));
    let rows = paid
        .into_iter()
        .map(|(o, p)| {
            let signed = match p.kind {
                PaymentKind::Payment => p.amount,
                PaymentKind::Refund => -p.amount,
            };
            vec![
                p.paid_on.to_string(),
                p.kind.as_str().to_string(),
                o.number.to_string(),
                number(o.invoice_number),
                customer(o),
                text(o.source.as_deref()),
                text(p.method.as_deref()),
                o.currency.clone(),
                amount(signed),
                p.fee.map(amount).unwrap_or_default(),
                amount(signed - p.fee.unwrap_or_default()),
                text(p.note.as_deref()),
            ]
        })
        .collect();
    write(
        &[
            "date",
            "kind",
            "order",
            "invoice",
            "customer",
            "sold_on",
            "method",
            "currency",
            "amount",
            "fee",
            "after_fee",
            "note",
        ],
        rows,
    )
}

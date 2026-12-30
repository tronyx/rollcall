//! The tax report: a period's sales and tax, added up from the shop's
//! orders as they are. Sales count on the day they were ordered, credit
//! notes on their own day, so a refund can fall in a later period.

use super::*;
use crate::models::{
    CurrencyTaxReport, MarketplaceSales, TaxByPlace, TaxCheck, TaxCheckWhy, TaxCollectedBy,
    TaxMode, TaxReport, TaxReportLine, TaxSummary, UntaxedSales,
};

/// The most days one report covers: a few years.
const MOST_DAYS: i64 = 366 * 5;

/// Refuses a period that ends before it starts, or is too long.
pub(super) fn check_period(from: NaiveDate, to: NaiveDate) -> AppResult<()> {
    if from > to {
        return Err(AppError::BadRequest(
            "The period ends before it starts.".into(),
        ));
    }
    if (to - from).num_days() > MOST_DAYS {
        return Err(AppError::BadRequest(
            "A report covers at most five years.".into(),
        ));
    }
    Ok(())
}

pub async fn tax_report(
    pool: &Db,
    me: Uuid,
    from: NaiveDate,
    to: NaiveDate,
) -> AppResult<TaxReport> {
    check_period(from, to)?;
    let orders = list(pool, me, &OrderFilter::default()).await?;
    Ok(build(&orders, from, to))
}

/// Where a sale was taxed, and at what: the key of its place row.
type PlaceKey = (Option<String>, Option<String>, String, Option<Decimal>);

#[derive(Default)]
struct Sheet {
    summary: TaxSummary,
    places: BTreeMap<PlaceKey, TaxByPlace>,
    untaxed: BTreeMap<String, UntaxedSales>,
    marketplaces: BTreeMap<String, MarketplaceSales>,
    checks: Vec<TaxCheck>,
    lines: Vec<TaxReportLine>,
}

fn snake<T: serde::Serialize>(v: T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// Where an order went: its tax copy's place, else its address.
fn place(o: &Order) -> (Option<String>, Option<String>) {
    let d = o.tax_details.as_ref();
    let a = o.address.as_ref();
    (
        d.and_then(|d| d.country.clone())
            .or_else(|| a.and_then(|a| a.country.clone())),
        d.and_then(|d| d.region.clone())
            .or_else(|| a.and_then(|a| a.region.clone())),
    )
}

/// The place row an order's own tax goes in, if it has one.
fn place_key(o: &Order) -> Option<PlaceKey> {
    let (country, region) = place(o);
    match (o.tax_mode, o.tax_details.as_ref()) {
        (TaxMode::Rate, Some(d)) => Some((country, region, d.label.clone(), Some(d.total_rate))),
        (TaxMode::Manual, _) if o.tax > Decimal::ZERO => {
            Some((country, region, "Typed tax".into(), None))
        }
        _ => None,
    }
}

/// The shipping in an order's sales: after its share of the discount, and
/// without the tax inside it.
fn shipping(o: &Order) -> Decimal {
    match o
        .tax_details
        .as_ref()
        .filter(|_| o.tax_mode == TaxMode::Rate)
    {
        Some(d) => {
            let net = d.shipping_net.unwrap_or(o.shipping);
            if d.prices_include {
                net - d.shipping_tax.unwrap_or_default()
            } else {
                net
            }
        }
        None => (o.shipping - (o.discount - o.subtotal).max(Decimal::ZERO)).max(Decimal::ZERO),
    }
}

fn line(o: &Order, kind: &str, date: NaiveDate) -> TaxReportLine {
    let (country, region) = place(o);
    let d = o.tax_details.as_ref();
    TaxReportLine {
        kind: kind.into(),
        order_id: o.id,
        number: o.number,
        invoice_number: o.invoice_number,
        credit_number: None,
        date,
        country,
        region,
        tax_name: match o.tax_mode {
            TaxMode::Rate => d.map(|d| d.label.clone()),
            TaxMode::Untaxed => d.and_then(|d| d.untaxed_reason).map(snake),
            TaxMode::Manual => (o.tax > Decimal::ZERO).then(|| "Typed tax".into()),
        },
        rate: d
            .filter(|_| o.tax_mode == TaxMode::Rate)
            .map(|d| d.total_rate),
        tax_mode: o.tax_mode,
        collected_by: o.tax_collected_by,
        source: o.source.clone(),
        sales: Decimal::ZERO,
        shipping: Decimal::ZERO,
        tax: Decimal::ZERO,
    }
}

fn check(sheet: &mut Sheet, o: &Order, why: TaxCheckWhy) {
    sheet.checks.push(TaxCheck {
        order_id: o.id,
        number: o.number,
        why,
    });
}

fn sale(sheet: &mut Sheet, o: &Order) {
    let sales = o.before_tax;
    let tax = o.tax + o.tax_included;
    let ship = shipping(o);
    let s = &mut sheet.summary;
    s.orders += 1;
    s.sales += sales;
    s.shipping += ship;
    let mut l = line(o, "sale", o.ordered_on);
    (l.sales, l.shipping, l.tax) = (sales, ship, tax);
    sheet.lines.push(l);

    if o.tax_collected_by == TaxCollectedBy::Marketplace {
        s.marketplace_sales += sales;
        let name = o.source.clone().unwrap_or_else(|| "Marketplace".into());
        let m = sheet
            .marketplaces
            .entry(name.to_lowercase())
            .or_insert_with(|| MarketplaceSales {
                source: name,
                orders: 0,
                sales: Decimal::ZERO,
                tax: Decimal::ZERO,
            });
        m.orders += 1;
        m.sales += sales;
        m.tax += tax;
        return;
    }
    if o.tax_collected_by == TaxCollectedBy::Unknown {
        check(sheet, o, TaxCheckWhy::CollectedByUnknown);
    }
    let Some(key) = place_key(o) else {
        // No tax: by why.
        let d = o.tax_details.as_ref();
        let reason = d.and_then(|d| d.untaxed_reason);
        if o.tax_mode == TaxMode::Untaxed && reason.is_none() {
            check(sheet, o, TaxCheckWhy::UntaxedNoReason);
        }
        let reason = reason.map(snake).unwrap_or_else(|| "not_said".into());
        sheet.summary.untaxed_sales += sales;
        let u = sheet
            .untaxed
            .entry(reason.clone())
            .or_insert_with(|| UntaxedSales {
                reason,
                orders: 0,
                sales: Decimal::ZERO,
                notes: vec![],
            });
        u.orders += 1;
        u.sales += sales;
        if let Some(n) = d.and_then(|d| d.untaxed_note.clone()) {
            u.notes.push(n);
        }
        return;
    };
    if o.tax_mode == TaxMode::Manual {
        check(sheet, o, TaxCheckWhy::TypedTax);
    }
    if o.delivery_method == DeliveryMethod::Ship && key.0.is_none() && o.address.is_none() {
        check(sheet, o, TaxCheckWhy::NoAddress);
    }
    sheet.summary.taxed_sales += sales;
    sheet.summary.tax_collected += tax;
    // What the tax was worked out on: the most any part was on.
    let taxed = o
        .tax_details
        .as_ref()
        .filter(|_| o.tax_mode == TaxMode::Rate)
        .and_then(|d| d.parts.iter().map(|p| p.taxable_amount).max())
        .unwrap_or(sales);
    let p = row(sheet, key);
    p.orders += 1;
    p.taxed += taxed;
    p.tax += tax;
}

fn row(sheet: &mut Sheet, key: PlaceKey) -> &mut TaxByPlace {
    sheet
        .places
        .entry(key.clone())
        .or_insert_with(|| TaxByPlace {
            country: key.0,
            region: key.1,
            name: key.2,
            rate: key.3,
            orders: 0,
            taxed: Decimal::ZERO,
            tax: Decimal::ZERO,
            refunded: Decimal::ZERO,
        })
}

fn credits(sheet: &mut Sheet, o: &Order, from: NaiveDate, to: NaiveDate) {
    let inside =
        o.tax_details.as_ref().is_some_and(|d| d.prices_include) && o.tax_mode == TaxMode::Rate;
    for c in o
        .credits
        .iter()
        .filter(|c| c.credited_on >= from && c.credited_on <= to)
    {
        let sales = if inside { c.charged - c.tax } else { c.charged };
        let ship = if inside {
            c.shipping - c.shipping_tax
        } else {
            c.shipping
        };
        let mut l = line(o, "credit", c.credited_on);
        l.credit_number = Some(format!("CN-{}", c.number));
        (l.sales, l.shipping, l.tax) = (-sales, -ship, -c.tax);
        sheet.lines.push(l);
        sheet.summary.credited_sales += sales;
        if o.tax_collected_by == TaxCollectedBy::Marketplace {
            continue;
        }
        sheet.summary.tax_refunded += c.tax;
        if let Some(key) = place_key(o) {
            row(sheet, key).refunded += c.tax;
        }
    }
}

fn build(orders: &[Order], from: NaiveDate, to: NaiveDate) -> TaxReport {
    let mut sheets: BTreeMap<String, Sheet> = BTreeMap::new();
    for o in orders {
        if o.status == OrderStatus::Quote {
            continue;
        }
        let ordered = o.ordered_on >= from && o.ordered_on <= to;
        let credited = o
            .credits
            .iter()
            .any(|c| c.credited_on >= from && c.credited_on <= to);
        let cancelled = o.status == OrderStatus::Cancelled;
        let money_on = cancelled && ordered && o.amount_paid > Decimal::ZERO;
        if !(ordered && !cancelled) && !credited && !money_on {
            continue;
        }
        let sheet = sheets.entry(o.currency.clone()).or_default();
        if ordered && !cancelled {
            sale(sheet, o);
        }
        if money_on {
            check(sheet, o, TaxCheckWhy::CancelledWithMoney);
        }
        credits(sheet, o, from, to);
    }
    let currencies = sheets
        .into_iter()
        .map(|(currency, mut s)| {
            s.summary.tax_to_pay = s.summary.tax_collected - s.summary.tax_refunded;
            s.lines.sort_by_key(|l| (l.date, l.number, l.kind.clone()));
            s.checks.sort_by_key(|c| c.number);
            CurrencyTaxReport {
                currency,
                summary: s.summary,
                places: s.places.into_values().collect(),
                untaxed: s.untaxed.into_values().collect(),
                marketplaces: s.marketplaces.into_values().collect(),
                checks: s.checks,
                lines: s.lines,
            }
        })
        .collect();
    TaxReport {
        from,
        to,
        currencies,
    }
}

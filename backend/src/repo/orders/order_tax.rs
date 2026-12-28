//! An order's tax: how it's set, worked out from the order's own copy of a
//! rate, kept with the order, and read back; and the rate an address
//! suggests.

use super::tax::rates;
use super::*;
use crate::models::{
    CustomerTax, CustomerTaxStatus, ExemptReason, OrderTax, OrderTaxPart, TaxChoice, TaxMode,
    TaxRate, TaxRateSource, TaxSuggestion, UntaxedReason,
};
use crate::tax;

/// An item as its tax sees it.
pub(super) struct TaxLine {
    pub quantity: i32,
    pub unit_price: Decimal,
    pub taxable: bool,
}

/// What an order's tax comes to.
pub(super) struct Worked {
    pub mode: TaxMode,
    /// Added on top.
    pub tax: Decimal,
    /// Inside the prices.
    pub included: Decimal,
    /// The copy the order keeps; None keeps none.
    pub details: Option<OrderTax>,
    /// Each item's share of the discount and of the tax, when worked out.
    pub shares: Option<(Vec<Decimal>, Vec<Decimal>)>,
}

/// Where an order goes, as a rate's area is matched against.
#[derive(Default, Clone)]
pub(super) struct Place {
    pub country: Option<String>,
    pub region: Option<String>,
    pub postal_code: Option<String>,
}

/// Where the order goes and how: its address (none for pickup) and
/// delivery, the ones sent or else the ones it has.
pub(super) async fn place_of(
    tx: &mut Tx,
    existing: Option<Uuid>,
    input: &NewOrder,
) -> AppResult<(DeliveryMethod, Option<Place>)> {
    let delivery = match (input.delivery_method, existing) {
        (Some(d), _) => d,
        (None, Some(id)) => tx
            .scalar_opt(q("SELECT delivery_method FROM orders WHERE id = $1").bind(id))
            .await?
            .unwrap_or_default(),
        (None, None) => DeliveryMethod::Ship,
    };
    let Some(a) = input.address_id else {
        return Ok((delivery, None));
    };
    #[derive(sqlx::FromRow)]
    struct Row {
        country_code: Option<String>,
        region: Option<String>,
        postal_code: Option<String>,
    }
    let row: Option<Row> = tx
        .opt(
            q("SELECT country_code, region, postal_code FROM customer_addresses WHERE id = $1")
                .bind(a),
        )
        .await?;
    let clean = |v: Option<String>| v.map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
    Ok((
        delivery,
        row.map(|r| Place {
            country: clean(r.country_code).map(|c| c.to_uppercase()),
            region: clean(r.region),
            postal_code: clean(r.postal_code),
        }),
    ))
}

#[derive(sqlx::FromRow)]
pub(super) struct TaxRow {
    order_id: Uuid,
    tax_rate_id: Option<Uuid>,
    name: String,
    label: String,
    rate_source: String,
    prices_include: bool,
    shipping_taxed: bool,
    round_each: bool,
    country: Option<String>,
    region: Option<String>,
    postal_code: Option<String>,
    #[sqlx(try_from = "OptDec")]
    shipping_net: Option<Decimal>,
    #[sqlx(try_from = "OptDec")]
    shipping_tax: Option<Decimal>,
    untaxed_reason: Option<UntaxedReason>,
    untaxed_note: Option<String>,
    seller_tax_id: Option<String>,
    changed_by_hand: bool,
}

#[derive(sqlx::FromRow)]
pub(super) struct TaxPartRow {
    order_id: Uuid,
    name: String,
    #[sqlx(try_from = "Dec")]
    rate: Decimal,
    #[sqlx(try_from = "Dec")]
    taxable_amount: Decimal,
    #[sqlx(try_from = "Dec")]
    tax_amount: Decimal,
}

/// The copies of `$1`'s orders, or of the one `$2` names.
pub(super) const TAX_ROWS: &str = "SELECT t.order_id, t.tax_rate_id, t.name, t.label, \
     t.rate_source, t.prices_include, t.shipping_taxed, t.round_each, t.country, t.region, \
     t.postal_code, t.shipping_net, t.shipping_tax, t.untaxed_reason, t.untaxed_note, \
     t.seller_tax_id, t.changed_by_hand \
     FROM order_tax t JOIN orders o ON o.id = t.order_id \
     WHERE o.owner_id = $1 AND ($2 IS NULL OR t.order_id = $2)";

/// Their parts.
pub(super) const TAX_PART_ROWS: &str = "SELECT x.order_id, x.name, x.rate, x.taxable_amount, \
     x.tax_amount FROM order_taxes x JOIN orders o ON o.id = x.order_id \
     WHERE o.owner_id = $1 AND ($2 IS NULL OR x.order_id = $2) ORDER BY x.sort_order, x.id";

/// Each order's copy, from the rows of `TAX_ROWS` and `TAX_PART_ROWS`.
pub(super) fn assemble(rows: Vec<TaxRow>, parts: Vec<TaxPartRow>) -> HashMap<Uuid, OrderTax> {
    let mut by_order: HashMap<Uuid, Vec<OrderTaxPart>> = HashMap::new();
    for p in parts {
        by_order.entry(p.order_id).or_default().push(OrderTaxPart {
            name: p.name,
            rate: p.rate.normalize(),
            taxable_amount: p.taxable_amount,
            tax_amount: p.tax_amount,
        });
    }
    rows.into_iter()
        .map(|r| {
            let parts = by_order.remove(&r.order_id).unwrap_or_default();
            let source = match r.rate_source.as_str() {
                "saved" => Some(TaxRateSource::Saved),
                "typed" => Some(TaxRateSource::Typed),
                _ => None,
            };
            (
                r.order_id,
                OrderTax {
                    rate_id: r.tax_rate_id,
                    name: r.name,
                    label: r.label,
                    source,
                    prices_include: r.prices_include,
                    shipping_taxed: r.shipping_taxed,
                    round_each: r.round_each,
                    country: r.country,
                    region: r.region,
                    postal_code: r.postal_code,
                    total_rate: parts.iter().map(|p| p.rate).sum::<Decimal>().normalize(),
                    parts,
                    shipping_net: r.shipping_net,
                    shipping_tax: r.shipping_tax,
                    untaxed_reason: r.untaxed_reason,
                    untaxed_note: r.untaxed_note,
                    seller_tax_id: r.seller_tax_id,
                    changed_by_hand: r.changed_by_hand,
                },
            )
        })
        .collect()
}

/// An order's tax as it's saved.
struct Saved {
    mode: TaxMode,
    tax: Decimal,
    details: Option<OrderTax>,
}

async fn saved(tx: &mut Tx, me: Uuid, id: Uuid) -> AppResult<Saved> {
    #[derive(sqlx::FromRow)]
    struct Row {
        tax_mode: Option<TaxMode>,
        #[sqlx(try_from = "Dec")]
        tax: Decimal,
    }
    let row: Option<Row> = tx
        .opt(
            q("SELECT tax_mode, tax FROM orders WHERE id = $1 AND owner_id = $2")
                .bind(id)
                .bind(me),
        )
        .await?;
    let Some(row) = row else {
        return Err(AppError::NotFound("order"));
    };
    let rows: Vec<TaxRow> = tx.all(q(TAX_ROWS).bind(me).bind(Some(id))).await?;
    let parts: Vec<TaxPartRow> = tx.all(q(TAX_PART_ROWS).bind(me).bind(Some(id))).await?;
    Ok(Saved {
        mode: row.tax_mode.unwrap_or_default(),
        tax: row.tax,
        details: assemble(rows, parts).remove(&id),
    })
}

/// Whether the shop works tax out, and its tax ID.
pub(super) async fn shop_tax(tx: &mut Tx, me: Uuid) -> AppResult<(bool, Option<String>)> {
    #[derive(sqlx::FromRow)]
    struct Row {
        tax_enabled: Option<bool>,
        tax_id: Option<String>,
    }
    let row: Option<Row> = tx
        .opt(q("SELECT tax_enabled, tax_id FROM user_settings WHERE user_id = $1").bind(me))
        .await?;
    Ok(row
        .map(|r| (r.tax_enabled.unwrap_or(false), r.tax_id))
        .unwrap_or((false, None)))
}

fn turned_off() -> AppError {
    AppError::BadRequest(
        "Turn on tax in Settings › Shop › Tax to work it out from a rate, or type the tax.".into(),
    )
}

/// Works out the tax of an order being saved (`existing`, unless it's
/// new) or previewed: by how `input` sets it, or else as it was set.
#[allow(clippy::too_many_arguments)]
pub(super) async fn work_out(
    tx: &mut Tx,
    me: Uuid,
    existing: Option<Uuid>,
    input: &NewOrder,
    lines: &[TaxLine],
    discount: Decimal,
    shipping: Decimal,
    currency: &str,
    place: Option<&Place>,
) -> AppResult<Worked> {
    let prev = match existing {
        Some(id) => Some(saved(tx, me, id).await?),
        None => None,
    };
    let (enabled, seller_tax_id) = shop_tax(tx, me).await?;
    let typed = money(input.tax.unwrap_or_default(), "tax")?;
    // Left out, the order keeps how its tax was set, unless another amount
    // is typed over it.
    let choice = match &input.tax_details {
        Some(c) => c.clone(),
        None => match &prev {
            Some(p) if p.mode == TaxMode::Rate && input.tax.is_none_or(|t| t == p.tax) => {
                TaxChoice {
                    mode: TaxMode::Rate,
                    ..TaxChoice::default()
                }
            }
            Some(p) if p.mode == TaxMode::Untaxed && typed.is_zero() => TaxChoice {
                mode: TaxMode::Untaxed,
                untaxed_reason: p.details.as_ref().and_then(|d| d.untaxed_reason),
                untaxed_note: p.details.as_ref().and_then(|d| d.untaxed_note.clone()),
                ..TaxChoice::default()
            },
            _ => TaxChoice::default(),
        },
    };
    let prev_mode = prev.as_ref().map(|p| p.mode);
    // The rate the order had, to go back to.
    let prev_copy = prev.and_then(|p| p.details).filter(|d| d.source.is_some());
    let subtotal: Decimal = lines
        .iter()
        .map(|l| Decimal::from(l.quantity) * l.unit_price)
        .sum();

    match choice.mode {
        TaxMode::Manual => Ok(Worked {
            mode: TaxMode::Manual,
            tax: typed,
            included: Decimal::ZERO,
            details: prev_copy.map(|d| OrderTax {
                changed_by_hand: true,
                ..d
            }),
            shares: None,
        }),
        TaxMode::Untaxed => {
            if !enabled && prev_mode != Some(TaxMode::Untaxed) {
                return Err(turned_off());
            }
            let Some(reason) = choice.untaxed_reason else {
                return Err(AppError::BadRequest("Say why the order has no tax.".into()));
            };
            let note = text(choice.untaxed_note.as_deref(), "the reason's note", 500)?;
            if reason == UntaxedReason::Other && note.is_none() {
                return Err(AppError::BadRequest(
                    "Say in the note why the order has no tax.".into(),
                ));
            }
            if discount > subtotal + shipping {
                return Err(too_much_off());
            }
            let place = place.cloned().unwrap_or_default();
            Ok(Worked {
                mode: TaxMode::Untaxed,
                tax: Decimal::ZERO,
                included: Decimal::ZERO,
                details: Some(OrderTax {
                    rate_id: None,
                    name: "No tax".into(),
                    label: "Tax".into(),
                    source: None,
                    prices_include: false,
                    shipping_taxed: false,
                    round_each: false,
                    country: place.country,
                    region: place.region,
                    postal_code: place.postal_code,
                    parts: vec![],
                    total_rate: Decimal::ZERO,
                    shipping_net: None,
                    shipping_tax: None,
                    untaxed_reason: Some(reason),
                    untaxed_note: note,
                    seller_tax_id,
                    changed_by_hand: false,
                }),
                shares: None,
            })
        }
        TaxMode::Rate => {
            // The rate to copy: a saved one picked now, one typed for the
            // order, or the order's own copy.
            let mut copy = if let Some(id) = choice.rate_id {
                if !enabled {
                    return Err(turned_off());
                }
                let rate = rates(tx, me, Some(id))
                    .await?
                    .pop()
                    .ok_or_else(|| AppError::BadRequest("no such tax rate".into()))?;
                if rate.archived_at.is_some() {
                    return Err(AppError::BadRequest(format!(
                        "{} is archived. Unarchive it in Settings › Shop › Tax to use it.",
                        rate.name
                    )));
                }
                copy_of(&rate)
            } else if let Some(parts) = &choice.parts {
                if !enabled {
                    return Err(turned_off());
                }
                OrderTax {
                    rate_id: None,
                    name: "Rate for this order".into(),
                    label: "Tax".into(),
                    source: Some(TaxRateSource::Typed),
                    prices_include: false,
                    shipping_taxed: false,
                    round_each: false,
                    country: None,
                    region: None,
                    postal_code: None,
                    total_rate: Decimal::ZERO,
                    parts: parts
                        .iter()
                        .map(|p| {
                            Ok(OrderTaxPart {
                                name: text(Some(&p.name), "a part's name", 40)?.ok_or_else(
                                    || AppError::BadRequest("each part needs a name".into()),
                                )?,
                                rate: p.rate,
                                taxable_amount: Decimal::ZERO,
                                tax_amount: Decimal::ZERO,
                            })
                        })
                        .collect::<AppResult<_>>()?,
                    shipping_net: None,
                    shipping_tax: None,
                    untaxed_reason: None,
                    untaxed_note: None,
                    seller_tax_id: None,
                    changed_by_hand: false,
                }
            } else if let Some(d) = prev_copy {
                d
            } else {
                return Err(AppError::BadRequest(
                    "Choose a tax rate for the order, or type its tax.".into(),
                ));
            };
            if let Some(n) = text(choice.name.as_deref(), "the rate's name", 100)? {
                copy.name = n;
            }
            if let Some(l) = text(choice.label.as_deref(), "what invoices call the tax", 40)? {
                copy.label = l;
            }
            copy.prices_include = choice.prices_include.unwrap_or(copy.prices_include);
            copy.shipping_taxed = choice.shipping_taxed.unwrap_or(copy.shipping_taxed);
            copy.round_each = choice.round_each.unwrap_or(copy.round_each);
            if discount > subtotal + shipping {
                return Err(too_much_off());
            }
            let rate = tax::Rate {
                parts: copy.parts.iter().map(|p| p.rate).collect(),
                prices_include: copy.prices_include,
                shipping_taxed: copy.shipping_taxed,
                round_each: copy.round_each,
            };
            let order = tax::Order {
                lines: lines
                    .iter()
                    .map(|l| tax::Line {
                        quantity: Decimal::from(l.quantity),
                        unit_price: l.unit_price,
                        taxable: l.taxable,
                    })
                    .collect(),
                discount,
                shipping,
                places: tax::places(currency),
            };
            let t = tax::calculate(&order, &rate)?;
            for (part, amount) in copy.parts.iter_mut().zip(&t.parts) {
                part.rate = part.rate.normalize();
                part.taxable_amount = t.taxable;
                part.tax_amount = *amount;
            }
            copy.total_rate = rate.parts.iter().sum::<Decimal>().normalize();
            copy.shipping_net = Some(shipping - t.shipping_discount);
            copy.shipping_tax = Some(t.shipping_tax);
            copy.changed_by_hand = false;
            copy.untaxed_reason = None;
            copy.untaxed_note = None;
            copy.seller_tax_id = seller_tax_id;
            if let Some(p) = place {
                copy.country = p.country.clone();
                copy.region = p.region.clone();
                copy.postal_code = p.postal_code.clone();
            } else {
                copy.country = None;
                copy.region = None;
                copy.postal_code = None;
            }
            Ok(Worked {
                mode: TaxMode::Rate,
                tax: t.added,
                included: t.included,
                details: Some(copy),
                shares: Some((t.line_discounts, t.line_taxes)),
            })
        }
    }
}

fn too_much_off() -> AppError {
    AppError::BadRequest("The discount is more than the order comes to, with shipping.".into())
}

/// A saved rate as an order copies it.
fn copy_of(r: &TaxRate) -> OrderTax {
    OrderTax {
        rate_id: Some(r.id),
        name: r.name.clone(),
        label: r.label.clone(),
        source: Some(TaxRateSource::Saved),
        prices_include: r.prices_include,
        shipping_taxed: r.shipping_taxed,
        round_each: r.round_each,
        country: None,
        region: None,
        postal_code: None,
        parts: r
            .parts
            .iter()
            .map(|p| OrderTaxPart {
                name: p.name.clone(),
                rate: p.rate,
                taxable_amount: Decimal::ZERO,
                tax_amount: Decimal::ZERO,
            })
            .collect(),
        total_rate: r.total,
        shipping_net: None,
        shipping_tax: None,
        untaxed_reason: None,
        untaxed_note: None,
        seller_tax_id: None,
        changed_by_hand: false,
    }
}

/// Keeps what `work_out` came to with order `id`, whose items, in order,
/// are `items` (their ids, and whether each is taxed).
pub(super) async fn keep(
    tx: &mut Tx,
    id: Uuid,
    w: &Worked,
    items: &[(Uuid, bool)],
    at: DateTime<Utc>,
) -> AppResult<()> {
    tx.run(
        q("UPDATE orders SET tax = $2, tax_included = $3, tax_mode = $4 WHERE id = $1")
            .bind(id)
            .bind(w.tax)
            .bind(w.included)
            .bind(w.mode),
    )
    .await?;
    for (n, (item, taxable)) in items.iter().enumerate() {
        let (share, item_tax) = match &w.shares {
            Some((d, t)) => (d.get(n).copied(), t.get(n).copied()),
            None => (None, None),
        };
        tx.run(
            q(
                "UPDATE order_items SET taxable = $2, discount_share = $3, tax_amount = $4 \
               WHERE id = $1",
            )
            .bind(*item)
            .bind(*taxable)
            .bind(share)
            .bind(item_tax),
        )
        .await?;
    }
    tx.run(q("DELETE FROM order_taxes WHERE order_id = $1").bind(id))
        .await?;
    let created: Option<DateTime<Utc>> = tx
        .scalar_opt(q("SELECT created_at FROM order_tax WHERE order_id = $1").bind(id))
        .await?;
    tx.run(q("DELETE FROM order_tax WHERE order_id = $1").bind(id))
        .await?;
    let Some(d) = &w.details else {
        return Ok(());
    };
    let source = match d.source {
        Some(TaxRateSource::Saved) => "saved",
        Some(TaxRateSource::Typed) => "typed",
        None => "none",
    };
    // A rate deleted since it was copied is no rate to point at.
    let rate_id = match d.rate_id {
        Some(r) => {
            tx.scalar_opt::<Uuid>(q("SELECT id FROM tax_rates WHERE id = $1").bind(r))
                .await?
        }
        None => None,
    };
    tx.run(
        q(r#"
        INSERT INTO order_tax (order_id, tax_rate_id, name, label, rate_source, prices_include,
                               shipping_taxed, round_each, country, region, postal_code,
                               shipping_net, shipping_tax, untaxed_reason, untaxed_note,
                               seller_tax_id, changed_by_hand, calculation_version,
                               created_at, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17,
                1, $18, $19)
        "#)
        .bind(id)
        .bind(rate_id)
        .bind(d.name.as_str())
        .bind(d.label.as_str())
        .bind(source)
        .bind(d.prices_include)
        .bind(d.shipping_taxed)
        .bind(d.round_each)
        .bind(d.country.as_deref())
        .bind(d.region.as_deref())
        .bind(d.postal_code.as_deref())
        .bind(d.shipping_net)
        .bind(d.shipping_tax)
        .bind(d.untaxed_reason)
        .bind(d.untaxed_note.as_deref())
        .bind(d.seller_tax_id.as_deref())
        .bind(d.changed_by_hand)
        .bind(created.unwrap_or(at))
        .bind(at),
    )
    .await?;
    for (n, p) in d.parts.iter().enumerate() {
        tx.run(
            q(
                "INSERT INTO order_taxes (id, order_id, name, rate, taxable_amount, tax_amount, \
               sort_order) VALUES ($1, $2, $3, $4, $5, $6, $7)",
            )
            .bind(new_id())
            .bind(id)
            .bind(p.name.as_str())
            .bind(p.rate)
            .bind(p.taxable_amount)
            .bind(p.tax_amount)
            .bind(n as i32),
        )
        .await?;
    }
    Ok(())
}

/// The saved rate that fits an order: the one for pickup, or for an address
/// the one with the longest postcode beginning, then a region, then a
/// country. Never one that doesn't cover it.
/// Who an order is for, as their tax sees them.
pub(super) struct Buyer {
    pub name: String,
    pub tax: CustomerTax,
}

/// The order's customer and their tax; None with no customer.
pub(super) async fn buyer(tx: &mut Tx, customer: Option<Uuid>) -> AppResult<Option<Buyer>> {
    let Some(id) = customer else { return Ok(None) };
    #[derive(sqlx::FromRow)]
    struct Row {
        name: String,
        tax_status: Option<CustomerTaxStatus>,
        exempt_reason: Option<ExemptReason>,
        exempt_region: Option<String>,
        exempt_certificate: Option<String>,
        exempt_until: Option<NaiveDate>,
    }
    let row: Option<Row> = tx
        .opt(
            q(
                "SELECT name, tax_status, exempt_reason, exempt_region, exempt_certificate, \
               exempt_until FROM customers WHERE id = $1",
            )
            .bind(id),
        )
        .await?;
    Ok(row.map(|r| Buyer {
        name: r.name,
        tax: CustomerTax {
            status: r.tax_status.unwrap_or_default(),
            exempt_reason: r.exempt_reason,
            exempt_region: r.exempt_region,
            exempt_certificate: r.exempt_certificate,
            exempt_until: r.exempt_until,
            tax_id: None,
        },
    }))
}

/// The tax to suggest for an order placed `on`: none for a customer who is
/// exempt there and then, or who accounts for the VAT themselves; else the
/// rate where it goes.
pub(super) fn suggest(
    all: &[TaxRate],
    delivery: DeliveryMethod,
    place: Option<&Place>,
    buyer: Option<&Buyer>,
    on: NaiveDate,
) -> TaxSuggestion {
    let mut warning = None;
    if let Some(b) = buyer {
        match b.tax.status {
            CustomerTaxStatus::ReverseCharge => {
                return TaxSuggestion {
                    untaxed_reason: Some(UntaxedReason::ReverseCharge),
                    ..TaxSuggestion::default()
                };
            }
            CustomerTaxStatus::Exempt => {
                // Where the sale is: the pickup rate's region, else where
                // it goes. Not known, the exemption counts.
                let region = if delivery == DeliveryMethod::Pickup {
                    all.iter()
                        .find(|r| r.archived_at.is_none() && r.is_home)
                        .and_then(|r| r.region.clone())
                } else {
                    place.and_then(|p| p.region.clone())
                };
                let there = match (b.tax.exempt_region.as_deref(), region.as_deref()) {
                    (Some(e), Some(g)) => e.trim().eq_ignore_ascii_case(g.trim()),
                    _ => true,
                };
                if there {
                    match b.tax.exempt_until {
                        Some(until) if until < on => {
                            warning = Some(format!(
                                "{}'s tax exemption ended on {}.",
                                b.name,
                                until.format("%b %-d, %Y")
                            ));
                        }
                        _ => {
                            let note = b
                                .tax
                                .exempt_certificate
                                .as_ref()
                                .map(|c| format!("Certificate {c}"));
                            let reason = match b.tax.exempt_reason {
                                Some(ExemptReason::Resale) => UntaxedReason::Resale,
                                Some(ExemptReason::Other) => UntaxedReason::Other,
                                _ => UntaxedReason::ExemptBuyer,
                            };
                            return TaxSuggestion {
                                untaxed_reason: Some(reason),
                                untaxed_note: note.or_else(|| {
                                    (reason == UntaxedReason::Other)
                                        .then(|| "Tax exempt customer".into())
                                }),
                                ..TaxSuggestion::default()
                            };
                        }
                    }
                }
            }
            CustomerTaxStatus::Taxable => {}
        }
    }
    TaxSuggestion {
        warning,
        ..by_place(all, delivery, place)
    }
}

/// The saved rate for where the order goes.
fn by_place(all: &[TaxRate], delivery: DeliveryMethod, place: Option<&Place>) -> TaxSuggestion {
    let live = || all.iter().filter(|r| r.archived_at.is_none());
    if delivery == DeliveryMethod::Pickup {
        return match live().find(|r| r.is_home) {
            Some(r) => TaxSuggestion {
                rate: Some(r.clone()),
                ..TaxSuggestion::default()
            },
            None => TaxSuggestion {
                message: Some(
                    "No saved rate is for pickup orders. Choose one, or mark one for pickup \
                     in Settings › Shop › Tax."
                        .into(),
                ),
                ..TaxSuggestion::default()
            },
        };
    }
    let Some(place) = place else {
        return TaxSuggestion {
            message: Some("Add the customer's address to suggest a rate.".into()),
            ..TaxSuggestion::default()
        };
    };
    let squash = |v: &str| v.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    let postal = place
        .postal_code
        .as_deref()
        .map(|p| squash(p).to_uppercase());
    let same = |a: &Option<String>, b: &str| {
        a.as_deref()
            .is_some_and(|a| a.eq_ignore_ascii_case(b.trim()))
    };
    let mut scored: Vec<((usize, bool, bool), &TaxRate)> = vec![];
    for r in live() {
        if r.country.is_none() && r.region.is_none() && r.postal_prefixes.is_empty() {
            continue;
        }
        if r.country
            .as_deref()
            .is_some_and(|c| !same(&place.country, c))
        {
            continue;
        }
        if r.region.as_deref().is_some_and(|g| !same(&place.region, g)) {
            continue;
        }
        let prefix = if r.postal_prefixes.is_empty() {
            0
        } else {
            match r
                .postal_prefixes
                .iter()
                .map(|p| squash(p).to_uppercase())
                .filter(|p| postal.as_deref().is_some_and(|c| c.starts_with(p.as_str())))
                .map(|p| p.len())
                .max()
            {
                Some(n) => n,
                None => continue,
            }
        };
        scored.push(((prefix, r.region.is_some(), r.country.is_some()), r));
    }
    let Some(best) = scored.iter().map(|(s, _)| *s).max() else {
        let at = place
            .region
            .clone()
            .or_else(|| place.country.clone())
            .unwrap_or_else(|| "this address".into());
        return TaxSuggestion {
            message: Some(format!(
                "No saved rate covers {at}. Add one, or choose why there is no tax."
            )),
            ..TaxSuggestion::default()
        };
    };
    let mut top: Vec<TaxRate> = scored
        .into_iter()
        .filter(|(s, _)| *s == best)
        .map(|(_, r)| r.clone())
        .collect();
    if top.len() == 1 {
        TaxSuggestion {
            rate: top.pop(),
            ..TaxSuggestion::default()
        }
    } else {
        TaxSuggestion {
            message: Some(format!(
                "{} saved rates fit this address as well as each other. Choose one.",
                top.len()
            )),
            ties: top,
            ..TaxSuggestion::default()
        }
    }
}

/// The shop's rates, for a suggestion.
pub(super) async fn all_rates(tx: &mut Tx, me: Uuid) -> AppResult<Vec<TaxRate>> {
    rates(tx, me, None).await
}

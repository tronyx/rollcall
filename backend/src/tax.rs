//! Working out an order's tax from a rate: the sums only, with nothing read
//! from or written to the database. Amounts are exact decimals, rounded to
//! the currency's smallest unit with an exact half going up, and every split
//! (a discount over the items, a tax over its parts and lines) adds back up
//! to the amount split, to the cent.
//!
//! `tax` on an order keeps meaning tax added on top of the prices. Tax
//! already inside the prices comes out as `included`, so the order's total
//! stays `items - discount + shipping + tax` either way.

use rust_decimal::{Decimal, RoundingStrategy};

use crate::error::{AppError, AppResult};

/// The most parts a rate has, such as a state, a county, a city and a
/// transit district.
pub const MOST_PARTS: usize = 8;

/// One item of an order.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub quantity: Decimal,
    pub unit_price: Decimal,
    /// Whether tax applies to it at all.
    pub taxable: bool,
}

/// A tax rate, as copied onto an order.
#[derive(Debug, Clone, PartialEq)]
pub struct Rate {
    /// Each part's percent, such as 6.25, 1 and 1 for a state, a city and a
    /// transit district. One part at the least.
    pub parts: Vec<Decimal>,
    /// The prices have the tax in them already, as VAT prices usually do.
    pub prices_include: bool,
    /// Shipping is taxed along with the items.
    pub shipping_taxed: bool,
    /// Each part is a tax of its own, rounded by itself (Canada's GST and
    /// Quebec's QST). Otherwise the parts are added up and rounded once.
    pub round_each: bool,
}

/// What the tax is worked out on.
#[derive(Debug, Clone, PartialEq)]
pub struct Order {
    pub lines: Vec<Line>,
    /// Off the items first, then off shipping.
    pub discount: Decimal,
    pub shipping: Decimal,
    /// Decimal places of the currency: 2, or 0 for yen and the like.
    pub places: u32,
}

/// The tax on an order, and how it's made up.
#[derive(Debug, Clone, PartialEq)]
pub struct Tax {
    /// The items before the discount.
    pub subtotal: Decimal,
    /// Each line's share of the discount.
    pub line_discounts: Vec<Decimal>,
    /// The part of the discount that came off shipping.
    pub shipping_discount: Decimal,
    /// What the tax was worked out on: the taxable lines after the discount,
    /// and shipping when it's taxed.
    pub taxable: Decimal,
    /// The whole tax, added on top or included.
    pub tax: Decimal,
    /// The tax of each of the rate's parts, in the rate's order.
    pub parts: Vec<Decimal>,
    /// Each line's share of the tax: nothing on an untaxed line.
    pub line_taxes: Vec<Decimal>,
    /// Shipping's share of the tax.
    pub shipping_tax: Decimal,
    /// The order's `tax`: tax added on top of the prices.
    pub added: Decimal,
    /// Tax inside the prices.
    pub included: Decimal,
    /// Items - discount + shipping + added tax.
    pub total: Decimal,
    /// The total without any tax, added or included.
    pub before_tax: Decimal,
}

/// Decimal places of a currency's smallest unit: 0 for those without cents,
/// 2 for the rest. Orders keep two places, so a currency with three (such
/// as the Kuwaiti dinar) is worked out to two.
pub fn places(currency: &str) -> u32 {
    const WHOLE: [&str; 17] = [
        "BIF", "CLP", "DJF", "GNF", "ISK", "JPY", "KMF", "KRW", "PYG", "RWF", "UGX", "UYI", "VND",
        "VUV", "XAF", "XOF", "XPF",
    ];
    if WHOLE
        .iter()
        .any(|c| c.eq_ignore_ascii_case(currency.trim()))
    {
        0
    } else {
        2
    }
}

/// `v` rounded to `places`, with an exact half going up (away from zero).
pub fn half_up(v: Decimal, places: u32) -> Decimal {
    v.round_dp_with_strategy(places, RoundingStrategy::MidpointAwayFromZero)
}

/// `v` as a whole number of units of `places` decimal places.
fn units(mut v: Decimal, places: u32) -> i128 {
    v.rescale(places);
    v.mantissa()
}

/// `total` split by `weights`, in units of `places`: each gets its whole
/// units of `total x weight / all weights`, and the units left over go to
/// the largest fractions left, the first on a tie. They add up to `total`.
/// With no weight at all, each gets nothing. Weights are never negative.
pub fn share(total: Decimal, weights: &[Decimal], places: u32) -> Vec<Decimal> {
    let scale = weights.iter().map(|w| w.scale()).max().unwrap_or(0);
    let w: Vec<i128> = weights.iter().map(|&x| units(x, scale)).collect();
    let all: i128 = w.iter().sum();
    if all <= 0 {
        return vec![Decimal::ZERO; weights.len()];
    }
    let t = units(half_up(total, places), places);
    let mut got: Vec<i128> = w.iter().map(|x| t * x / all).collect();
    let mut by_fraction: Vec<usize> = (0..w.len()).collect();
    // A stable sort, so a tie keeps the first first.
    by_fraction.sort_by_key(|&i| std::cmp::Reverse(t * w[i] % all));
    let left = t - got.iter().sum::<i128>();
    for &i in by_fraction.iter().take(left.max(0) as usize) {
        got[i] += 1;
    }
    got.into_iter()
        .map(|g| Decimal::from_i128_with_scale(g, places))
        .collect()
}

fn refuse<T>(why: &str) -> AppResult<T> {
    Err(AppError::BadRequest(why.into()))
}

/// Refuses a rate without one to eight parts, each from 0 to 100% with
/// six decimals at most.
pub fn check_parts(parts: &[Decimal]) -> AppResult<()> {
    if parts.is_empty() || parts.len() > MOST_PARTS {
        return refuse("A tax rate has one to eight parts.");
    }
    if parts
        .iter()
        .any(|&x| x < Decimal::ZERO || x > Decimal::ONE_HUNDRED || x.normalize().scale() > 6)
    {
        return refuse(
            "Each part of a tax rate is from 0 to 100 percent, with six decimals at most.",
        );
    }
    Ok(())
}

/// The tax on `order` at `rate`.
pub fn calculate(order: &Order, rate: &Rate) -> AppResult<Tax> {
    let hundred = Decimal::ONE_HUNDRED;
    check_parts(&rate.parts)?;
    let p = order.places.min(2);
    if order.discount < Decimal::ZERO
        || order.shipping < Decimal::ZERO
        || order
            .lines
            .iter()
            .any(|l| l.quantity < Decimal::ZERO || l.unit_price < Decimal::ZERO)
    {
        return refuse("Amounts for tax can't be below nothing.");
    }

    let gross: Vec<Decimal> = order
        .lines
        .iter()
        .map(|l| half_up(l.quantity * l.unit_price, p))
        .collect();
    let subtotal: Decimal = gross.iter().sum();
    let discount = half_up(order.discount, p);
    let shipping = half_up(order.shipping, p);
    if discount > subtotal + shipping {
        return refuse("The discount is more than the items and shipping come to.");
    }
    // Off the items first, then off shipping.
    let items_discount = discount.min(subtotal);
    let shipping_discount = discount - items_discount;
    let line_discounts = share(items_discount, &gross, p);
    let shipping_net = shipping - shipping_discount;

    let mut weights: Vec<Decimal> = order
        .lines
        .iter()
        .zip(&gross)
        .zip(&line_discounts)
        .map(|((l, g), d)| if l.taxable { g - d } else { Decimal::ZERO })
        .collect();
    weights.push(if rate.shipping_taxed {
        shipping_net
    } else {
        Decimal::ZERO
    });
    let taxable: Decimal = weights.iter().sum();

    let all: Decimal = rate.parts.iter().sum();
    let on = |percent: Decimal| {
        if rate.prices_include {
            taxable * percent / (hundred + all)
        } else {
            taxable * percent / hundred
        }
    };
    let (tax, parts) = if rate.round_each {
        let parts: Vec<Decimal> = rate.parts.iter().map(|&x| half_up(on(x), p)).collect();
        (parts.iter().sum(), parts)
    } else {
        let tax = half_up(on(all), p);
        (tax, share(tax, &rate.parts, p))
    };

    let mut line_taxes = share(tax, &weights, p);
    let shipping_tax = line_taxes.pop().unwrap_or_default();
    let (added, included) = if rate.prices_include {
        (Decimal::ZERO, tax)
    } else {
        (tax, Decimal::ZERO)
    };
    let total = subtotal - discount + shipping + added;
    Ok(Tax {
        subtotal,
        line_discounts,
        shipping_discount,
        taxable,
        tax,
        parts,
        line_taxes,
        shipping_tax,
        added,
        included,
        total,
        before_tax: total - added - included,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    fn line(quantity: Decimal, unit_price: Decimal) -> Line {
        Line {
            quantity,
            unit_price,
            taxable: true,
        }
    }

    fn rate(parts: &[Decimal]) -> Rate {
        Rate {
            parts: parts.to_vec(),
            prices_include: false,
            shipping_taxed: true,
            round_each: false,
        }
    }

    fn order(lines: Vec<Line>, discount: Decimal, shipping: Decimal) -> Order {
        Order {
            lines,
            discount,
            shipping,
            places: 2,
        }
    }

    /// The report's first example: a Texas seller, 8.25% in three parts.
    fn austin() -> (Order, Rate) {
        (
            order(
                vec![line(dec!(2), dec!(18.00)), line(dec!(1), dec!(24.95))],
                dec!(5.00),
                dec!(8.50),
            ),
            rate(&[dec!(6.25), dec!(1), dec!(1)]),
        )
    }

    #[test]
    fn an_exact_half_cent_goes_up() {
        assert_eq!(half_up(dec!(0.125), 2), dec!(0.13));
        assert_eq!(half_up(dec!(0.124999), 2), dec!(0.12));
        assert_eq!(half_up(dec!(5.317125), 2), dec!(5.32));
        assert_eq!(half_up(dec!(98.5), 0), dec!(99));
    }

    #[test]
    fn a_share_gives_the_cents_left_to_the_largest_fractions() {
        assert_eq!(
            share(dec!(5.00), &[dec!(36.00), dec!(24.95)], 2),
            [dec!(2.95), dec!(2.05)]
        );
        // A tie goes to the first.
        assert_eq!(
            share(dec!(0.01), &[dec!(1), dec!(1)], 2),
            [dec!(0.01), dec!(0)]
        );
        assert_eq!(
            share(dec!(5.32), &[dec!(6.25), dec!(1), dec!(1)], 2),
            [dec!(4.03), dec!(0.65), dec!(0.64)]
        );
        // Nothing to share by.
        assert_eq!(
            share(dec!(3.00), &[dec!(0), dec!(0)], 2),
            [dec!(0), dec!(0)]
        );
        assert_eq!(share(dec!(7), &[dec!(1), dec!(1)], 0), [dec!(4), dec!(3)]);
    }

    #[test]
    fn currencies_without_cents_have_no_places() {
        assert_eq!(places("JPY"), 0);
        assert_eq!(places("krw"), 0);
        assert_eq!(places("USD"), 2);
        assert_eq!(places("GBP"), 2);
        assert_eq!(places("KWD"), 2);
    }

    #[test]
    fn us_sales_tax_on_items_and_shipping_after_a_discount() {
        let (o, r) = austin();
        let t = calculate(&o, &r).unwrap();
        assert_eq!(t.subtotal, dec!(60.95));
        assert_eq!(t.line_discounts, [dec!(2.95), dec!(2.05)]);
        assert_eq!(t.shipping_discount, dec!(0));
        assert_eq!(t.taxable, dec!(64.45));
        assert_eq!(t.tax, dec!(5.32));
        assert_eq!(t.parts, [dec!(4.03), dec!(0.65), dec!(0.64)]);
        assert_eq!(t.line_taxes, [dec!(2.73), dec!(1.89)]);
        assert_eq!(t.shipping_tax, dec!(0.70));
        assert_eq!((t.added, t.included), (dec!(5.32), dec!(0)));
        assert_eq!(t.total, dec!(69.77));
        assert_eq!(t.before_tax, dec!(64.45));
    }

    #[test]
    fn untaxed_shipping_is_left_out() {
        let (o, mut r) = austin();
        r.shipping_taxed = false;
        let t = calculate(&o, &r).unwrap();
        assert_eq!(t.taxable, dec!(55.95));
        assert_eq!(t.tax, dec!(4.62));
        assert_eq!(t.shipping_tax, dec!(0));
        assert_eq!(t.total, dec!(69.07));
    }

    #[test]
    fn uk_vat_inside_the_prices() {
        let o = order(vec![line(dec!(3), dec!(12.00))], dec!(3.60), dec!(3.95));
        let r = Rate {
            prices_include: true,
            ..rate(&[dec!(20)])
        };
        let t = calculate(&o, &r).unwrap();
        assert_eq!(t.taxable, dec!(36.35));
        assert_eq!(t.tax, dec!(6.06));
        assert_eq!(t.line_taxes, [dec!(5.40)]);
        assert_eq!(t.shipping_tax, dec!(0.66));
        // Never added again: the total is what the customer was shown.
        assert_eq!((t.added, t.included), (dec!(0), dec!(6.06)));
        assert_eq!(t.total, dec!(36.35));
        assert_eq!(t.before_tax, dec!(30.29));
    }

    #[test]
    fn gst_and_qst_are_each_rounded_alone() {
        let o = order(vec![line(dec!(1), dec!(10.10))], dec!(0), dec!(0));
        let apart = Rate {
            round_each: true,
            ..rate(&[dec!(5), dec!(9.975)])
        };
        let t = calculate(&o, &apart).unwrap();
        assert_eq!(t.parts, [dec!(0.51), dec!(1.01)]);
        assert_eq!(t.tax, dec!(1.52));
        // Added up first, it rounds to a cent less.
        let together = rate(&[dec!(5), dec!(9.975)]);
        assert_eq!(calculate(&o, &together).unwrap().tax, dec!(1.51));
    }

    #[test]
    fn many_lines_are_rounded_once_for_the_order() {
        // Shopify's own example: per line it came to 113.40.
        let o = order(vec![line(dec!(1), dec!(14.99)); 42], dec!(0), dec!(0));
        let t = calculate(&o, &rate(&[dec!(18)])).unwrap();
        assert_eq!(t.tax, dec!(113.32));
        assert_eq!(t.line_taxes.iter().sum::<Decimal>(), dec!(113.32));
    }

    #[test]
    fn untaxed_items_get_no_tax() {
        let mut o = order(
            vec![line(dec!(1), dec!(20)), line(dec!(1), dec!(10))],
            dec!(0),
            dec!(0),
        );
        o.lines[1].taxable = false;
        let t = calculate(&o, &rate(&[dec!(10)])).unwrap();
        assert_eq!(t.taxable, dec!(20));
        assert_eq!(t.line_taxes, [dec!(2.00), dec!(0)]);
        assert_eq!(t.total, dec!(32.00));
        // None taxed, and shipping not either.
        o.lines[0].taxable = false;
        let t = calculate(
            &o,
            &Rate {
                shipping_taxed: false,
                ..rate(&[dec!(10)])
            },
        )
        .unwrap();
        assert_eq!((t.taxable, t.tax), (dec!(0), dec!(0)));
    }

    #[test]
    fn a_nought_rate_comes_to_nothing() {
        let (o, _) = austin();
        let t = calculate(&o, &rate(&[dec!(0)])).unwrap();
        assert_eq!(t.tax, dec!(0));
        assert_eq!(t.total, dec!(64.45));
    }

    #[test]
    fn a_discount_past_the_items_comes_off_shipping() {
        let o = order(vec![line(dec!(1), dec!(10))], dec!(12), dec!(5));
        let t = calculate(&o, &rate(&[dec!(10)])).unwrap();
        assert_eq!(t.line_discounts, [dec!(10)]);
        assert_eq!(t.shipping_discount, dec!(2));
        assert_eq!(t.taxable, dec!(3));
        assert_eq!(t.tax, dec!(0.30));
        assert_eq!(t.total, dec!(3.30));
        // The whole order free: no tax either.
        let free = order(vec![line(dec!(1), dec!(10))], dec!(15), dec!(5));
        let t = calculate(&free, &rate(&[dec!(10)])).unwrap();
        assert_eq!((t.tax, t.total), (dec!(0), dec!(0)));
    }

    #[test]
    fn a_discount_can_t_be_more_than_the_order() {
        let o = order(vec![line(dec!(1), dec!(10))], dec!(15.01), dec!(5));
        assert!(matches!(
            calculate(&o, &rate(&[dec!(10)])),
            Err(AppError::BadRequest(_))
        ));
    }

    #[test]
    fn a_rate_has_one_to_eight_parts_of_up_to_a_hundred_percent() {
        let (o, _) = austin();
        let eight = rate(&[dec!(1); MOST_PARTS]);
        assert_eq!(calculate(&o, &eight).unwrap().parts.len(), MOST_PARTS);
        for bad in [
            rate(&[]),
            rate(&[dec!(1); MOST_PARTS + 1]),
            rate(&[dec!(100.000001)]),
            rate(&[dec!(-1)]),
            rate(&[dec!(1.0000001)]),
        ] {
            assert!(
                matches!(calculate(&o, &bad), Err(AppError::BadRequest(_))),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn negative_amounts_are_refused() {
        let (mut o, r) = austin();
        o.shipping = dec!(-1);
        assert!(calculate(&o, &r).is_err());
        let (mut o, r) = austin();
        o.lines[0].quantity = dec!(-1);
        assert!(calculate(&o, &r).is_err());
    }

    #[test]
    fn yen_tax_is_in_whole_yen() {
        let o = Order {
            places: 0,
            ..order(vec![line(dec!(1), dec!(1234))], dec!(0), dec!(0))
        };
        let t = calculate(&o, &rate(&[dec!(8)])).unwrap();
        assert_eq!(t.tax, dec!(99));
        assert_eq!(t.total, dec!(1333));
    }

    #[test]
    fn large_orders_add_up() {
        let o = order(
            vec![line(dec!(1000), dec!(99999.99)); 200],
            dec!(0.03),
            dec!(999.99),
        );
        let t = calculate(&o, &rate(&[dec!(6.25), dec!(2.25), dec!(0.5)])).unwrap();
        assert_eq!(t.subtotal, dec!(19999998000));
        assert_eq!(t.parts.iter().sum::<Decimal>(), t.tax);
        assert_eq!(t.line_taxes.iter().sum::<Decimal>() + t.shipping_tax, t.tax);
        assert_eq!(t.line_discounts.iter().sum::<Decimal>(), dec!(0.03));
    }

    /// A small, fixed source of numbers, so the orders below are the same on
    /// every run.
    struct Numbers(u64);
    impl Numbers {
        fn next(&mut self, below: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % below
        }
        fn money(&mut self, below_cents: u64) -> Decimal {
            Decimal::new(self.next(below_cents) as i64, 2)
        }
    }

    #[test]
    fn made_up_orders_always_add_up() {
        let mut n = Numbers(0x2545_F491_4F6C_DD1D);
        for _ in 0..2000 {
            let lines: Vec<Line> = (0..1 + n.next(12))
                .map(|_| Line {
                    quantity: Decimal::from(1 + n.next(9)),
                    unit_price: n.money(50_000),
                    taxable: n.next(4) != 0,
                })
                .collect();
            let shipping = n.money(2_000);
            let subtotal: Decimal = lines.iter().map(|l| l.quantity * l.unit_price).sum();
            let discount = half_up(
                (subtotal + shipping) * Decimal::from(n.next(120)) / dec!(100),
                2,
            )
            .min(subtotal + shipping);
            let parts: Vec<Decimal> = (0..1 + n.next(4))
                .map(|_| Decimal::new(n.next(12_000_000) as i64, 6))
                .collect();
            let r = Rate {
                parts,
                prices_include: n.next(2) == 0,
                shipping_taxed: n.next(2) == 0,
                round_each: n.next(3) == 0,
            };
            let o = order(lines, discount, shipping);
            let t = calculate(&o, &r).unwrap();

            assert_eq!(t.parts.iter().sum::<Decimal>(), t.tax, "{o:?} {r:?}");
            assert_eq!(
                t.line_taxes.iter().sum::<Decimal>() + t.shipping_tax,
                t.tax,
                "{o:?} {r:?}"
            );
            assert_eq!(
                t.line_discounts.iter().sum::<Decimal>() + t.shipping_discount,
                discount
            );
            assert_eq!(t.total, subtotal - discount + shipping + t.added);
            assert_eq!(t.before_tax, t.total - t.added - t.included);
            assert!(t.tax >= Decimal::ZERO && t.tax <= t.taxable.max(Decimal::ZERO));
            for (i, l) in o.lines.iter().enumerate() {
                let net = l.quantity * l.unit_price - t.line_discounts[i];
                assert!(t.line_discounts[i] >= Decimal::ZERO && net >= Decimal::ZERO);
                assert!(t.line_taxes[i] >= Decimal::ZERO && t.line_taxes[i] <= net);
                if !l.taxable {
                    assert_eq!(t.line_taxes[i], Decimal::ZERO);
                }
            }

            // The lines in another order come to the same tax.
            let mut turned = o.clone();
            turned.lines.reverse();
            assert_eq!(calculate(&turned, &r).unwrap().tax, t.tax);

            // A price with the tax in it, worked back, is within a cent of the
            // tax added on top of the price without it.
            if !r.round_each && r.parts.len() == 1 {
                let net = order(vec![line(dec!(1), t.before_tax)], dec!(0), dec!(0));
                let on_top = calculate(
                    &net,
                    &Rate {
                        prices_include: false,
                        shipping_taxed: true,
                        ..r.clone()
                    },
                )
                .unwrap();
                let gross = order(vec![line(dec!(1), on_top.total)], dec!(0), dec!(0));
                let inside = calculate(
                    &gross,
                    &Rate {
                        prices_include: true,
                        shipping_taxed: true,
                        ..r.clone()
                    },
                )
                .unwrap();
                assert!((on_top.tax - inside.tax).abs() <= dec!(0.01), "{o:?} {r:?}");
            }
        }
    }
}

//! The order list by tab, sort, search and page, what the board counts, and
//! the items sold before.
//!
//! Which orders a list shows is worked out from a few columns of every
//! order; only the orders on the page are then read in full.

use super::*;
use crate::{
    models::{ItemSuggestion, OrderBoard, OrderBoardQuery, OrderSort, OrderView, OrderViewCounts},
    repo::page::{self, Page},
};
use rust_decimal::prelude::ToPrimitive;

/// The most orders one page returns.
const MAX_PAGE: i64 = 500;
/// How many a page holds when a cursor comes without a limit.
const DEFAULT_PAGE: i64 = 50;
/// Past this many orders, it's one read of them all rather than a list of ids.
const MOST_IDS: usize = 500;
/// The most items suggested.
const MAX_SUGGESTIONS: usize = 1000;

/// The statuses in a `status=a,b` filter; None for every status.
fn statuses(raw: Option<&str>) -> AppResult<Option<Vec<OrderStatus>>> {
    let wanted: Vec<&str> = raw
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if wanted.is_empty() {
        return Ok(None);
    }
    wanted
        .into_iter()
        .map(|s| s.parse::<OrderStatus>().map_err(AppError::BadRequest))
        .collect::<AppResult<Vec<_>>>()
        .map(Some)
}

/// What a list needs to know of an order to pick, sort and count it.
#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    number: i32,
    status: OrderStatus,
    customer_name: Option<String>,
    customer_kind: Option<CustomerKind>,
    customer_company: Option<String>,
    customer_details: Option<String>,
    source: Option<String>,
    external_ref: Option<String>,
    notes: Option<String>,
    tracking: Option<String>,
    due_date: Option<NaiveDate>,
    payment_due_on: Option<NaiveDate>,
    paid_at: Option<DateTime<Utc>>,
    currency: String,
    ordered_on: Option<NaiveDate>,
    created_at: DateTime<Utc>,
    archived_at: Option<DateTime<Utc>>,
    #[sqlx(try_from = "OptDec")]
    items: Option<Decimal>,
    #[sqlx(try_from = "Dec")]
    discount: Decimal,
    #[sqlx(try_from = "Dec")]
    shipping: Decimal,
    #[sqlx(try_from = "Dec")]
    tax: Decimal,
    #[sqlx(try_from = "OptDec")]
    paid: Option<Decimal>,
    #[sqlx(try_from = "OptDec")]
    credited: Option<Decimal>,
}

/// A shop's (`$1`) orders, to add conditions to.
const ROWS: &str = r#"
        SELECT o.id, o.number, o.status, c.name AS customer_name, c.kind AS customer_kind,
               c.company AS customer_company, o.customer_details, o.source, o.external_ref,
               o.notes, o.tracking, o.due_date, o.payment_due_on, o.paid_at, o.currency,
               o.ordered_on, o.created_at, o.archived_at,
               (SELECT sum(i.quantity * i.unit_price) FROM order_items i
                WHERE i.order_id = o.id) AS items,
               o.discount, o.shipping, o.tax,
               (SELECT sum(CASE WHEN p.kind = 'refund' THEN -p.amount ELSE p.amount END)
                FROM order_payments p
                WHERE p.order_id = o.id AND p.voided_at IS NULL) AS paid,
               (SELECT sum(k.money) FROM order_credits k WHERE k.order_id = o.id) AS credited
        FROM orders o
        LEFT JOIN customers c ON c.id = o.customer_id
        WHERE o.owner_id = $1"#;

async fn rows(pool: &Db, me: Uuid, customer: Option<Uuid>) -> AppResult<Vec<Row>> {
    Ok(pool
        .all(
            q(format!(
                "{ROWS} AND ($2 IS NULL OR o.customer_id = $2) ORDER BY o.number DESC"
            ))
            .bind(me)
            .bind(customer),
        )
        .await?)
}

impl Row {
    fn total(&self) -> Decimal {
        (self.items.unwrap_or_default() - self.discount + self.shipping + self.tax
            - self.credited.unwrap_or_default())
        .round_dp(2)
    }

    /// What's left to pay, as the order's own balance.
    fn balance(&self) -> Decimal {
        (self.total() - self.paid.unwrap_or_default()).round_dp(2)
    }

    /// Whether it's owed money: never a quote or a cancelled order.
    fn unpaid(&self) -> bool {
        !matches!(self.status, OrderStatus::Quote | OrderStatus::Cancelled)
            && self.balance() > Decimal::ZERO
    }

    fn in_view(&self, view: OrderView) -> bool {
        use OrderStatus as S;
        if self.archived_at.is_some() || view == OrderView::Archived {
            return self.archived_at.is_some() && view == OrderView::Archived;
        }
        match view {
            OrderView::ToPrint => self.status == S::Confirmed,
            OrderView::Printing => matches!(self.status, S::Printing | S::Assembling),
            OrderView::ToSend => matches!(self.status, S::Ready | S::Pickup | S::Delivery),
            OrderView::Unpaid => self.unpaid(),
            OrderView::Quotes => self.status == S::Quote,
            OrderView::Done => matches!(self.status, S::Shipped | S::Completed) && !self.unpaid(),
            OrderView::Cancelled => self.status == S::Cancelled,
            OrderView::Open => {
                !matches!(
                    self.status,
                    S::Quote | S::Shipped | S::Completed | S::Cancelled
                ) || self.unpaid()
            }
            OrderView::All | OrderView::Archived => true,
        }
    }

    /// Still to be made, sent or dropped off. One waiting for its customer
    /// to pick it up isn't.
    fn to_do(&self) -> bool {
        use OrderStatus as S;
        self.archived_at.is_none()
            && matches!(
                self.status,
                S::Confirmed | S::Printing | S::Assembling | S::Ready | S::Delivery
            )
    }

    /// Due before `today` and still to do.
    fn late(&self, today: NaiveDate) -> bool {
        self.to_do() && self.due_date.is_some_and(|d| d < today)
    }

    /// Who it's for, as the order calls them: a business by its name, and
    /// past Quote from the order's own copy.
    fn name(&self) -> Option<String> {
        if self.status != OrderStatus::Quote
            && let Some(d) = self
                .customer_details
                .as_deref()
                .and_then(|d| serde_json::from_str::<CustomerDetails>(d).ok())
        {
            return d.company.or(d.name);
        }
        self.customer_company
            .clone()
            .filter(|_| self.customer_kind == Some(CustomerKind::Business))
            .or_else(|| self.customer_name.clone())
    }
}

/// Keeps the orders with every word of `words` in the number, customer,
/// items and their SKUs, source, reference, notes or tracking.
async fn search(pool: &Db, me: Uuid, list: &mut Vec<Row>, words: &str) -> AppResult<()> {
    let words: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return Ok(());
    }
    #[derive(sqlx::FromRow)]
    struct Item {
        order_id: Uuid,
        description: String,
        sku: Option<String>,
    }
    let mut items: HashMap<Uuid, String> = HashMap::new();
    for i in pool
        .all::<Item>(
            q(
                "SELECT i.order_id, i.description, i.sku FROM order_items i \
               JOIN orders o ON o.id = i.order_id WHERE o.owner_id = $1",
            )
            .bind(me),
        )
        .await?
    {
        let all = items.entry(i.order_id).or_default();
        all.push(' ');
        all.push_str(&i.description);
        if let Some(sku) = &i.sku {
            all.push(' ');
            all.push_str(sku);
        }
    }
    list.retain(|o| {
        let hay = [
            o.name().as_deref(),
            o.source.as_deref(),
            o.external_ref.as_deref(),
            o.notes.as_deref(),
            o.tracking.as_deref(),
            items.get(&o.id).map(String::as_str),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
        // `#12` is order 12, and only that one.
        words.iter().all(|w| match w.strip_prefix('#') {
            Some(n) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => {
                n.trim_start_matches('0') == o.number.to_string()
            }
            _ => hay.contains(w.as_str()),
        })
    });
    Ok(())
}

/// Puts the orders, highest number first until now, in the sort's order.
fn sort(list: &mut [Row], by: OrderSort) {
    match by {
        OrderSort::Number => {}
        OrderSort::Newest => list.sort_by_key(|o| std::cmp::Reverse((o.created_at, o.number))),
        OrderSort::Due => {
            list.sort_by_key(|o| (o.due_date.is_none(), o.due_date, o.number));
        }
        OrderSort::Customer => list.sort_by_cached_key(|o| {
            let name = o.name().map(|n| n.to_lowercase());
            (name.is_none(), name)
        }),
    }
}

/// `GET /api/orders`: the orders a filter picks, in its sort's order; a page
/// of them when a limit or cursor is given.
pub async fn page(
    pool: &Db,
    me: Uuid,
    f: &OrderFilter,
    cursor: Option<&str>,
) -> AppResult<Page<Order>> {
    let wanted = statuses(f.status.as_deref())?;
    let mut list = rows(pool, me, f.customer_id).await?;
    list.retain(|o| {
        wanted.as_ref().is_none_or(|w| w.contains(&o.status)) && f.view.is_none_or(|v| o.in_view(v))
    });
    search(pool, me, &mut list, f.q.as_deref().unwrap_or_default()).await?;
    sort(&mut list, f.sort.unwrap_or_default());
    let mut ids: Vec<Uuid> = list.iter().map(|o| o.id).collect();
    let total = ids.len();
    let mut next_cursor = None;
    let cursor = cursor.filter(|c| !c.trim().is_empty());
    if f.limit.is_some() || cursor.is_some() {
        let limit = page::size(f.limit, DEFAULT_PAGE, MAX_PAGE);
        let start = page::start_after(cursor, ids.iter().copied())?;
        ids.drain(..start);
        if page::cut(&mut ids, limit) {
            next_cursor = ids.last().map(|id| page::after_id(*id, start + ids.len()));
        }
    }
    Ok(Page {
        items: in_full(pool, me, &ids).await?,
        next_cursor,
        total: Some(total as i64),
    })
}

/// These orders in full, in this order.
async fn in_full(pool: &Db, me: Uuid, ids: &[Uuid]) -> AppResult<Vec<Order>> {
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let only = if ids.len() > MOST_IDS { &[] } else { ids };
    let mut orders: HashMap<Uuid, Order> = load(pool, me, only)
        .await?
        .into_iter()
        .map(|o| (o.id, o))
        .collect();
    Ok(ids.iter().filter_map(|id| orders.remove(id)).collect())
}

/// Every order a filter picks.
pub async fn list(pool: &Db, me: Uuid, f: &OrderFilter) -> AppResult<Vec<Order>> {
    Ok(page(pool, me, f, None).await?.items)
}

/// `GET /api/orders/board`.
pub async fn board(pool: &Db, me: Uuid, f: &OrderBoardQuery) -> AppResult<OrderBoard> {
    let today = f.today.unwrap_or_else(|| Utc::now().date_naive());
    let list = rows(pool, me, f.customer_id).await?;
    let count = |v: OrderView| list.iter().filter(|o| o.in_view(v)).count() as i64;
    let open: HashSet<Uuid> = list
        .iter()
        .filter(|o| o.in_view(OrderView::Open))
        .map(|o| o.id)
        .collect();
    #[derive(sqlx::FromRow)]
    struct Item {
        order_id: Uuid,
        quantity: i32,
        printed_by_hand: i32,
        plates: i32,
        /// Plates its counted prints made, leaving out failed ones and
        /// those still to print.
        #[sqlx(try_from = "OptDec")]
        counted: Option<Decimal>,
    }
    let items: Vec<Item> = pool
        .all(
            q(r#"
        SELECT i.order_id, i.quantity, i.printed_by_hand, i.plates,
               (SELECT sum(l.pieces) FROM order_item_prints l
                JOIN prints p ON p.id = l.print_id
                WHERE l.item_id = i.id AND p.outcome <> 'failed' AND NOT p.awaiting_print)
               AS counted
        FROM order_items i
        JOIN orders o ON o.id = i.order_id
        WHERE o.owner_id = $1 AND ($2 IS NULL OR o.customer_id = $2)
        "#)
            .bind(me)
            .bind(f.customer_id),
        )
        .await?;
    let to_print_pieces = items
        .iter()
        .filter(|i| open.contains(&i.order_id))
        .map(|i| {
            let counted = i.counted.and_then(|c| c.to_i64()).unwrap_or(0);
            let printed = i64::from(i.printed_by_hand) + counted / i64::from(i.plates.max(1));
            (i64::from(i.quantity) - printed).max(0)
        })
        .sum();
    Ok(OrderBoard {
        orders: list.len() as i64,
        views: OrderViewCounts {
            to_print: count(OrderView::ToPrint),
            printing: count(OrderView::Printing),
            to_send: count(OrderView::ToSend),
            unpaid: count(OrderView::Unpaid),
            quotes: count(OrderView::Quotes),
            done: count(OrderView::Done),
            cancelled: count(OrderView::Cancelled),
            all: count(OrderView::All),
            archived: count(OrderView::Archived),
            open: open.len() as i64,
        },
        to_print_pieces,
        late: list.iter().filter(|o| o.late(today)).count() as i64,
    })
}

/// What an item is called, for telling alike items: lower case, single
/// spaces, and the last word without a plural "s", so "Dice towers" and
/// "dice tower" are one. As `itemKey` in the web app.
fn item_key(description: &str) -> String {
    let lower = description.to_lowercase();
    let mut words: Vec<&str> = lower.split_whitespace().collect();
    let last = words.pop().unwrap_or_default();
    let before = |end: &str| last.strip_suffix(end).and_then(|w| w.chars().last());
    let cut = |n: usize| last[..last.len() - n].to_string();
    let one = if before("ies").is_some_and(|c| !"aeiou".contains(c)) {
        cut(3) + "y"
    } else if ["sses", "xes", "ches", "shes", "zzes"]
        .iter()
        .any(|end| last.ends_with(end))
    {
        cut(2)
    } else if before("s").is_some_and(|c| c != 's') {
        cut(1)
    } else {
        last.to_string()
    };
    words.push(&one);
    words.join(" ")
}

/// `GET /api/orders/item-suggestions`.
pub async fn item_suggestions(pool: &Db, me: Uuid) -> AppResult<Vec<ItemSuggestion>> {
    #[derive(sqlx::FromRow)]
    struct Item {
        description: String,
        #[sqlx(try_from = "Dec")]
        unit_price: Decimal,
    }
    let items: Vec<Item> = pool
        .all(
            q("SELECT i.description, i.unit_price FROM order_items i \
               JOIN orders o ON o.id = i.order_id WHERE o.owner_id = $1 \
               ORDER BY o.created_at DESC, o.number DESC, i.sort_order, i.id")
            .bind(me),
        )
        .await?;
    let mut seen = HashSet::new();
    Ok(items
        .into_iter()
        .filter(|i| {
            let key = item_key(&i.description);
            !key.is_empty() && seen.insert(key)
        })
        .take(MAX_SUGGESTIONS)
        .map(|i| ItemSuggestion {
            description: i.description.trim().to_string(),
            unit_price: i.unit_price,
        })
        .collect())
}

/// Something about an order that its shop's people can be told.
#[derive(Debug, Clone)]
pub struct OrderNews {
    pub what: OrderNewsKind,
    pub order: Uuid,
    /// "#12 · Pat Doe".
    pub name: String,
    pub detail: String,
    /// Tells it apart from the same thing on the same order another time.
    pub mark: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderNewsKind {
    /// Etsy or WooCommerce brought it in.
    CameIn,
    /// Its customer accepted the quote.
    Accepted,
    /// Its day has come and it's still to do.
    Due,
    /// Its day has passed.
    Late,
    PaymentLate,
    Paid,
    Status,
}

/// How old an order brought in can be to be news: connecting a shop
/// reads months of them.
const CAME_IN_NEWS_DAYS: i64 = 7;

fn status_label(s: OrderStatus) -> &'static str {
    use OrderStatus as S;
    match s {
        S::Quote => "Quote",
        S::Confirmed => "Confirmed",
        S::Printing => "Printing",
        S::Assembling => "Assembling",
        S::Ready => "Ready",
        S::Pickup => "Pending pickup",
        S::Delivery => "Pending delivery",
        S::Shipped => "Shipped",
        S::Completed => "Completed",
        S::Cancelled => "Cancelled",
    }
}

/// What there is to tell about a shop's orders at `at`: the ones due, late
/// or late to be paid now, and what happened since `since`.
pub async fn news(
    pool: &Db,
    shop: Uuid,
    since: DateTime<Utc>,
    at: DateTime<Utc>,
) -> AppResult<Vec<OrderNews>> {
    if !settings(pool, shop).await?.enabled {
        return Ok(Vec::new());
    }
    let today = at.date_naive();
    // No account says its time zone, so a day has passed once it has
    // everywhere: nobody is told "late" on the evening before.
    let passed = (at - chrono::Duration::hours(12)).date_naive();

    #[derive(sqlx::FromRow)]
    struct Kept {
        order_id: Uuid,
        via: Option<String>,
        at: DateTime<Utc>,
        entity: String,
        action: String,
        changes: String,
        actor: Option<String>,
    }
    let kept: Vec<Kept> = pool
        .all(
            q(
                "SELECT h.order_id, h.via, h.at, h.entity, h.action, h.changes, u.username AS actor \
               FROM shop_history h LEFT JOIN users u ON u.id = h.actor_id \
               WHERE h.owner_id = $1 AND h.order_id IS NOT NULL \
                 AND h.at >= $2 AND h.entity IN ('order', 'quote_link') AND h.action IN ('created', 'changed', 'status', 'accepted') \
               ORDER BY h.at, h.id",
            )
            .bind(shop)
            .bind(since),
        )
        .await?;
    let rows: HashMap<Uuid, Row> = pool
        .all::<Row>(
            q(format!(
                "{ROWS} AND (\
                   (o.archived_at IS NULL AND o.due_date <= $2 \
                    AND o.status IN ('confirmed', 'printing', 'assembling', 'ready', 'delivery')) \
                   OR (o.archived_at IS NULL AND o.payment_due_on < $3 AND o.paid_at IS NULL \
                       AND o.status NOT IN ('quote', 'cancelled')) \
                   OR o.paid_at >= $4 \
                   OR o.id IN (SELECT h.order_id FROM shop_history h WHERE h.owner_id = $5 \
                               AND h.entity IN ('order', 'quote_link') AND h.order_id IS NOT NULL \
                               AND h.at >= $6))"
            ))
            .bind(shop)
            .bind(today)
            .bind(passed)
            .bind(since)
            .bind(shop)
            .bind(since),
        )
        .await?
        .into_iter()
        .map(|r| (r.id, r))
        .collect();

    let mut out: Vec<OrderNews> = Vec::new();
    let mut tell = |r: &Row, what: OrderNewsKind, detail: String, mark: String| {
        out.push(OrderNews {
            what,
            order: r.id,
            name: match r.name() {
                Some(n) => format!("#{} · {n}", r.number),
                None => format!("#{}", r.number),
            },
            detail,
            mark,
        });
    };
    for r in rows.values() {
        if let Some(due) = r.due_date {
            if r.late(passed) {
                tell(
                    r,
                    OrderNewsKind::Late,
                    format!("was due {due}"),
                    due.to_string(),
                );
            } else if r.to_do() && due <= today {
                tell(r, OrderNewsKind::Due, format!("due {due}"), due.to_string());
            }
        }
        if let Some(by) = r.payment_due_on
            && by < passed
            && r.archived_at.is_none()
            && r.unpaid()
        {
            let owed = r.balance();
            let detail = format!("{owed:.2} {} was to be paid by {by}", r.currency);
            tell(r, OrderNewsKind::PaymentLate, detail, by.to_string());
        }
        // Etsy's and WooCommerce's come in paid already.
        let sold_elsewhere = r.source.as_deref().is_some_and(|s| {
            [crate::etsy::SOURCE, crate::woo::SOURCE]
                .iter()
                .any(|c| s.trim().eq_ignore_ascii_case(c))
        });
        if let Some(paid) = r.paid_at.filter(|p| *p >= since)
            && !sold_elsewhere
            && r.status != OrderStatus::Cancelled
        {
            let detail = format!("{:.2} {}", r.total(), r.currency);
            tell(r, OrderNewsKind::Paid, detail, paid.timestamp().to_string());
        }
    }
    // The last move of each order: moved on twice in a row, it's one thing
    // to tell, and a later move is news again.
    let mut moves: HashMap<Uuid, (i64, String)> = HashMap::new();
    for k in &kept {
        let Some(r) = rows.get(&k.order_id) else {
            continue;
        };
        if k.entity == "quote_link" {
            if k.action == "accepted" {
                let changes: serde_json::Value =
                    serde_json::from_str(&k.changes).unwrap_or_default();
                let name = changes["name"][1].as_str().unwrap_or("the customer");
                tell(
                    r,
                    OrderNewsKind::Accepted,
                    format!("{:.2} {}, by {name}", r.total(), r.currency),
                    k.at.timestamp_micros().to_string(),
                );
            }
            continue;
        }
        if k.action == "created" {
            let fresh = r.created_at.date_naive() - chrono::Duration::days(CAME_IN_NEWS_DAYS);
            if let Some(via) = k.via.as_deref()
                && [crate::etsy::SOURCE, crate::woo::SOURCE].contains(&via)
                && r.ordered_on.is_none_or(|on| on >= fresh)
            {
                let mut detail = format!("{:.2} {} from {via}", r.total(), r.currency);
                if let Some(due) = r.due_date {
                    detail.push_str(&format!(", due {due}"));
                }
                tell(r, OrderNewsKind::CameIn, detail, String::new());
            }
            continue;
        }
        let changes: serde_json::Value = serde_json::from_str(&k.changes).unwrap_or_default();
        let side = |i: usize| -> Option<OrderStatus> {
            serde_json::from_value(changes["status"][i].clone()).ok()
        };
        let (Some(from), Some(to)) = (side(0), side(1)) else {
            continue;
        };
        if from == to {
            continue;
        }
        let mut detail = format!("{} → {}", status_label(from), status_label(to));
        if let Some(by) = k.actor.as_ref().or(k.via.as_ref()) {
            detail.push_str(&format!(", by {by}"));
        }
        moves.insert(k.order_id, (k.at.timestamp_micros(), detail));
    }
    for (id, (when, detail)) in moves {
        if let Some(r) = rows.get(&id) {
            tell(r, OrderNewsKind::Status, detail, when.to_string());
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::item_key;

    #[test]
    fn alike_items_share_a_key() {
        for (a, b) in [
            ("Dice tower", " dice  TOWERS "),
            ("Box", "boxes"),
            ("Glass", "Glasses"),
            ("Battery", "batteries"),
            ("Vase", "vases"),
        ] {
            assert_eq!(item_key(a), item_key(b), "{a}");
        }
        assert_ne!(item_key("Dice tower"), item_key("Dice tray"));
        assert_eq!(item_key("s"), "s");
        assert_eq!(item_key("  "), "");
    }
}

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

async fn rows(pool: &Db, me: Uuid, customer: Option<Uuid>) -> AppResult<Vec<Row>> {
    Ok(pool
        .all(
            q(r#"
        SELECT o.id, o.number, o.status, c.name AS customer_name, c.kind AS customer_kind,
               c.company AS customer_company, o.customer_details, o.source, o.external_ref,
               o.notes, o.tracking, o.due_date, o.created_at, o.archived_at,
               (SELECT sum(i.quantity * i.unit_price) FROM order_items i
                WHERE i.order_id = o.id) AS items,
               o.discount, o.shipping, o.tax,
               (SELECT sum(CASE WHEN p.kind = 'refund' THEN -p.amount ELSE p.amount END)
                FROM order_payments p
                WHERE p.order_id = o.id AND p.voided_at IS NULL) AS paid,
               (SELECT sum(k.money) FROM order_credits k WHERE k.order_id = o.id) AS credited
        FROM orders o
        LEFT JOIN customers c ON c.id = o.customer_id
        WHERE o.owner_id = $1 AND ($2 IS NULL OR o.customer_id = $2)
        ORDER BY o.number DESC
        "#)
            .bind(me)
            .bind(customer),
        )
        .await?)
}

impl Row {
    /// Whether it's owed money: never a quote or a cancelled order.
    fn unpaid(&self) -> bool {
        // As the order's own balance.
        let total = self.items.unwrap_or_default() - self.discount + self.shipping + self.tax
            - self.credited.unwrap_or_default();
        !matches!(self.status, OrderStatus::Quote | OrderStatus::Cancelled)
            && (total - self.paid.unwrap_or_default()).round_dp(2) > Decimal::ZERO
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

    /// Due before `today` and still to be made, sent or dropped off. One
    /// waiting for its customer to pick it up isn't late.
    fn late(&self, today: NaiveDate) -> bool {
        use OrderStatus as S;
        self.archived_at.is_none()
            && self.due_date.is_some_and(|d| d < today)
            && matches!(
                self.status,
                S::Confirmed | S::Printing | S::Assembling | S::Ready | S::Delivery
            )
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

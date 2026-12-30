use crate::openapi::area;
use crate::{
    AppState,
    auth::CurrentUser,
    error::{AppError, AppResult},
    models::{
        Customer, CustomerData, CustomerMatch, CustomerMatchQuery, CustomersImported, EmailInvoice,
        EtsyCallback, EtsyConnect, EtsyConnectUrl, EtsyStatus, EtsySync, HistoryEntry,
        ImportCustomers, ImportOrders, InvoiceEmailSettings, InvoiceSettings, ItemSuggestion,
        KeepDocument, LinkOrderPrint, MadeQuoteLink, MarkPrinted, MergeCustomer, NewAddress,
        NewCredit, NewCustomer, NewOrder, NewPackage, NewParcels, NewPayment, NewPaymentMethod,
        NewQuoteLink, NewShopMember, NewStripeLink, NewTaxRate, NotForOrder, NotSameCustomer,
        Order, OrderBoard, OrderBoardQuery, OrderDocument, OrderFilter, OrderSettings, OrderTotals,
        OrdersImported, Package, PaymentMethod, PrintSuggestion, QuoteLinksEnabled, SaveEtsy,
        SaveStripe, SaveWoo, SetOrderCosts, SetOrderStatus, SetPaymentFee, ShopAccess, ShopCosts,
        ShopInvitation, ShopInvite, ShopMember, ShopRole, StockPieces, StripeStatus, TaxRate,
        TaxReport, TaxReportQuery, TaxSettings, TotalsQuery, User, WooStatus, WooSync,
    },
    repo::orders,
};
use axum::{
    Json,
    body::Body,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{StatusCode, header},
    response::Response,
};
use utoipa_axum::{
    router::{OpenApiRouter, UtoipaMethodRouterExt},
    routes,
};
use uuid::Uuid;

/// The signed-in login and the shop it works in: the one it was added to,
/// else its own. Every Shop route reads and writes that shop; what the
/// login may do there is its role.
pub struct InShop {
    pub user: User,
    pub access: ShopAccess,
}

impl InShop {
    /// The shop, for reading: everyone in it may look.
    pub(super) fn id(&self) -> Uuid {
        self.access.owner_id
    }

    /// The shop, for working its orders, customers and payments: its owner
    /// and staff.
    pub(super) fn writer(&self) -> AppResult<Uuid> {
        if self.access.role == ShopRole::Viewer {
            return Err(AppError::Forbidden(format!(
                "You can look at {}'s shop, but not change it.",
                self.access.owner_name
            )));
        }
        Ok(self.access.owner_id)
    }

    /// Who's making a change, and in which shop.
    fn by(&self) -> AppResult<orders::By> {
        let shop = self.writer()?;
        Ok(if shop == self.user.id {
            orders::By::user(shop)
        } else {
            orders::By::member(shop, self.user.id)
        })
    }

    /// The shop, for what only its owner does: its settings, payment
    /// methods, Etsy and who's in it.
    fn owner(&self) -> AppResult<Uuid> {
        if self.access.role != ShopRole::Owner {
            return Err(AppError::Forbidden(format!(
                "Only {} changes the shop's settings.",
                self.access.owner_name
            )));
        }
        Ok(self.access.owner_id)
    }
}

impl axum::extract::FromRequestParts<AppState> for InShop {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let CurrentUser(user) = CurrentUser::from_request_parts(parts, state).await?;
        let access = orders::shop_of(&state.pool, user.id).await?;
        Ok(Self { user, access })
    }
}

// In parts, as one chain of them all takes more stack than a debug build's
// main thread has on Windows.
pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "Orders",
        OpenApiRouter::default()
            .merge(settings_routes())
            .merge(order_routes())
            .merge(customer_routes())
            .merge(money_routes()),
    )
}

fn settings_routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::default()
        .routes(routes!(get_settings, put_settings))
        .routes(routes!(shop, leave_shop))
        .routes(routes!(invitations))
        .routes(routes!(accept_invite))
        .routes(routes!(decline_invite))
        .routes(routes!(members))
        .routes(routes!(remove_member))
        .routes(routes!(invites, invite))
        .routes(routes!(cancel_invite))
        .routes(routes!(get_invoice_settings, put_invoice_settings))
        .routes(routes!(get_shop_costs, put_shop_costs))
        .routes(routes!(get_tax_settings, put_tax_settings))
        .routes(routes!(order_totals))
        .routes(routes!(tax_rates, add_tax_rate))
        .routes(routes!(update_tax_rate, remove_tax_rate))
        .routes(routes!(archive_tax_rate))
        .routes(routes!(unarchive_tax_rate))
        .routes(routes!(get_email_settings, put_email_settings))
        // A PDF of up to 5 MB, in base64, and the message: more than
        // the 2 MB every other JSON body is held to.
        .routes(
            routes!(email_invoice)
                .layer(DefaultBodyLimit::max(orders::MAX_PDF * 4 / 3 + 256 * 1024)),
        )
        .routes(
            routes!(list_documents, keep_document)
                .layer(DefaultBodyLimit::max(orders::MAX_PDF * 4 / 3 + 64 * 1024)),
        )
        .routes(routes!(document_file))
}

fn order_routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::default()
        .routes(routes!(list, create))
        .routes(routes!(import_orders).layer(DefaultBodyLimit::max(10 * 1024 * 1024)))
        .routes(routes!(board))
        .routes(routes!(item_suggestions))
        .routes(routes!(show, update))
        .routes(routes!(archive))
        .routes(routes!(unarchive))
        .routes(routes!(set_status))
        .routes(routes!(history))
        .routes(routes!(order_filament))
        .routes(routes!(refresh_details))
        .routes(routes!(link_print))
        .routes(routes!(print_suggestions))
        .routes(routes!(count_suggested))
        .routes(routes!(not_for_order))
        .routes(routes!(mark_printed))
        .routes(routes!(unlink_print))
        .routes(routes!(keep_leftover))
        .routes(routes!(use_stock, return_stock))
}

fn customer_routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::default()
        .routes(routes!(customers, create_customer))
        .routes(routes!(customer_matches))
        .routes(routes!(import_customers).layer(DefaultBodyLimit::max(10 * 1024 * 1024)))
        .routes(routes!(customer, update_customer, remove_customer))
        .routes(routes!(archive_customer))
        .routes(routes!(merge_customer))
        .routes(routes!(customer_history))
        .routes(routes!(customers_csv))
        .routes(routes!(customer_data))
        .routes(routes!(erase_customer))
        .routes(routes!(not_same_customer))
        .routes(routes!(unarchive_customer))
        .routes(routes!(add_address))
        .routes(routes!(update_address, remove_address))
}

fn money_routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::default()
        .routes(routes!(add_payment))
        .routes(routes!(add_credit))
        .routes(routes!(duplicate_order))
        .routes(routes!(tax_report))
        .routes(routes!(orders_csv))
        .routes(routes!(payments_csv))
        .routes(routes!(void_payment))
        .routes(routes!(set_payment_fee))
        .routes(routes!(set_costs))
        .routes(routes!(packages, add_package))
        .routes(routes!(update_package, remove_package))
        .routes(routes!(set_parcels))
        .routes(routes!(pirate_ship_csv))
        .routes(routes!(payment_methods, add_payment_method))
        .routes(routes!(update_payment_method, remove_payment_method))
        .routes(routes!(etsy_status, save_etsy, remove_etsy))
        .routes(routes!(etsy_connect))
        .routes(routes!(etsy_callback))
        .routes(routes!(etsy_sync))
        .routes(routes!(woo_status, save_woo, remove_woo))
        .routes(routes!(woo_sync))
        .routes(routes!(stripe_status, save_stripe, remove_stripe))
        .routes(routes!(add_stripe_link, close_stripe_link))
        .routes(routes!(check_stripe_link))
        .routes(routes!(quote_links_enabled))
        .routes(
            routes!(add_quote_link, cancel_quote_link)
                .layer(DefaultBodyLimit::max(orders::MAX_PDF * 4 / 3 + 64 * 1024)),
        )
}

#[utoipa::path(
    get,
    path = "/orders/invoice",
    summary = "What your invoices and quotes carry: business name, details, logo and note",
    responses((status = 200, body = InvoiceSettings)),
)]
async fn get_invoice_settings(
    State(s): State<AppState>,
    shop: InShop,
) -> AppResult<Json<InvoiceSettings>> {
    Ok(Json(orders::invoice_settings(&s.pool, shop.id()).await?))
}

#[utoipa::path(
    put,
    path = "/orders/invoice",
    summary = "Change what your invoices and quotes carry",
    responses((status = 200, body = InvoiceSettings)),
)]
async fn put_invoice_settings(
    State(s): State<AppState>,
    shop: InShop,
    Json(body): Json<InvoiceSettings>,
) -> AppResult<Json<InvoiceSettings>> {
    let me = shop.owner()?;
    Ok(Json(
        orders::set_invoice_settings(&s.pool, me, &body).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/orders/costs",
    summary = "What an hour of your time counts for on the shop's orders",
    responses((status = 200, body = ShopCosts)),
)]
async fn get_shop_costs(State(s): State<AppState>, shop: InShop) -> AppResult<Json<ShopCosts>> {
    Ok(Json(orders::shop_costs(&s.pool, shop.id()).await?))
}

#[utoipa::path(
    put,
    path = "/orders/costs",
    summary = "Change what an hour of your time counts for",
    description = "For the orders whose time is filled in from now on. Each keeps the rate it had.",
    responses((status = 200, body = ShopCosts)),
)]
async fn put_shop_costs(
    State(s): State<AppState>,
    shop: InShop,
    Json(body): Json<ShopCosts>,
) -> AppResult<Json<ShopCosts>> {
    let me = shop.owner()?;
    Ok(Json(orders::set_shop_costs(&s.pool, me, &body).await?))
}

#[utoipa::path(
    get,
    path = "/orders/email",
    summary = "How your invoices and quotes are emailed to customers",
    responses((status = 200, body = InvoiceEmailSettings)),
)]
async fn get_email_settings(
    State(s): State<AppState>,
    shop: InShop,
) -> AppResult<Json<InvoiceEmailSettings>> {
    Ok(Json(orders::email_settings(&s.pool, shop.id()).await?))
}

#[utoipa::path(
    put,
    path = "/orders/email",
    summary = "Change how your invoices and quotes are emailed",
    responses((status = 200, body = InvoiceEmailSettings)),
)]
async fn put_email_settings(
    State(s): State<AppState>,
    shop: InShop,
    Json(body): Json<InvoiceEmailSettings>,
) -> AppResult<Json<InvoiceEmailSettings>> {
    let me = shop.owner()?;
    Ok(Json(orders::set_email_settings(&s.pool, me, &body).await?))
}

#[utoipa::path(
    post,
    path = "/orders/{id}/email",
    summary = "Email a customer an order's invoice or quote, or how it's getting on",
    description = "Sent with the mail server under Settings › Email, from its address with \
                   your business name, replies going to your reply-to address. 503 with \
                   the reason when it can't be sent. Noted in the order's history. A \
                   member sends only to the order's customer's saved address, at most 20 \
                   an hour (429 past that), and only with Orders turned on.",
    responses((status = 200, body = Order)),
)]
async fn email_invoice(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
    Json(body): Json<EmailInvoice>,
) -> AppResult<Json<Order>> {
    Ok(Json(
        orders::email(
            &s.pool,
            &s.uploads,
            shop.by()?,
            shop.user.is_admin,
            id,
            &body,
        )
        .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/orders/shop",
    summary = "The shop you work in, and your role in it",
    description = "Your own, unless you accepted an invite into another: then `role` is \
                   `staff` (works its orders, customers and payments) or `viewer` (looks \
                   only), and every Shop route works in that shop.",
    responses((status = 200, body = ShopAccess)),
)]
async fn shop(shop: InShop) -> AppResult<Json<ShopAccess>> {
    Ok(Json(shop.access))
}

#[utoipa::path(
    delete,
    path = "/orders/shop",
    summary = "Leave the shop you work in: you're back in your own",
    description = "400 when it's your own shop.",
    responses((status = 204)),
)]
async fn leave_shop(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<StatusCode> {
    orders::leave(&s.pool, me.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/orders/shop/invites",
    summary = "The invites into other shops sent to you",
    description = "Each waits for your answer, and runs out at `expires_at`, two weeks after \
                   it was sent.",
    responses((status = 200, body = [ShopInvitation])),
)]
async fn invitations(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<ShopInvitation>>> {
    Ok(Json(orders::invitations(&s.pool, me.id).await?))
}

#[utoipa::path(
    post,
    path = "/orders/shop/invites/{owner_id}/accept",
    summary = "Accept an invite: from now on you work in that shop",
    description = "Your own shop's data stays, untouched, until you leave. 400 when you work \
                   in another shop, share your own, or its owner now works in another; 404 \
                   when there's no such invite, or it ran out.",
    responses((status = 200, body = ShopAccess)),
)]
async fn accept_invite(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(owner_id): Path<Uuid>,
) -> AppResult<Json<ShopAccess>> {
    Ok(Json(orders::accept(&s.pool, me.id, owner_id).await?))
}

#[utoipa::path(
    delete,
    path = "/orders/shop/invites/{owner_id}",
    summary = "Say no to an invite into a shop",
    responses((status = 204)),
)]
async fn decline_invite(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(owner_id): Path<Uuid>,
) -> AppResult<StatusCode> {
    orders::decline(&s.pool, me.id, owner_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/orders/members",
    summary = "Who your shop is shared with",
    description = "Only the shop's owner sees this.",
    responses((status = 200, body = [ShopMember])),
)]
async fn members(State(s): State<AppState>, shop: InShop) -> AppResult<Json<Vec<ShopMember>>> {
    let me = shop.owner()?;
    Ok(Json(orders::members(&s.pool, me).await?))
}

#[utoipa::path(
    get,
    path = "/orders/invites",
    summary = "The invites your shop sent that wait for an answer",
    description = "Only the shop's owner sees these. One runs out at `expires_at`, two weeks \
                   after it was sent.",
    responses((status = 200, body = [ShopInvite])),
)]
async fn invites(State(s): State<AppState>, shop: InShop) -> AppResult<Json<Vec<ShopInvite>>> {
    let me = shop.owner()?;
    Ok(Json(orders::invites(&s.pool, me).await?))
}

#[utoipa::path(
    post,
    path = "/orders/invites",
    summary = "Invite another login into your shop, as staff or a viewer",
    description = "By their username. They join only when they accept it, under \
                   `/orders/shop/invites`; asking again sends a fresh invite with the new \
                   role. 404 for no such login, 400 for yourself or someone already in your \
                   shop.",
    request_body = NewShopMember,
    responses((status = 201, body = ShopInvite)),
)]
async fn invite(
    State(s): State<AppState>,
    shop: InShop,
    Json(body): Json<NewShopMember>,
) -> AppResult<(StatusCode, Json<ShopInvite>)> {
    let me = shop.owner()?;
    Ok((
        StatusCode::CREATED,
        Json(orders::invite(&s.pool, me, &body).await?),
    ))
}

#[utoipa::path(
    delete,
    path = "/orders/invites/{user_id}",
    summary = "Take back an invite your shop sent",
    responses((status = 204)),
)]
async fn cancel_invite(
    State(s): State<AppState>,
    shop: InShop,
    Path(user_id): Path<Uuid>,
) -> AppResult<StatusCode> {
    let me = shop.owner()?;
    orders::cancel_invite(&s.pool, me, user_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete,
    path = "/orders/members/{user_id}",
    summary = "Take someone out of your shop: they're back in their own",
    responses((status = 204)),
)]
async fn remove_member(
    State(s): State<AppState>,
    shop: InShop,
    Path(user_id): Path<Uuid>,
) -> AppResult<StatusCode> {
    let me = shop.owner()?;
    orders::remove_member(&s.pool, me, user_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/orders/settings",
    summary = "Whether Orders is turned on for you",
    responses((status = 200, body = OrderSettings)),
)]
async fn get_settings(State(s): State<AppState>, shop: InShop) -> AppResult<Json<OrderSettings>> {
    Ok(Json(orders::settings(&s.pool, shop.id()).await?))
}

#[utoipa::path(
    put,
    path = "/orders/settings",
    summary = "Turn Orders on or off for you",
    responses((status = 200, body = OrderSettings)),
)]
async fn put_settings(
    State(s): State<AppState>,
    shop: InShop,
    Json(body): Json<OrderSettings>,
) -> AppResult<Json<OrderSettings>> {
    let me = shop.owner()?;
    Ok(Json(orders::set_settings(&s.pool, me, &body).await?))
}

#[utoipa::path(
    get,
    path = "/orders",
    summary = "Your orders, newest first",
    description = "Every order that matches, or a page of them with `limit`: \
                   `X-Next-Cursor` then says there are more, and `X-Total-Count` how many \
                   match in all.",
    params(OrderFilter, super::paged::Cursor),
    responses((status = 200, body = [Order])),
)]
async fn list(
    State(s): State<AppState>,
    shop: InShop,
    Query(f): Query<OrderFilter>,
    Query(at): Query<super::paged::Cursor>,
) -> AppResult<Response> {
    let page = orders::page(&s.pool, shop.id(), &f, at.cursor.as_deref()).await?;
    Ok(super::paged::paged(page))
}

#[utoipa::path(
    get,
    path = "/orders/board",
    summary = "How many orders are at each stage, late and still to print",
    params(OrderBoardQuery),
    responses((status = 200, body = OrderBoard)),
)]
async fn board(
    State(s): State<AppState>,
    shop: InShop,
    Query(query): Query<OrderBoardQuery>,
) -> AppResult<Json<OrderBoard>> {
    Ok(Json(orders::board(&s.pool, shop.id(), &query).await?))
}

#[utoipa::path(
    get,
    path = "/orders/item-suggestions",
    summary = "Items you sold before, newest first, once each with the last price",
    responses((status = 200, body = [ItemSuggestion])),
)]
async fn item_suggestions(
    State(s): State<AppState>,
    shop: InShop,
) -> AppResult<Json<Vec<ItemSuggestion>>> {
    Ok(Json(orders::item_suggestions(&s.pool, shop.id()).await?))
}

#[utoipa::path(
    post,
    path = "/orders/totals",
    summary = "Preview an order's totals",
    description = "Takes an order as `POST /api/orders` and `PUT /api/orders/{id}` do, \
                   and answers what it would come to: its tax worked out as it would be \
                   saved, and, while tax is on, the saved rate its address and delivery \
                   suggest. Saves nothing. With `order_id`, the order being changed, whose \
                   own copy of its rate it uses.",
    params(TotalsQuery),
    responses((status = 200, body = OrderTotals)),
)]
async fn order_totals(
    State(s): State<AppState>,
    shop: InShop,
    Query(query): Query<TotalsQuery>,
    Json(body): Json<NewOrder>,
) -> AppResult<Json<OrderTotals>> {
    Ok(Json(
        orders::totals(&s.pool, shop.id(), query.order_id, &body).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/orders",
    summary = "Add an order",
    responses((status = 201, body = Order)),
)]
async fn create(
    State(s): State<AppState>,
    shop: InShop,
    Json(body): Json<NewOrder>,
) -> AppResult<(StatusCode, Json<Order>)> {
    Ok((
        StatusCode::CREATED,
        Json(orders::create(&s.pool, shop.by()?, &body).await?),
    ))
}

#[utoipa::path(
    get,
    path = "/orders/{id}",
    summary = "One order, with its history",
    responses((status = 200, body = Order)),
)]
async fn show(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Order>> {
    Ok(Json(orders::get(&s.pool, shop.id(), id).await?))
}

#[utoipa::path(
    get,
    path = "/orders/{id}/filament",
    summary = "The filament an order still needs, and whether there's enough",
    description = "Worked out from what its items' models take when sliced, for the pieces not \
                   printed yet, beside what's on hand and what the shop's other confirmed and \
                   printing orders need. No spool is set aside. Empty once the order is past \
                   Printing.",
    responses((status = 200, body = crate::models::OrderFilament)),
)]
async fn order_filament(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
) -> AppResult<Json<crate::models::OrderFilament>> {
    Ok(Json(
        orders::filament(&s.pool, &s.uploads, &s.library, shop.id(), id).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/orders/{id}",
    summary = "Change an order and its items",
    responses((status = 200, body = Order)),
)]
async fn update(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
    Json(body): Json<NewOrder>,
) -> AppResult<Json<Order>> {
    Ok(Json(orders::update(&s.pool, shop.by()?, id, &body).await?))
}

#[utoipa::path(
    post,
    path = "/orders/{id}/archive",
    summary = "Archive an order that's a quote, shipped, completed or cancelled, hiding it from the lists",
    responses((status = 200, body = Order)),
)]
async fn archive(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Order>> {
    Ok(Json(orders::archive(&s.pool, shop.by()?, id, true).await?))
}

#[utoipa::path(
    post,
    path = "/orders/{id}/unarchive",
    summary = "Bring an archived order back to the lists",
    responses((status = 200, body = Order)),
)]
async fn unarchive(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Order>> {
    Ok(Json(orders::archive(&s.pool, shop.by()?, id, false).await?))
}

#[utoipa::path(
    post,
    path = "/orders/{id}/status",
    summary = "Move an order to another status, with a note",
    responses((status = 200, body = Order)),
)]
async fn set_status(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
    Json(body): Json<SetOrderStatus>,
) -> AppResult<Json<Order>> {
    Ok(Json(
        orders::ship(
            &s.pool,
            shop.by()?,
            id,
            body.status,
            body.note.as_deref(),
            body.carrier.as_deref(),
            body.tracking.as_deref(),
            body.postage,
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/orders/{id}/customer-details",
    summary = "Put the customer's current details on an order past Quote, in place of the ones it kept",
    responses((status = 200, body = Order)),
)]
async fn refresh_details(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Order>> {
    Ok(Json(
        orders::refresh_details(&s.pool, shop.by()?, id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/orders/{id}/documents",
    summary = "The invoice and quote PDFs given out for an order, newest first",
    description = "A copy of each PDF emailed (with who it went to) or downloaded, as the \
                   browser made it.",
    responses((status = 200, body = [OrderDocument])),
)]
async fn list_documents(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Vec<OrderDocument>>> {
    Ok(Json(orders::documents(&s.pool, shop.id(), id).await?))
}

#[utoipa::path(
    post,
    path = "/orders/{id}/documents",
    summary = "Keep a copy of an invoice or quote PDF that was downloaded",
    description = "The PDF in base64, at most 5 MB. An invoice, or a quote for an order still \
                   at Quote. Noted in the order's history. Emailing one keeps it by itself.",
    request_body = KeepDocument,
    responses((status = 201, body = OrderDocument)),
)]
async fn keep_document(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
    Json(body): Json<KeepDocument>,
) -> AppResult<(StatusCode, Json<OrderDocument>)> {
    let doc = orders::keep_download(&s.pool, &s.uploads, shop.by()?, id, &body).await?;
    Ok((StatusCode::CREATED, Json(doc)))
}

#[utoipa::path(
    get,
    path = "/orders/{id}/documents/{document_id}/file",
    summary = "Download a kept invoice or quote PDF",
    responses((status = 200, description = "The PDF", content_type = "application/pdf")),
)]
async fn document_file(
    State(s): State<AppState>,
    shop: InShop,
    Path((id, document_id)): Path<(Uuid, Uuid)>,
) -> AppResult<Response> {
    let (path, name) =
        orders::document_file(&s.pool, &s.uploads, shop.id(), id, document_id).await?;
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|_| AppError::NotFound("document file"))?;
    Response::builder()
        .header(header::CONTENT_TYPE, "application/pdf")
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{name}\""),
        )
        .header(
            header::CACHE_CONTROL,
            "private, max-age=31536000, immutable",
        )
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .body(Body::from(bytes))
        .map_err(|e| AppError::Internal(e.into()))
}

#[utoipa::path(
    get,
    path = "/orders/{id}/history",
    summary = "An order's history: every change to it and its payments, newest first",
    responses((status = 200, body = [HistoryEntry])),
)]
async fn history(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Vec<HistoryEntry>>> {
    Ok(Json(orders::order_history(&s.pool, shop.id(), id).await?))
}

#[utoipa::path(
    get,
    path = "/orders/print-suggestions",
    summary = "Finished prints that look made for open orders",
    description = "Each finished print of a model an open order still needs, not counted toward an \
                   order yet nor marked not for one, with the order items counting it would count \
                   toward: its queue entry's first, then the others due first.",
    responses((status = 200, body = [PrintSuggestion])),
)]
async fn print_suggestions(
    State(s): State<AppState>,
    shop: InShop,
) -> AppResult<Json<Vec<PrintSuggestion>>> {
    Ok(Json(orders::print_suggestions(&s.pool, shop.id()).await?))
}

#[utoipa::path(
    post,
    path = "/orders/print-suggestions/{print_id}/count",
    summary = "Count a print toward the orders it's suggested for",
    description = "Counts it toward every order item of its suggestion at once, and gives what \
                   it counted. 404 when it has no suggestion; 409 when it was counted meanwhile.",
    responses((status = 200, body = PrintSuggestion)),
)]
async fn count_suggested(
    State(s): State<AppState>,
    shop: InShop,
    Path(print_id): Path<Uuid>,
) -> AppResult<Json<PrintSuggestion>> {
    Ok(Json(
        orders::count_suggested(&s.pool, shop.by()?, print_id).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/orders/print-suggestions/{print_id}/not-for-order",
    summary = "Say a print isn't for an order",
    description = "Stops suggesting it, or with `false`, suggests it again.",
    responses((status = 204)),
)]
async fn not_for_order(
    State(s): State<AppState>,
    shop: InShop,
    Path(print_id): Path<Uuid>,
    Json(body): Json<NotForOrder>,
) -> AppResult<StatusCode> {
    orders::set_not_for_order(&s.pool, shop.by()?, print_id, body.not_for_order).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/orders/{id}/items/{item_id}/prints",
    summary = "Count a print toward an order's item",
    responses((status = 200, body = Order)),
)]
async fn link_print(
    State(s): State<AppState>,
    shop: InShop,
    Path((id, item_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<LinkOrderPrint>,
) -> AppResult<Json<Order>> {
    Ok(Json(
        orders::link_print(&s.pool, shop.by()?, id, item_id, &body).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/orders/{id}/items/{item_id}/printed",
    summary = "Mark pieces of an order's item printed by hand",
    responses((status = 200, body = Order)),
)]
async fn mark_printed(
    State(s): State<AppState>,
    shop: InShop,
    Path((id, item_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<MarkPrinted>,
) -> AppResult<Json<Order>> {
    Ok(Json(
        orders::set_printed_by_hand(&s.pool, shop.by()?, id, item_id, &body).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/orders/{id}/items/{item_id}/prints/{print_id}",
    summary = "Stop counting a print toward an order's item",
    responses((status = 200, body = Order)),
)]
async fn unlink_print(
    State(s): State<AppState>,
    shop: InShop,
    Path((id, item_id, print_id)): Path<(Uuid, Uuid, Uuid)>,
) -> AppResult<Json<Order>> {
    Ok(Json(
        orders::unlink_print(&s.pool, shop.by()?, id, item_id, print_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/orders/{id}/items/{item_id}/prints/{print_id}/stock",
    summary = "Keep what's left over of a print as stock of the item's product",
    responses((status = 200, body = Order), (status = 409, description = "Nothing is left over")),
)]
async fn keep_leftover(
    State(s): State<AppState>,
    shop: InShop,
    Path((id, item_id, print_id)): Path<(Uuid, Uuid, Uuid)>,
) -> AppResult<Json<Order>> {
    Ok(Json(
        orders::keep_leftover(&s.pool, shop.by()?, id, item_id, print_id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/orders/{id}/items/{item_id}/stock",
    summary = "Take pieces of an item from its product's stock",
    responses((status = 200, body = Order), (status = 409, description = "Fewer are in stock")),
)]
async fn use_stock(
    State(s): State<AppState>,
    shop: InShop,
    Path((id, item_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<StockPieces>,
) -> AppResult<Json<Order>> {
    Ok(Json(
        orders::use_stock(&s.pool, shop.by()?, id, item_id, body.pieces).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/orders/{id}/items/{item_id}/stock",
    summary = "Put back all an item took from stock",
    responses((status = 200, body = Order), (status = 409, description = "It took nothing")),
)]
async fn return_stock(
    State(s): State<AppState>,
    shop: InShop,
    Path((id, item_id)): Path<(Uuid, Uuid)>,
) -> AppResult<Json<Order>> {
    Ok(Json(
        orders::return_stock(&s.pool, shop.by()?, id, item_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/customers",
    summary = "Your customers",
    responses((status = 200, body = [Customer])),
)]
async fn customers(State(s): State<AppState>, shop: InShop) -> AppResult<Json<Vec<Customer>>> {
    Ok(Json(orders::customers(&s.pool, shop.id()).await?))
}

/// Erases a customer, for one who asks to be forgotten.
#[utoipa::path(
    post,
    path = "/customers/{id}/erase",
    summary = "Erase a customer",
    description = "For a customer who asks to be forgotten. One with orders keeps them, for \
                   your totals, as \"Erased customer\": their email, phone, notes, tags, \
                   addresses and Etsy id go, and so do the details their orders copied, the \
                   invoice and quote files kept for those orders, and their name and contact \
                   in the shop history. They're archived. One with no orders is deleted \
                   (204). Backups made before still hold them. Can't be undone.",
    responses(
        (status = 200, body = Customer, description = "Erased, with their orders kept"),
        (status = 204, description = "Deleted: they had no orders"),
    ),
)]
async fn erase_customer(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
) -> AppResult<axum::response::Response> {
    use axum::response::IntoResponse;
    let (kept, files) = orders::erase_customer(&s.pool, shop.by()?, id).await?;
    for f in files {
        let path = s.uploads.join(orders::DOCUMENTS_FOLDER).join(&f);
        if let Err(e) = tokio::fs::remove_file(&path).await
            && e.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(
                "couldn't remove an erased customer's {}: {e}",
                path.display()
            );
        }
    }
    Ok(match kept {
        Some(c) => Json(c).into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    })
}

/// Everything kept about one customer, as a file to give them.
#[utoipa::path(
    get,
    path = "/customers/{id}/export",
    summary = "Everything kept about a customer, as a file",
    description = "Who they are, their orders in full (items, payments and prints) and \
                   what happened to them and their orders, all of it: for a customer who \
                   asks what you keep. Sent as a download named after them.",
    responses((status = 200, body = CustomerData)),
)]
async fn customer_data(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
) -> AppResult<impl axum::response::IntoResponse> {
    let data = orders::customer_data(&s.pool, shop.id(), id).await?;
    let name = format!(
        "rollcall-customer-{}-{}.json",
        file_slug(&data.customer.name),
        chrono::Utc::now().format("%Y-%m-%d")
    );
    let body = serde_json::to_vec_pretty(&data).map_err(|e| AppError::Internal(e.into()))?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/json".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}\""),
            ),
        ],
        body,
    ))
}

/// A name as it goes in a file name: its ASCII letters and digits, lower
/// case, with a dash for what's between them, at most 40; "data" when
/// nothing is left.
fn file_slug(name: &str) -> String {
    let mut slug = String::new();
    for ch in name.to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.truncate(40);
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        "data".into()
    } else {
        slug.into()
    }
}

/// Your customers as CSV, for a spreadsheet.
#[utoipa::path(
    get,
    path = "/customers/export.csv",
    summary = "Your customers as CSV",
    responses((status = 200, description = "A CSV file, one row per customer, archived ones too.", body = String, content_type = "text/csv")),
)]
async fn customers_csv(
    State(s): State<AppState>,
    shop: InShop,
) -> AppResult<impl axum::response::IntoResponse> {
    let csv = orders::customers_csv(&s.pool, shop.id()).await?;
    let day = chrono::Utc::now().format("%Y-%m-%d");
    Ok(csv_file(&format!("rollcall-customers-{day}.csv"), csv))
}

/// A CSV the browser saves under `name`.
fn csv_file(name: &str, csv: String) -> impl axum::response::IntoResponse + use<> {
    (
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}\""),
            ),
        ],
        csv,
    )
}

#[utoipa::path(
    get,
    path = "/customers/matches",
    summary = "Customers who may be the same person",
    description = "Your customers with the same email (in any case), the same phone number \
                   (its digits, at least 7) or the same name as the one given, strongest \
                   first, each with what is the same. For a warning before adding a customer \
                   who is already there.",
    params(CustomerMatchQuery),
    responses((status = 200, body = [CustomerMatch])),
)]
async fn customer_matches(
    State(s): State<AppState>,
    shop: InShop,
    Query(f): Query<CustomerMatchQuery>,
) -> AppResult<Json<Vec<CustomerMatch>>> {
    Ok(Json(
        orders::customer_matches(&s.pool, shop.id(), &f).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/customers",
    summary = "Add a customer",
    responses((status = 201, body = Customer)),
)]
async fn create_customer(
    State(s): State<AppState>,
    shop: InShop,
    Json(body): Json<NewCustomer>,
) -> AppResult<(StatusCode, Json<Customer>)> {
    let me = shop.writer()?;
    Ok((
        StatusCode::CREATED,
        Json(orders::create_customer(&s.pool, me, &body).await?),
    ))
}

#[utoipa::path(
    post,
    path = "/orders/import",
    summary = "Add many orders at once",
    description = "All or none: one that's wrong adds nothing, and the answer says which. An \
                   order whose number is there already from the same `source` is left out and \
                   listed. Customers are added unless they're there already (see \
                   `POST /api/customers/import`), and so are addresses. Orders are numbered \
                   from the oldest. With `check`, nothing is saved and the answer says what \
                   would happen. At most 1000 orders and 10 MB.",
    responses((status = 200, body = OrdersImported)),
)]
async fn import_orders(
    State(s): State<AppState>,
    shop: InShop,
    Json(body): Json<ImportOrders>,
) -> AppResult<Json<OrdersImported>> {
    Ok(Json(
        orders::import_orders(&s.pool, shop.by()?, &body).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/customers/import",
    summary = "Add many customers at once",
    description = "All or none: one that's wrong adds nobody, and the answer says which. One \
                   already there is left out and listed: a customer with the same email; for \
                   one without an email, the same name and phone number; with neither, the \
                   same name. With `check`, nothing is saved and the answer says what would \
                   happen. At most 5000 customers and 10 MB.",
    responses((status = 200, body = CustomersImported)),
)]
async fn import_customers(
    State(s): State<AppState>,
    shop: InShop,
    Json(body): Json<ImportCustomers>,
) -> AppResult<Json<CustomersImported>> {
    let me = shop.writer()?;
    Ok(Json(orders::import_customers(&s.pool, me, &body).await?))
}

#[utoipa::path(
    get,
    path = "/customers/{id}",
    summary = "One customer",
    responses((status = 200, body = Customer)),
)]
async fn customer(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Customer>> {
    Ok(Json(orders::customer(&s.pool, shop.id(), id).await?))
}

#[utoipa::path(
    put,
    path = "/customers/{id}",
    summary = "Change a customer",
    responses((status = 200, body = Customer)),
)]
async fn update_customer(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
    Json(body): Json<NewCustomer>,
) -> AppResult<Json<Customer>> {
    let me = shop.writer()?;
    Ok(Json(orders::update_customer(&s.pool, me, id, &body).await?))
}

#[utoipa::path(
    post,
    path = "/customers/{id}/archive",
    summary = "Archive a customer, leaving them out of the lists; their orders keep them",
    responses((status = 200, body = Customer)),
)]
async fn archive_customer(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Customer>> {
    let me = shop.writer()?;
    Ok(Json(orders::archive_customer(&s.pool, me, id, true).await?))
}

#[utoipa::path(
    post,
    path = "/customers/{id}/unarchive",
    summary = "Bring an archived customer back to the lists",
    responses((status = 200, body = Customer)),
)]
async fn unarchive_customer(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Customer>> {
    let me = shop.writer()?;
    Ok(Json(
        orders::archive_customer(&s.pool, me, id, false).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/customers/{id}/history",
    summary = "A customer's history: their orders' changes and their own, newest first",
    description = "What happened to the customer's orders and payments, and to the customer \
                   (such as another merged in), the latest 200. Each entry's `order_id` says \
                   which order it was about, or is null for the customer itself.",
    responses((status = 200, body = [HistoryEntry])),
)]
async fn customer_history(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Vec<HistoryEntry>>> {
    Ok(Json(
        orders::customer_history(&s.pool, shop.id(), id).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/customers/{id}/merge",
    summary = "Merge another customer into this one",
    description = "Moves the other customer's orders, addresses and ids elsewhere (such as \
                   Etsy's) to this one, which takes their email and phone where it has none \
                   and their notes after its own; then the other is removed. This customer's \
                   default addresses stay. Orders past Quote keep the details their invoices \
                   show. It can't be undone, and is kept in the shop's history.",
    request_body = MergeCustomer,
    responses((status = 200, body = Customer)),
)]
async fn merge_customer(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
    Json(body): Json<MergeCustomer>,
) -> AppResult<Json<Customer>> {
    Ok(Json(
        orders::merge_customers(&s.pool, shop.by()?, id, body.from).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/customers/{id}/not-same",
    summary = "Say two customers aren't the same person",
    description = "Neither is then among the other's matches \
                   (`GET /api/customers/matches` with `except`).",
    request_body = NotSameCustomer,
    responses((status = 204)),
)]
async fn not_same_customer(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
    Json(body): Json<NotSameCustomer>,
) -> AppResult<StatusCode> {
    let me = shop.writer()?;
    orders::not_same(&s.pool, me, id, body.other).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete,
    path = "/customers/{id}",
    summary = "Delete a customer with no orders; one with orders is archived instead",
    responses((status = 204)),
)]
async fn remove_customer(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    let me = shop.writer()?;
    orders::delete_customer(&s.pool, me, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/customers/{id}/addresses",
    summary = "Add an address to a customer",
    responses((status = 201, body = Customer)),
)]
async fn add_address(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
    Json(body): Json<NewAddress>,
) -> AppResult<(StatusCode, Json<Customer>)> {
    let me = shop.writer()?;
    Ok((
        StatusCode::CREATED,
        Json(orders::add_address(&s.pool, me, id, &body).await?),
    ))
}

#[utoipa::path(
    put,
    path = "/customers/{id}/addresses/{address_id}",
    summary = "Change one of a customer's addresses",
    responses((status = 200, body = Customer)),
)]
async fn update_address(
    State(s): State<AppState>,
    shop: InShop,
    Path((id, address_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<NewAddress>,
) -> AppResult<Json<Customer>> {
    let me = shop.writer()?;
    Ok(Json(
        orders::update_address(&s.pool, me, id, address_id, &body).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/customers/{id}/addresses/{address_id}",
    summary = "Delete one of a customer's addresses",
    responses((status = 200, body = Customer)),
)]
async fn remove_address(
    State(s): State<AppState>,
    shop: InShop,
    Path((id, address_id)): Path<(Uuid, Uuid)>,
) -> AppResult<Json<Customer>> {
    let me = shop.writer()?;
    Ok(Json(
        orders::delete_address(&s.pool, me, id, address_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/orders/tax-report",
    summary = "A period's sales and tax, by currency",
    description = "Sales count on the day they were ordered, credit notes on their own day. \
        Quotes and cancelled orders are left out. Each currency has its own table, and \
        nothing is converted. Added up from the rates and choices you entered: a report, \
        not a tax return.",
    params(TaxReportQuery),
    responses((status = 200, body = TaxReport)),
)]
async fn tax_report(
    State(s): State<AppState>,
    shop: InShop,
    Query(q): Query<TaxReportQuery>,
) -> AppResult<Json<TaxReport>> {
    Ok(Json(
        orders::tax_report(&s.pool, shop.id(), q.from, q.to).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/orders/export.csv",
    summary = "A period's orders and their items as CSV",
    description = "The orders placed in the period, oldest first, a row for each item. What \
        belongs to the whole order (discount, shipping, tax, total, costs, profit) is on its \
        first row only, so a column adds up. Quotes and cancelled orders are left out. \
        Nothing is converted: each row says its currency.",
    params(TaxReportQuery),
    responses((status = 200, description = "A CSV file, one row per item.", body = String, content_type = "text/csv")),
)]
async fn orders_csv(
    State(s): State<AppState>,
    shop: InShop,
    Query(q): Query<TaxReportQuery>,
) -> AppResult<impl axum::response::IntoResponse> {
    let csv = orders::orders_csv(&s.pool, shop.id(), q.from, q.to).await?;
    let name = format!("rollcall-orders-{}-to-{}.csv", q.from, q.to);
    Ok(csv_file(&name, csv))
}

#[utoipa::path(
    get,
    path = "/orders/payments.csv",
    summary = "A period's payments and refunds as CSV",
    description = "The payments and refunds dated in the period, oldest first, with the fee \
        each cost and what was left after it. A refund's amount is below zero. Voided ones \
        are left out. Nothing is converted: each row says its currency.",
    params(TaxReportQuery),
    responses((status = 200, description = "A CSV file, one row per payment or refund.", body = String, content_type = "text/csv")),
)]
async fn payments_csv(
    State(s): State<AppState>,
    shop: InShop,
    Query(q): Query<TaxReportQuery>,
) -> AppResult<impl axum::response::IntoResponse> {
    let csv = orders::payments_csv(&s.pool, shop.id(), q.from, q.to).await?;
    let name = format!("rollcall-payments-{}-to-{}.csv", q.from, q.to);
    Ok(csv_file(&name, csv))
}

#[utoipa::path(
    post,
    path = "/orders/{id}/duplicate",
    summary = "Copy an order into a new quote",
    description = "The new order is a Quote with the same customer, addresses, source, \
        items (with their models, filaments, plates, notes and Taxed boxes), discount, \
        shipping, delivery, carrier, notes and tax choice. A saved rate is used as it is \
        now, or the order's own copy when the rate is archived; an archived address is \
        left out. Payments, prints, credit notes, dates, tracking and the order's numbers \
        aren't copied. Its history notes the order it came from.",
    responses((status = 201, body = Order)),
)]
async fn duplicate_order(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
) -> AppResult<(StatusCode, Json<Order>)> {
    Ok((
        StatusCode::CREATED,
        Json(orders::duplicate(&s.pool, shop.by()?, id).await?),
    ))
}

#[utoipa::path(
    post,
    path = "/orders/{id}/credits",
    summary = "Take some of an order back on a credit note",
    description = "Items (how many of each) and the shipping, an amount, or tax alone, with \
        its tax worked out from the order's copied rate (estimated when the order's tax was \
        typed). The credit's money is paid back as a refund in the same step unless \
        `refund` is false. The order's total stays as invoiced: `net_total` is what it \
        comes to now.",
    responses((status = 201, body = Order)),
)]
async fn add_credit(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
    Json(body): Json<NewCredit>,
) -> AppResult<(StatusCode, Json<Order>)> {
    Ok((
        StatusCode::CREATED,
        Json(orders::add_credit(&s.pool, shop.by()?, id, &body).await?),
    ))
}

#[utoipa::path(
    post,
    path = "/orders/{id}/payments",
    summary = "Record money paid toward an order",
    responses((status = 201, body = Order)),
)]
async fn add_payment(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
    Json(body): Json<NewPayment>,
) -> AppResult<(StatusCode, Json<Order>)> {
    Ok((
        StatusCode::CREATED,
        Json(orders::add_payment(&s.pool, shop.by()?, id, &body).await?),
    ))
}

#[utoipa::path(
    put,
    path = "/orders/{id}/payments/{payment_id}/fee",
    summary = "Set what was kept of a payment, such as by a card processor",
    responses((status = 200, body = Order)),
)]
async fn set_payment_fee(
    State(s): State<AppState>,
    shop: InShop,
    Path((id, payment_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<SetPaymentFee>,
) -> AppResult<Json<Order>> {
    Ok(Json(
        orders::set_payment_fee(&s.pool, shop.by()?, id, payment_id, body.fee).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/orders/{id}/costs",
    summary = "Set what an order cost besides its prints: postage, packaging, your time",
    responses((status = 200, body = Order)),
)]
async fn set_costs(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
    Json(body): Json<SetOrderCosts>,
) -> AppResult<Json<Order>> {
    Ok(Json(
        orders::set_costs(&s.pool, shop.by()?, id, &body).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/orders/{id}/payments/{payment_id}/void",
    summary = "Void a payment or refund: it stays on the order, but no longer counts",
    responses((status = 200, body = Order)),
)]
async fn void_payment(
    State(s): State<AppState>,
    shop: InShop,
    Path((id, payment_id)): Path<(Uuid, Uuid)>,
) -> AppResult<Json<Order>> {
    Ok(Json(
        orders::void_payment(&s.pool, shop.by()?, id, payment_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/orders/tax",
    summary = "Whether the shop works tax out from saved rates, and its tax ID",
    responses((status = 200, body = TaxSettings)),
)]
async fn get_tax_settings(State(s): State<AppState>, shop: InShop) -> AppResult<Json<TaxSettings>> {
    Ok(Json(orders::tax_settings(&s.pool, shop.id()).await?))
}

#[utoipa::path(
    put,
    path = "/orders/tax",
    summary = "Turn working out tax on or off, and set the shop's tax country and ID",
    responses((status = 200, body = TaxSettings)),
)]
async fn put_tax_settings(
    State(s): State<AppState>,
    shop: InShop,
    Json(body): Json<TaxSettings>,
) -> AppResult<Json<TaxSettings>> {
    let me = shop.owner()?;
    Ok(Json(orders::set_tax_settings(&s.pool, me, &body).await?))
}

#[utoipa::path(
    get,
    path = "/orders/tax-rates",
    summary = "The shop's tax rates, archived ones too, with their parts",
    responses((status = 200, body = [TaxRate])),
)]
async fn tax_rates(State(s): State<AppState>, shop: InShop) -> AppResult<Json<Vec<TaxRate>>> {
    Ok(Json(orders::tax_rates(&s.pool, shop.id()).await?))
}

#[utoipa::path(
    post,
    path = "/orders/tax-rates",
    summary = "Keep a tax rate, in one to eight parts",
    responses((status = 201, body = TaxRate)),
)]
async fn add_tax_rate(
    State(s): State<AppState>,
    shop: InShop,
    Json(body): Json<NewTaxRate>,
) -> AppResult<(StatusCode, Json<TaxRate>)> {
    let me = shop.owner()?;
    Ok((
        StatusCode::CREATED,
        Json(orders::add_tax_rate(&s.pool, me, &body).await?),
    ))
}

#[utoipa::path(
    put,
    path = "/orders/tax-rates/{id}",
    summary = "Change a tax rate; orders that used it keep their own copy",
    responses((status = 200, body = TaxRate)),
)]
async fn update_tax_rate(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
    Json(body): Json<NewTaxRate>,
) -> AppResult<Json<TaxRate>> {
    let me = shop.owner()?;
    Ok(Json(orders::update_tax_rate(&s.pool, me, id, &body).await?))
}

#[utoipa::path(
    delete,
    path = "/orders/tax-rates/{id}",
    summary = "Delete a tax rate no order has used; archive one that has",
    responses((status = 204), (status = 409, description = "An order has used it")),
)]
async fn remove_tax_rate(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    let me = shop.owner()?;
    orders::delete_tax_rate(&s.pool, me, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/orders/tax-rates/{id}/archive",
    summary = "Archive a tax rate, so new orders don't offer it",
    responses((status = 200, body = TaxRate)),
)]
async fn archive_tax_rate(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
) -> AppResult<Json<TaxRate>> {
    let me = shop.owner()?;
    Ok(Json(
        orders::set_tax_rate_archived(&s.pool, me, id, true).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/orders/tax-rates/{id}/unarchive",
    summary = "Bring back an archived tax rate",
    responses((status = 200, body = TaxRate)),
)]
async fn unarchive_tax_rate(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
) -> AppResult<Json<TaxRate>> {
    let me = shop.owner()?;
    Ok(Json(
        orders::set_tax_rate_archived(&s.pool, me, id, false).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/packages",
    summary = "The boxes and mailers you send orders in",
    responses((status = 200, body = [Package])),
)]
async fn packages(State(s): State<AppState>, shop: InShop) -> AppResult<Json<Vec<Package>>> {
    Ok(Json(orders::packages(&s.pool, shop.id()).await?))
}

#[utoipa::path(
    post,
    path = "/packages",
    summary = "Add a package size",
    responses((status = 201, body = Package)),
)]
async fn add_package(
    State(s): State<AppState>,
    shop: InShop,
    Json(body): Json<NewPackage>,
) -> AppResult<(StatusCode, Json<Package>)> {
    let me = shop.owner()?;
    Ok((
        StatusCode::CREATED,
        Json(orders::add_package(&s.pool, me, &body).await?),
    ))
}

#[utoipa::path(
    put,
    path = "/packages/{id}",
    summary = "Change a package size",
    responses((status = 200, body = Package)),
)]
async fn update_package(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
    Json(body): Json<NewPackage>,
) -> AppResult<Json<Package>> {
    let me = shop.owner()?;
    Ok(Json(orders::update_package(&s.pool, me, id, &body).await?))
}

#[utoipa::path(
    delete,
    path = "/packages/{id}",
    summary = "Delete a package size; orders sent in it keep their weight",
    responses((status = 204)),
)]
async fn remove_package(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    let me = shop.owner()?;
    orders::delete_package(&s.pool, me, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    put,
    path = "/orders/parcels",
    summary = "Set what orders are sent in and weigh",
    description = "All or none. The orders keep their `version`.",
    responses((status = 204)),
)]
async fn set_parcels(
    State(s): State<AppState>,
    shop: InShop,
    Json(body): Json<NewParcels>,
) -> AppResult<StatusCode> {
    orders::set_parcels(&s.pool, shop.writer()?, &body.parcels).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, serde::Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
struct ParcelFile {
    /// The orders' ids, with commas between; at most 500.
    ids: String,
}

#[utoipa::path(
    get,
    path = "/orders/pirate-ship.csv",
    summary = "Orders as a file Pirate Ship reads",
    description = "Each order's address, package and weight, to upload at Pirate Ship and buy \
                   the labels there. Every order needs an address.",
    params(ParcelFile),
    responses((status = 200, description = "A CSV file, one row per order.", body = String, content_type = "text/csv")),
)]
async fn pirate_ship_csv(
    State(s): State<AppState>,
    shop: InShop,
    Query(f): Query<ParcelFile>,
) -> AppResult<impl axum::response::IntoResponse> {
    let ids = f
        .ids
        .split(',')
        .filter(|i| !i.trim().is_empty())
        .map(|i| {
            i.trim()
                .parse::<Uuid>()
                .map_err(|_| AppError::BadRequest("that isn't an order's id".into()))
        })
        .collect::<AppResult<Vec<_>>>()?;
    let csv = orders::pirate_ship_csv(&s.pool, shop.id(), &ids).await?;
    let day = chrono::Utc::now().format("%Y-%m-%d");
    Ok(csv_file(&format!("rollcall-pirate-ship-{day}.csv"), csv))
}

#[utoipa::path(
    get,
    path = "/payment-methods",
    summary = "The ways you take payment, as listed on invoices",
    responses((status = 200, body = [PaymentMethod])),
)]
async fn payment_methods(
    State(s): State<AppState>,
    shop: InShop,
) -> AppResult<Json<Vec<PaymentMethod>>> {
    Ok(Json(orders::payment_methods(&s.pool, shop.id()).await?))
}

#[utoipa::path(
    post,
    path = "/payment-methods",
    summary = "Add a way you take payment",
    responses((status = 201, body = PaymentMethod)),
)]
async fn add_payment_method(
    State(s): State<AppState>,
    shop: InShop,
    Json(body): Json<NewPaymentMethod>,
) -> AppResult<(StatusCode, Json<PaymentMethod>)> {
    let me = shop.owner()?;
    Ok((
        StatusCode::CREATED,
        Json(orders::add_payment_method(&s.pool, me, &body).await?),
    ))
}

#[utoipa::path(
    put,
    path = "/payment-methods/{id}",
    summary = "Change a way you take payment",
    responses((status = 200, body = PaymentMethod)),
)]
async fn update_payment_method(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
    Json(body): Json<NewPaymentMethod>,
) -> AppResult<Json<PaymentMethod>> {
    let me = shop.owner()?;
    Ok(Json(
        orders::update_payment_method(&s.pool, me, id, &body).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/payment-methods/{id}",
    summary = "Delete a way you take payment; payments made that way keep its name",
    responses((status = 204)),
)]
async fn remove_payment_method(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    let me = shop.owner()?;
    orders::delete_payment_method(&s.pool, me, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/orders/etsy",
    summary = "Your Etsy app and shop, and how reading its orders last went",
    responses((status = 200, body = EtsyStatus)),
)]
async fn etsy_status(State(s): State<AppState>, shop: InShop) -> AppResult<Json<EtsyStatus>> {
    Ok(Json(crate::repo::etsy::status(&s.pool, shop.id()).await?))
}

#[utoipa::path(
    put,
    path = "/orders/etsy",
    summary = "Save your Etsy app's keystring and shared secret",
    description = "From etsy.com/developers/your-apps. A different keystring signs Rollcall out \
                   of the shop the old app was signed in to.",
    request_body = SaveEtsy,
    responses((status = 200, body = EtsyStatus)),
)]
async fn save_etsy(
    State(s): State<AppState>,
    shop: InShop,
    Json(body): Json<SaveEtsy>,
) -> AppResult<Json<EtsyStatus>> {
    let me = shop.owner()?;
    Ok(Json(crate::repo::etsy::save(&s.pool, me, &body).await?))
}

#[utoipa::path(
    delete,
    path = "/orders/etsy",
    summary = "Forget your Etsy app and the sign-in to your shop",
    description = "The orders that came from Etsy stay.",
    responses((status = 204)),
)]
async fn remove_etsy(State(s): State<AppState>, shop: InShop) -> AppResult<StatusCode> {
    let me = shop.owner()?;
    crate::repo::etsy::delete(&s.pool, me).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/orders/etsy/connect",
    summary = "Start signing in to your Etsy shop",
    description = "Answers the Etsy address to send the browser to. Etsy sends it back to \
                   `redirect_uri` with a code for `POST /orders/etsy/callback`.",
    request_body = EtsyConnect,
    responses((status = 200, body = EtsyConnectUrl)),
)]
async fn etsy_connect(
    State(s): State<AppState>,
    shop: InShop,
    Json(body): Json<EtsyConnect>,
) -> AppResult<Json<EtsyConnectUrl>> {
    let me = shop.owner()?;
    let url = crate::etsy::connect(&s.pool, me, &body.redirect_uri).await?;
    Ok(Json(EtsyConnectUrl { url }))
}

#[utoipa::path(
    post,
    path = "/orders/etsy/callback",
    summary = "Finish signing in to your Etsy shop with the code Etsy sent back",
    request_body = EtsyCallback,
    responses((status = 200, body = EtsyStatus)),
)]
async fn etsy_callback(
    State(s): State<AppState>,
    shop: InShop,
    Json(body): Json<EtsyCallback>,
) -> AppResult<Json<EtsyStatus>> {
    let me = shop.owner()?;
    Ok(Json(
        crate::etsy::finish(&s.pool, me, &body.code, &body.state).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/orders/etsy/sync",
    summary = "Read your Etsy orders now",
    description = "New paid orders come in with their buyer and address; orders shipped or \
                   cancelled on Etsy move on. It also happens every 15 minutes.",
    responses((status = 200, body = EtsySync)),
)]
async fn etsy_sync(State(s): State<AppState>, shop: InShop) -> AppResult<Json<EtsySync>> {
    let me = shop.writer()?;
    let result = crate::etsy::sync(&s.pool, &s.events, me).await;
    let status = crate::repo::etsy::status(&s.pool, me).await?;
    let (added, updated) = result?;
    Ok(Json(EtsySync {
        added,
        updated,
        status,
    }))
}

#[utoipa::path(
    get,
    path = "/orders/woocommerce",
    summary = "Your WooCommerce store, and how reading its orders last went",
    responses((status = 200, body = WooStatus)),
)]
async fn woo_status(State(s): State<AppState>, shop: InShop) -> AppResult<Json<WooStatus>> {
    Ok(Json(crate::repo::woo::status(&s.pool, shop.id()).await?))
}

#[utoipa::path(
    put,
    path = "/orders/woocommerce",
    summary = "Save your WooCommerce store's address and a key to it",
    description = "The key is made in WooCommerce › Settings › Advanced › REST API, with Read \
                   permission. It's tried at the store before it's saved. Another store needs \
                   its own key.",
    request_body = SaveWoo,
    responses((status = 200, body = WooStatus)),
)]
async fn save_woo(
    State(s): State<AppState>,
    shop: InShop,
    Json(body): Json<SaveWoo>,
) -> AppResult<Json<WooStatus>> {
    let me = shop.owner()?;
    Ok(Json(crate::woo::save(&s.pool, me, &body).await?))
}

#[utoipa::path(
    delete,
    path = "/orders/woocommerce",
    summary = "Forget your WooCommerce store and the key to it",
    description = "The orders that came from it stay.",
    responses((status = 204)),
)]
async fn remove_woo(State(s): State<AppState>, shop: InShop) -> AppResult<StatusCode> {
    let me = shop.owner()?;
    crate::repo::woo::delete(&s.pool, me).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/orders/woocommerce/sync",
    summary = "Read your WooCommerce orders now",
    description = "New orders come in with their customer and addresses; orders paid, completed \
                   or cancelled at the store move on. It also happens every 15 minutes. Nothing \
                   is changed at the store.",
    responses((status = 200, body = WooSync)),
)]
async fn woo_sync(State(s): State<AppState>, shop: InShop) -> AppResult<Json<WooSync>> {
    let me = shop.writer()?;
    let (added, updated) = crate::woo::sync(&s.pool, &s.events, me).await?;
    Ok(Json(WooSync {
        added,
        updated,
        status: crate::repo::woo::status(&s.pool, me).await?,
    }))
}

#[utoipa::path(
    get,
    path = "/orders/stripe",
    summary = "The Stripe key your payment links are made with",
    responses((status = 200, body = StripeStatus)),
)]
async fn stripe_status(State(s): State<AppState>, shop: InShop) -> AppResult<Json<StripeStatus>> {
    Ok(Json(crate::repo::stripe::status(&s.pool, shop.id()).await?))
}

#[utoipa::path(
    put,
    path = "/orders/stripe",
    summary = "Save a Stripe key to make payment links with",
    description = "A restricted key, made in Stripe's Dashboard, that can write Payment Links \
                   and Checkout Sessions, and read Payment Intents, Charges and Balance \
                   Transactions. It's tried at Stripe before it's saved.",
    request_body = SaveStripe,
    responses((status = 200, body = StripeStatus)),
)]
async fn save_stripe(
    State(s): State<AppState>,
    shop: InShop,
    Json(body): Json<SaveStripe>,
) -> AppResult<Json<StripeStatus>> {
    let me = shop.owner()?;
    Ok(Json(
        crate::stripe::save(&s.pool, me, &body.secret_key).await?,
    ))
}

/// `DELETE /orders/stripe`
#[derive(Debug, serde::Deserialize, utoipa::IntoParams)]
struct RemoveStripe {
    /// Forget the key even when its open links can't be closed. They can
    /// still be paid then, and those payments never show here.
    #[serde(default)]
    anyway: bool,
}

#[utoipa::path(
    delete,
    path = "/orders/stripe",
    summary = "Close your open Stripe links and forget the key",
    description = "The payments recorded from them stay.",
    params(RemoveStripe),
    responses((status = 204)),
)]
async fn remove_stripe(
    State(s): State<AppState>,
    shop: InShop,
    Query(how): Query<RemoveStripe>,
) -> AppResult<StatusCode> {
    let me = shop.owner()?;
    crate::stripe::remove(&s.pool, me, how.anyway).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/orders/{id}/stripe-link",
    summary = "Make a Stripe payment link for what an order asks for",
    description = "One link is open at a time: the one there is comes back while it still asks \
                   for the right amount, and is closed otherwise. A payment on it is recorded \
                   with Stripe's fee within a few minutes.",
    request_body = NewStripeLink,
    responses((status = 200, body = Order)),
)]
async fn add_stripe_link(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
    Json(body): Json<NewStripeLink>,
) -> AppResult<Json<Order>> {
    let me = shop.writer()?;
    Ok(Json(crate::stripe::make(&s.pool, me, id, body.asks).await?))
}

#[utoipa::path(
    delete,
    path = "/orders/{id}/stripe-link",
    summary = "Close an order's open Stripe payment link",
    responses((status = 200, body = Order)),
)]
async fn close_stripe_link(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Order>> {
    let me = shop.writer()?;
    Ok(Json(crate::stripe::close(&s.pool, me, id).await?))
}

#[utoipa::path(
    post,
    path = "/orders/{id}/stripe-link/check",
    summary = "Ask Stripe now whether an order's payment links were paid",
    description = "It also happens by itself every few minutes.",
    responses((status = 200, body = Order)),
)]
async fn check_stripe_link(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Order>> {
    let me = shop.writer()?;
    Ok(Json(crate::stripe::check_order(&s.pool, me, id).await?))
}

#[utoipa::path(
    get,
    path = "/orders/quote-links",
    summary = "Whether customers can be sent links to their quotes",
    responses((status = 200, body = QuoteLinksEnabled)),
)]
async fn quote_links_enabled(
    State(s): State<AppState>,
    axum::Extension(site): axum::Extension<std::sync::Arc<crate::site::Site>>,
    _: InShop,
) -> AppResult<Json<QuoteLinksEnabled>> {
    let enabled = orders::quote_links_on(&s.pool).await?;
    Ok(Json(QuoteLinksEnabled {
        enabled,
        origin: site.public_origin(),
    }))
}

#[utoipa::path(
    post,
    path = "/orders/{id}/quote-link",
    summary = "Make a link for a quote's customer to look at it and accept it",
    description = "In place of the link it had. It works until the quote's last day (a year at most), or for 30 \
                   days, and only while the quote says what it says now. The token is shown only \
                   here. 409 when the order isn't at `version` any more.",
    request_body = NewQuoteLink,
    responses((status = 201, body = MadeQuoteLink)),
)]
async fn add_quote_link(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
    Json(body): Json<NewQuoteLink>,
) -> AppResult<(StatusCode, Json<MadeQuoteLink>)> {
    let token = orders::make_quote_link(&s.pool, &s.uploads, shop.by()?, id, &body).await?;
    let order = orders::get(&s.pool, shop.id(), id).await?;
    Ok((StatusCode::CREATED, Json(MadeQuoteLink { token, order })))
}

#[utoipa::path(
    delete,
    path = "/orders/{id}/quote-link",
    summary = "Cancel the link a quote's customer has",
    description = "Nobody can open it any more. What a customer accepted stays on the order.",
    responses((status = 200, body = Order)),
)]
async fn cancel_quote_link(
    State(s): State<AppState>,
    shop: InShop,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Order>> {
    orders::cancel_quote_link(&s.pool, shop.by()?, id).await?;
    Ok(Json(orders::get(&s.pool, shop.id(), id).await?))
}

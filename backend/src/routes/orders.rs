use crate::openapi::area;
use crate::{
    AppState,
    auth::CurrentUser,
    error::{AppError, AppResult},
    models::{
        Customer, EmailInvoice, EtsyCallback, EtsyConnect, EtsyConnectUrl, EtsyStatus, EtsySync,
        HistoryEntry, InvoiceEmailSettings, InvoiceSettings, KeepDocument, LinkOrderPrint,
        MarkPrinted, NewAddress, NewCustomer, NewOrder, NewPayment, NewPaymentMethod, Order,
        OrderDocument, OrderFilter, OrderSettings, PaymentMethod, SaveEtsy, SetOrderStatus,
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

pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "Orders",
        OpenApiRouter::default()
            .routes(routes!(get_settings, put_settings))
            .routes(routes!(get_invoice_settings, put_invoice_settings))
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
            .routes(routes!(list, create))
            .routes(routes!(show, update))
            .routes(routes!(archive))
            .routes(routes!(unarchive))
            .routes(routes!(set_status))
            .routes(routes!(history))
            .routes(routes!(refresh_details))
            .routes(routes!(link_print))
            .routes(routes!(mark_printed))
            .routes(routes!(unlink_print))
            .routes(routes!(customers, create_customer))
            .routes(routes!(customer, update_customer, remove_customer))
            .routes(routes!(archive_customer))
            .routes(routes!(unarchive_customer))
            .routes(routes!(add_address))
            .routes(routes!(update_address, remove_address))
            .routes(routes!(add_payment))
            .routes(routes!(void_payment))
            .routes(routes!(payment_methods, add_payment_method))
            .routes(routes!(update_payment_method, remove_payment_method))
            .routes(routes!(etsy_status, save_etsy, remove_etsy))
            .routes(routes!(etsy_connect))
            .routes(routes!(etsy_callback))
            .routes(routes!(etsy_sync)),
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
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<InvoiceSettings>> {
    Ok(Json(orders::invoice_settings(&s.pool, me.id).await?))
}

#[utoipa::path(
    put,
    path = "/orders/invoice",
    summary = "Change what your invoices and quotes carry",
    responses((status = 200, body = InvoiceSettings)),
)]
async fn put_invoice_settings(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<InvoiceSettings>,
) -> AppResult<Json<InvoiceSettings>> {
    Ok(Json(
        orders::set_invoice_settings(&s.pool, me.id, &body).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/orders/email",
    summary = "How your invoices and quotes are emailed to customers",
    responses((status = 200, body = InvoiceEmailSettings)),
)]
async fn get_email_settings(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<InvoiceEmailSettings>> {
    Ok(Json(orders::email_settings(&s.pool, me.id).await?))
}

#[utoipa::path(
    put,
    path = "/orders/email",
    summary = "Change how your invoices and quotes are emailed",
    responses((status = 200, body = InvoiceEmailSettings)),
)]
async fn put_email_settings(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<InvoiceEmailSettings>,
) -> AppResult<Json<InvoiceEmailSettings>> {
    Ok(Json(
        orders::set_email_settings(&s.pool, me.id, &body).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/orders/{id}/email",
    summary = "Email an order's invoice or quote to a customer",
    description = "Sent with the mail server under Settings › Email, from its address with \
                   your business name, replies going to your reply-to address. 503 with \
                   the reason when it can't be sent. Noted in the order's history. A \
                   member sends only to the order's customer's saved address, at most 20 \
                   an hour (429 past that), and only with Orders turned on.",
    responses((status = 200, body = Order)),
)]
async fn email_invoice(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<EmailInvoice>,
) -> AppResult<Json<Order>> {
    Ok(Json(
        orders::email(
            &s.pool,
            &s.uploads,
            orders::By::user(me.id),
            me.is_admin,
            id,
            &body,
        )
        .await?,
    ))
}

#[utoipa::path(
    get,
    path = "/orders/settings",
    summary = "Whether Orders is turned on for you",
    responses((status = 200, body = OrderSettings)),
)]
async fn get_settings(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<OrderSettings>> {
    Ok(Json(orders::settings(&s.pool, me.id).await?))
}

#[utoipa::path(
    put,
    path = "/orders/settings",
    summary = "Turn Orders on or off for you",
    responses((status = 200, body = OrderSettings)),
)]
async fn put_settings(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<OrderSettings>,
) -> AppResult<Json<OrderSettings>> {
    Ok(Json(orders::set_settings(&s.pool, me.id, &body).await?))
}

#[utoipa::path(
    get,
    path = "/orders",
    summary = "Your orders, newest first",
    params(OrderFilter),
    responses((status = 200, body = [Order])),
)]
async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Query(f): Query<OrderFilter>,
) -> AppResult<Json<Vec<Order>>> {
    Ok(Json(orders::list(&s.pool, me.id, &f).await?))
}

#[utoipa::path(
    post,
    path = "/orders",
    summary = "Add an order",
    responses((status = 201, body = Order)),
)]
async fn create(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<NewOrder>,
) -> AppResult<(StatusCode, Json<Order>)> {
    Ok((
        StatusCode::CREATED,
        Json(orders::create(&s.pool, orders::By::user(me.id), &body).await?),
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
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Order>> {
    Ok(Json(orders::get(&s.pool, me.id, id).await?))
}

#[utoipa::path(
    put,
    path = "/orders/{id}",
    summary = "Change an order and its items",
    responses((status = 200, body = Order)),
)]
async fn update(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<NewOrder>,
) -> AppResult<Json<Order>> {
    Ok(Json(
        orders::update(&s.pool, orders::By::user(me.id), id, &body).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/orders/{id}/archive",
    summary = "Archive an order that's a quote, shipped, completed or cancelled, hiding it from the lists",
    responses((status = 200, body = Order)),
)]
async fn archive(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Order>> {
    Ok(Json(
        orders::archive(&s.pool, orders::By::user(me.id), id, true).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/orders/{id}/unarchive",
    summary = "Bring an archived order back to the lists",
    responses((status = 200, body = Order)),
)]
async fn unarchive(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Order>> {
    Ok(Json(
        orders::archive(&s.pool, orders::By::user(me.id), id, false).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/orders/{id}/status",
    summary = "Move an order to another status, with a note",
    responses((status = 200, body = Order)),
)]
async fn set_status(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<SetOrderStatus>,
) -> AppResult<Json<Order>> {
    Ok(Json(
        orders::set_status(
            &s.pool,
            orders::By::user(me.id),
            id,
            body.status,
            body.note.as_deref(),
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
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Order>> {
    Ok(Json(
        orders::refresh_details(&s.pool, orders::By::user(me.id), id).await?,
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
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Vec<OrderDocument>>> {
    Ok(Json(orders::documents(&s.pool, me.id, id).await?))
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
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<KeepDocument>,
) -> AppResult<(StatusCode, Json<OrderDocument>)> {
    let doc =
        orders::keep_download(&s.pool, &s.uploads, orders::By::user(me.id), id, &body).await?;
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
    CurrentUser(me): CurrentUser,
    Path((id, document_id)): Path<(Uuid, Uuid)>,
) -> AppResult<Response> {
    let (path, name) = orders::document_file(&s.pool, &s.uploads, me.id, id, document_id).await?;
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
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Vec<HistoryEntry>>> {
    Ok(Json(orders::order_history(&s.pool, me.id, id).await?))
}

#[utoipa::path(
    post,
    path = "/orders/{id}/items/{item_id}/prints",
    summary = "Count a print toward an order's item",
    responses((status = 200, body = Order)),
)]
async fn link_print(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, item_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<LinkOrderPrint>,
) -> AppResult<Json<Order>> {
    Ok(Json(
        orders::link_print(&s.pool, orders::By::user(me.id), id, item_id, &body).await?,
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
    CurrentUser(me): CurrentUser,
    Path((id, item_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<MarkPrinted>,
) -> AppResult<Json<Order>> {
    Ok(Json(
        orders::set_printed_by_hand(&s.pool, orders::By::user(me.id), id, item_id, &body).await?,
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
    CurrentUser(me): CurrentUser,
    Path((id, item_id, print_id)): Path<(Uuid, Uuid, Uuid)>,
) -> AppResult<Json<Order>> {
    Ok(Json(
        orders::unlink_print(&s.pool, orders::By::user(me.id), id, item_id, print_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/customers",
    summary = "Your customers",
    responses((status = 200, body = [Customer])),
)]
async fn customers(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<Customer>>> {
    Ok(Json(orders::customers(&s.pool, me.id).await?))
}

#[utoipa::path(
    post,
    path = "/customers",
    summary = "Add a customer",
    responses((status = 201, body = Customer)),
)]
async fn create_customer(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<NewCustomer>,
) -> AppResult<(StatusCode, Json<Customer>)> {
    Ok((
        StatusCode::CREATED,
        Json(orders::create_customer(&s.pool, me.id, &body).await?),
    ))
}

#[utoipa::path(
    get,
    path = "/customers/{id}",
    summary = "One customer",
    responses((status = 200, body = Customer)),
)]
async fn customer(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Customer>> {
    Ok(Json(orders::customer(&s.pool, me.id, id).await?))
}

#[utoipa::path(
    put,
    path = "/customers/{id}",
    summary = "Change a customer",
    responses((status = 200, body = Customer)),
)]
async fn update_customer(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<NewCustomer>,
) -> AppResult<Json<Customer>> {
    Ok(Json(
        orders::update_customer(&s.pool, me.id, id, &body).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/customers/{id}/archive",
    summary = "Archive a customer, leaving them out of the lists; their orders keep them",
    responses((status = 200, body = Customer)),
)]
async fn archive_customer(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Customer>> {
    Ok(Json(
        orders::archive_customer(&s.pool, me.id, id, true).await?,
    ))
}

#[utoipa::path(
    post,
    path = "/customers/{id}/unarchive",
    summary = "Bring an archived customer back to the lists",
    responses((status = 200, body = Customer)),
)]
async fn unarchive_customer(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Customer>> {
    Ok(Json(
        orders::archive_customer(&s.pool, me.id, id, false).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/customers/{id}",
    summary = "Delete a customer with no orders; one with orders is archived instead",
    responses((status = 204)),
)]
async fn remove_customer(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    orders::delete_customer(&s.pool, me.id, id).await?;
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
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<NewAddress>,
) -> AppResult<(StatusCode, Json<Customer>)> {
    Ok((
        StatusCode::CREATED,
        Json(orders::add_address(&s.pool, me.id, id, &body).await?),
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
    CurrentUser(me): CurrentUser,
    Path((id, address_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<NewAddress>,
) -> AppResult<Json<Customer>> {
    Ok(Json(
        orders::update_address(&s.pool, me.id, id, address_id, &body).await?,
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
    CurrentUser(me): CurrentUser,
    Path((id, address_id)): Path<(Uuid, Uuid)>,
) -> AppResult<Json<Customer>> {
    Ok(Json(
        orders::delete_address(&s.pool, me.id, id, address_id).await?,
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
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<NewPayment>,
) -> AppResult<(StatusCode, Json<Order>)> {
    Ok((
        StatusCode::CREATED,
        Json(orders::add_payment(&s.pool, orders::By::user(me.id), id, &body).await?),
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
    CurrentUser(me): CurrentUser,
    Path((id, payment_id)): Path<(Uuid, Uuid)>,
) -> AppResult<Json<Order>> {
    Ok(Json(
        orders::void_payment(&s.pool, orders::By::user(me.id), id, payment_id).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/payment-methods",
    summary = "The ways you take payment, as listed on invoices",
    responses((status = 200, body = [PaymentMethod])),
)]
async fn payment_methods(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<PaymentMethod>>> {
    Ok(Json(orders::payment_methods(&s.pool, me.id).await?))
}

#[utoipa::path(
    post,
    path = "/payment-methods",
    summary = "Add a way you take payment",
    responses((status = 201, body = PaymentMethod)),
)]
async fn add_payment_method(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<NewPaymentMethod>,
) -> AppResult<(StatusCode, Json<PaymentMethod>)> {
    Ok((
        StatusCode::CREATED,
        Json(orders::add_payment_method(&s.pool, me.id, &body).await?),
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
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<NewPaymentMethod>,
) -> AppResult<Json<PaymentMethod>> {
    Ok(Json(
        orders::update_payment_method(&s.pool, me.id, id, &body).await?,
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
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    orders::delete_payment_method(&s.pool, me.id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/orders/etsy",
    summary = "Your Etsy app and shop, and how reading its orders last went",
    responses((status = 200, body = EtsyStatus)),
)]
async fn etsy_status(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<EtsyStatus>> {
    Ok(Json(crate::repo::etsy::status(&s.pool, me.id).await?))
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
    CurrentUser(me): CurrentUser,
    Json(body): Json<SaveEtsy>,
) -> AppResult<Json<EtsyStatus>> {
    Ok(Json(crate::repo::etsy::save(&s.pool, me.id, &body).await?))
}

#[utoipa::path(
    delete,
    path = "/orders/etsy",
    summary = "Forget your Etsy app and the sign-in to your shop",
    description = "The orders that came from Etsy stay.",
    responses((status = 204)),
)]
async fn remove_etsy(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<StatusCode> {
    crate::repo::etsy::delete(&s.pool, me.id).await?;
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
    CurrentUser(me): CurrentUser,
    Json(body): Json<EtsyConnect>,
) -> AppResult<Json<EtsyConnectUrl>> {
    let url = crate::etsy::connect(&s.pool, me.id, &body.redirect_uri).await?;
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
    CurrentUser(me): CurrentUser,
    Json(body): Json<EtsyCallback>,
) -> AppResult<Json<EtsyStatus>> {
    Ok(Json(
        crate::etsy::finish(&s.pool, me.id, &body.code, &body.state).await?,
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
async fn etsy_sync(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<EtsySync>> {
    let result = crate::etsy::sync(&s.pool, &s.events, me.id).await;
    let status = crate::repo::etsy::status(&s.pool, me.id).await?;
    let (added, updated) = result?;
    Ok(Json(EtsySync {
        added,
        updated,
        status,
    }))
}

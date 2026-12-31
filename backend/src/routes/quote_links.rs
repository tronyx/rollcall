//! What a customer's link to their quote opens, for anyone who has it. The
//! link's secret is after the `#` of its address and comes in the body here,
//! so it's in no address a server or proxy writes to its log.

use crate::{
    AppState,
    error::{AppError, AppResult},
    models::{AcceptQuote, CustomerQuoteView, QuoteToken},
    openapi::area,
    ratelimit::{Limiter, limit_quote_links},
    repo::orders,
};
use axum::{
    Json,
    body::Body,
    extract::{DefaultBodyLimit, State},
    http::header,
    middleware,
    response::Response,
};
use std::sync::Arc;
use utoipa_axum::{
    router::{OpenApiRouter, UtoipaMethodRouterExt},
    routes,
};

/// More than a token and a name need.
const MAX_BODY: usize = 4 * 1024;

pub fn public_routes() -> OpenApiRouter<AppState> {
    let limit = Arc::new(Limiter::new(
        crate::ratelimit::QUOTE_LOOKS,
        crate::ratelimit::QUOTE_WINDOW,
    ));
    let limited = || middleware::from_fn_with_state(limit.clone(), limit_quote_links);
    area(
        "Customer links",
        OpenApiRouter::default()
            .routes(
                routes!(look)
                    .layer(DefaultBodyLimit::max(MAX_BODY))
                    .layer(limited()),
            )
            .routes(
                routes!(pdf)
                    .layer(DefaultBodyLimit::max(MAX_BODY))
                    .layer(limited()),
            )
            .routes(
                routes!(accept)
                    .layer(DefaultBodyLimit::max(MAX_BODY))
                    .layer(limited()),
            ),
    )
}

#[utoipa::path(
    post,
    path = "/customer/quote",
    summary = "The quote a customer's link opens",
    description = "The token is the sign-in. 404 for a link that was cancelled or never was, and \
                   while an admin has these links off. The quote is there while it can be \
                   accepted, and for 30 days once it was.",
    request_body = QuoteToken,
    responses((status = 200, body = CustomerQuoteView)),
)]
async fn look(
    State(s): State<AppState>,
    Json(body): Json<QuoteToken>,
) -> AppResult<Json<CustomerQuoteView>> {
    Ok(Json(orders::customer_quote(&s.pool, &body.token).await?))
}

#[utoipa::path(
    post,
    path = "/customer/quote/pdf",
    summary = "The PDF of the quote a customer's link opens",
    request_body = QuoteToken,
    responses((status = 200, description = "The PDF", content_type = "application/pdf")),
)]
async fn pdf(State(s): State<AppState>, Json(body): Json<QuoteToken>) -> AppResult<Response> {
    let (path, name) = orders::customer_quote_pdf(&s.pool, &s.uploads, &body.token).await?;
    // Sent as it's read, so many at once don't fill the memory.
    let file = tokio::fs::File::open(&path)
        .await
        .map_err(|_| AppError::NotFound("quote"))?;
    Response::builder()
        .header(header::CONTENT_TYPE, "application/pdf")
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{name}\""),
        )
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .body(Body::from_stream(tokio_util::io::ReaderStream::new(file)))
        .map_err(|e| AppError::Internal(e.into()))
}

#[utoipa::path(
    post,
    path = "/customer/quote/accept",
    summary = "Accept the quote a customer's link opens",
    description = "Keeps the name and the time. The order stays a quote: the shop is told, and \
                   confirms it. 409 once the quote changed, expired or was confirmed.",
    request_body = AcceptQuote,
    responses((status = 200, body = CustomerQuoteView)),
)]
async fn accept(
    State(s): State<AppState>,
    Json(body): Json<AcceptQuote>,
) -> AppResult<Json<CustomerQuoteView>> {
    if let Some(shop) = orders::accept_quote(&s.pool, &body.token, &body.name).await? {
        // The shop's open pages show it at once.
        s.events.send(crate::events::Change {
            topic: "orders".into(),
            client: None,
            users: crate::events::audience(&s.pool, shop).await?,
        });
    }
    Ok(Json(orders::customer_quote(&s.pool, &body.token).await?))
}

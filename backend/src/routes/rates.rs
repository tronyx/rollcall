//! Settings › Exchange rates: what 1 EUR buys in each currency, so totals in
//! several currencies add up. Anyone signed in can read them; only an admin
//! can type a rate or turn the daily fetch off.

use crate::openapi::area;
use crate::{
    AppState,
    auth::{Admin, CurrentUser, Rights},
    error::{AppError, AppResult},
    repo::rates::{self, ExchangeRates, UpdateExchangeRates},
};
use axum::{Json, extract::State};
use utoipa_axum::{router::OpenApiRouter, routes};

pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "Exchange rates",
        OpenApiRouter::default()
            .routes(routes!(list, update))
            .routes(routes!(fetch_now)),
    )
}

#[utoipa::path(
    get,
    path = "/exchange-rates",
    summary = "Exchange rates",
    description = "What 1 EUR buys in each currency, and whether Rollcall fetches the European Central Bank's rates once a day. A rate an admin typed wins over the fetched one. Totals in several currencies are added up in your default currency through EUR; a currency with no rate stays apart.",
    responses((status = 200, body = ExchangeRates)),
)]
async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    rights: Rights,
) -> AppResult<Json<ExchangeRates>> {
    Ok(Json(
        rates::overview(&s.pool, me.id, rights.is_admin()).await?,
    ))
}

#[utoipa::path(
    put,
    path = "/exchange-rates",
    summary = "Change the exchange rates",
    description = "Turns the daily fetch on or off, and sets or takes away typed rates (admins only). Each rate is what 1 EUR buys, from 0.000001 to 1000000000, kept to six decimal places. Null takes a typed rate away, so the bank's is used again. Changes only what it names. Turning the fetch on fetches soon. With it off, the bank's rates fetched before stay in use.",
    request_body = UpdateExchangeRates,
    responses((status = 200, body = ExchangeRates)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn update(
    State(s): State<AppState>,
    Admin(me): Admin,
    Json(body): Json<UpdateExchangeRates>,
) -> AppResult<Json<ExchangeRates>> {
    if rates::update(&s.pool, body).await? {
        s.rates.wake();
    }
    Ok(Json(rates::overview(&s.pool, me.id, true).await?))
}

#[utoipa::path(
    post,
    path = "/admin/exchange-rates/fetch",
    summary = "Fetch the exchange rates now",
    description = "Fetches the bank's rates now, as the daily fetch does (admins only). 409 when the fetch is turned off, and 503 with the reason when the rates couldn't be fetched; the old rates stay.",
    responses((status = 200, body = ExchangeRates)),
    security(("session" = ["admin"]), ("token" = ["admin"])),
)]
async fn fetch_now(State(s): State<AppState>, Admin(me): Admin) -> AppResult<Json<ExchangeRates>> {
    match s.rates.fetch(&s.pool).await {
        Ok(rates::Fetched::Stored(_)) => Ok(Json(rates::overview(&s.pool, me.id, true).await?)),
        Ok(rates::Fetched::Off) => Err(AppError::Conflict(
            "Fetching is turned off. Turn on Fetch rates once a day first.".into(),
        )),
        Err(e) => Err(AppError::Unavailable(format!(
            "The rates couldn't be fetched, so the old ones stay: {e:#}"
        ))),
    }
}

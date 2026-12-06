//! A list answered in pages: the body stays the array it always was, and
//! the paging goes in headers, so clients that never page see no change.

use crate::repo::page::Page;
use axum::{
    Json,
    http::{HeaderName, HeaderValue},
    response::{IntoResponse, Response},
};
use serde::Serialize;

/// The cursor for the page after this one; left out on the last page.
pub const NEXT_CURSOR: HeaderName = HeaderName::from_static("x-next-cursor");
/// How many rows match in all, where the list counts them.
pub const TOTAL_COUNT: HeaderName = HeaderName::from_static("x-total-count");

/// `?cursor=`: the `X-Next-Cursor` of the page before.
#[derive(Debug, Default, serde::Deserialize, utoipa::IntoParams)]
pub struct Cursor {
    pub cursor: Option<String>,
}

pub fn paged<T: Serialize>(page: Page<T>) -> Response {
    let mut res = Json(page.items).into_response();
    if let Some(v) = page
        .next_cursor
        .and_then(|c| HeaderValue::from_str(&c).ok())
    {
        res.headers_mut().insert(NEXT_CURSOR, v);
    }
    if let Some(total) = page.total {
        res.headers_mut()
            .insert(TOTAL_COUNT, HeaderValue::from(total));
    }
    res
}

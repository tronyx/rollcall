use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;

pub type AppResult<T> = Result<T, AppError>;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0} not found")]
    NotFound(&'static str),
    #[error("{0}")]
    BadRequest(String),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    Unauthorized(String),
    #[error("{0}")]
    Forbidden(String),
    /// Something Rollcall relies on, like the filament catalog, can't be reached.
    #[error("{0}")]
    Unavailable(String),
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

impl AppError {
    fn parts(&self) -> (StatusCode, &'static str, String) {
        match self {
            Self::NotFound(_) => (StatusCode::NOT_FOUND, "not_found", self.to_string()),
            Self::BadRequest(m) => (StatusCode::BAD_REQUEST, "bad_request", m.clone()),
            Self::Conflict(m) => (StatusCode::CONFLICT, "conflict", m.clone()),
            Self::Unauthorized(m) => (StatusCode::UNAUTHORIZED, "unauthorized", m.clone()),
            Self::Forbidden(m) => (StatusCode::FORBIDDEN, "forbidden", m.clone()),
            Self::Unavailable(m) => (StatusCode::SERVICE_UNAVAILABLE, "unavailable", m.clone()),
            Self::Database(sqlx::Error::RowNotFound) => (
                StatusCode::NOT_FOUND,
                "not_found",
                "record not found".into(),
            ),
            Self::Database(sqlx::Error::Database(db)) => {
                use sqlx::error::ErrorKind;
                // The constraint name, where the database reports one (PostgreSQL).
                let what = || db.constraint().unwrap_or(db.message()).to_string();
                match db.kind() {
                    ErrorKind::UniqueViolation => (
                        StatusCode::CONFLICT,
                        "conflict",
                        format!("already exists ({})", db.constraint().unwrap_or("unique")),
                    ),
                    ErrorKind::ForeignKeyViolation
                    | ErrorKind::CheckViolation
                    | ErrorKind::NotNullViolation => (
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "validation_failed",
                        format!("invalid value ({})", what()),
                    ),
                    _ if is_bad_value(db.as_ref()) => (
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "validation_failed",
                        format!("invalid value ({})", what()),
                    ),
                    _ => internal(),
                }
            }
            Self::Database(_) | Self::Internal(_) => internal(),
        }
    }
}

/// Values a column can't hold, which each database reports its own way:
/// invalid text, out of range, too long, or a bad date.
fn is_bad_value(db: &dyn sqlx::error::DatabaseError) -> bool {
    if let Some(my) = db.try_downcast_ref::<sqlx::mysql::MySqlDatabaseError>() {
        // Out of range, too long, truncated, incorrect value or date.
        return matches!(my.number(), 1264 | 1406 | 1265 | 1366 | 1292);
    }
    matches!(
        db.code().as_deref(),
        Some("22P02" | "22003" | "22001" | "22007" | "22008")
    )
}

fn internal() -> (StatusCode, &'static str, String) {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal",
        "internal server error".into(),
    )
}

/// The body every API error has: `{"error":{"code":...,"message":...}}`.
pub fn error_response(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        Json(json!({ "error": { "code": code, "message": message } })),
    )
        .into_response()
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code, message) = self.parts();
        if status.is_server_error() {
            tracing::error!(error = ?self, "request failed");
        }
        error_response(status, code, &message)
    }
}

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
    /// Something this Rollcall doesn't have, the way it is set up: 404,
    /// with why in the message as it is written.
    #[error("{0}")]
    NotHere(&'static str),
    #[error("{0}")]
    BadRequest(String),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    Unauthorized(String),
    #[error("{0}")]
    Forbidden(String),
    /// Refused for what the caller is, with a code of its own so the app
    /// can say it once and plainly: `view_only` for a view-only account,
    /// `token_scope` for an API token that may not do this.
    #[error("{message}")]
    Denied { code: &'static str, message: String },
    /// More was sent than Rollcall takes: a file over its limit, or one
    /// that would put an account over its storage limit.
    #[error("{0}")]
    TooLarge(String),
    /// Asked too often: 429, with when to try again in the message.
    #[error("{0}")]
    TooMany(String),
    /// Something Rollcall relies on, like the filament catalog, can't be reached.
    #[error("{0}")]
    Unavailable(String),
    /// A change the app should ask the person about first, or offer another
    /// way to make: 409 with a code of its own, and what the app needs to
    /// ask (`data`, an object) beside the error.
    #[error("{message}")]
    Ask {
        code: &'static str,
        message: String,
        data: serde_json::Value,
    },
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

impl AppError {
    fn parts(&self) -> (StatusCode, &'static str, String) {
        match self {
            Self::NotFound(_) | Self::NotHere(_) => {
                (StatusCode::NOT_FOUND, "not_found", self.to_string())
            }
            Self::BadRequest(m) => (StatusCode::BAD_REQUEST, "bad_request", m.clone()),
            Self::Conflict(m) => (StatusCode::CONFLICT, "conflict", m.clone()),
            Self::Unauthorized(m) => (StatusCode::UNAUTHORIZED, "unauthorized", m.clone()),
            Self::Forbidden(m) => (StatusCode::FORBIDDEN, "forbidden", m.clone()),
            Self::Denied { code, message } => (StatusCode::FORBIDDEN, code, message.clone()),
            Self::TooLarge(m) => (
                StatusCode::PAYLOAD_TOO_LARGE,
                "payload_too_large",
                m.clone(),
            ),
            Self::Unavailable(m) => (StatusCode::SERVICE_UNAVAILABLE, "unavailable", m.clone()),
            Self::TooMany(m) => (
                StatusCode::TOO_MANY_REQUESTS,
                "too_many_requests",
                m.clone(),
            ),
            Self::Ask { code, message, .. } => (StatusCode::CONFLICT, code, message.clone()),
            Self::Database(sqlx::Error::RowNotFound) => (
                StatusCode::NOT_FOUND,
                "not_found",
                "record not found".into(),
            ),
            Self::Database(sqlx::Error::Database(db)) => {
                use sqlx::error::ErrorKind;
                // In fixed words: the database's own text names tables and
                // columns and repeats values, and differs on each database.
                let refused = |message: String| {
                    tracing::debug!(
                        constraint = db.constraint(),
                        "the database refused a value: {}",
                        db.message()
                    );
                    (
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "validation_failed",
                        message,
                    )
                };
                match db.kind() {
                    ErrorKind::UniqueViolation => (
                        StatusCode::CONFLICT,
                        "conflict",
                        "That already exists.".into(),
                    ),
                    ErrorKind::ForeignKeyViolation => refused(
                        "That refers to something that isn't there (any more). Reload the \
                         page and try again."
                            .into(),
                    ),
                    ErrorKind::NotNullViolation => {
                        refused("A value that's needed is missing.".into())
                    }
                    ErrorKind::CheckViolation => refused(match field(db.as_ref()) {
                        Some(what) => format!("{what} isn't a value Rollcall accepts."),
                        None => "One of the values isn't one Rollcall accepts.".into(),
                    }),
                    _ if is_bad_value(db.as_ref()) => refused(
                        "One of the values is too long, too large or not in the form \
                         Rollcall expects."
                            .into(),
                    ),
                    _ => internal(),
                }
            }
            Self::Database(_) | Self::Internal(_) => internal(),
        }
    }
}

/// What a check that failed is about, in plain words, where the database
/// says enough to tell: PostgreSQL names the constraint after the column,
/// SQLite quotes the rule, and MySQL does for the constraints that are
/// named. Only these fixed words go into the answer.
fn field(db: &dyn sqlx::error::DatabaseError) -> Option<&'static str> {
    const FIELDS: &[(&str, &str)] = &[
        ("nozzle", "The nozzle temperature"),
        ("bed_temp", "The bed temperature"),
        ("bed_range", "The bed temperature"),
        ("speed", "The print speed"),
        ("drying", "The drying temperature or time"),
        ("td_value", "The TD value"),
        ("density", "The density"),
        ("diameter", "The diameter"),
        ("remaining", "The weight left"),
        ("initial_weight", "The spool's weight"),
        ("tare", "The empty spool's weight"),
        ("price", "The price"),
        ("currency", "The currency"),
        ("label_code", "The label code"),
        ("color_hex", "The color"),
        ("capacity", "The capacity"),
        ("humidity", "The humidity"),
    ];
    let said = format!("{} {}", db.constraint().unwrap_or(""), db.message()).to_lowercase();
    FIELDS
        .iter()
        .find(|(word, _)| said.contains(word))
        .map(|(_, what)| *what)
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
        if let Self::Ask { data, .. } = self {
            let mut body = json!({ "error": { "code": code, "message": message } });
            if let (Some(body), serde_json::Value::Object(more)) = (body.as_object_mut(), data) {
                for (k, v) in more {
                    body.entry(k).or_insert(v);
                }
            }
            return (status, Json(body)).into_response();
        }
        error_response(status, code, &message)
    }
}

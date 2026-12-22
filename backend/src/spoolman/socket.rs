//! The WebSocket Moonraker and Fluidd open: kept open and answered, with no
//! events sent.

use super::auth::Caller;
use crate::{
    AppState,
    error::{AppError, AppResult},
    repo::spoolman::{self as store},
};
use axum::{
    Extension,
    body::Bytes,
    extract::{
        FromRequestParts, Request, State,
        ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade},
    },
    http::header,
    response::{IntoResponse, Response},
};

pub(super) fn is_upgrade(req: &Request) -> bool {
    req.headers()
        .get(header::UPGRADE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("websocket"))
}

// ---------------------------------------------------------------------------
// The WebSocket
// ---------------------------------------------------------------------------

/// How often an open socket checks its token is still there, and pings.
pub(super) const SOCKET_CHECK: std::time::Duration = std::time::Duration::from_secs(30);

/// `GET /` asked to upgrade: the socket Fluidd opens. Not asked, there's
/// nothing here.
pub(super) async fn socket(
    State(s): State<AppState>,
    Extension(me): Extension<Caller>,
    req: Request,
) -> AppResult<Response> {
    if !is_upgrade(&req) {
        return Err(AppError::NotFound("path"));
    }
    Ok(upgrade(s, me, req).await)
}

pub(super) async fn upgrade(s: AppState, me: Caller, req: Request) -> Response {
    let (mut parts, _) = req.into_parts();
    match WebSocketUpgrade::from_request_parts(&mut parts, &s).await {
        Ok(ws) => ws.on_upgrade(move |socket| run_socket(socket, s, me.token_hash)),
        Err(rejection) => rejection.into_response(),
    }
}

/// Keeps a socket open: Moonraker reports filament use only while it has
/// one. A text message gets Spoolman's `{"status": "healthy"}`, pings are
/// answered, and the socket is closed when its token is deleted or the
/// server shuts down. No change events are sent: Moonraker finds a deleted
/// spool when its next report gets a 404.
pub(super) async fn run_socket(mut ws: WebSocket, s: AppState, token_hash: Vec<u8>) {
    let mut check = tokio::time::interval(SOCKET_CHECK);
    check.tick().await;
    loop {
        tokio::select! {
            msg = ws.recv() => match msg {
                Some(Ok(Message::Text(_))) => {
                    let healthy = Message::Text(r#"{"status":"healthy"}"#.into());
                    if ws.send(healthy).await.is_err() {
                        break;
                    }
                }
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                Some(Ok(_)) => {}
            },
            _ = check.tick() => {
                match store::token_user(&s.pool, &token_hash).await {
                    Ok(Some(_)) => {
                        if ws.send(Message::Ping(Bytes::new())).await.is_err() {
                            break;
                        }
                    }
                    Ok(None) => {
                        let _ = ws
                            .send(Message::Close(Some(CloseFrame {
                                code: 1008,
                                reason: "The Spoolman token was deleted.".into(),
                            })))
                            .await;
                        break;
                    }
                    Err(e) => tracing::warn!("a Spoolman socket couldn't check its token: {e}"),
                }
            }
            _ = s.events.closed() => {
                let _ = ws
                    .send(Message::Close(Some(CloseFrame {
                        code: 1001,
                        reason: "Rollcall is shutting down.".into(),
                    })))
                    .await;
                break;
            }
        }
    }
}

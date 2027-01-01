use crate::openapi::area;
use crate::{
    AppState,
    auth::CurrentUser,
    error::{AppError, AppResult},
    gcode,
    models::{
        AssignSlot, ByHandPrint, PhotoOwner, Print, PrintFilter, SlicerProfile, SplitSlot,
        UpdatePrint,
    },
    repo::{activity, photos, prints, projects},
};
use axum::{
    Json,
    body::{Body, HttpBody},
    extract::{Path, Query, State},
    http::StatusCode,
    response::Response,
};
use http_body_util::BodyExt;
use serde::Deserialize;
use std::time::Duration;
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

/// Enough for a whole G-code file, for `curl --data-binary @print.gcode`. The
/// script and the web page send only the comment lines, a few kilobytes.
const MAX_GCODE_BYTES: u64 = 256 * 1024 * 1024;
/// An upload up to this size is the script's or the web page's, and is
/// read at once. A bigger one is a whole file, and takes a turn.
const SMALL_UPLOAD_BYTES: u64 = 1024 * 1024;
/// How many whole files are read at once. One takes little memory (only
/// the lines Rollcall reads are kept) but a while to come in.
static WHOLE_FILES: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);
/// How long a whole file waits for its turn before it's turned away.
const TURN_WAIT: Duration = Duration::from_secs(30);

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::default()
        .merge(area(
            "Prints",
            OpenApiRouter::default()
                .routes(routes!(list, create))
                .routes(routes!(by_hand))
                .routes(routes!(show, update, remove))
                .routes(routes!(add_slot))
                .routes(routes!(assign, remove_slot))
                .routes(routes!(again))
                .routes(routes!(printed))
                .routes(routes!(undo))
                .routes(routes!(split, unsplit))
                .routes(routes!(not_ran_out)),
        ))
        .merge(area(
            "Slicer profiles",
            OpenApiRouter::default()
                .routes(routes!(profiles, save_profile))
                .routes(routes!(delete_profile)),
        ))
}

#[derive(Deserialize, utoipa::IntoParams)]
struct CreateQuery {
    /// The file name the slicer saves; the extension is dropped.
    name: Option<String>,
    /// Log it as printed now, rather than waiting for the printer.
    #[serde(default)]
    printed: bool,
}

/// The print's name from a file name: "Benchy_PLA_1h2m.gcode" → "Benchy_PLA_1h2m".
pub(super) fn print_name(raw: Option<&str>) -> String {
    let base = raw
        .unwrap_or("")
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .trim();
    let lower = base.to_ascii_lowercase();
    let cut = [".gcode.3mf", ".gcode", ".3mf", ".bgcode"]
        .iter()
        .find(|ext| lower.ends_with(*ext))
        .map_or(base.len(), |ext| base.len() - ext.len());
    let name = base[..cut].trim();
    if name.is_empty() {
        "Untitled print".into()
    } else {
        name.chars().take(200).collect()
    }
}

/// `POST /api/prints?name=<file name>` with G-code (or just its comment lines)
/// as the body. 201 for a new print, 200 when the same upload came moments ago.
/// It waits to be printed (`awaiting_print`) unless `printed=true`.
#[utoipa::path(
    post,
    path = "/prints",
    summary = "Add a print from a sliced file",
    params(CreateQuery),
    request_body(content = crate::openapi::File, content_type = "application/octet-stream", description = "G-code (or just its comment lines), or a sliced 3MF. At most 256 MB."),
    responses(
        (status = 201, description = "The new print.", body = Print),
        (status = 200, description = "The same upload came moments ago: that print.", body = Print),
    ),
)]
async fn create(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Query(q): Query<CreateQuery>,
    body: Body,
) -> AppResult<(StatusCode, Json<Print>)> {
    let text = read_gcode(body, MAX_GCODE_BYTES).await?;
    let sliced = tokio::task::spawn_blocking(move || gcode::parse(&text))
        .await
        .map_err(anyhow::Error::from)?;
    let (print, new) = prints::create(
        &s.pool,
        me.id,
        &print_name(q.name.as_deref()),
        &sliced,
        q.printed,
    )
    .await?;
    if new && q.printed {
        activity::print(&s.pool, me.id, Some(me.id), &print, "from the slicer").await;
    }
    Ok((
        if new {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
        Json(print),
    ))
}

/// Reads an upload as it comes in, keeping only the lines that say what
/// the print uses: a file of hundreds of megabytes takes a few kilobytes
/// of memory, and one over `max` is turned away where it passes it.
async fn read_gcode(mut body: Body, max: u64) -> AppResult<String> {
    let too_large = || {
        AppError::TooLarge(format!(
            "G-code can be up to {} MB. The slicer script sends only the lines Rollcall reads.",
            max / 1024 / 1024
        ))
    };
    let size = body.size_hint();
    if size.lower() > max {
        return Err(too_large());
    }
    let _turn = if size.upper().is_some_and(|n| n <= SMALL_UPLOAD_BYTES) {
        None
    } else {
        match tokio::time::timeout(TURN_WAIT, WHOLE_FILES.acquire()).await {
            Ok(Ok(turn)) => Some(turn),
            _ => {
                return Err(AppError::Unavailable(
                    "Rollcall is reading other G-code files right now. Try again in a moment."
                        .into(),
                ));
            }
        }
    };
    let mut kept = gcode::Comments::new();
    let mut total = 0u64;
    while let Some(frame) = body.frame().await {
        let frame = frame.map_err(|e| AppError::BadRequest(format!("upload failed: {e}")))?;
        let Some(data) = frame.data_ref() else {
            continue;
        };
        total += data.len() as u64;
        if total > max {
            return Err(too_large());
        }
        kept.push(data).map_err(|e| {
            AppError::TooLarge(format!("That isn't a print Rollcall can read: {e}."))
        })?;
    }
    kept.finish()
        .map_err(|e| AppError::TooLarge(format!("That isn't a print Rollcall can read: {e}.")))
}

/// `POST /api/prints/by-hand`: logs a print without a slicer's file, with
/// one filament or several, each from its own spool. All or nothing.
#[utoipa::path(
    post,
    path = "/prints/by-hand",
    summary = "Log a print without a sliced file",
    responses((status = 201, body = Print)),
)]
async fn by_hand(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<ByHandPrint>,
) -> AppResult<(StatusCode, Json<Print>)> {
    let print = prints::log_several_by_hand(&s.pool, me.id, &body).await?;
    activity::print(&s.pool, me.id, Some(me.id), &print, "logged by hand").await;
    Ok((StatusCode::CREATED, Json(print)))
}

/// `GET /api/prints`: newest first, a page at a time. The answer is the
/// array it always was; `X-Next-Cursor` says there are older ones, and
/// `X-Total-Count` how many match in all.
#[utoipa::path(
    get,
    path = "/prints",
    summary = "Your prints, newest first",
    params(PrintFilter, super::paged::Cursor),
    responses((status = 200, body = [Print])),
)]
async fn list(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Query(f): Query<PrintFilter>,
    Query(at): Query<super::paged::Cursor>,
) -> AppResult<Response> {
    let page = prints::page(&s.pool, me.id, &f, at.cursor.as_deref()).await?;
    Ok(super::paged::paged(page))
}

#[utoipa::path(
    get,
    path = "/prints/{id}",
    summary = "One print",
    responses((status = 200, body = Print)),
)]
async fn show(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Print>> {
    Ok(Json(prints::get(&s.pool, me.id, id).await?))
}

/// Sets the print's project and whether it failed.
#[utoipa::path(
    put,
    path = "/prints/{id}",
    summary = "Set a print's project, whether it failed, its time and pieces",
    responses((status = 200, body = Print)),
)]
async fn update(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdatePrint>,
) -> AppResult<Json<Print>> {
    projects::set_print(
        &s.pool,
        me.id,
        id,
        body.project_id,
        body.outcome,
        body.failure_reason,
        body.failure_note,
        body.duration_s,
        body.pieces,
    )
    .await?;
    Ok(Json(prints::get(&s.pool, me.id, id).await?))
}

/// `POST /api/prints/{id}/again`: logs the same print once more.
/// `POST /api/prints/{id}/printed`: a waiting slice was printed; its
/// filament comes off the spools now.
#[utoipa::path(
    post,
    path = "/prints/{id}/printed",
    summary = "Mark a waiting print as printed",
    responses((status = 200, body = Print)),
)]
async fn printed(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Print>> {
    Ok(Json(
        prints::printed(
            &s.pool,
            me.id,
            id,
            None,
            &Default::default(),
            true,
            (&[], 100),
            &Default::default(),
        )
        .await?,
    ))
}

#[utoipa::path(
    post,
    path = "/prints/{id}/again",
    summary = "Log the same print once more",
    responses((status = 201, body = Print)),
)]
async fn again(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<(StatusCode, Json<Print>)> {
    let print = prints::again(&s.pool, me.id, id).await?;
    activity::print(&s.pool, me.id, Some(me.id), &print, "printed again").await;
    Ok((StatusCode::CREATED, Json(print)))
}

#[utoipa::path(
    delete,
    path = "/prints/{id}",
    summary = "Delete a print and put its filament back",
    responses((status = 204)),
)]
async fn remove(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<StatusCode> {
    let print = prints::get(&s.pool, me.id, id).await?;
    let owner = PhotoOwner {
        print_id: Some(id),
        ..Default::default()
    };
    let files = photos::file_names(&s.pool, &owner).await?;
    prints::delete(&s.pool, me.id, id).await?;
    photos::remove_files(&s.uploads, &files).await;
    activity::record(
        &s.pool,
        activity::Entry {
            owner: me.id,
            actor: Some(me.id),
            spool_id: None,
            print_id: None,
            action: activity::Action::Unprinted,
            subject: print.name,
            detail: Some("deleted, filament put back".into()),
        },
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/prints/{id}/slots",
    summary = "Add a filament to a print",
    responses((status = 201, body = Print)),
)]
async fn add_slot(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<(StatusCode, Json<Print>)> {
    Ok((
        StatusCode::CREATED,
        Json(prints::add_slot(&s.pool, me.id, id).await?),
    ))
}

#[utoipa::path(
    delete,
    path = "/prints/{id}/slots/{slot}",
    summary = "Take a filament off a print",
    responses((status = 200, body = Print)),
)]
async fn remove_slot(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, slot)): Path<(Uuid, i16)>,
) -> AppResult<Json<Print>> {
    Ok(Json(prints::remove_slot(&s.pool, me.id, id, slot).await?))
}

#[utoipa::path(
    put,
    path = "/prints/{id}/slots/{slot}",
    summary = "Choose the spool for one of a print's filaments, and log it",
    responses((status = 200, body = Print)),
)]
async fn assign(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, slot)): Path<(Uuid, i16)>,
    Json(body): Json<AssignSlot>,
) -> AppResult<Json<Print>> {
    let spool_id = body.spool_id.filter(|_| !body.skip);
    let print = prints::assign(&s.pool, me.id, id, slot, body).await?;
    if let Some(spool_id) = spool_id
        && let Ok(spool) = crate::repo::spools::get_spool(&s.pool, me.id, spool_id).await
    {
        let grams = print
            .slots
            .iter()
            .find(|x| x.slot == slot)
            .and_then(|x| x.grams)
            .map(|g| g.round_dp(0).normalize().to_string())
            .unwrap_or_default();
        let detail = format!("−{grams} g printed for {}", print.name);
        activity::spool(
            &s.pool,
            Some(me.id),
            &spool,
            activity::Action::Weight,
            Some(detail),
        )
        .await;
    }
    Ok(Json(print))
}

#[utoipa::path(
    post,
    path = "/prints/{id}/slots/{slot}/undo",
    summary = "Undo one of a print's filaments: the weight goes back on the spool",
    responses((status = 200, body = Print)),
)]
async fn undo(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, slot)): Path<(Uuid, i16)>,
) -> AppResult<Json<Print>> {
    Ok(Json(prints::undo(&s.pool, me.id, id, slot).await?))
}

/// A spool ran out partway through a print and another finished it: the
/// filament is split between them, whole or not at all. The part from the
/// spool that finished it is a new filament of the print, with `split_from`.
#[utoipa::path(
    post,
    path = "/prints/{id}/slots/{slot}/split",
    summary = "Split a filament between the spool that ran out and the one that finished the print",
    responses((status = 200, body = Print)),
)]
async fn split(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, slot)): Path<(Uuid, i16)>,
    Json(body): Json<SplitSlot>,
) -> AppResult<Json<Print>> {
    let print = prints::split(&s.pool, me.id, id, slot, &body).await?;
    // The two parts: the one that ran out, and the one split from it.
    for part in &print.slots {
        let what = if part.slot == slot {
            "printed, then it ran out, for"
        } else if part.split_from == Some(slot) {
            "printed, after another ran out, for"
        } else {
            continue;
        };
        if let Some(spool_id) = part.spool_id
            && let Ok(spool) = crate::repo::spools::get_spool(&s.pool, me.id, spool_id).await
        {
            let grams = part.grams.unwrap_or_default().round_dp(2).normalize();
            activity::spool(
                &s.pool,
                Some(me.id),
                &spool,
                activity::Action::Weight,
                Some(format!("−{grams} g {what} {}", print.name)),
            )
            .await;
        }
    }
    Ok(Json(print))
}

/// `slot` is the part from the spool that finished the print, the one with
/// `split_from`. Both spools get back what the split took, and the filament
/// is as it was before it.
#[utoipa::path(
    delete,
    path = "/prints/{id}/slots/{slot}/split",
    summary = "Undo a split: both spools and the filament are as they were",
    responses((status = 200, body = Print)),
)]
async fn unsplit(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, slot)): Path<(Uuid, i16)>,
) -> AppResult<Json<Print>> {
    Ok(Json(prints::unsplit(&s.pool, me.id, id, slot).await?))
}

/// The printer's reports showed a spool running out partway (`ran_out_at`),
/// but it didn't. The filament goes on waiting for its spool, and nothing
/// is taken from one.
#[utoipa::path(
    delete,
    path = "/prints/{id}/slots/{slot}/ran-out",
    summary = "Say that a filament's spool didn't run out",
    responses((status = 200, body = Print)),
)]
async fn not_ran_out(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, slot)): Path<(Uuid, i16)>,
) -> AppResult<Json<Print>> {
    Ok(Json(prints::not_ran_out(&s.pool, me.id, id, slot).await?))
}

#[derive(Deserialize, utoipa::IntoParams)]
struct ProfileQuery {
    filament_id: Option<Uuid>,
}

#[utoipa::path(
    get,
    path = "/slicer-profiles",
    summary = "The slicer profiles linked to your filaments",
    params(ProfileQuery),
    responses((status = 200, body = [SlicerProfile])),
)]
async fn profiles(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Query(q): Query<ProfileQuery>,
) -> AppResult<Json<Vec<SlicerProfile>>> {
    Ok(Json(prints::profiles(&s.pool, me.id, q.filament_id).await?))
}

#[utoipa::path(
    put,
    path = "/slicer-profiles",
    summary = "Link a slicer profile to a filament",
    responses((status = 200, body = SlicerProfile)),
)]
async fn save_profile(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Json(body): Json<SlicerProfile>,
) -> AppResult<Json<SlicerProfile>> {
    Ok(Json(prints::save_profile(&s.pool, me.id, &body).await?))
}

#[utoipa::path(
    delete,
    path = "/slicer-profiles/{name}",
    summary = "Forget a slicer profile",
    responses((status = 204)),
)]
async fn delete_profile(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(name): Path<String>,
) -> AppResult<StatusCode> {
    prints::delete_profile(&s.pool, me.id, &name).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::{AppError, Body, gcode, print_name, read_gcode};
    use futures_util::stream;

    /// A body that comes in `pieces` pieces of `piece`, like an upload does.
    fn pieces(piece: Vec<u8>, pieces: usize, end: &'static str) -> Body {
        let parts = (0..pieces)
            .map(move |_| piece.clone())
            .chain([end.as_bytes().to_vec()])
            .map(Ok::<_, std::io::Error>);
        Body::from_stream(stream::iter(parts))
    }

    #[tokio::test]
    async fn a_whole_file_is_read_in_passing() {
        // 48 MB of moves and the line that counts: only that line is kept.
        let moves = b"G1 X10.000 Y10.000 E0.01234\n".repeat(40_000);
        let text = read_gcode(
            pieces(moves, 43, "; filament used [g] = 12.5\n"),
            64 * 1024 * 1024,
        )
        .await
        .unwrap();
        assert_eq!(text, "; filament used [g] = 12.5\n");
        assert_eq!(gcode::parse(&text).slots.len(), 1);
    }

    #[tokio::test]
    async fn too_much_gcode_is_turned_away() {
        // Past the limit, with no length given first.
        let e = read_gcode(pieces(vec![b'\n'; 1024 * 1024], 3, ""), 2 * 1024 * 1024)
            .await
            .unwrap_err();
        assert!(
            matches!(&e, AppError::TooLarge(m) if m.contains("up to 2 MB")),
            "{e}"
        );
        // With the length given, before any of it is read.
        let e = read_gcode(Body::from(vec![b'\n'; 4096]), 1024)
            .await
            .unwrap_err();
        assert!(matches!(e, AppError::TooLarge(_)), "{e}");
        // More lines that look like settings than any slicer writes.
        let line = format!("; filament_type = {}\n", "PLA;".repeat(10_000)).into_bytes();
        let e = read_gcode(pieces(line, 200, ""), 64 * 1024 * 1024)
            .await
            .unwrap_err();
        assert!(
            matches!(&e, AppError::TooLarge(m) if m.contains("more settings")),
            "{e}"
        );
    }

    #[test]
    fn names_from_files() {
        assert_eq!(print_name(Some("Benchy_PLA_1h2m.gcode")), "Benchy_PLA_1h2m");
        assert_eq!(print_name(Some("C:\\out\\Plate 1.gcode.3mf")), "Plate 1");
        assert_eq!(print_name(Some("/tmp/x/Cube.GCODE")), "Cube");
        assert_eq!(print_name(Some("  ")), "Untitled print");
        assert_eq!(print_name(None), "Untitled print");
    }
}

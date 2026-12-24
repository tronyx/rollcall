use crate::openapi::area;
use crate::{
    AppState,
    auth::CurrentUser,
    error::AppResult,
    repo::maintenance::{
        self, MaintenanceDone, MaintenanceEntry, MaintenanceTask, NewMaintenanceEntry,
        SaveMaintenanceTask,
    },
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

pub fn routes() -> OpenApiRouter<AppState> {
    area(
        "Maintenance",
        OpenApiRouter::default()
            .routes(routes!(all_tasks))
            .routes(routes!(tasks, create_task))
            .routes(routes!(update_task, delete_task))
            .routes(routes!(done))
            .routes(routes!(log, add_entry))
            .routes(routes!(delete_entry)),
    )
}

/// `GET /api/maintenance/tasks`: every task on every printer, with how
/// close each is.
#[utoipa::path(
    get,
    path = "/maintenance/tasks",
    summary = "Your maintenance tasks on all your printers",
    description = "Each task says the print hours and days since it was last done, and whether it is `due` or `due_soon` (90% of an interval).",
    responses((status = 200, body = [MaintenanceTask])),
)]
async fn all_tasks(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
) -> AppResult<Json<Vec<MaintenanceTask>>> {
    Ok(Json(maintenance::tasks(&s.pool, me.id, None).await?))
}

#[utoipa::path(
    get,
    path = "/printers/{id}/maintenance/tasks",
    summary = "A printer's maintenance tasks",
    responses((status = 200, body = [MaintenanceTask])),
)]
async fn tasks(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Vec<MaintenanceTask>>> {
    Ok(Json(maintenance::tasks(&s.pool, me.id, Some(id)).await?))
}

#[utoipa::path(
    post,
    path = "/printers/{id}/maintenance/tasks",
    summary = "Add a maintenance task to a printer",
    description = "Set `every_hours` (print hours), `every_days`, or both: the task is due at whichever comes first.",
    responses((status = 201, body = MaintenanceTask)),
)]
async fn create_task(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<SaveMaintenanceTask>,
) -> AppResult<(StatusCode, Json<MaintenanceTask>)> {
    Ok((
        StatusCode::CREATED,
        Json(maintenance::save_task(&s.pool, me.id, id, None, body).await?),
    ))
}

#[utoipa::path(
    put,
    path = "/printers/{id}/maintenance/tasks/{task_id}",
    summary = "Change a maintenance task",
    responses((status = 200, body = MaintenanceTask)),
)]
async fn update_task(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, task_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<SaveMaintenanceTask>,
) -> AppResult<Json<MaintenanceTask>> {
    Ok(Json(
        maintenance::save_task(&s.pool, me.id, id, Some(task_id), body).await?,
    ))
}

#[utoipa::path(
    delete,
    path = "/printers/{id}/maintenance/tasks/{task_id}",
    summary = "Delete a maintenance task",
    description = "Its log entries stay, with the task's name in their note.",
    responses((status = 204)),
)]
async fn delete_task(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, task_id)): Path<(Uuid, Uuid)>,
) -> AppResult<StatusCode> {
    maintenance::delete_task(&s.pool, me.id, id, task_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/maintenance/tasks/{id}/done`: it was done, so its counters
/// start again.
#[utoipa::path(
    post,
    path = "/maintenance/tasks/{id}/done",
    summary = "Mark a maintenance task done",
    description = "Writes a log entry for the task, with an optional `note`, at `done_at` or now. Its hours and days count from the newest entry.",
    responses((status = 200, body = MaintenanceTask)),
)]
async fn done(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<MaintenanceDone>,
) -> AppResult<Json<MaintenanceTask>> {
    Ok(Json(maintenance::done(&s.pool, me.id, id, body).await?))
}

#[utoipa::path(
    get,
    path = "/printers/{id}/maintenance/log",
    summary = "What was done on a printer, newest first",
    description = "Tasks done, parts replaced (a wear reset) and free-form entries. The newest 500.",
    responses((status = 200, body = [MaintenanceEntry])),
)]
async fn log(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
) -> AppResult<Json<Vec<MaintenanceEntry>>> {
    Ok(Json(maintenance::log(&s.pool, me.id, id).await?))
}

#[utoipa::path(
    post,
    path = "/printers/{id}/maintenance/log",
    summary = "Write down work done on a printer",
    description = "A `note` like \"Replaced the belt\", one of the printer's tasks (`task_id`), or both.",
    responses((status = 201, body = MaintenanceEntry)),
)]
async fn add_entry(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path(id): Path<Uuid>,
    Json(body): Json<NewMaintenanceEntry>,
) -> AppResult<(StatusCode, Json<MaintenanceEntry>)> {
    Ok((
        StatusCode::CREATED,
        Json(maintenance::add_entry(&s.pool, me.id, id, body).await?),
    ))
}

#[utoipa::path(
    delete,
    path = "/printers/{id}/maintenance/log/{entry_id}",
    summary = "Delete a maintenance log entry",
    responses((status = 204)),
)]
async fn delete_entry(
    State(s): State<AppState>,
    CurrentUser(me): CurrentUser,
    Path((id, entry_id)): Path<(Uuid, Uuid)>,
) -> AppResult<StatusCode> {
    maintenance::delete_entry(&s.pool, me.id, id, entry_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

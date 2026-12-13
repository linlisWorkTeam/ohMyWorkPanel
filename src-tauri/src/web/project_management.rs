//! Legacy project routes. Resolve identifiers and authorize the operation in
//! one snapshot, without relying on a group or role asserted by the client.
use super::{map_acl_err, AppState, ClaimsExtractor};
use crate::{
    db::{self, ProjectResource as Resource},
    models::{
        CreateFeatureInput, CreateFeatureTaskInput, CreateRoadmapItemInput, Feature, FeatureTask,
        RoadmapItem, RoadmapOrchestration, RoadmapState, UpdateFeatureInput,
        UpdateFeatureTaskInput, UpdateRoadmapItemInput,
    },
    orchestrator,
    workflow::access::require_manager,
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use rusqlite::{Connection, TransactionBehavior};
use std::sync::Arc;

type Error = (StatusCode, String);
type Response<T> = Result<Json<T>, Error>;

fn storage(err: impl ToString) -> Error {
    (StatusCode::INTERNAL_SERVER_ERROR, err.to_string())
}

fn denied() -> Error {
    (StatusCode::FORBIDDEN, db::INVALID_PROJECT_LINKS.into())
}

fn project_error(err: String) -> Error {
    match err.as_str() {
        db::INVALID_PROJECT_LINKS | db::ARCHIVED_WORK => (StatusCode::FORBIDDEN, err),
        _ => storage(err),
    }
}

fn require_title(title: &str) -> Result<(), Error> {
    if title.trim().is_empty() {
        return Err((StatusCode::BAD_REQUEST, "title required".into()));
    }
    Ok(())
}

fn visible_features(conn: &Connection, group: &str) -> Result<Vec<Feature>, Error> {
    let mut visible = Vec::new();
    for feature in db::get_features(conn, group).map_err(storage)? {
        if db::valid_feature_links(
            conn,
            group,
            feature.assignee_member_id.as_deref(),
            feature.target_roadmap_item_id.as_deref(),
        )
        .map_err(storage)?
        {
            visible.push(feature);
        }
    }
    Ok(visible)
}

enum Access {
    Read,
    Manage,
}

fn project<T>(
    state: &AppState,
    user: &str,
    access: Access,
    resource: Resource<'_>,
    operation: impl FnOnce(&Connection, &str) -> Result<T, Error>,
) -> Response<T> {
    let mut conn = db::open_db(&state.db_path).map_err(storage)?;
    let behavior = match access {
        Access::Read => TransactionBehavior::Deferred,
        Access::Manage => TransactionBehavior::Immediate,
    };
    let tx = conn.transaction_with_behavior(behavior).map_err(storage)?;
    let exists: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM users WHERE id=?1)",
            [user],
            |r| r.get(0),
        )
        .map_err(storage)?;
    if !exists {
        return Err(denied());
    }
    let group_id = resource.group(&tx).map_err(project_error)?;
    db::require_group_access(&tx, user, &group_id).map_err(map_acl_err)?;
    let group = db::get_group(&tx, &group_id).map_err(|_| denied())?;
    if matches!(access, Access::Manage) {
        require_manager(&tx, &group, Some(user), None).map_err(map_acl_err)?;
    }
    let result = operation(&tx, &group_id)?;
    tx.commit().map_err(storage)?;
    Ok(Json(result))
}

pub(super) async fn list_roadmap_items_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group_id): Path<String>,
) -> Response<Vec<RoadmapItem>> {
    project(
        &state,
        &claims.sub,
        Access::Read,
        Resource::Group(&group_id),
        |conn, _| db::get_roadmap_items(conn, &group_id).map_err(storage),
    )
}

pub(super) async fn create_roadmap_item_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Json(input): Json<CreateRoadmapItemInput>,
) -> Response<RoadmapItem> {
    project(
        &state,
        &claims.sub,
        Access::Manage,
        Resource::Group(&input.group_id),
        |conn, _| {
            require_title(&input.title)?;
            db::create_roadmap_item_db(conn, &input).map_err(project_error)
        },
    )
}

pub(super) async fn update_roadmap_item_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(id): Path<String>,
    Json(input): Json<UpdateRoadmapItemInput>,
) -> Response<RoadmapItem> {
    project(
        &state,
        &claims.sub,
        Access::Manage,
        Resource::Item(&id),
        |conn, _| db::update_roadmap_item_db(conn, &id, &input).map_err(project_error),
    )
}

pub(super) async fn delete_roadmap_item_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(id): Path<String>,
) -> Response<()> {
    project(
        &state,
        &claims.sub,
        Access::Manage,
        Resource::Item(&id),
        |conn, _| db::delete_roadmap_item_db(conn, &id).map_err(project_error),
    )
}

pub(super) async fn list_features_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group_id): Path<String>,
) -> Response<Vec<Feature>> {
    project(
        &state,
        &claims.sub,
        Access::Read,
        Resource::Group(&group_id),
        visible_features,
    )
}

pub(super) async fn create_feature_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Json(input): Json<CreateFeatureInput>,
) -> Response<Feature> {
    project(
        &state,
        &claims.sub,
        Access::Manage,
        Resource::Group(&input.group_id),
        |conn, _| {
            require_title(&input.title)?;
            db::create_feature_db(conn, &input).map_err(project_error)
        },
    )
}

pub(super) async fn update_feature_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(id): Path<String>,
    Json(input): Json<UpdateFeatureInput>,
) -> Response<Feature> {
    project(
        &state,
        &claims.sub,
        Access::Manage,
        Resource::Feature(&id),
        |conn, _| db::update_feature_db(conn, &id, &input).map_err(project_error),
    )
}

pub(super) async fn delete_feature_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(id): Path<String>,
) -> Response<()> {
    project(
        &state,
        &claims.sub,
        Access::Manage,
        Resource::Feature(&id),
        |conn, _| db::delete_feature_db(conn, &id).map_err(project_error),
    )
}

pub(super) async fn list_feature_tasks_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(feature_id): Path<String>,
) -> Response<Vec<FeatureTask>> {
    project(
        &state,
        &claims.sub,
        Access::Read,
        Resource::Feature(&feature_id),
        |conn, _| db::get_feature_tasks(conn, &feature_id).map_err(storage),
    )
}

pub(super) async fn create_feature_task_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Json(input): Json<CreateFeatureTaskInput>,
) -> Response<FeatureTask> {
    project(
        &state,
        &claims.sub,
        Access::Manage,
        Resource::Feature(&input.feature_id),
        |conn, _| {
            require_title(&input.title)?;
            db::create_feature_task_db(conn, &input).map_err(project_error)
        },
    )
}

pub(super) async fn update_feature_task_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(id): Path<String>,
    Json(input): Json<UpdateFeatureTaskInput>,
) -> Response<FeatureTask> {
    project(
        &state,
        &claims.sub,
        Access::Manage,
        Resource::Task(&id),
        |conn, _| db::update_feature_task_db(conn, &id, &input).map_err(project_error),
    )
}

pub(super) async fn delete_feature_task_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(id): Path<String>,
) -> Response<()> {
    project(
        &state,
        &claims.sub,
        Access::Manage,
        Resource::Task(&id),
        |conn, _| db::delete_feature_task_db(conn, &id).map_err(project_error),
    )
}

pub(super) async fn get_roadmap_state_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group_id): Path<String>,
) -> Response<RoadmapState> {
    project(
        &state,
        &claims.sub,
        Access::Read,
        Resource::Group(&group_id),
        |conn, group| {
            let features = visible_features(conn, group)?;
            let mut tasks = Vec::new();
            for feature in &features {
                tasks.extend(db::get_feature_tasks(conn, &feature.id).map_err(storage)?);
            }
            Ok(RoadmapState {
                group_id: group.into(),
                items: db::get_roadmap_items(conn, group).map_err(storage)?,
                features,
                tasks,
            })
        },
    )
}

pub(super) async fn list_orchestrations_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(group_id): Path<String>,
) -> Response<Vec<RoadmapOrchestration>> {
    project(
        &state,
        &claims.sub,
        Access::Read,
        Resource::Group(&group_id),
        |conn, group| {
            let mut visible = Vec::new();
            for orch in orchestrator::list_orchestrations(conn, group).map_err(storage)? {
                if orchestrator::belongs(conn, &orch).map_err(storage)? {
                    visible.push(orch);
                }
            }
            Ok(visible)
        },
    )
}

fn orchestration_error(err: String) -> Error {
    if err.contains("无权") {
        (StatusCode::FORBIDDEN, err)
    } else {
        (StatusCode::BAD_REQUEST, err)
    }
}

pub(super) async fn start_roadmap_item_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(id): Path<String>,
) -> Response<RoadmapOrchestration> {
    orchestrator::start_roadmap_item_web(
        &state.db_path,
        &id,
        &state.tx,
        state.sched.clone(),
        &claims.sub,
    )
    .map(Json)
    .map_err(orchestration_error)
}

pub(super) async fn pause_orchestration_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(id): Path<String>,
) -> Response<RoadmapOrchestration> {
    orchestrator::pause_orchestration_web(&state.db_path, &id, &state.tx, &claims.sub)
        .map(Json)
        .map_err(orchestration_error)
}

pub(super) async fn resume_orchestration_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(id): Path<String>,
) -> Response<RoadmapOrchestration> {
    orchestrator::resume_orchestration_web(
        &state.db_path,
        &id,
        &state.tx,
        state.sched.clone(),
        &claims.sub,
    )
    .map(Json)
    .map_err(orchestration_error)
}

pub(super) async fn cancel_orchestration_web(
    State(state): State<Arc<AppState>>,
    ClaimsExtractor(claims): ClaimsExtractor,
    Path(id): Path<String>,
) -> Response<RoadmapOrchestration> {
    orchestrator::cancel_orchestration_web(&state.db_path, &id, &state.tx, &claims.sub)
        .map(Json)
        .map_err(orchestration_error)
}

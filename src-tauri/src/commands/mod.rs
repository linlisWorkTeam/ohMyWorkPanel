use crate::adapters::AdapterKind;
use crate::db::{
    assert_member_mutable, create_feature_db, create_feature_task_db, create_roadmap_item_db,
    delete_experience as delete_experience_db, delete_feature_db, delete_feature_task_db,
    delete_roadmap_item_db, get_feature_tasks, get_features, get_group, get_groups,
    get_roadmap_items, get_roadmap_state_db, get_settings_from, group_state, id, now, open_db,
    query_experiences as query_experiences_db, run_from_row, save_experience as save_experience_db,
    update_feature_db, update_feature_task_db, update_roadmap_item_db, AppResult,
};
use crate::event_sender::EventSender;
use crate::groups::{
    guide_access,
    rule_access::{self, Change, RuleView},
    rules::{self, RuleConfig},
};
use crate::logger::{self, LogEntry, LogQuery};
use crate::models::{
    AddMemberInput, Bootstrap, ChatEvent, CreateFeatureInput, CreateFeatureTaskInput,
    CreateGroupInput, CreateRoadmapItemInput, Experience, Feature, FeatureTask, GroupState, Member,
    PresetRole, RoadmapItem, RoadmapState, RuntimeSettings, SendResult, TaskRun,
    UpdateFeatureInput, UpdateFeatureTaskInput, UpdateRoadmapItemInput,
};
use crate::scheduler::{schedule_group, SchedulerState};
use crate::AppState;
pub mod cli_switch;
pub mod deletion;
pub mod desktop;
pub mod goals;
pub mod group_profiles;
pub mod lifecycle;
pub mod worker_profiles;
pub use goals::*;
pub mod workflow;
pub use workflow::*;
pub mod marketing;
pub use marketing::*;
pub mod members;
pub use members::*;
pub mod pm;
pub use pm::*;
pub mod notifications;
pub mod observability;
pub use observability::*;
pub mod ops;
pub use ops::*;
pub mod chat;
pub use chat::*;
pub mod update;
pub use update::*;
pub mod agents;
pub use agents::*;

use rusqlite::{params, OptionalExtension};
use std::{sync::atomic::Ordering, time::Duration};
use tauri::{AppHandle, Emitter, State};
use tokio::process::Command;

/// Convert Tauri AppState+AppHandle to SchedulerState for use by scheduler functions
pub(crate) fn to_scheduler(state: &AppState, app: &AppHandle) -> SchedulerState {
    SchedulerState {
        db_path: state.db_path.clone(),
        event_sender: EventSender::Tauri(app.clone()),
        cancellations: state.cancellations.clone(),
        scheduling_groups: state.scheduling_groups.clone(),
        live_sessions: state.live_sessions.clone(),
    }
}

#[tauri::command]
pub fn bootstrap(state: State<'_, AppState>) -> AppResult<Bootstrap> {
    let conn = open_db(&state.db_path)?;
    if !matches!(
        crate::accounts::desktop::startup(&conn)?,
        crate::accounts::desktop::Startup::Ready { .. }
    ) {
        return Err("请先完成本地管理员设置及初始化。".into());
    }
    Ok(Bootstrap {
        groups: get_groups(&conn)?,
    })
}

#[tauri::command]
pub fn get_group_state(group_id: String, state: State<'_, AppState>) -> AppResult<GroupState> {
    group_state(&open_db(&state.db_path)?, &group_id)
}

#[tauri::command]
pub fn get_runtime_settings(state: State<'_, AppState>) -> AppResult<RuntimeSettings> {
    get_settings_from(&open_db(&state.db_path)?)
}

#[tauri::command]
pub fn update_runtime_settings(
    settings: RuntimeSettings,
    state: State<'_, AppState>,
) -> AppResult<RuntimeSettings> {
    if settings.max_concurrent_runs < 1
        || settings.run_timeout_seconds < 30
        || settings.context_message_limit < 5
        || !(5..=40).contains(&settings.chat_context_message_limit)
        || !(0..=4).contains(&settings.max_delegation_depth)
    {
        return Err("运行设置超出允许范围。".into());
    }
    if !(1..=30).contains(&settings.heartbeat_focus_seconds)
        || !(1..=60).contains(&settings.heartbeat_background_seconds)
    {
        return Err("心跳间隔超出允许范围。".into());
    }
    let conn = open_db(&state.db_path)?;
    for (key, value) in [
        ("max_concurrent_runs", settings.max_concurrent_runs),
        ("run_timeout_seconds", settings.run_timeout_seconds),
        ("context_message_limit", settings.context_message_limit),
        (
            "chat_context_message_limit",
            settings.chat_context_message_limit,
        ),
        ("max_delegation_depth", settings.max_delegation_depth),
        (
            "heartbeat_auto",
            if settings.heartbeat_auto { 1 } else { 0 },
        ),
        ("heartbeat_focus_seconds", settings.heartbeat_focus_seconds),
        (
            "heartbeat_background_seconds",
            settings.heartbeat_background_seconds,
        ),
    ] {
        conn.execute(
            "INSERT INTO app_settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, value.to_string()],
        )
        .map_err(|e| e.to_string())?;
    }
    get_settings_from(&conn)
}

#[tauri::command]
pub fn create_group(input: CreateGroupInput, state: State<'_, AppState>) -> AppResult<GroupState> {
    use crate::groups::project::{create, CreateError};
    create(&mut open_db(&state.db_path)?, input, None).map_err(|err| match err {
        CreateError::Denied(e) | CreateError::Invalid(e) | CreateError::Storage(e) => e,
    })
}

#[tauri::command]
pub fn list_server_dir(path: String) -> AppResult<crate::fs_browse::DirListing> {
    crate::fs_browse::list_server_dir(&path)
}

#[tauri::command]
pub fn create_server_dir(parent: String, name: String) -> AppResult<String> {
    crate::fs_browse::create_server_dir(&parent, &name).map(|p| p.to_string_lossy().into_owned())
}

#[tauri::command]
pub fn update_group_workspace_cmd(
    group_id: String,
    workspace_path: String,
    state: State<'_, AppState>,
) -> AppResult<crate::models::Group> {
    let conn = open_db(&state.db_path)?;
    crate::db::edit_group_config(&conn, || {
        guide_access::require_mutable(&conn, &group_id)?;
        if get_group(&conn, &group_id)?.archived {
            return Err(crate::db::ARCHIVED_CONFIG.into());
        }
        let workspace = crate::fs_browse::resolve_server_dir(&workspace_path)?;
        crate::db::update_group_workspace(&conn, &group_id, workspace.to_string_lossy().as_ref())
    })
}

// Opening a member directory may create it. Serialize that work and the
// underlying setting with archive so rejection never creates local paths.
fn edit_member_profile(
    conn: &rusqlite::Connection,
    id: &str,
    edit: impl FnOnce() -> AppResult<()>,
) -> AppResult<Member> {
    crate::db::edit_group_config(conn, || {
        assert_member_mutable(conn, id)?;
        edit()?;
        crate::db::get_member(conn, id)
    })
}

#[tauri::command]
pub fn update_member_workspace_cmd(
    member_id: String,
    workspace_path: String,
    state: State<'_, AppState>,
) -> AppResult<crate::models::Member> {
    let conn = open_db(&state.db_path)?;
    edit_member_profile(&conn, &member_id, || {
        let member = crate::db::get_member(&conn, &member_id)?;
        crate::db::require_config_writable(&conn, &member.group_id)?;
        let group = get_group(&conn, &member.group_id)?;
        let resolved = crate::memory::resolve_agent_workspace(
            std::path::Path::new(&group.workspace_path),
            &member_id,
            Some(&workspace_path),
            group.is_system,
        )?;
        crate::db::set_member_workspace(&conn, &member_id, resolved.to_string_lossy().as_ref())
    })
}

fn change_rules(state: &AppState, group: &str, change: Change) -> AppResult<RuleView> {
    let mut conn = open_db(&state.db_path)?;
    guide_access::require_mutable(&conn, group)?;
    if !rules::creator(&conn, group, None)? {
        return Err("仅群创建者可以修改群规则。".into());
    }
    crate::db::require_config_writable(&conn, group)?;
    rule_access::desktop_check(&state.db_path, group)?;
    rule_access::write(&mut conn, group, None, change)
}

#[tauri::command]
pub fn get_group_rules(group_id: String, state: State<'_, AppState>) -> AppResult<RuleView> {
    let conn = open_db(&state.db_path)?;
    rule_access::view(&conn, &group_id, None)
}

#[tauri::command]
pub fn set_group_rules(input: RuleConfig, state: State<'_, AppState>) -> AppResult<RuleView> {
    change_rules(&state, &input.group_id.clone(), Change::Full(input))
}

#[tauri::command]
pub fn get_group_announcement(
    group_id: String,
    state: State<'_, AppState>,
) -> AppResult<crate::models::Group> {
    let conn = open_db(&state.db_path)?;
    guide_access::require_visible(&conn, &group_id)?;
    get_group(&conn, &group_id)
}

#[tauri::command]
pub fn set_group_announcement_cmd(
    group_id: String,
    announcement: String,
    state: State<'_, AppState>,
) -> AppResult<crate::models::Group> {
    change_rules(&state, &group_id, Change::Text(announcement))?;
    get_group(&open_db(&state.db_path)?, &group_id)
}

#[tauri::command]
pub fn set_group_archived_cmd(
    group_id: String,
    archived: bool,
    state: State<'_, AppState>,
) -> AppResult<crate::models::Group> {
    lifecycle::apply_group_archive_cmd(group_id, archived, None, state)
}

#[tauri::command]
pub fn update_member_model_cmd(
    member_id: String,
    model: Option<String>,
    state: State<'_, AppState>,
) -> AppResult<Member> {
    let mut conn = open_db(&state.db_path)?;
    let tx = conn
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let saved = crate::agents::model_choice::legacy(&tx, &member_id, model.as_deref())
        .map_err(|e| e.message().to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(saved)
}

/// 人类对「待审批」任务的裁决（P2：审批内联）。
/// decision: approved → review_status=approved/status=completed；rejected → rejected/changes_requested。
/// 解析 "x.y.z" / "x.y.z-beta" / "x.y.z+build" → 数值三元组（忽略预发布/构建后缀）。
/// （比较逻辑与单测见 models::parse_version / models::is_newer_version，双特性共同编译。）
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub enabled: bool,
    pub current_version: String,
    pub latest_version: Option<String>,
    pub has_update: bool,
    pub notes: Option<String>,
    pub download_url: Option<String>,
    pub sha256: Option<String>,
    pub error: Option<String>,
}

/// 检查更新：拉取更新清单（{version,notes,url,sha256}），与当前版本比较。
/// 未配置 manifest_url 时的自动发现候选源（依次尝试，取第一个可解析的清单）：
/// 1) 本机灰度 Web 服务（出包脚本同步 dist/update.json）
/// 2) 云端发布源（ECS 灰度 Web；正式发布时部署清单+安装包）
const DEFAULT_MANIFEST_CANDIDATES: [&str; 2] = [
    "http://127.0.0.1:8082/update.json",
    "http://101.132.60.79:8081/update.json",
];

// ============================================================================
// 版本 / Wave 工作流（Desktop 桥——与 web handler 同语义；桌面为单机无登录）
// ============================================================================

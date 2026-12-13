pub mod accounts;
pub mod agents;
pub(crate) mod groups;
pub mod operations;

// Compatibility re-exports preserve existing Rust paths while the filesystem is
// organized by product domain. New code should use the domain paths.
pub use accounts::{auth, presence};
pub(crate) use agents::adapters;
pub use agents::{agent_config, model_catalog};
pub use operations::{keepalive, logger, metrics, ops, release_drain};

pub mod a2a;

pub mod codex_proxy;
#[cfg(feature = "gui")]
mod commands;
mod context_policy;
mod context_seams;
pub mod db;
pub mod db_migrations;
pub mod event_sender;
pub mod extensions;
pub mod fs_browse;
pub mod git_inspect;
pub mod goals;
pub mod kernel;
pub mod live_prompt;
pub mod marketing;
pub mod memory;
mod message_content;
mod models;
mod ocr;
pub mod orchestrator;
pub mod plugins;
pub mod routing;
pub mod scheduler;
pub mod web;
pub mod wiki_context;
pub mod workflow;

#[cfg(feature = "gui")]
use accounts::desktop::initialize as init_desktop_db;
pub use adapters::manifest::reload_manifests as reload_cli_adapter_manifests;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{atomic::AtomicBool, Arc, Mutex},
};

#[cfg(feature = "gui")]
use std::fs;
#[cfg(feature = "gui")]
use tauri::Manager;

#[derive(Clone)]
pub struct AppState {
    #[cfg(feature = "gui")]
    pub app_handle: tauri::AppHandle,
    pub db_path: PathBuf,
    pub cancellations: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    pub scheduling_groups: Arc<Mutex<HashSet<String>>>,
    pub live_sessions: Arc<Mutex<HashMap<String, i64>>>,
}

#[cfg(feature = "gui")]
pub fn run() {
    #[cfg(windows)]
    if operations::update::supervisor::run_companion() {
        return;
    }
    tauri::Builder::default()
        .plugin(operations::desktop::instance::plugin())
        .plugin(tauri_plugin_dialog::init())
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" {
                    api.prevent_close();
                    use operations::desktop::tray;
                    tray::request(window.app_handle(), tray::Request::Close);
                }
            }
        })
        .setup(|app| {
            let dir = app
                .path()
                .app_data_dir()
                .map_err(|e| std::io::Error::other(e.to_string()))?;
            fs::create_dir_all(&dir)?;
            let db_path = dir.join("ohmyworkpanel.sqlite3");
            #[cfg(windows)]
            operations::update::supervisor::cleanup(&dir);
            init_desktop_db(&db_path).map_err(std::io::Error::other)?;
            goals::service::recover_on_startup(&db_path).map_err(std::io::Error::other)?;
            if let Ok(groups) = groups::rule_access::groups(&db_path) {
                for id in groups {
                    let _ = groups::rule_access::desktop_check(&db_path, &id);
                }
            }
            #[cfg(any(windows, target_os = "linux"))]
            operations::notifications::desktop::listen(app);
            let state = AppState {
                app_handle: app.handle().clone(),
                db_path,
                cancellations: Arc::new(Mutex::new(HashMap::new())),
                scheduling_groups: Arc::new(Mutex::new(HashSet::new())),
                live_sessions: Arc::new(Mutex::new(HashMap::new())),
            };
            // Goal 自动推进：扫描 active + auto_advance 的目标，默认无目标时为空转。
            let sched = crate::scheduler::SchedulerState {
                db_path: state.db_path.clone(),
                event_sender: crate::event_sender::EventSender::Tauri(app.handle().clone()),
                cancellations: state.cancellations.clone(),
                scheduling_groups: state.scheduling_groups.clone(),
                live_sessions: state.live_sessions.clone(),
            };
            tauri::async_runtime::spawn(scheduler::collaboration_loop(sched.clone()));
            let wake = sched.clone();
            tauri::async_runtime::spawn(async move {
                match db::open_db(&wake.db_path)
                    .and_then(|conn| groups::queue_lifecycle::desktop_wakeups(&conn))
                {
                    Ok(groups) => {
                        for group in groups {
                            scheduler::schedule_group(wake.clone(), group);
                        }
                    }
                    Err(err) => eprintln!("恢复项目等待队列失败：{err}"),
                }
            });
            tauri::async_runtime::spawn(crate::goals::autopilot_loop::run_forever(
                state.db_path.clone(),
                sched,
                std::time::Duration::from_secs(10),
            ));
            app.manage(agents::desktop_setup::Pending::default());
            app.manage(state);
            if let Err(error) = operations::desktop::tray::install(app) {
                eprintln!("系统托盘不可用：{error}");
            }
            operations::desktop::instance::listen(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::desktop::desktop_startup,
            commands::desktop::create_desktop_admin,
            commands::desktop::desktop_environment,
            commands::desktop::desktop_install_cli,
            commands::desktop::desktop_preview_config,
            commands::desktop::desktop_cancel_config,
            commands::desktop::desktop_confirm_config,
            commands::desktop::desktop_resume_setup,
            commands::desktop::desktop_set_cli_confirmed,
            commands::desktop::finish_desktop_setup,
            commands::bootstrap,
            commands::get_group_state,
            commands::list_messages_before,
            commands::get_message_channel_part,
            commands::get_runtime_settings,
            commands::update_runtime_settings,
            commands::create_group,
            commands::add_member,
            commands::list_joinable_users,
            commands::remove_member,
            commands::purge_member,
            commands::set_admin,
            commands::send_message,
            commands::list_agent_git_actions,
            commands::decide_agent_git_action,
            commands::list_waiting_requests,
            commands::save_waiting_request,
            commands::remove_waiting_request,
            commands::send_waiting_request,
            commands::queue_action,
            commands::cancel_run,
            commands::retry_run,
            commands::set_run_review,
            commands::vote_message,
            commands::get_message_feedback,
            commands::get_run_delivery,
            commands::get_run_phases,
            commands::get_version_board,
            commands::select_current_version,
            commands::accept_version_suggestion,
            commands::preview_version_git,
            commands::set_version_git,
            commands::create_project_version,
            commands::update_version_roadmap,
            commands::start_version_ask,
            commands::cancel_version_ask,
            commands::approve_version_waves,
            commands::play_wave,
            commands::pause_wave,
            commands::advance_wave,
            commands::play_version,
            commands::pause_version,
            commands::decide_version_acceptance,
            commands::preview_git_release,
            commands::confirm_git_release,
            commands::recover_git_release,
            commands::release_version,
            commands::set_member_api_url,
            commands::set_member_api_key,
            commands::check_for_update,
            commands::download_update,
            commands::exit_and_install,
            commands::detect_agent,
            commands::ocr_image,
            commands::ocr_image_base64,
            commands::get_preset_roles_command,
            // PM: Roadmap Items
            commands::list_roadmap_items,
            commands::create_roadmap_item,
            commands::update_roadmap_item,
            commands::delete_roadmap_item,
            // PM: Features
            commands::list_features,
            commands::create_feature,
            commands::update_feature,
            commands::delete_feature,
            // PM: Feature Tasks
            commands::list_feature_tasks,
            commands::create_feature_task,
            commands::update_feature_task,
            commands::delete_feature_task,
            // PM: Aggregated
            commands::get_roadmap_state,
            // Shared Memory: Experiences
            commands::save_experience,
            commands::query_experiences,
            commands::delete_experience,
            // Logs
            commands::runtime_metrics,
            commands::notifications::list_notifications,
            commands::notifications::read_notifications,
            commands::notifications::notification_target,
            commands::monitor_trace,
            commands::monitor_alerts,
            commands::save_monitor_limits,
            commands::host_metrics,
            commands::platform_report,
            commands::export_logs,
            commands::search_logs,
            commands::list_logs,
            commands::count_logs,
            commands::clear_logs,
            commands::list_server_dir,
            commands::create_server_dir,
            commands::group_profiles::list_group_profiles_cmd,
            commands::group_profiles::update_group_profile_cmd,
            commands::group_profiles::scene_history_cmd,
            commands::group_profiles::update_group_scene_cmd,
            commands::cli_switch::switch_member_cli,
            commands::cli_switch::set_member_cli_setting,
            commands::cli_switch::set_member_model_choice,
            commands::cli_switch::refresh_member_model_catalog,
            commands::cli_switch::get_member_effort,
            commands::cli_switch::set_member_effort,
            commands::cli_switch::get_member_cli_limits,
            commands::cli_switch::set_member_cli_limits,
            commands::cli_switch::get_member_panel_tools,
            commands::cli_switch::set_member_panel_tools,
            commands::worker_profiles::list_worker_profiles,
            commands::worker_profiles::get_worker_profile,
            commands::worker_profiles::update_worker_profile,
            commands::update_group_workspace_cmd,
            commands::update_member_workspace_cmd,
            commands::get_group_rules,
            commands::set_group_rules,
            commands::get_group_announcement,
            commands::set_group_announcement_cmd,
            commands::ops_release_status,
            commands::ops_job_status,
            commands::ops_run_test_gate,
            commands::ops_deploy_canary,
            commands::deletion::preview_group_deletion_cmd,
            commands::deletion::delete_project_group_cmd,
            commands::lifecycle::preview_group_archive_cmd,
            commands::lifecycle::apply_group_archive_cmd,
            commands::set_group_archived_cmd,
            commands::update_member_model_cmd,
            commands::create_marketing_campaign,
            commands::list_marketing_campaigns,
            commands::get_marketing_campaign,
            commands::revise_marketing_campaign,
            commands::approve_marketing_campaign,
            commands::export_marketing_campaign,
            commands::list_goals,
            commands::get_goal,
            commands::create_goal,
            commands::start_goal,
            commands::pause_goal,
            commands::approve_goal,
            commands::decide_goal_acceptance,
            commands::decide_goal_change,
            commands::abort_goal,
            commands::advance_goal,
            commands::set_goal_auto_advance,
        ])
        .run(tauri::generate_context!())
        .expect("Failed to launch ohMyWorkPanel");
}

#[cfg(not(feature = "gui"))]
pub fn run() {}
